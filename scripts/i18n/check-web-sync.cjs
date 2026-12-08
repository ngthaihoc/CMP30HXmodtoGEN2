#!/usr/bin/env node
'use strict';

const fs = require('node:fs');
const path = require('node:path');

const ROOT = path.resolve(__dirname, '../..');
const DEFAULT_SRC = path.join(ROOT, 'windows-v3.0/tools/inst40hx/web');
const DEFAULT_DST = path.join(ROOT, 'windows-v3.0/release/web');

function walkFiles(dir, base = dir, acc = []) {
  if (!fs.existsSync(dir)) return acc;
  const entries = fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name));
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkFiles(full, base, acc);
    } else if (entry.isFile()) {
      acc.push(path.relative(base, full).replace(/\\/g, '/'));
    }
  }
  return acc;
}

function compareWebTrees(srcDir = DEFAULT_SRC, dstDir = DEFAULT_DST) {
  const errors = [];
  if (!fs.existsSync(srcDir)) {
    errors.push(`Missing source web directory: ${srcDir}`);
    return { ok: false, errors, count: 0 };
  }
  if (!fs.existsSync(dstDir)) {
    errors.push(`Missing release web directory: ${dstDir}`);
    return { ok: false, errors, count: 0 };
  }

  const srcFiles = walkFiles(srcDir);
  const dstFiles = walkFiles(dstDir);
  const srcSet = new Set(srcFiles);
  const dstSet = new Set(dstFiles);

  for (const rel of srcFiles) {
    if (!dstSet.has(rel)) {
      errors.push(`Missing file in release/web: ${rel}`);
      continue;
    }
    const a = fs.readFileSync(path.join(srcDir, rel));
    const b = fs.readFileSync(path.join(dstDir, rel));
    if (!a.equals(b)) {
      errors.push(`Content mismatch for ${rel}`);
    }
  }
  for (const rel of dstFiles) {
    if (!srcSet.has(rel)) {
      errors.push(`Extra file in release/web not present in inst40hx/web: ${rel}`);
    }
  }

  return { ok: errors.length === 0, errors, count: srcFiles.length };
}

if (require.main === module) {
  const src = process.argv[2] ? path.resolve(process.argv[2]) : DEFAULT_SRC;
  const dst = process.argv[3] ? path.resolve(process.argv[3]) : DEFAULT_DST;
  const res = compareWebTrees(src, dst);
  if (!res.ok) {
    for (const err of res.errors) console.error('ERROR [web_sync]', err);
    process.exit(1);
  }
  console.log(`PASS inst40hx/web == release/web (${res.count} files)`);
}

module.exports = { compareWebTrees, walkFiles };
