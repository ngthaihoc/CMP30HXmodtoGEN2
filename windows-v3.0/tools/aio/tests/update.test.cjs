'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const ROOT = path.resolve(__dirname, '../../../..');
const FRONTEND = path.join(__dirname, '../frontend');
const LOCALES_DIR = path.join(ROOT, 'windows-v3.0/tools/40hxcore/i18n/locales');
const RELEASES_TAG_PREFIX = 'https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases/tag/';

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
    this.classes = new Set();
    this.classList = {
      add: (...names) => names.forEach(n => this.classes.add(n)),
      remove: (...names) => names.forEach(n => this.classes.delete(n)),
      contains: n => this.classes.has(n)
    };
    this.textContent = '';
    this.href = '';
    this.target = '';
    this.rel = '';
    this.hidden = false;
    this.disabled = false;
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
    if (name === 'href') this.href = String(value);
    if (name === 'target') this.target = String(value);
    if (name === 'rel') this.rel = String(value);
  }
  getAttribute(name) {
    if (name === 'class') return this.className;
    return Object.prototype.hasOwnProperty.call(this.attributes, name) ? this.attributes[name] : null;
  }
  removeAttribute(name) {
    delete this.attributes[name];
    if (name === 'href') this.href = '';
  }
  addEventListener(type, fn) {
    if (!this.listeners[type]) this.listeners[type] = [];
    this.listeners[type].push(fn);
  }
  dispatchEvent(type, event = {}) {
    let defaultPrevented = false;
    const ev = {
      type,
      target: this,
      preventDefault() { defaultPrevented = true; },
      get defaultPrevented() { return defaultPrevented; },
      ...event
    };
    for (const fn of (this.listeners[type] || [])) fn(ev);
    return ev;
  }
  click(event = {}) {
    return this.dispatchEvent('click', event);
  }
  focus() {
    if (this.ownerDocument) this.ownerDocument.activeElement = this;
  }
}

function createHarness(options = {}) {
  const bundles = loadRealBundles();
  const initialLang = options.lang || 'vi';
  const nodes = {
    updateBanner: new MockNode('div', 'updateBanner'),
    updateBannerTitle: new MockNode('strong', 'updateBannerTitle'),
    updateBannerCurrent: new MockNode('span', 'updateBannerCurrent'),
    updateBannerAdviceStrong: new MockNode('strong', 'updateBannerAdviceStrong'),
    updateBannerAdviceRest: new MockNode('span', 'updateBannerAdviceRest'),
    btnUpdateKeepCurrent: new MockNode('button', 'btnUpdateKeepCurrent'),
    linkUpdateViewChanges: new MockNode('a', 'linkUpdateViewChanges'),
    btnUnlockGen2: new MockNode('button', 'btnUnlockGen2')
  };
  nodes.updateBanner.hidden = true;
  nodes.updateBanner.setAttribute('role', 'status');

  const doc = {
    activeElement: nodes.btnUnlockGen2,
    getElementById(id) {
      return nodes[id] || null;
    }
  };
  for (const n of Object.values(nodes)) n.ownerDocument = doc;

  const calls = { check: 0, dismiss: [], openURL: [] };
  const checkImpl = options.checkForUpdate || (async () => ({ currentVersion: 'v3.5.0', available: false }));
  const dismissImpl = options.dismissUpdate || (async () => {});

  const webI18nSrc = fs.readFileSync(path.join(FRONTEND, 'js/web-i18n.js'), 'utf8');
  const updateSrc = fs.readFileSync(path.join(FRONTEND, 'js/update.js'), 'utf8');

  const sandbox = {
    console,
    document: doc,
    window: {
      go: {
        main: {
          App: {
            CheckForUpdate: () => {
              calls.check++;
              return checkImpl();
            },
            DismissUpdateNotification: (tag) => {
              calls.dismiss.push(tag);
              return dismissImpl(tag);
            }
          }
        }
      },
      runtime: options.withWailsRuntime
        ? { BrowserOpenURL: (url) => { calls.openURL.push(url); } }
        : {}
    }
  };
  sandbox.globalThis = sandbox;
  sandbox.window.window = sandbox.window;
  sandbox.self = sandbox.window;
  vm.createContext(sandbox);
  vm.runInContext(webI18nSrc, sandbox);
  const translator = (sandbox.window.WebI18n || sandbox.WebI18n).createTranslator(bundles, initialLang);
  sandbox.window.AioI18n = {
    translator,
    getLang: () => translator.getLang(),
    setLang: (lang) => translator.setLang(lang),
    t: (key, params, fallback) => {
      const resolved = translator.t(key, params);
      if (resolved !== key || fallback === undefined) return resolved;
      return fallback;
    }
  };
  vm.runInContext(updateSrc, sandbox);

  return {
    nodes,
    doc,
    calls,
    window: sandbox.window,
    notifier: sandbox.window.UpdateNotifier,
    setLang(lang) {
      translator.setLang(lang);
      sandbox.window.UpdateNotifier.rerender();
    }
  };
}

function flushMicrotasks() {
  return new Promise(resolve => setImmediate(resolve));
}

test('banner is hidden in index.html with role=status and calm styling', () => {
  const html = fs.readFileSync(path.join(FRONTEND, 'index.html'), 'utf8');
  assert.match(html, /id="updateBanner"[^>]*role="status"[^>]*hidden|id="updateBanner"[^>]*hidden[^>]*role="status"/);
  assert.match(html, /<script src="js\/update\.js"><\/script>/);
  const css = fs.readFileSync(path.join(FRONTEND, 'css/components.css'), 'utf8');
  assert.match(css, /\.update-banner/);
  assert.match(css, /\.update-banner\[hidden\]/);
  const appJs = fs.readFileSync(path.join(FRONTEND, 'js/app.js'), 'utf8');
  assert.match(appJs, /Actions\.init\(\);\s*if \(typeof UpdateNotifier !== 'undefined' && UpdateNotifier\.init\) UpdateNotifier\.init\(\);|Actions\.init\(\);\s*UpdateNotifier\.init\(\);/);
});

test('shows stable update with keep-current advice and does not steal focus', async () => {
  const h = createHarness({
    lang: 'vi',
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0-rc1',
      available: true,
      latestVersion: 'v3.5.0',
      isPrerelease: false
    })
  });
  h.notifier.init();
  assert.equal(h.nodes.updateBanner.hidden, true);
  await flushMicrotasks();

  assert.equal(h.nodes.updateBanner.hidden, false);
  assert.equal(h.nodes.updateBanner.getAttribute('role'), 'status');
  assert.equal(h.doc.activeElement, h.nodes.btnUnlockGen2);
  assert.equal(h.nodes.updateBannerTitle.textContent, 'Đã có CMP Unlock v3.5.0.');
  assert.equal(h.nodes.updateBannerCurrent.textContent, 'Bạn đang dùng v3.5.0-rc1.');
  assert.equal(h.nodes.updateBannerAdviceStrong.textContent, 'Nếu phiên bản hiện tại đang hoạt động ổn định, bạn nên tiếp tục sử dụng.');
  assert.equal(h.nodes.updateBannerAdviceRest.textContent, 'Bạn không cần cập nhật.');
  assert.equal(h.nodes.linkUpdateViewChanges.getAttribute('href'), `${RELEASES_TAG_PREFIX}v3.5.0`);
  assert.equal(h.nodes.linkUpdateViewChanges.getAttribute('target'), '_blank');
  assert.equal(h.nodes.linkUpdateViewChanges.getAttribute('rel'), 'noopener noreferrer');
  assert.equal(h.nodes.updateBanner.classList.contains('is-error'), false);
});

test('shows prerelease label for RC updates', async () => {
  const h = createHarness({
    lang: 'vi',
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0-rc2',
      available: true,
      latestVersion: 'v3.5.0-rc10',
      isPrerelease: true
    })
  });
  h.notifier.init();
  await flushMicrotasks();

  assert.equal(h.nodes.updateBanner.hidden, false);
  assert.equal(h.nodes.updateBannerTitle.textContent, 'Đã có bản thử nghiệm CMP Unlock v3.5.0-rc10.');
  assert.equal(h.nodes.linkUpdateViewChanges.getAttribute('href'), `${RELEASES_TAG_PREFIX}v3.5.0-rc10`);
});

test('rejects invalid or injected release tags safely', async () => {
  const h = createHarness({
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0',
      available: true,
      latestVersion: 'v3.5.1"><script>alert(1)</script>',
      isPrerelease: false
    })
  });
  h.notifier.init();
  await flushMicrotasks();

  assert.equal(h.nodes.updateBanner.hidden, true);
  assert.equal(h.nodes.linkUpdateViewChanges.getAttribute('href'), null);
});

test('view changes uses BrowserOpenURL in Wails and native anchor in fallback web', async () => {
  const wails = createHarness({
    withWailsRuntime: true,
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0',
      available: true,
      latestVersion: 'v3.5.1',
      isPrerelease: false
    })
  });
  wails.notifier.init();
  await flushMicrotasks();
  const evWails = wails.nodes.linkUpdateViewChanges.click();
  assert.equal(evWails.defaultPrevented, true);
  assert.deepEqual(wails.calls.openURL, [`${RELEASES_TAG_PREFIX}v3.5.1`]);

  const web = createHarness({
    withWailsRuntime: false,
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0',
      available: true,
      latestVersion: 'v3.5.1',
      isPrerelease: false
    })
  });
  web.notifier.init();
  await flushMicrotasks();
  const evWeb = web.nodes.linkUpdateViewChanges.click();
  assert.equal(evWeb.defaultPrevented, false);
  assert.equal(web.nodes.linkUpdateViewChanges.getAttribute('href'), `${RELEASES_TAG_PREFIX}v3.5.1`);
  assert.deepEqual(web.calls.openURL, []);
});

test('keep current hides banner immediately, persists tag, and stays hidden across language switch', async () => {
  const h = createHarness({
    lang: 'vi',
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0',
      available: true,
      latestVersion: 'v3.5.1',
      isPrerelease: false
    })
  });
  h.notifier.init();
  await flushMicrotasks();

  assert.equal(h.nodes.updateBanner.hidden, false);
  h.nodes.btnUpdateKeepCurrent.click();
  assert.equal(h.nodes.updateBanner.hidden, true);
  await flushMicrotasks();
  assert.deepEqual(h.calls.dismiss, ['v3.5.1']);

  h.setLang('en');
  assert.equal(h.nodes.updateBanner.hidden, true);
  assert.equal(h.calls.check, 1);

  // Reopen with same tag dismissed -> backend returns unavailable -> stays hidden.
  const reopenSame = createHarness({
    checkForUpdate: async () => ({ currentVersion: 'v3.5.0', available: false })
  });
  reopenSame.notifier.init();
  await flushMicrotasks();
  assert.equal(reopenSame.nodes.updateBanner.hidden, true);

  // Reopen when newer tag v3.5.2 exists -> banner shows again.
  const reopenNewer = createHarness({
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0',
      available: true,
      latestVersion: 'v3.5.2',
      isPrerelease: false
    })
  });
  reopenNewer.notifier.init();
  await flushMicrotasks();
  assert.equal(reopenNewer.nodes.updateBanner.hidden, false);
  assert.equal(reopenNewer.nodes.linkUpdateViewChanges.getAttribute('href'), `${RELEASES_TAG_PREFIX}v3.5.2`);
});

test('keep current still hides banner for current session if persistence fails', async () => {
  const h = createHarness({
    checkForUpdate: async () => ({
      currentVersion: 'v3.5.0',
      available: true,
      latestVersion: 'v3.5.1',
      isPrerelease: false
    }),
    dismissUpdate: async () => { throw new Error('disk full'); }
  });
  h.notifier.init();
  await flushMicrotasks();

  h.nodes.btnUpdateKeepCurrent.click();
  await flushMicrotasks();
  assert.equal(h.nodes.updateBanner.hidden, true);
  assert.deepEqual(h.calls.dismiss, ['v3.5.1']);
});

test('language switch re-renders without extra network call and late response uses active language', async () => {
  let resolveCheck;
  const h = createHarness({
    lang: 'vi',
    checkForUpdate: () => new Promise(res => { resolveCheck = res; })
  });
  h.notifier.init();
  await flushMicrotasks();
  // User can switch language while check is still pending.
  h.setLang('en');
  assert.equal(h.nodes.updateBanner.hidden, true);

  resolveCheck({
    currentVersion: 'v3.5.0-rc1',
    available: true,
    latestVersion: 'v3.5.0',
    isPrerelease: false
  });
  await flushMicrotasks();

  assert.equal(h.nodes.updateBanner.hidden, false);
  assert.equal(h.nodes.updateBannerTitle.textContent, 'CMP Unlock v3.5.0 is available.');
  assert.equal(h.nodes.btnUpdateKeepCurrent.textContent, 'Keep current version');
  assert.equal(h.nodes.linkUpdateViewChanges.textContent, 'View changes');

  h.setLang('zh');
  assert.equal(h.nodes.updateBannerTitle.textContent, 'CMP Unlock v3.5.0 已发布。');
  assert.equal(h.calls.check, 1);
});

test('rejected update check stays silent and hidden', async () => {
  const h = createHarness({
    checkForUpdate: async () => { throw new Error('offline'); }
  });
  h.notifier.init();
  await flushMicrotasks();
  assert.equal(h.nodes.updateBanner.hidden, true);
});
