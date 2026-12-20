const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const ROOT = path.resolve(__dirname, '../../../..');
const INST_WEB = path.join(ROOT, 'windows-v3.0/tools/inst40hx/web');
const RELEASE_WEB = path.join(ROOT, 'windows-v3.0/release/web');
const LOCALES_DIR = path.join(ROOT, 'windows-v3.0/tools/40hxcore/i18n/locales');

function loadBundles() {
  return {
    vi: JSON.parse(fs.readFileSync(path.join(LOCALES_DIR, 'vi.json'), 'utf8')),
    en: JSON.parse(fs.readFileSync(path.join(LOCALES_DIR, 'en.json'), 'utf8')),
    zh: JSON.parse(fs.readFileSync(path.join(LOCALES_DIR, 'zh.json'), 'utf8'))
  };
}

class MockNode {
  constructor(tagName = 'div', id = '') {
    this.tagName = tagName.toUpperCase();
    this.id = id;
    this.style = {};
    this.attributes = {};
    this.listeners = {};
    this.classes = new Set();
    this.classList = {
      add: (...names) => names.forEach(n => this.classes.add(n)),
      remove: (...names) => names.forEach(n => this.classes.delete(n)),
      contains: n => this.classes.has(n)
    };
    this.textContent = '';
    this.innerHTML = '';
    this.value = '';
    this.checked = false;
    this.disabled = false;
    this.hidden = false;
    this.title = '';
    this.scrollTop = 0;
    this.scrollHeight = 100;
    this.ownerDocument = null;
  }
  set className(val) { this.classes = new Set(String(val || '').split(/\s+/).filter(Boolean)); }
  get className() { return Array.from(this.classes).join(' '); }
  setAttribute(name, value) {
    this.attributes[name] = String(value);
    if (name === 'id') this.id = String(value);
    if (name === 'class') this.className = String(value);
    if (name === 'title') this.title = String(value);
    if (name === 'hidden') this.hidden = true;
  }
  removeAttribute(name) {
    delete this.attributes[name];
    if (name === 'hidden') this.hidden = false;
  }
  getAttribute(name) {
    if (name === 'class') return this.className;
    if (name === 'title') return this.title || this.attributes.title || null;
    return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null;
  }
  hasAttribute(name) { return Object.prototype.hasOwnProperty.call(this.attributes, name); }
  addEventListener(type, fn) {
    if (!this.listeners[type]) this.listeners[type] = [];
    this.listeners[type].push(fn);
  }
  dispatchEvent(type, event = {}) {
    const ev = { type, target: this, preventDefault() {}, ...event };
    if (typeof this['on' + type] === 'function') this['on' + type](ev);
    for (const fn of (this.listeners[type] || [])) fn(ev);
  }
  click(event = {}) { this.dispatchEvent('click', event); }
  focus() { if (this.ownerDocument) this.ownerDocument.activeElement = this; }
  querySelector(sel) {
    if (sel === '.btn-title') return this._btnTitle || (this._btnTitle = new MockNode('span'));
    if (sel === '.btn-sub') return this._btnSub || (this._btnSub = new MockNode('span'));
    return null;
  }
  appendChild(child) {
    child.ownerDocument = this.ownerDocument;
    if (!this.children) this.children = [];
    this.children.push(child);
    return child;
  }
}

function parseAttributes(rawAttrs) {
  const attrs = {};
  const re = /([a-zA-Z0-9_-]+)(?:=(?:"([^"]*)"|'([^']*)'))?/g;
  let m;
  while ((m = re.exec(rawAttrs)) !== null) {
    attrs[m[1]] = m[2] !== undefined ? m[2] : (m[3] !== undefined ? m[3] : '');
  }
  return attrs;
}

function buildDocument(html) {
  const allNodes = [];
  const byId = new Map();
  const docElement = new MockNode('html');
  docElement.setAttribute('lang', 'vi');
  const titleNode = new MockNode('title');
  const titleMatch = html.match(/<title([^>]*)>([\s\S]*?)<\/title>/i);
  if (titleMatch) {
    const tAttrs = parseAttributes(titleMatch[1]);
    for (const [k, v] of Object.entries(tAttrs)) titleNode.setAttribute(k, v);
    titleNode.textContent = titleMatch[2].trim();
  }
  const doc = {
    documentElement: docElement,
    activeElement: null,
    listeners: {},
    get title() { return titleNode.textContent; },
    set title(v) { titleNode.textContent = String(v); },
    createElement(tag) {
      const node = new MockNode(tag);
      node.ownerDocument = doc;
      return node;
    },
    getElementById(id) { return byId.get(id) || null; },
    querySelectorAll(selector) {
      if (selector.startsWith('.')) {
        const cls = selector.slice(1);
        return allNodes.filter(n => n.classes.has(cls));
      }
      if (selector.startsWith('[') && selector.endsWith(']')) {
        const attr = selector.slice(1, -1);
        return allNodes.filter(n => n.hasAttribute(attr));
      }
      return [];
    },
    querySelector(selector) {
      if (selector === 'title') return titleNode;
      if (selector === '.tip-callout-box .tip-title') return doc._tipTitle || (doc._tipTitle = new MockNode('span'));
      if (selector === '.tip-callout-box .tip-desc') return doc._tipDesc || (doc._tipDesc = new MockNode('span'));
      return this.querySelectorAll(selector)[0] || null;
    },
    addEventListener(type, fn) {
      if (!this.listeners[type]) this.listeners[type] = [];
      this.listeners[type].push(fn);
    }
  };
  titleNode.ownerDocument = doc;
  allNodes.push(titleNode);
  const tagRe = /<([a-zA-Z0-9]+)([^>]*?)>([^<]*)/g;
  let match;
  while ((match = tagRe.exec(html)) !== null) {
    const tag = match[1].toLowerCase();
    if (['!doctype', 'html', 'head', 'meta', 'link', 'script', 'body', 'svg', 'path', 'polygon', 'polyline', 'circle', 'line', 'rect', 'title'].includes(tag)) continue;
    const attrs = parseAttributes(match[2]);
    const node = new MockNode(tag, attrs.id || '');
    node.ownerDocument = doc;
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
    const inner = match[3].replace(/\s+/g, ' ').trim();
    if (inner) node.textContent = inner;
    allNodes.push(node);
    if (node.id && !byId.has(node.id)) byId.set(node.id, node);
  }
  return doc;
}

function flushAsync() {
  return new Promise(resolve => setTimeout(resolve, 25));
}

function bootInstallerWeb({ webDir, defaultLang = 'vi', bundles, failBundles = false, failStatus = false, statusPayload = null, onUnlock = null, onXp3g = null }) {
  const html = fs.readFileSync(path.join(webDir, 'index.html'), 'utf8');
  const doc = buildDocument(html);
  const saveCalls = [];
  const xp3gCalls = [];
  let unlockCalls = 0;

  const defaultStatus = statusPayload || {
    gpuDetected: true,
    gpuName: 'CMP 30HX (TU116)',
    pciBusId: 'PCI\\VEN_10DE&DEV_2189',
    is30HX: true,
    isGen2: true,
    linkSpeed: 2,
    linkWidth: 8,
    throughputMBs: 4000,
    driverStrategy: 0,
    items: [{ key: 'gpu', name: 'Card', ok: true, note: 'CMP 30HX' }]
  };

  const ctx = {
    document: doc,
    window: { document: doc, addEventListener() {} },
    navigator: { clipboard: { writeText: async () => {} } },
    EventSource: class { close() {} },
    setTimeout,
    clearTimeout,
    console,
    fetch: async (url, options = {}) => {
      const body = options.body ? JSON.parse(options.body) : {};
      if (url === '/api/i18n-bundles') {
        if (failBundles) throw new Error('offline bundle error');
        return { ok: true, json: async () => bundles };
      }
      if (url === '/api/default-language') return { ok: true, json: async () => defaultLang };
      if (url === '/api/save-language') {
        saveCalls.push(body.lang);
        return { ok: true, json: async () => ({ success: true, lang: body.lang }) };
      }
      if (url === '/api/status') {
        if (failStatus) throw new Error('status unreachable');
        return { ok: true, json: async () => defaultStatus };
      }
      if (url === '/api/riot/status') {
        return { ok: true, json: async () => ({ model: 'CMP 30HX', canPlayLeagueOfLegends: true, canPlayValorant: true }) };
      }
      if (url === '/api/pending-prompt') return { ok: true, json: async () => null };
      if (url === '/api/unlock-now') {
        unlockCalls++;
        if (onUnlock) return { ok: true, json: async () => onUnlock() };
        return { ok: true, json: async () => ({ status: 'started' }) };
      }
      if (url === '/api/exp-xp3g-30hx') {
        xp3gCalls.push(body);
        if (onXp3g) return { ok: true, json: async () => onXp3g(body) };
        return { ok: true, json: async () => ({ status: 'started' }) };
      }
      return { ok: true, json: async () => ({ ok: true }) };
    }
  };
  ctx.globalThis = ctx.window;
  const context = vm.createContext(ctx);
  vm.runInContext(fs.readFileSync(path.join(webDir, 'web-i18n.js'), 'utf8'), context);
  ctx.WebI18n = ctx.window.WebI18n;
  vm.runInContext(fs.readFileSync(path.join(webDir, 'app.js'), 'utf8'), context);
  return { doc, saveCalls, xp3gCalls, getUnlockCalls: () => unlockCalls };
}

test('inst40hx/web and release/web match web-i18n.js and selector markup', () => {
  for (const dir of [INST_WEB, RELEASE_WEB]) {
    assert.ok(fs.existsSync(path.join(dir, 'web-i18n.js')), `${dir} missing web-i18n.js`);
    const html = fs.readFileSync(path.join(dir, 'index.html'), 'utf8');
    assert.match(html, /<select[^>]+id="uiLangSelect"[^>]+aria-label=/);
    assert.equal((html.match(/<script src="web-i18n\.js"><\/script>/g) || []).length, 1);
  }
});

for (const [label, dir] of [['tools/inst40hx/web', INST_WEB], ['release/web', RELEASE_WEB]]) {
  test(`${label} offline i18n switching preserves progress and focus, reload boots in saved lang, and handles load errors`, async () => {
    const bundles = loadBundles();
    let resolveUnlock;
    const { doc, saveCalls, getUnlockCalls } = bootInstallerWeb({
      webDir: dir,
      defaultLang: 'vi',
      bundles,
      onUnlock: () => new Promise(resolve => { resolveUnlock = resolve; })
    });
    await flushAsync();

    assert.equal(doc.documentElement.getAttribute('lang'), 'vi');
    assert.equal(saveCalls.length, 0);
    assert.equal(doc.getElementById('gaugeBarFill').style.width, '50%');

    doc.getElementById('btnUnlockNow').click();
    assert.equal(getUnlockCalls(), 1);

    const sel = doc.getElementById('uiLangSelect');
    sel.focus();
    sel.value = 'en';
    sel.dispatchEvent('change');
    await flushAsync();
    assert.equal(doc.documentElement.getAttribute('lang'), 'en');
    assert.equal(doc.activeElement, sel);
    assert.equal(doc.getElementById('gaugeBarFill').style.width, '50%');

    sel.value = 'zh';
    sel.dispatchEvent('change');
    await flushAsync();
    assert.equal(doc.documentElement.getAttribute('lang'), 'zh-CN');
    assert.equal(doc.activeElement, sel);
    assert.equal(doc.getElementById('gaugeBarFill').style.width, '50%');
    assert.deepEqual(saveCalls, ['en', 'zh']);
    assert.equal(getUnlockCalls(), 1);

    resolveUnlock({ status: 'started' });
    await flushAsync();
    assert.equal(getUnlockCalls(), 1);

    // Simulated reload in saved zh
    const reload = bootInstallerWeb({ webDir: dir, defaultLang: 'zh', bundles });
    await flushAsync();
    assert.equal(reload.doc.documentElement.getAttribute('lang'), 'zh-CN');
    assert.equal(reload.doc.getElementById('uiLangSelect').value, 'zh');

    // Bundle/status asset error fallback stays resilient
    const degraded = bootInstallerWeb({ webDir: dir, defaultLang: 'vi', bundles, failBundles: true, failStatus: true });
    await flushAsync();
    assert.equal(degraded.doc.getElementById('gaugeBarFill').style.width, '0%');
    assert.equal(degraded.doc.getElementById('currentSpeedSub').textContent, 'Chưa có dữ liệu GPU');
  });

  test(`${label} XP3G button stays hidden unless eligible 30HX and requires modal confirmation`, async () => {
    const bundles = loadBundles();
    const baseStatus = {
      gpuDetected: true,
      gpuName: 'CMP 30HX (TU116)',
      pciBusId: 'PCI\\VEN_10DE&DEV_2189',
      is30HX: true,
      is40HX: false,
      isGen2: false,
      linkSpeed: 1,
      linkWidth: 8,
      throughputMBs: 2000,
      driverStrategy: 0,
      items: []
    };

    const hiddenDefault = bootInstallerWeb({ webDir: dir, defaultLang: 'vi', bundles, statusPayload: { ...baseStatus, canRetryXP3G: false } });
    await flushAsync();
    assert.equal(hiddenDefault.doc.getElementById('btnExpXp3g30hx').hidden, true);

    const hidden40 = bootInstallerWeb({ webDir: dir, defaultLang: 'vi', bundles, statusPayload: { ...baseStatus, gpuName: 'CMP 40HX (TU106)', pciBusId: 'PCI\\VEN_10DE&DEV_1F0B', is30HX: false, is40HX: true, canRetryXP3G: true } });
    await flushAsync();
    assert.equal(hidden40.doc.getElementById('btnExpXp3g30hx').hidden, true);

    const eligible = bootInstallerWeb({ webDir: dir, defaultLang: 'en', bundles, statusPayload: { ...baseStatus, canRetryXP3G: true } });
    await flushAsync();
    const btn = eligible.doc.getElementById('btnExpXp3g30hx');
    const modal = eligible.doc.getElementById('modalXp3gConfirm');
    assert.equal(btn.hidden, false);
    assert.equal(modal.hidden, true);
    assert.equal(eligible.doc.getElementById('btnXp3gConfirm').textContent, bundles.en['inst.web.xp3g_confirm']);

    btn.click();
    assert.equal(modal.hidden, false);
    assert.equal(eligible.doc.activeElement, eligible.doc.getElementById('btnXp3gCancel'));
    eligible.doc.getElementById('btnXp3gCancel').click();
    assert.equal(modal.hidden, true);
    assert.equal(eligible.xp3gCalls.length, 0);

    btn.click();
    for (const fn of (eligible.doc.listeners.keydown || [])) fn({ key: 'Escape' });
    assert.equal(modal.hidden, true);
    assert.equal(eligible.xp3gCalls.length, 0);

    btn.click();
    eligible.doc.getElementById('btnXp3gConfirm').click();
    await flushAsync();
    assert.equal(modal.hidden, true);
    assert.deepEqual(eligible.xp3gCalls, [{ confirmed: true }]);
  });
}
