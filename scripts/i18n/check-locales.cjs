#!/usr/bin/env node
'use strict';

const fs = require('node:fs');
const path = require('node:path');

const LANGS = ['vi', 'en', 'zh'];

/**
 * Parse a flat JSON object and detect duplicate top-level keys.
 */
function parseFlatJsonWithDuplicateCheck(rawText) {
  const text = rawText.replace(/^\uFEFF/, '');
  let parsed;
  try {
    parsed = JSON.parse(text);
  } catch (err) {
    return { ok: false, errors: [{ type: 'invalid_json', message: err.message }], data: null };
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return { ok: false, errors: [{ type: 'invalid_root', message: 'Root must be a JSON object' }], data: null };
  }

  // Scan top-level object keys (depth === 1) to catch duplicate keys overwritten by JSON.parse.
  const seenKeys = new Set();
  const dupErrors = [];
  let depth = 0;
  let inString = false;
  let escape = false;
  let expectingKey = false;
  let curStr = '';
  let readingKey = false;

  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (inString) {
      if (escape) {
        curStr += ch;
        escape = false;
        continue;
      }
      if (ch === '\\') {
        curStr += ch;
        escape = true;
        continue;
      }
      if (ch === '"') {
        inString = false;
        if (readingKey) {
          let decodedKey = curStr;
          try {
            decodedKey = JSON.parse(`"${curStr}"`);
          } catch {
            // Keep raw string if decode fails
          }
          if (seenKeys.has(decodedKey)) {
            dupErrors.push({ type: 'duplicate_key', key: decodedKey });
          } else {
            seenKeys.add(decodedKey);
          }
          readingKey = false;
        }
        curStr = '';
        continue;
      }
      if (readingKey) curStr += ch;
      continue;
    }

    if (ch === '"') {
      inString = true;
      curStr = '';
      if (depth === 1 && expectingKey) {
        readingKey = true;
        expectingKey = false;
      }
      continue;
    }
    if (ch === '{') {
      depth++;
      if (depth === 1) expectingKey = true;
      continue;
    }
    if (ch === '}') {
      depth--;
      expectingKey = false;
      continue;
    }
    if (ch === ',' && depth === 1) {
      expectingKey = true;
    }
  }

  if (dupErrors.length > 0) {
    return { ok: false, errors: dupErrors, data: parsed };
  }
  return { ok: true, errors: [], data: parsed };
}

function extractPlaceholders(str) {
  const set = new Set();
  const re = /\{([a-zA-Z0-9_]+)\}/g;
  let m;
  while ((m = re.exec(str)) !== null) {
    set.add(m[1]);
  }
  return Array.from(set).sort();
}

function validateLocalesDir(localesDir, options = {}) {
  const errors = [];
  const dicts = {};

  for (const lang of LANGS) {
    const filePath = path.join(localesDir, `${lang}.json`);
    if (!fs.existsSync(filePath)) {
      errors.push({ type: 'missing_file', lang, key: '', message: `Missing ${lang}.json` });
      continue;
    }
    const raw = fs.readFileSync(filePath, 'utf8');
    const parsed = parseFlatJsonWithDuplicateCheck(raw);
    if (!parsed.ok) {
      for (const e of parsed.errors) {
        errors.push({ ...e, lang, key: e.key || '', message: `${lang}.json: ${e.type}${e.key ? ` (${e.key})` : ''}` });
      }
      continue;
    }
    dicts[lang] = parsed.data;
    for (const [key, val] of Object.entries(parsed.data)) {
      if (typeof val !== 'string') {
        errors.push({ type: 'non_string_value', lang, key, message: `${lang}.${key}: value must be string` });
      } else if (val.trim() === '') {
        errors.push({ type: 'empty_value', lang, key, message: `${lang}.${key}: value is empty` });
      }
    }
  }

  if (!dicts.vi) {
    return { ok: false, errors };
  }

  const viKeys = Object.keys(dicts.vi);
  for (const lang of ['en', 'zh']) {
    const target = dicts[lang];
    if (!target) continue;

    for (const key of viKeys) {
      if (!Object.prototype.hasOwnProperty.call(target, key)) {
        errors.push({ type: 'missing_key', lang, key, message: `${lang}: missing key '${key}'` });
        continue;
      }
      const viVal = dicts.vi[key];
      const tgtVal = target[key];
      if (typeof viVal === 'string' && typeof tgtVal === 'string') {
        const expectedPh = extractPlaceholders(viVal);
        const actualPh = extractPlaceholders(tgtVal);
        if (JSON.stringify(expectedPh) !== JSON.stringify(actualPh)) {
          errors.push({
            type: 'placeholder_mismatch',
            lang,
            key,
            expected: expectedPh,
            actual: actualPh,
            message: `${lang}.${key}: placeholder mismatch (expected [${expectedPh.join(',')}], got [${actualPh.join(',')}])`
          });
        }
      }
    }

    for (const key of Object.keys(target)) {
      if (!Object.prototype.hasOwnProperty.call(dicts.vi, key)) {
        errors.push({ type: 'extra_key', lang, key, message: `${lang}: extra key '${key}' not in vi.json` });
      }
    }
  }

  if (options.scanRoot) {
    const usedKeys = scanUsedKeys(options.scanRoot);
    for (const ref of usedKeys) {
      if (!Object.prototype.hasOwnProperty.call(dicts.vi, ref.key)) {
        errors.push({
          type: 'unknown_used_key',
          lang: 'vi',
          key: ref.key,
          file: ref.file,
          message: `vi.json missing key '${ref.key}' referenced in ${ref.file}`
        });
      }
    }
  }

  return { ok: errors.length === 0, errors };
}

function collectFiles(dir, exts, out = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === '.git' || entry.name === 'node_modules' || entry.name === '.claude' || entry.name === '.local') continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      collectFiles(full, exts, out);
    } else if (exts.some(ext => entry.name.endsWith(ext))) {
      out.push(full);
    }
  }
  return out;
}

function scanUsedKeys(scanRoot) {
  const refs = [];
  const files = [
    ...collectFiles(path.join(scanRoot, 'windows-v3.0/tools'), ['.go', '.js', '.html']),
    ...collectFiles(scanRoot, ['.bat']).filter(f => !f.includes('Test_') && !f.includes('Build_'))
  ];
  const patterns = [
    /\bi18n\.(?:T|Format)\([^,]+,\s*"([a-zA-Z0-9_.-]+)"/g,
    /\bdata-i18n(?:-title|-aria-label|-placeholder)?="([a-zA-Z0-9_.-]+)"/g,
    /\bWebI18n\.t\(\s*['"]([a-zA-Z0-9_.-]+)['"]/g
  ];
  for (const file of files) {
    if (file.endsWith('_test.go') || file.endsWith('.test.cjs')) continue;
    const content = fs.readFileSync(file, 'utf8');
    for (const re of patterns) {
      re.lastIndex = 0;
      let m;
      while ((m = re.exec(content)) !== null) {
        refs.push({ key: m[1], file: path.relative(scanRoot, file) });
      }
    }
    if (file.endsWith('.bat')) {
      for (const line of content.split(/\r?\n/)) {
        const km = line.match(/^::\s*I18N_KEYS:\s*(.+)$/i);
        if (km) {
          for (const k of km[1].split(',').map(s => s.trim()).filter(Boolean)) {
            refs.push({ key: k, file: path.relative(scanRoot, file) });
          }
        }
      }
    }
  }
  return refs;
}

if (require.main === module) {
  const args = process.argv.slice(2);
  let localesDir = path.resolve(__dirname, '../../windows-v3.0/tools/40hxcore/i18n/locales');
  let scanRoot = path.resolve(__dirname, '../..');
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--locales-dir' && args[i + 1]) {
      localesDir = path.resolve(args[++i]);
    } else if (args[i] === '--scan-root' && args[i + 1]) {
      scanRoot = path.resolve(args[++i]);
    } else if (args[i] === '--no-scan') {
      scanRoot = '';
    }
  }
  const res = validateLocalesDir(localesDir, { scanRoot: scanRoot || undefined });
  if (!res.ok) {
    for (const err of res.errors) {
      console.error(`ERROR [${err.type}] ${err.message}`);
    }
    process.exit(1);
  }
  console.log(`PASS i18n locale check (${localesDir})`);
}

module.exports = {
  parseFlatJsonWithDuplicateCheck,
  extractPlaceholders,
  validateLocalesDir,
  scanUsedKeys
};
