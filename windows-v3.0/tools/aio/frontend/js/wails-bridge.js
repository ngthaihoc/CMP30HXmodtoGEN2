// Wails Web Bridge: Polyfills window.go and window.runtime when WebView2 is absent
(function() {
  if (window.runtime && window.go) return;

  const eventCallbacks = {};

  window.runtime = {
    EventsOn(event, callback) {
      if (!eventCallbacks[event]) eventCallbacks[event] = [];
      eventCallbacks[event].push(callback);
    },
    EventsEmit(event, data) {
      // client-to-client or future use
    }
  };

  function connectSSE() {
    try {
      const src = new EventSource('/api/events/stream');
      src.onmessage = (e) => {
        try {
          const payload = JSON.parse(e.data);
          const cbs = eventCallbacks[payload.event] || [];
          cbs.forEach(fn => fn(payload.data));
        } catch {}
      };
      src.onerror = () => {
        src.close();
        setTimeout(connectSSE, 2000);
      };
    } catch {}
  }
  connectSSE();

  async function rpc(endpoint, body) {
    const opts = { method: 'POST' };
    if (body !== undefined) {
      opts.headers = { 'Content-Type': 'application/json' };
      opts.body = JSON.stringify(body);
    }
    const res = await fetch('/api/' + endpoint, opts);
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    return await res.json();
  }

  window.go = {
    main: {
      App: {
        UnlockGen2Now: () => rpc('unlock-now'),
        ForceRootGen2: () => rpc('force-root-gen2'),
        RetryGen2WithXP3G: (confirmed) => rpc('exp-xp3g-30hx', { confirmed }),
        RegisterAutostartTask: () => rpc('register-task'),
        UnregisterAutostartTask: () => rpc('unregister-task'),
        SavePolicy: (cfg) => rpc('save-policy', cfg),
        ScanEnvironment: () => rpc('scan'),
        CheckHVCIStatus: () => rpc('hvci'),
        OpenCoreIsolationSettings: () => rpc('open-core-isolation'),
        GetRiotStatus: () => rpc('riot-status'),
        RiotOptimize: (confirmed) => rpc('riot-optimize', { confirmed }),
        RiotRevertOptimization: () => rpc('riot-revert'),
        RiotSignEFI: (phrase) => rpc('riot-sign-efi', { phrase }),
        RebootToBIOS: () => rpc('reboot-bios'),
        FixCSMError43: () => rpc('fix-csm'),
        SetupReBar: (sz) => rpc('setup-rebar', { barSizeGB: sz }),
        RevertReBar: () => rpc('revert-rebar'),
        UninstallAll: () => rpc('uninstall'),
        GetDefaultLanguage: () => rpc('default-language'),
        SaveLanguagePreference: (lang) => rpc('save-language', { lang }),
        GetI18nBundles: () => rpc('i18n-bundles'),
        GetPendingFailurePrompt: (lang) => rpc('pending-prompt', { lang }),
        DismissPendingFailurePrompt: () => rpc('dismiss-pending-prompt'),
        GetFailurePromptBySession: (sessionId, lang) => rpc('failure-prompt', { sessionId, lang }),
        HandleFailureReportAction: (sessionId, action, lang, pendingPath) => rpc('failure-action', { sessionId, action, lang, pendingPath }),
        OpenDiagnosticPath: (targetPath) => rpc('open-path', { path: targetPath }),
        CheckForUpdate: () => rpc('check-update'),
        DismissUpdateNotification: (tag) => rpc('dismiss-update', { tag }),
        GetAppVersion: () => Promise.resolve("v3.5.0-rc2")
      }
    }
  };
})();
