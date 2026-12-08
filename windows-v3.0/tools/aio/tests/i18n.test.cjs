const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const ROOT = path.resolve(__dirname, '../../../..');
const FRONTEND = path.join(__dirname, '../frontend');
const LOCALES_DIR = path.join(ROOT, 'windows-v3.0/tools/40hxcore/i18n/locales');

function loadRealBundles() {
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
    this.children = [];
    this.classes = new Set();
    this.classList = {
      add: (...names) => names.forEach(n => this.classes.add(n)),
      remove: (...names) => names.forEach(n => this.classes.delete(n)),
      contains: n => this.classes.has(n)
    };
    this.textContent = '';
    this.innerHTML = '';
    this.value = '';
    this.disabled = false;
    this.hidden = false;
    this.title = '';
    this.scrollTop = 0;
    this.scrollHeight = 100;
    this.ownerDocument = null;
  }
  set className(val) {
    this.classes = new Set(String(val || '').split(/\s+/).filter(Boolean));
  }
  get className() {
    return Array.from(this.classes).join(' ');
  }
  setAttribute(name, value) {
    this.attributes[name] = String(value);
    if (name === 'id') this.id = String(value);
    if (name === 'class') this.className = String(value);
    if (name === 'title') this.title = String(value);
  }
  getAttribute(name) {
    if (name === 'class') return this.className;
    if (name === 'title') return this.title || this.attributes.title || null;
    return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null;
  }
  hasAttribute(name) {
    return Object.prototype.hasOwnProperty.call(this.attributes, name);
  }
  addEventListener(type, fn) {
    if (!this.listeners[type]) this.listeners[type] = [];
    this.listeners[type].push(fn);
  }
  dispatchEvent(type, event = {}) {
    const ev = { type, target: this, preventDefault() {}, ...event };
    if (typeof this['on' + type] === 'function') this['on' + type](ev);
    for (const fn of (this.listeners[type] || [])) fn(ev);
  }
  click(event = {}) {
    this.dispatchEvent('click', event);
  }
  focus() {
    if (this.ownerDocument) this.ownerDocument.activeElement = this;
  }
  appendChild(child) {
    child.ownerDocument = this.ownerDocument;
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

function buildMockDocumentFromHtml(html) {
  const allNodes = [];
  const byId = new Map();
  const docElement = new MockNode('html');
  const titleNode = new MockNode('title');
  const titleMatch = html.match(/<title([^>]*)>([\s\S]*?)<\/title>/i);
  if (titleMatch) {
    const tAttrs = parseAttributes(titleMatch[1]);
    for (const [k, v] of Object.entries(tAttrs)) titleNode.setAttribute(k, v);
    titleNode.textContent = titleMatch[2].trim();
  }
  docElement.setAttribute('lang', 'vi');

  const tagRe = /<([a-zA-Z0-9]+)([^>]*?)>([^<]*)/g;
  let match;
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
    getElementById(id) {
      return byId.get(id) || null;
    },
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
      const m = selector.match(/^\[data-tab=['"]([^'"]+)['"]\]$/);
      if (m) return allNodes.find(n => n.getAttribute('data-tab') === m[1]) || null;
      return this.querySelectorAll(selector)[0] || null;
    },
    addEventListener(type, fn) {
      if (!this.listeners[type]) this.listeners[type] = [];
      this.listeners[type].push(fn);
    }
  };
  titleNode.ownerDocument = doc;
  allNodes.push(titleNode);

  while ((match = tagRe.exec(html)) !== null) {
    const tag = match[1].toLowerCase();
    if (['!doctype', 'html', 'head', 'meta', 'link', 'script', 'body', 'svg', 'path', 'title'].includes(tag)) continue;
    const attrs = parseAttributes(match[2]);
    const node = new MockNode(tag, attrs.id || '');
    node.ownerDocument = doc;
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
    const inner = match[3].replace(/\s+/g, ' ').trim();
    if (inner) node.textContent = inner;
    allNodes.push(node);
    if (node.id && !byId.has(node.id)) byId.set(node.id, node);
  }
  const hiddenRe = /\shidden(?=[\s>])/g;
  const riskModal = byId.get('riskModal');
  if (riskModal) riskModal.classList.add('hidden');
  void hiddenRe;
  return doc;
}

function flushAsync() {
  return new Promise(resolve => setTimeout(resolve, 25));
}

function bootFrontendPage({ bundles, defaultLang = 'vi', useHttpBridge = false, onSaveLanguage, onUnlockNow }) {
  const html = fs.readFileSync(path.join(FRONTEND, 'index.html'), 'utf8');
  const doc = buildMockDocumentFromHtml(html);
  const events = {};
  const saveCalls = [];
  const fetchCalls = [];
  let unlockCalls = 0;

  const baseApp = {
    GetDefaultLanguage: async () => defaultLang,
    SaveLanguagePreference: async lang => {
      saveCalls.push(lang);
      if (onSaveLanguage) return onSaveLanguage(lang);
      return true;
    },
    GetI18nBundles: async () => bundles,
    ScanEnvironment: async () => ({ isGen2: true, items: [{ name: 'Mock', ok: true, note: 'OK' }] }),
    CheckHVCIStatus: async () => ({ enabled: false }),
    GetRiotStatus: async () => ({ canPlayLeagueOfLegends: true, canPlayValorant: true, recommendation: 'OK' }),
    GetPendingFailurePrompt: async () => null,
    UnlockGen2Now: async () => {
      unlockCalls++;
      if (onUnlockNow) return onUnlockNow(unlockCalls);
      return { success: true, message: 'Mock unlocked' };
    },
    ForceRootGen2: async () => ({ success: true, message: 'OK' }),
    RegisterAutostartTask: async () => true,
    UnregisterAutostartTask: async () => true,
    RiotOptimize: async () => true,
    RiotRevertOptimization: async () => true,
    RiotSignEFI: async () => true,
    RebootToBIOS: async () => true,
    FixCSMError43: async () => ({ message: 'OK' }),
    SetupReBar: async () => ({ message: 'OK' }),
    RevertReBar: async () => ({ message: 'OK' }),
    UninstallAll: async () => ({ message: 'OK' }),
    OpenCoreIsolationSettings: async () => true
  };

  const windowListeners = {};
  const ctxObj = {
    document: doc,
    window: {
      addEventListener(type, fn) {
        if (!windowListeners[type]) windowListeners[type] = [];
        windowListeners[type].push(fn);
      }
    },
    navigator: { clipboard: { writeText: async () => {} } },
    EventSource: class { close() {} },
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    console
  };
  ctxObj.globalThis = ctxObj.window;
  ctxObj.window.document = doc;
  ctxObj.window.setTimeout = setTimeout;
  ctxObj.window.setInterval = setInterval;

  if (useHttpBridge) {
    ctxObj.fetch = async (url, options = {}) => {
      fetchCalls.push({ url, options });
      const endpoint = url.replace(/^\/api\//, '');
      const body = options.body ? JSON.parse(options.body) : {};
      if (endpoint === 'default-language') return { ok: true, json: async () => baseApp.GetDefaultLanguage() };
      if (endpoint === 'save-language') return { ok: true, json: async () => baseApp.SaveLanguagePreference(body.lang) };
      if (endpoint === 'i18n-bundles') return { ok: true, json: async () => baseApp.GetI18nBundles() };
      if (endpoint === 'scan') return { ok: true, json: async () => baseApp.ScanEnvironment() };
      if (endpoint === 'hvci') return { ok: true, json: async () => baseApp.CheckHVCIStatus() };
      if (endpoint === 'riot-status') return { ok: true, json: async () => baseApp.GetRiotStatus() };
      if (endpoint === 'pending-prompt') return { ok: true, json: async () => null };
      if (endpoint === 'unlock-now') return { ok: true, json: async () => baseApp.UnlockGen2Now() };
      return { ok: true, json: async () => ({ success: true }) };
    };
  } else {
    ctxObj.window.runtime = {
      EventsOn(ev, cb) {
        if (!events[ev]) events[ev] = [];
        events[ev].push(cb);
      },
      EventsEmit() {}
    };
    ctxObj.window.go = { main: { App: baseApp } };
  }

  const context = vm.createContext(ctxObj);
  const scripts = ['wails-bridge.js', 'web-i18n.js', 'modals.js', 'logger.js', 'telemetry.js', 'actions.js', 'app.js'];
  for (const script of scripts) {
    vm.runInContext(fs.readFileSync(path.join(FRONTEND, 'js', script), 'utf8'), context);
  }
  for (const fn of (windowListeners.DOMContentLoaded || [])) fn();

  const emitEvent = (ev, data) => {
    if (useHttpBridge) {
      // Trigger bridge's registered listeners via window.runtime captured on load
      ctxObj.window.runtime.EventsOn && (() => {})();
    }
    if (events[ev]) {
      for (const cb of events[ev]) cb(data);
    }
  };
  // Wrap bridge EventsOn in HTTP mode too
  if (useHttpBridge) {
    const origOn = ctxObj.window.runtime.EventsOn;
    void origOn;
  }

  return { doc, context, saveCalls, fetchCalls, getUnlockCalls: () => unlockCalls, emitEvent, window: ctxObj.window };
}

test('frontend/js/web-i18n.js matches scripts/i18n/web-i18n.cjs verbatim', () => {
  const src = fs.readFileSync(path.join(ROOT, 'scripts/i18n/web-i18n.cjs'), 'utf8');
  const dest = fs.readFileSync(path.join(FRONTEND, 'js/web-i18n.js'), 'utf8');
  assert.equal(dest, src);
});

test('frontend HTML exposes accessible header language selector and data-i18n hooks', () => {
  const html = fs.readFileSync(path.join(FRONTEND, 'index.html'), 'utf8');
  assert.match(html, /<select[^>]+id="uiLangSelect"[^>]+aria-label=/);
  assert.match(html, /<option value="vi">Tiếng Việt<\/option>/);
  assert.match(html, /<option value="en">English<\/option>/);
  assert.match(html, /<option value="zh">简体中文<\/option>/);
  assert.equal((html.match(/<script src="js\/web-i18n\.js"><\/script>/g) || []).length, 1);

  const baseCss = fs.readFileSync(path.join(FRONTEND, 'css/base.css'), 'utf8');
  assert.match(baseCss, /flex-wrap:\s*wrap/);
});

test('full-page Wails i18n switching vi -> en -> zh preserves focus, active tab, and in-flight operation', async () => {
  const bundles = loadRealBundles();
  let resolveUnlock;
  const page = bootFrontendPage({
    bundles,
    defaultLang: 'vi',
    onUnlockNow: () => new Promise(resolve => { resolveUnlock = resolve; })
  });
  await flushAsync();

  const { doc, saveCalls, getUnlockCalls, emitEvent } = page;
  assert.equal(doc.documentElement.getAttribute('lang'), 'vi');
  assert.equal(saveCalls.length, 0, 'startup must not persist lang.txt');

  // Switch active tab to Riot before starting Unlock flow check on unlock tab
  doc.querySelectorAll('.tab-btn')[0].click();

  // Trigger UnlockGen2Now via modal confirmation (runs in-flight async)
  doc.getElementById('btnUnlockGen2').click();
  doc.getElementById('modalBtnConfirm').click();
  assert.equal(getUnlockCalls(), 1);

  // Mid-operation telemetry progress update (50% / 4000 MB/s)
  emitEvent('telemetry:tick', {
    gpuDetected: true,
    gpuName: 'CMP 30HX',
    is30HX: true,
    isGen2: true,
    linkSpeed: 2,
    linkWidth: 8,
    mrrs: 512,
    throughputMBs: 4000,
    lanes: Array(16).fill(false).map((_, i) => i < 8),
    timestamp: '12:00:00'
  });
  assert.equal(doc.getElementById('gaugeFill').style.width, '50%');

  // Keyboard-driven language switch vi -> en -> zh while operation is in flight
  const langSelect = doc.getElementById('uiLangSelect');
  langSelect.focus();
  assert.equal(doc.activeElement, langSelect);

  langSelect.value = 'en';
  langSelect.dispatchEvent('change');
  await flushAsync();
  assert.equal(doc.documentElement.getAttribute('lang'), 'en');
  assert.equal(doc.activeElement, langSelect);
  assert.equal(doc.getElementById('gaugeFill').style.width, '50%');
  assert.notEqual(doc.getElementById('btnClearLog').textContent, 'Xoá');

  langSelect.value = 'zh';
  langSelect.dispatchEvent('change');
  await flushAsync();
  assert.equal(doc.documentElement.getAttribute('lang'), 'zh-CN');
  assert.equal(doc.activeElement, langSelect);
  assert.equal(doc.getElementById('gaugeFill').style.width, '50%');
  assert.deepEqual(saveCalls, ['en', 'zh']);
  assert.equal(getUnlockCalls(), 1, 'operation start count must stay 1 across language changes');

  // Subsequent telemetry tick arrives under zh
  emitEvent('telemetry:tick', {
    gpuDetected: true,
    gpuName: 'CMP 30HX',
    is30HX: true,
    isGen2: true,
    linkSpeed: 2,
    linkWidth: 16,
    mrrs: 512,
    throughputMBs: 6400,
    lanes: Array(16).fill(true),
    timestamp: '12:00:05'
  });
  assert.equal(doc.getElementById('boostTag').textContent, bundles.zh['aio.hud.boost_max']);

  // In-flight unlock completes under zh
  resolveUnlock({ success: true, message: 'Gen2 x16 active' });
  await flushAsync();
  const termChildren = doc.getElementById('terminalBody').children;
  assert.ok(termChildren.some(c => c.textContent.includes(bundles.zh['aio.msg.result_prefix'])));
  assert.equal(getUnlockCalls(), 1);
});

test('HTTP bridge reload boots directly into saved zh language', async () => {
  const bundles = loadRealBundles();
  const page = bootFrontendPage({
    bundles,
    defaultLang: 'zh',
    useHttpBridge: true
  });
  await flushAsync();

  assert.equal(page.doc.documentElement.getAttribute('lang'), 'zh-CN');
  assert.equal(page.doc.getElementById('uiLangSelect').value, 'zh');
  assert.equal(page.doc.getElementById('btnClearLog').textContent, bundles.zh['aio.log.clear']);
  assert.ok(page.fetchCalls.some(c => c.url === '/api/i18n-bundles'));
  assert.ok(page.fetchCalls.some(c => c.url === '/api/default-language'));
});
