(function (root) {
  'use strict';

  function normalizeLang(raw) {
    const l = String(raw || '').trim().toLowerCase();
    if (!l) return 'vi';
    if (l === 'en' || l === 'english' || l.startsWith('en-') || l.startsWith('en_')) return 'en';
    if (l === 'zh' || l === 'cn' || l === 'chs' || l === 'cht' || l === 'chinese' ||
      l.startsWith('zh-') || l.startsWith('zh_') || l.includes('china')) return 'zh';
    if (l === 'vi' || l === 'vn' || l === 'vietnamese' || l.startsWith('vi-') || l.startsWith('vi_')) return 'vi';
    return 'vi';
  }

  function htmlLang(lang) {
    const norm = normalizeLang(lang);
    return norm === 'zh' ? 'zh-CN' : norm;
  }

  function formatTemplate(tmpl, params) {
    if (!params || typeof tmpl !== 'string' || !tmpl.includes('{')) return tmpl;
    let out = '';
    for (let i = 0; i < tmpl.length;) {
      if (tmpl[i] === '{') {
        const end = tmpl.indexOf('}', i + 1);
        if (end > i + 1) {
          const name = tmpl.slice(i + 1, end);
          if (Object.prototype.hasOwnProperty.call(params, name)) {
            out += String(params[name]);
            i = end + 1;
            continue;
          }
        }
      }
      out += tmpl[i];
      i++;
    }
    return out;
  }

  function createTranslator(bundles, initialLang) {
    let currentLang = normalizeLang(initialLang);
    const dicts = bundles || {};

    return {
      getLang() {
        return currentLang;
      },
      setLang(lang) {
        currentLang = normalizeLang(lang);
        return currentLang;
      },
      htmlLang() {
        return htmlLang(currentLang);
      },
      t(key, params) {
        const active = dicts[currentLang] || {};
        const fallback = dicts.vi || {};
        let tmpl = Object.prototype.hasOwnProperty.call(active, key) && String(active[key]).trim() !== ''
          ? active[key]
          : (Object.prototype.hasOwnProperty.call(fallback, key) ? fallback[key] : key);
        return formatTemplate(String(tmpl), params);
      }
    };
  }

  const api = { normalizeLang, htmlLang, formatTemplate, createTranslator };
  if (typeof module === 'object' && module.exports) {
    module.exports = api;
  } else {
    root.WebI18n = api;
  }
})(typeof globalThis !== 'undefined' ? globalThis : this);
