const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const test = require('node:test');

const { validateLocalesDir, extractPlaceholders } = require('./check-locales.cjs');
const { syncBatFile, renderLoadLangBlock } = require('./sync-bat-lang.cjs');
const { compareWebTrees } = require('./check-web-sync.cjs');
const { createTranslator } = require('./web-i18n.cjs');

const realLocalesDir = path.resolve(__dirname, '../../windows-v3.0/tools/40hxcore/i18n/locales');

function writeTempLocales(obj) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-neg-'));
  for (const [name, content] of Object.entries(obj)) {
    fs.writeFileSync(path.join(dir, `${name}.json`), typeof content === 'string' ? content : JSON.stringify(content, null, 2), 'utf8');
  }
  return dir;
}

test('real locales/*.json pass full validation', () => {
  const res = validateLocalesDir(realLocalesDir);
  assert.equal(res.ok, true, `Expected real locales to pass, got errors: ${JSON.stringify(res.errors)}`);
});

test('allows reordered named placeholders across languages', () => {
  const dir = writeTempLocales({
    vi: { 'msg.pair': 'Bước {step} mã {code}' },
    en: { 'msg.pair': 'Code {code} at step {step}' },
    zh: { 'msg.pair': '代码 {code} 步骤 {step}' }
  });
  try {
    const res = validateLocalesDir(dir);
    assert.equal(res.ok, true, JSON.stringify(res.errors));
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('negative fixtures: missing key, duplicate key, empty value, mismatched placeholder fail with key and lang', () => {
  // 1. Missing key in zh
  const d1 = writeTempLocales({
    vi: { a: 'Xin chào', b: 'Tạm biệt' },
    en: { a: 'Hello', b: 'Goodbye' },
    zh: { a: '你好' }
  });
  try {
    const r1 = validateLocalesDir(d1);
    assert.equal(r1.ok, false);
    assert.ok(r1.errors.some(e => e.lang === 'zh' && e.key === 'b' && e.type === 'missing_key'), JSON.stringify(r1.errors));
  } finally {
    fs.rmSync(d1, { recursive: true, force: true });
  }

  // 2. Duplicate key in raw JSON (en)
  const d2 = writeTempLocales({
    vi: '{"a": "1"}',
    en: '{\n  "a": "One",\n  "a": "Two"\n}',
    zh: '{"a": "一"}'
  });
  try {
    const r2 = validateLocalesDir(d2);
    assert.equal(r2.ok, false);
    assert.ok(r2.errors.some(e => e.lang === 'en' && e.key === 'a' && e.type === 'duplicate_key'), JSON.stringify(r2.errors));
  } finally {
    fs.rmSync(d2, { recursive: true, force: true });
  }

  // 3. Empty value in vi/en
  const d3 = writeTempLocales({
    vi: { a: 'Xin chào' },
    en: { a: '   ' },
    zh: { a: '你好' }
  });
  try {
    const r3 = validateLocalesDir(d3);
    assert.equal(r3.ok, false);
    assert.ok(r3.errors.some(e => e.lang === 'en' && e.key === 'a' && e.type === 'empty_value'), JSON.stringify(r3.errors));
  } finally {
    fs.rmSync(d3, { recursive: true, force: true });
  }

  // 4. Placeholder mismatch in zh
  const d4 = writeTempLocales({
    vi: { a: 'Lỗi {code} ở {step}' },
    en: { a: 'Error {code} at {step}' },
    zh: { a: '错误 {wrong_name} 在 {step}' }
  });
  try {
    const r4 = validateLocalesDir(d4);
    assert.equal(r4.ok, false);
    assert.ok(r4.errors.some(e => e.lang === 'zh' && e.key === 'a' && e.type === 'placeholder_mismatch'), JSON.stringify(r4.errors));
  } finally {
    fs.rmSync(d4, { recursive: true, force: true });
  }
});

test('Web fallback uses vi string with params when target locale lacks a key, while CI check still fails', () => {
  const dir = writeTempLocales({
    vi: { 'ui.status': 'Trạng thái {code} tại {step}' },
    en: {},
    zh: { 'ui.status': '状态 {code} 步骤 {step}' }
  });
  try {
    const ciRes = validateLocalesDir(dir);
    assert.equal(ciRes.ok, false, 'CI check must fail on missing en key');

    const bundles = {
      vi: JSON.parse(fs.readFileSync(path.join(dir, 'vi.json'), 'utf8')),
      en: JSON.parse(fs.readFileSync(path.join(dir, 'en.json'), 'utf8')),
      zh: JSON.parse(fs.readFileSync(path.join(dir, 'zh.json'), 'utf8'))
    };
    const tr = createTranslator(bundles, 'en');
    const rendered = tr.t('ui.status', { code: 'GEN1_STUCK', step: 'retrain' });
    assert.equal(rendered, 'Trạng thái GEN1_STUCK tại retrain');
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('BAT :load_lang handles %, !, &, parentheses, and CJK in cmd.exe, is idempotent, and --check detects drift', () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-bat-'));
  try {
    const locDir = writeTempLocales({
      vi: {
        'test.special': '100% ! & echo INJECTED (nhóm A) Tiếng Việt',
        'test.param': 'Mã {code} ở (bước) !'
      },
      en: {
        'test.special': '100% ! & echo INJECTED (group A) English',
        'test.param': 'Code {code} at (step) !'
      },
      zh: {
        'test.special': '100% ! & echo INJECTED (组 A) 简体中文',
        'test.param': '代码 {code} 步骤 (1) !'
      }
    });

    for (const mode of ['disable', 'enable']) {
      const batPath = path.join(tmpDir, `sample_${mode}.bat`);
      const setlocalLine = mode === 'enable' ? 'setlocal EnableDelayedExpansion' : 'setlocal DisableDelayedExpansion';
      const printLine = mode === 'enable'
        ? 'echo(!MSG_TEST_SPECIAL!\r\necho(!MSG_TEST_PARAM!'
        : 'call :i18n_echo MSG_TEST_SPECIAL\r\ncall :i18n_echo MSG_TEST_PARAM';

      const initialBat = [
        '@echo off',
        setlocalLine,
        'chcp 65001 >nul',
        'call :load_lang "%~1"',
        printLine,
        'exit /b 0',
        '',
        `:: I18N_MODE: ${mode}`,
        ':: I18N_KEYS: test.special, test.param',
        ':: === BEGIN_LOAD_LANG ===',
        ':: === END_LOAD_LANG ===',
        ''
      ].join('\r\n');
      fs.writeFileSync(batPath, initialBat, 'utf8');

      // Sync twice -> identical bytes
      const r1 = syncBatFile(batPath, locDir, { checkOnly: false });
      assert.equal(r1.changed, true);
      const bytes1 = fs.readFileSync(batPath);
      const r2 = syncBatFile(batPath, locDir, { checkOnly: false });
      assert.equal(r2.changed, false);
      const bytes2 = fs.readFileSync(batPath);
      assert.deepEqual(bytes1, bytes2);

      // Check mode passes cleanly
      const chk = syncBatFile(batPath, locDir, { checkOnly: true });
      assert.equal(chk.inSync, true);

      // Run in real cmd.exe for vi, en, zh
      for (const [arg, expectedLine] of [
        ['vi', '100% ! & echo INJECTED (nhóm A) Tiếng Việt'],
        ['en', '100% ! & echo INJECTED (group A) English'],
        ['zh-Hans', '100% ! & echo INJECTED (组 A) 简体中文']
      ]) {
        const out = execFileSync('cmd.exe', ['/d', '/c', batPath, arg], { encoding: 'utf8' });
        const lines = out.trim().split(/\r?\n/);
        assert.equal(lines[0], expectedLine, `mode=${mode} arg=${arg}`);
      }

      // Mutate file -> checkOnly detects drift without changing file
      const mutated = bytes1.toString('utf8').replace('简体中文', 'DRIFT');
      fs.writeFileSync(batPath, mutated, 'utf8');
      const chkDrift = syncBatFile(batPath, locDir, { checkOnly: true });
      assert.equal(chkDrift.inSync, false);
      assert.ok(fs.readFileSync(batPath, 'utf8').includes('DRIFT'));
    }

    fs.rmSync(locDir, { recursive: true, force: true });
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('check-web-sync rejects extra, missing, or modified files in release web copy', () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'i18n-websync-'));
  try {
    const src = path.join(tmpDir, 'src');
    const dst = path.join(tmpDir, 'dst');
    fs.mkdirSync(src, { recursive: true });
    fs.mkdirSync(dst, { recursive: true });
    fs.writeFileSync(path.join(src, 'index.html'), '<html>vi</html>', 'utf8');
    fs.writeFileSync(path.join(dst, 'index.html'), '<html>vi</html>', 'utf8');
    assert.equal(compareWebTrees(src, dst).ok, true);

    // 1. Extra file in dst
    fs.writeFileSync(path.join(dst, 'extra.js'), '// extra', 'utf8');
    assert.equal(compareWebTrees(src, dst).ok, false);
    fs.unlinkSync(path.join(dst, 'extra.js'));

    // 2. Modified file in dst
    fs.writeFileSync(path.join(dst, 'index.html'), '<html>changed</html>', 'utf8');
    assert.equal(compareWebTrees(src, dst).ok, false);

    // 3. Missing file in dst
    fs.unlinkSync(path.join(dst, 'index.html'));
    assert.equal(compareWebTrees(src, dst).ok, false);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
