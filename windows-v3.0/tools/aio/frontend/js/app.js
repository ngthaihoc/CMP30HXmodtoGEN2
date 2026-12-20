// Main Entry Point & Runtime i18n Coordinator
const AioI18n = {
  translator: null,
  currentLang: 'vi',

  async init() {
    const api = window.go?.main?.App;
    let bundles = {};
    let defaultLang = 'vi';
    try {
      const [fetchedBundles, fetchedLang] = await Promise.all([
        api?.GetI18nBundles ? api.GetI18nBundles() : Promise.resolve({}),
        api?.GetDefaultLanguage ? api.GetDefaultLanguage() : Promise.resolve('vi')
      ]);
      if (fetchedBundles && typeof fetchedBundles === 'object') bundles = fetchedBundles;
      if (fetchedLang) defaultLang = fetchedLang;
    } catch {
      // Fallback safely to embedded Vietnamese DOM strings
    }

    if (typeof window.WebI18n !== 'undefined') {
      this.translator = window.WebI18n.createTranslator(bundles, defaultLang);
      this.currentLang = this.translator.getLang();
    } else {
      this.currentLang = defaultLang;
    }

    this.bindSelector();
    this.applyLanguage(this.currentLang, { persist: false, skipRerender: true });
  },

  getLang() {
    return this.translator ? this.translator.getLang() : this.currentLang;
  },

  t(key, params, fallback) {
    if (this.translator) {
      const resolved = this.translator.t(key, params);
      if (resolved !== key || fallback === undefined) return resolved;
    }
    if (fallback === undefined) return key;
    if (!params || typeof fallback !== 'string') return fallback;
    return fallback.replace(/\{([a-zA-Z0-9_.-]+)\}/g, (m, k) => (Object.prototype.hasOwnProperty.call(params, k) ? String(params[k]) : m));
  },

  bindSelector() {
    const select = document.getElementById('uiLangSelect');
    if (!select) return;
    select.value = this.getLang();
    select.addEventListener('change', (e) => {
      this.applyLanguage(e.target.value, { persist: true });
    });
  },

  applyLanguage(lang, { persist = false, skipRerender = false } = {}) {
    if (this.translator) {
      this.currentLang = this.translator.setLang(lang);
      document.documentElement.setAttribute('lang', this.translator.htmlLang());
    } else {
      this.currentLang = lang === 'zh' ? 'zh' : (lang === 'en' ? 'en' : 'vi');
      document.documentElement.setAttribute('lang', this.currentLang === 'zh' ? 'zh-CN' : this.currentLang);
    }

    const select = document.getElementById('uiLangSelect');
    if (select && select.value !== this.currentLang) {
      select.value = this.currentLang;
    }

    this.applyDomTranslations();

    if (!skipRerender) {
      if (typeof Telemetry !== 'undefined' && Telemetry.rerender) Telemetry.rerender();
      if (typeof Logger !== 'undefined' && Logger.updateCount) Logger.updateCount();
      if (typeof Actions !== 'undefined' && Actions.rerender) Actions.rerender();
      if (typeof Actions !== 'undefined' && Actions.refreshAudit) Actions.refreshAudit();
      if (typeof UpdateNotifier !== 'undefined' && UpdateNotifier.rerender) UpdateNotifier.rerender();
    }

    if (persist && window.go?.main?.App?.SaveLanguagePreference) {
      window.go.main.App.SaveLanguagePreference(this.currentLang).catch(() => {});
    }
  },

  applyDomTranslations() {
    document.querySelectorAll('[data-i18n]').forEach(el => {
      const key = el.getAttribute('data-i18n');
      if (!key) return;
      const val = this.t(key);
      if (val !== key) {
        el.textContent = val;
        if (el.tagName === 'TITLE') document.title = val;
      }
    });
    document.querySelectorAll('[data-i18n-title]').forEach(el => {
      const key = el.getAttribute('data-i18n-title');
      if (!key) return;
      const val = this.t(key);
      if (val !== key) el.setAttribute('title', val);
    });
    document.querySelectorAll('[data-i18n-aria-label]').forEach(el => {
      const key = el.getAttribute('data-i18n-aria-label');
      if (!key) return;
      const val = this.t(key);
      if (val !== key) el.setAttribute('aria-label', val);
    });
    document.querySelectorAll('[data-i18n-placeholder]').forEach(el => {
      const key = el.getAttribute('data-i18n-placeholder');
      if (!key) return;
      const val = this.t(key);
      if (val !== key) el.setAttribute('placeholder', val);
    });
  }
};

window.AioI18n = AioI18n;

window.addEventListener('DOMContentLoaded', async () => {
  await AioI18n.init();
  Logger.init();
  Telemetry.init();
  Actions.init();
  if (typeof UpdateNotifier !== 'undefined' && UpdateNotifier.init) UpdateNotifier.init();
});
