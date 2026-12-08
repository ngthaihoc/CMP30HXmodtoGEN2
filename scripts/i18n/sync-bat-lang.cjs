#!/usr/bin/env node
'use strict';

const fs = require('node:fs');
const path = require('node:path');

const BEGIN_MARKER = ':: === BEGIN_LOAD_LANG ===';
const END_MARKER = ':: === END_LOAD_LANG ===';

function keyToVarName(prefix, key) {
  return prefix + key.replace(/[^a-zA-Z0-9]+/g, '_').toUpperCase();
}

function escapeForBatSet(value, mode) {
  if (/[\r\n]/.test(value)) {
    throw new Error(`BAT i18n string cannot contain newlines: ${JSON.stringify(value)}`);
  }
  if (value.includes('"')) {
    throw new Error(`BAT i18n string cannot contain double quotes (use single quotes): ${JSON.stringify(value)}`);
  }
  let escaped = value.replace(/%/g, '%%');
  if (mode === 'enable') {
    escaped = escaped.replace(/!/g, '^!');
  }
  return escaped;
}

function loadLocales(localesDir) {
  const dicts = {};
  for (const lang of ['vi', 'en', 'zh']) {
    const p = path.join(localesDir, `${lang}.json`);
    dicts[lang] = JSON.parse(fs.readFileSync(p, 'utf8').replace(/^\uFEFF/, ''));
  }
  return dicts;
}

function renderLoadLangBlock(keys, dicts, options = {}) {
  const mode = options.mode === 'enable' ? 'enable' : 'disable';
  const prefix = options.prefix || 'MSG_';
  const lines = [
    BEGIN_MARKER,
    ':load_lang',
    'set "_I18N_RAW=%~1"',
    'set "CMP_LANG=vi"',
    'if /i "%_I18N_RAW%"=="en" set "CMP_LANG=en"',
    'if /i "%_I18N_RAW:~0,3%"=="en-" set "CMP_LANG=en"',
    'if /i "%_I18N_RAW:~0,3%"=="en_" set "CMP_LANG=en"',
    'if /i "%_I18N_RAW%"=="english" set "CMP_LANG=en"',
    'if /i "%_I18N_RAW%"=="zh" set "CMP_LANG=zh"',
    'if /i "%_I18N_RAW:~0,3%"=="zh-" set "CMP_LANG=zh"',
    'if /i "%_I18N_RAW:~0,3%"=="zh_" set "CMP_LANG=zh"',
    'if /i "%_I18N_RAW%"=="cn" set "CMP_LANG=zh"',
    'if /i "%_I18N_RAW%"=="chs" set "CMP_LANG=zh"',
    'if /i "%_I18N_RAW%"=="cht" set "CMP_LANG=zh"',
    'if /i "%_I18N_RAW%"=="chinese" set "CMP_LANG=zh"',
    'if /i "%CMP_LANG%"=="en" goto :_i18n_load_en',
    'if /i "%CMP_LANG%"=="zh" goto :_i18n_load_zh',
    ':_i18n_load_vi'
  ];

  for (const lang of ['vi', 'en', 'zh']) {
    if (lang !== 'vi') {
      lines.push(`:_i18n_load_${lang}`);
    }
    for (const key of keys) {
      const val = dicts[lang][key];
      if (typeof val !== 'string' || val.trim() === '') {
        throw new Error(`Missing or empty translation for ${lang}.${key}`);
      }
      const varName = keyToVarName(prefix, key);
      lines.push(`set "${varName}=${escapeForBatSet(val, mode)}"`);
    }
    lines.push('exit /b 0');
  }

  if (mode === 'disable') {
    lines.push(
      ':i18n_echo',
      'setlocal EnableDelayedExpansion',
      'echo(!%~1!',
      'endlocal',
      'exit /b 0'
    );
  }
  lines.push(END_MARKER);
  return lines.join('\r\n');
}

function parseBatDirectives(content) {
  let mode = 'disable';
  let prefix = 'MSG_';
  const keys = [];
  for (const line of content.split(/\r?\n/)) {
    const mMode = line.match(/^::\s*I18N_MODE:\s*(enable|disable)\s*$/i);
    if (mMode) mode = mMode[1].toLowerCase();
    const mPrefix = line.match(/^::\s*I18N_PREFIX:\s*([a-zA-Z0-9_]+)\s*$/i);
    if (mPrefix) prefix = mPrefix[1];
    const mKeys = line.match(/^::\s*I18N_KEYS:\s*(.+)$/i);
    if (mKeys) {
      for (const k of mKeys[1].split(',').map(s => s.trim()).filter(Boolean)) {
        if (!keys.includes(k)) keys.push(k);
      }
    }
  }
  return { mode, prefix, keys };
}

function syncBatFile(batPath, localesDir, options = {}) {
  const rawBuf = fs.readFileSync(batPath);
  if (rawBuf.length >= 3 && rawBuf[0] === 0xef && rawBuf[1] === 0xbb && rawBuf[2] === 0xbf) {
    throw new Error(`${batPath}: BAT file must be UTF-8 without BOM`);
  }
  const raw = rawBuf.toString('utf8');
  const beginIdx = raw.indexOf(BEGIN_MARKER);
  const endIdx = raw.indexOf(END_MARKER);
  if (beginIdx < 0 || endIdx < 0 || endIdx < beginIdx) {
    return { skipped: true, inSync: true, changed: false };
  }

  const { mode, prefix, keys } = parseBatDirectives(raw.slice(0, beginIdx));
  if (keys.length === 0) {
    throw new Error(`${batPath}: missing :: I18N_KEYS: directive before ${BEGIN_MARKER}`);
  }
  const dicts = loadLocales(localesDir);
  const block = renderLoadLangBlock(keys, dicts, { mode, prefix });
  const updated = (raw.slice(0, beginIdx) + block + raw.slice(endIdx + END_MARKER.length)).replace(/\r?\n/g, '\r\n');

  const inSync = updated === raw;
  if (!inSync && !options.checkOnly) {
    fs.writeFileSync(batPath, updated, 'utf8');
    return { skipped: false, inSync: true, changed: true };
  }
  return { skipped: false, inSync, changed: false };
}

function findManagedBats(repoRoot) {
  const candidates = [];
  for (const dir of [
    repoRoot,
    path.join(repoRoot, 'windows-v3.0/release'),
    path.join(repoRoot, 'select_default_GPU')
  ]) {
    if (!fs.existsSync(dir)) continue;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (entry.isFile() && entry.name.toLowerCase().endsWith('.bat')) {
        const name = entry.name;
        if (name === 'Build_WebUI.bat' || name === 'Test_Mock_CMP30HX.bat') continue;
        candidates.push(path.join(dir, name));
      }
    }
  }
  return candidates;
}

if (require.main === module) {
  const args = process.argv.slice(2);
  const checkOnly = args.includes('--check');
  let localesDir = path.resolve(__dirname, '../../windows-v3.0/tools/40hxcore/i18n/locales');
  const files = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--locales-dir' && args[i + 1]) {
      localesDir = path.resolve(args[++i]);
    } else if (args[i] !== '--check') {
      files.push(path.resolve(args[i]));
    }
  }
  const targets = files.length > 0 ? files : findManagedBats(path.resolve(__dirname, '../..'));
  let hasDrift = false;
  for (const file of targets) {
    const res = syncBatFile(file, localesDir, { checkOnly });
    if (!res.skipped) {
      if (!res.inSync) {
        console.error(`DRIFT: ${file} :load_lang block is out of sync with locales/*.json`);
        hasDrift = true;
      } else if (res.changed) {
        console.log(`SYNCED: ${file}`);
      }
    }
  }
  if (hasDrift) {
    process.exit(1);
  }
  console.log(`PASS bat :load_lang ${checkOnly ? 'check' : 'sync'}`);
}

module.exports = {
  BEGIN_MARKER,
  END_MARKER,
  keyToVarName,
  escapeForBatSet,
  renderLoadLangBlock,
  syncBatFile
};
