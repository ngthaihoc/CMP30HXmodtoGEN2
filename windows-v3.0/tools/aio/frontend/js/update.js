// Non-intrusive release update notification banner.
(function() {
  const RELEASE_TAG_PATTERN = /^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-rc([1-9][0-9]*))?$/;
  const RELEASES_TAG_PREFIX = 'https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases/tag/';

  function t(key, params, fallback) {
    if (typeof window !== 'undefined' && window.AioI18n && typeof window.AioI18n.t === 'function') {
      return window.AioI18n.t(key, params, fallback);
    }
    if (fallback === undefined) return key;
    if (!params || typeof fallback !== 'string') return fallback;
    return fallback.replace(/\{([a-zA-Z0-9_.-]+)\}/g, (m, k) => (Object.prototype.hasOwnProperty.call(params, k) ? String(params[k]) : m));
  }

  function isValidReleaseTag(tag) {
    return typeof tag === 'string' && RELEASE_TAG_PATTERN.test(tag);
  }

  const UpdateNotifier = {
    started: false,
    dismissed: false,
    bound: false,
    state: null,

    init() {
      if (this.started) return;
      this.started = true;
      this.bind();

      const api = window.go?.main?.App;
      if (!api || typeof api.CheckForUpdate !== 'function') return;

      Promise.resolve()
        .then(() => api.CheckForUpdate())
        .then((res) => {
          if (!res || !res.available || !isValidReleaseTag(res.latestVersion)) return;
          this.state = {
            currentVersion: typeof res.currentVersion === 'string' ? res.currentVersion : '',
            latestVersion: res.latestVersion,
            isPrerelease: Boolean(res.isPrerelease)
          };
          this.render();
        })
        .catch(() => {
          // Stay silent on offline, timeout, or backend error.
        });
    },

    bind() {
      if (this.bound) return;
      this.bound = true;

      const btnKeep = document.getElementById('btnUpdateKeepCurrent');
      if (btnKeep) {
        btnKeep.addEventListener('click', () => {
          this.dismiss();
        });
      }

      const link = document.getElementById('linkUpdateViewChanges');
      if (link) {
        link.addEventListener('click', (ev) => {
          if (!this.state || !isValidReleaseTag(this.state.latestVersion)) {
            if (ev && typeof ev.preventDefault === 'function') ev.preventDefault();
            return;
          }
          const url = RELEASES_TAG_PREFIX + this.state.latestVersion;
          const opener = window.runtime?.BrowserOpenURL;
          if (typeof opener === 'function') {
            if (ev && typeof ev.preventDefault === 'function') ev.preventDefault();
            opener(url);
          }
        });
      }
    },

    dismiss() {
      const tag = this.state?.latestVersion;
      this.dismissed = true;
      const banner = document.getElementById('updateBanner');
      if (banner) banner.hidden = true;

      const api = window.go?.main?.App;
      if (tag && isValidReleaseTag(tag) && api && typeof api.DismissUpdateNotification === 'function') {
        Promise.resolve()
          .then(() => api.DismissUpdateNotification(tag))
          .catch(() => {
            // Keep dismissed for current session even if saving fails.
          });
      }
    },

    rerender() {
      if (this.dismissed || !this.state) return;
      this.render();
    },

    render() {
      const banner = document.getElementById('updateBanner');
      if (!banner) return;
      if (this.dismissed || !this.state || !isValidReleaseTag(this.state.latestVersion)) {
        banner.hidden = true;
        return;
      }

      const { currentVersion, latestVersion, isPrerelease } = this.state;
      const titleEl = document.getElementById('updateBannerTitle');
      const currentEl = document.getElementById('updateBannerCurrent');
      const adviceStrongEl = document.getElementById('updateBannerAdviceStrong');
      const adviceRestEl = document.getElementById('updateBannerAdviceRest');
      const btnKeep = document.getElementById('btnUpdateKeepCurrent');
      const link = document.getElementById('linkUpdateViewChanges');

      const titleKey = isPrerelease ? 'aio.update.title_rc' : 'aio.update.title_stable';
      const titleFallback = isPrerelease
        ? 'Đã có bản thử nghiệm CMP Unlock {version}.'
        : 'Đã có CMP Unlock {version}.';

      if (titleEl) titleEl.textContent = t(titleKey, { version: latestVersion }, titleFallback);
      if (currentEl) currentEl.textContent = t('aio.update.current', { current: currentVersion }, 'Bạn đang dùng {current}.');
      if (adviceStrongEl) adviceStrongEl.textContent = t('aio.update.advice_strong', null, 'Nếu phiên bản hiện tại đang hoạt động ổn định, bạn nên tiếp tục sử dụng.');
      if (adviceRestEl) adviceRestEl.textContent = t('aio.update.advice_rest', null, 'Bạn không cần cập nhật.');
      if (btnKeep) btnKeep.textContent = t('aio.update.keep_current', null, 'Tiếp tục dùng bản hiện tại');
      if (link) {
        link.textContent = t('aio.update.view_changes', null, 'Xem thay đổi');
        link.setAttribute('href', RELEASES_TAG_PREFIX + latestVersion);
        link.setAttribute('target', '_blank');
        link.setAttribute('rel', 'noopener noreferrer');
      }

      banner.hidden = false;
    }
  };

  window.UpdateNotifier = UpdateNotifier;
})();
