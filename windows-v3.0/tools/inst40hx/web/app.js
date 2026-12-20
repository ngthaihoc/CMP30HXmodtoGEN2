/**
 * CMP 40HX / 30HX Unlock Control Center - Frontend Application Logic
 */

(function () {
  'use strict';

  // --- Helpers ---
  const $ = (id) => document.getElementById(id);
  const escapeHtml = (text) => {
    const map = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#039;' };
    return String(text).replace(/[&<>"']/g, m => map[m]);
  };

  let translator = null;
  let currentLang = 'vi';
  let lastStatusData = null;
  let lastRiotData = null;
  let lastLaneWidth = 0;
  let streamOnline = null;
  let logHistory = [];
  let currentFilter = 'all';

  function tr(key, params, fallback) {
    if (translator) {
      const resolved = translator.t(key, params);
      if (resolved !== key || fallback === undefined) return resolved;
    }
    if (fallback === undefined) return key;
    if (!params || typeof fallback !== 'string') return fallback;
    return fallback.replace(/\{([a-zA-Z0-9_.-]+)\}/g, (m, k) => (Object.prototype.hasOwnProperty.call(params, k) ? String(params[k]) : m));
  }

  function applyDomTranslations() {
    document.querySelectorAll('[data-i18n]').forEach(el => {
      const key = el.getAttribute('data-i18n');
      if (!key) return;
      const val = tr(key);
      if (val !== key) {
        el.textContent = val;
        if (el.tagName === 'TITLE') document.title = val;
      }
    });
    document.querySelectorAll('[data-i18n-title]').forEach(el => {
      const key = el.getAttribute('data-i18n-title');
      if (!key) return;
      const val = tr(key);
      if (val !== key) el.setAttribute('title', val);
    });
    document.querySelectorAll('[data-i18n-aria-label]').forEach(el => {
      const key = el.getAttribute('data-i18n-aria-label');
      if (!key) return;
      const val = tr(key);
      if (val !== key) el.setAttribute('aria-label', val);
    });
  }

  function applyLanguage(lang, { persist = false, skipFetch = false } = {}) {
    if (translator) {
      currentLang = translator.setLang(lang);
      document.documentElement?.setAttribute('lang', translator.htmlLang());
    } else {
      currentLang = lang === 'zh' ? 'zh' : (lang === 'en' ? 'en' : 'vi');
      document.documentElement?.setAttribute('lang', currentLang === 'zh' ? 'zh-CN' : currentLang);
    }
    const sel = $('uiLangSelect');
    if (sel && sel.value !== currentLang) sel.value = currentLang;

    applyDomTranslations();
    renderStreamStatus(streamOnline);
    initLaneMatrix(lastLaneWidth);
    if (lastStatusData) renderStatus(lastStatusData);
    if (lastRiotData) renderRiotStatus(lastRiotData);

    if (persist) {
      Promise.resolve().then(() =>
        fetch('/api/save-language', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ lang: currentLang })
        })
      ).then(() => {
        if (!skipFetch) fetchStatus();
      }).catch(() => {});
    }
  }

  async function initI18n() {
    const sel = $('uiLangSelect');
    if (sel) {
      sel.addEventListener('change', (e) => applyLanguage(e.target.value, { persist: true }));
    }
    let bundles = {};
    let defaultLang = 'vi';
    try {
      const [bundlesRes, langRes] = await Promise.all([
        fetch('/api/i18n-bundles', { method: 'POST' }),
        fetch('/api/default-language', { method: 'POST' })
      ]);
      if (bundlesRes.ok) bundles = await bundlesRes.json();
      if (langRes.ok) defaultLang = await langRes.json();
    } catch {}

    const api = typeof WebI18n !== 'undefined' ? WebI18n : (typeof window !== 'undefined' ? window.WebI18n : null);
    if (api) {
      translator = api.createTranslator(bundles || {}, defaultLang || 'vi');
      applyLanguage(translator.getLang(), { persist: false, skipFetch: true });
    }
  }

  // --- 16 Physical Lane Matrix Setup ---
  function initLaneMatrix(activeCount = 16) {
    lastLaneWidth = activeCount;
    const grid = $('lanePinsGrid');
    if (!grid) return;
    grid.innerHTML = '';
    for (let i = 1; i <= 16; i++) {
      const pin = document.createElement('div');
      pin.className = 'lane-pin' + (i <= activeCount ? ' active' : '');
      pin.textContent = i;
      pin.title = i <= activeCount
        ? tr('inst.web.lane_active', { index: i }, `PCIe Làn #${i}: Hoạt động (Negotiated)`)
        : tr('inst.web.lane_inactive', { index: i }, `PCIe Làn #${i}: Không hoạt động`);
      grid.appendChild(pin);
    }
    const summary = $('laneSummaryText');
    if (summary) {
      summary.textContent = tr('inst.web.lanes_summary', { active: activeCount }, `${activeCount}/16 Làn kết nối`);
    }
  }

  function renderStreamStatus(online) {
    if (online === null) return;
    const indicator = $('streamIndicator');
    const statusText = $('streamStatusText');
    if (!indicator || !statusText) return;
    if (online) {
      indicator.classList.add('online');
      statusText.textContent = tr('inst.web.live', null, "Trực tuyến (Live)");
    } else {
      indicator.classList.remove('online');
      statusText.textContent = tr('inst.web.disconnected', null, "Mất kết nối");
    }
  }

  // --- Log Streaming & SSE ---
  function initLogStream() {
    function setStatus(online) {
      streamOnline = online;
      renderStreamStatus(online);
    }

    try {
      const evtSource = new EventSource('/api/logs/stream');
      evtSource.onopen = () => setStatus(true);
      evtSource.onmessage = (e) => {
        setStatus(true);
        if (e.data) appendLogLine(e.data);
      };
      evtSource.onerror = () => {
        setStatus(false);
        evtSource.close();
        setTimeout(initLogStream, 3000);
      };
    } catch {
      setStatus(false);
    }
  }

  function appendLogLine(lineText) {
    const lines = lineText.split('\n').filter(l => l.trim() !== '');
    lines.forEach(line => {
      const logObj = parseLogLine(line);
      logHistory.push(logObj);
      renderLogLine(logObj);
    });
    const counter = $('logLineCount');
    if (counter) counter.textContent = logHistory.length;
  }

  function parseLogLine(line) {
    const now = new Date();
    const timeStr = `[${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}:${String(now.getSeconds()).padStart(2, '0')}]`;
    let category = 'sys';

    if (line.includes('[PCIe]') || line.includes('PCIe') || line.includes('Gen2') || line.includes('Gen1') || line.includes('Lanes')) {
      category = 'pcie';
    } else if (line.includes('[!]') || line.includes('Lỗi') || line.includes('thất bại') || line.includes('Error') || line.includes('Fail') || line.includes('cảnh báo') || line.includes('错误') || line.includes('失败')) {
      category = 'warn';
    } else if (line.includes('✓') || line.includes('thành công') || line.includes('OK') || line.includes('Success') || line.includes('成功')) {
      category = 'ok';
    }

    return { timeStr, raw: line, category };
  }

  function renderLogLine(logObj) {
    const termBody = $('terminalLogBody');
    if (!termBody) return;
    if (currentFilter !== 'all' && currentFilter !== logObj.category) return;

    const div = document.createElement('div');
    div.className = `log-line ${logObj.category}`;
    div.innerHTML = `<span class="log-time">${logObj.timeStr}</span> ${escapeHtml(logObj.raw)}`;
    termBody.appendChild(div);
    termBody.scrollTop = termBody.scrollHeight;
  }

  function reRenderLogs() {
    const termBody = $('terminalLogBody');
    if (!termBody) return;
    termBody.innerHTML = '';
    logHistory.forEach(logObj => {
      if (currentFilter === 'all' || currentFilter === logObj.category) {
        renderLogLine(logObj);
      }
    });
  }

  // --- Log Terminal Controls ---
  document.querySelectorAll('.btn-filter').forEach(btn => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('.btn-filter').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      currentFilter = btn.getAttribute('data-filter');
      reRenderLogs();
    });
  });

  const btnClearLog = $('btnClearLog');
  if (btnClearLog) {
    btnClearLog.addEventListener('click', () => {
      logHistory = [];
      const termBody = $('terminalLogBody');
      if (termBody) termBody.innerHTML = '';
      const counter = $('logLineCount');
      if (counter) counter.textContent = '0';
    });
  }

  const btnCopyLog = $('btnCopyLog');
  if (btnCopyLog) {
    btnCopyLog.addEventListener('click', () => {
      const allText = logHistory.map(l => `${l.timeStr} ${l.raw}`).join('\n');
      navigator.clipboard.writeText(allText).then(() => {
        appendLogLine(tr('inst.web.term_copied', null, "[SYSTEM] Đã sao chép toàn bộ nhật ký vào clipboard."));
      });
    });
  }

  // --- Fetch System Status ---
  async function fetchStatus() {
    try {
      const chip = $('auditSummaryChip');
      if (chip) chip.textContent = tr('inst.web.scanning', null, "Đang quét...");
      const res = await fetch('/api/status');
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      renderStatus(data);
    } catch {
      renderStatus({
        gpuDetected: false,
        items: [{
          name: tr('inst.web.status_conn_err_name', null, "Kết nối trạng thái"),
          ok: false,
          note: tr('inst.web.status_conn_err_note', null, "Không thể đọc trạng thái từ công cụ.")
        }]
      });
    }
    fetchRiotStatus();
  }

  function renderStatus(data) {
    lastStatusData = data;
    // 1. Audit List
    const auditList = $('auditList');
    if (auditList) {
      auditList.innerHTML = '';
      let warningCount = 0;

      (data.items || []).forEach(item => {
        const row = document.createElement('div');
        row.className = 'audit-item';
        if (!item.ok) warningCount++;

        row.innerHTML = `
          <div class="audit-left">
            <div class="audit-icon ${item.ok ? 'ok' : 'warn'}">${item.ok ? '✓' : '!'}</div>
            <span class="audit-name">${escapeHtml(item.name)}</span>
          </div>
          <div class="audit-note">${escapeHtml(item.note)}</div>
        `;
        auditList.appendChild(row);
      });

      const chip = $('auditSummaryChip');
      if (chip) {
        chip.textContent = warningCount === 0
          ? tr('inst.web.diag_opt', null, '✓ Môi trường tối ưu')
          : tr('inst.web.diag_warns', { count: warningCount }, `⚠ ${warningCount} cảnh báo cần xử lý`);
        chip.style.borderColor = warningCount === 0 ? 'var(--accent-phosphor)' : 'var(--accent-amber)';
        chip.style.color = warningCount === 0 ? 'var(--accent-phosphor)' : 'var(--accent-amber)';
      }
    }

    // 2. Hardware specs & Throughput
    const badge = $('gpuDetectedBadge');
    if (badge) {
      if (data.gpuDetected) {
        badge.textContent = data.gpuName || "CMP 40HX (TU106)";
        badge.className = "badge badge-emerald mono";
      } else {
        badge.textContent = tr('inst.web.gpu_not_detected', null, "Chưa phát hiện GPU");
        badge.className = "badge mono";
        badge.style.color = "var(--accent-crimson)";
        badge.style.borderColor = "var(--accent-crimson)";
      }
    }

    if ($('specBusId') && data.pciBusId) $('specBusId').textContent = data.pciBusId;

    const gspEl = $('specGsp');
    if (gspEl) {
      if (data.is30HX) {
        gspEl.textContent = tr('inst.web.gsp_na_30hx', null, "Không áp dụng cho CMP 30HX");
        gspEl.className = "spec-value";
        gspEl.style.color = "";
      } else if (data.gspActive) {
        gspEl.textContent = tr('inst.web.gsp_on', null, "Đã bật (GSP-RM Mode)");
        gspEl.className = "spec-value highlight-cyan";
      } else {
        gspEl.textContent = tr('inst.web.gsp_off', null, "Chưa bật (Nguy cơ lỗi 43)");
        gspEl.className = "spec-value";
        gspEl.style.color = "var(--accent-amber)";
      }
    }

    // Recommendations checkboxes
    if (data.recommendations) {
      const keys = ['gsp', 'drv', 'efi', 'task', 'fast', 'aspm', 'perf', 'defoff'];
      keys.forEach(k => {
        const ck = $('ck' + k.charAt(0).toUpperCase() + k.slice(1));
        if (ck && typeof data.recommendations[k] !== 'undefined') {
          ck.checked = data.recommendations[k];
        }
      });
    }

    // Driver Strategy
    const stratVal = data.driverStrategy || 0;
    const stratRadio = document.querySelector(`input[name="driverStrategy"][value="${stratVal}"]`);
    if (stratRadio) stratRadio.checked = true;

    const stratEl = $('specDriverStrategy');
    if (stratEl) {
      const stratKeys = ['inst.web.strat0_short', 'inst.web.strat1_short', 'inst.web.strat2_short'];
      const stratDefaults = ['Dùng xong gỡ ngay (Clean)', 'Tự động thử lại khi lỗi', 'Thường trú (Resident Guard)'];
      const idx = stratKeys[stratVal] ? stratVal : 0;
      stratEl.textContent = tr(stratKeys[idx], null, stratDefaults[idx]);
    }

    if ($('ckAutoHard') && typeof data.autoHard !== 'undefined') $('ckAutoHard').checked = data.autoHard;
    if ($('neRetryCnt') && typeof data.retryCount !== 'undefined') $('neRetryCnt').value = data.retryCount;
    if ($('neRetryMin') && typeof data.retryInterval !== 'undefined') $('neRetryMin').value = data.retryInterval;

    // PCIe Link status & gauge
    const throughput = $('currentThroughput');
    const gauge = $('gaugeBarFill');
    const speedSub = $('currentSpeedSub');
    const boostRatio = $('boostRatio');
    const width = data.gpuDetected ? (data.linkWidth || 0) : 0;
    const mb = data.gpuDetected ? (data.throughputMBs || 0) : 0;
    initLaneMatrix(width);
    if (throughput) throughput.innerHTML = `${mb >= 1000 ? (mb / 1000).toFixed(1) : mb} <span class="unit">${mb >= 1000 ? 'GB/s' : 'MB/s'}</span>`;
    if (gauge) gauge.style.width = `${Math.min(100, mb / 8000 * 100)}%`;
    if (speedSub) speedSub.textContent = data.gpuDetected
      ? tr('inst.web.prev_bw_sub', { gen: data.linkSpeed || '?', width: width || '?' }, `Kết quả trước: Gen${data.linkSpeed || '?'} x${width || '?'} · Băng thông lý thuyết`)
      : tr('inst.web.no_gpu_data', null, 'Chưa có dữ liệu GPU');
    if (boostRatio) boostRatio.textContent = data.isGen2
      ? tr('inst.web.boost_configured', null, 'ĐÃ CẤU HÌNH GEN2')
      : tr('inst.web.boost_none', null, 'CHƯA CÓ KẾT QUẢ GEN2');

    // Safe boundaries per card model (30HX vs 40HX)
    const is30HX = data.is30HX || (data.gpuName && (data.gpuName.includes("30HX") || data.gpuName.includes("TU116")));
    const is40HX = data.is40HX || (data.gpuName && (data.gpuName.includes("40HX") || data.gpuName.includes("TU106")));

    const forceRootBtn = $('btnForceRootGen2');
    if (forceRootBtn) {
      const btnTitle = forceRootBtn.querySelector('.btn-title');
      const btnSub = forceRootBtn.querySelector('.btn-sub');
      if (btnTitle && btnSub) {
        if (is30HX) {
          btnTitle.textContent = tr('inst.web.act_force_30_title', null, "⚡ Ép mở khóa Gen2 (CMP 30HX)");
          btnSub.textContent = tr('inst.web.act_force_30_sub', null, "Mục tiêu Gen2, nạp MMIO TU116 và cách ly luồng 40HX");
        } else if (is40HX) {
          btnTitle.textContent = tr('inst.web.act_force_40_title', null, "⚡ Ép mở khóa Gen2 (CMP 40HX)");
          btnSub.textContent = tr('inst.web.act_force_40_sub', null, "Bỏ qua kẹt LNKCAP Gen1, nạp MMIO TU106 & ép Root Port Gen2");
        } else {
          btnTitle.textContent = tr('inst.web.act_force_auto_title', null, "⚡ Ép mở khóa Gen2 (Tự nhận diện card)");
          btnSub.textContent = tr('inst.web.act_force_auto_sub', null, "Tự động nhận diện 30HX / 40HX để nạp đúng chuỗi an toàn");
        }
      }
    }

    const expXp3gBtn = $('btnExpXp3g30hx');
    if (expXp3gBtn) {
      expXp3gBtn.hidden = !(is30HX && data.canRetryXP3G === true);
    }

    const tipTitle = document.querySelector('.tip-callout-box .tip-title');
    const tipDesc = document.querySelector('.tip-callout-box .tip-desc');
    if (tipTitle && tipDesc) {
      if (is30HX) {
        tipTitle.textContent = tr('inst.web.tip_30_title', null, "🔒 BẢO VỆ PHẦN CỨNG CMP 30HX (TU116)");
        tipDesc.textContent = tr('inst.web.tip_30_desc', null, "Đã nhận diện NVIDIA CMP 30HX. Công cụ chỉ nhắm tới Gen2 (5,0 GT/s) và cách ly microcode, EFI và reset của 40HX.");
      } else if (is40HX) {
        tipTitle.textContent = tr('inst.web.tip_40_title', null, "⚡ KHUYẾN NGHỊ CMP 40HX (TU106) - BỎ QUA KẸT GEN1");
        tipDesc.textContent = tr('inst.web.tip_40_desc', null, "Đã nhận diện NVIDIA CMP 40HX. Khi chưa reboot EFI hoặc Fast Startup chặn UEFI, thanh ghi LNKCAP sẽ tạm thời báo Gen1 (0x00463D01).");
      }
    }
  }

  // --- API Action Triggers ---
  async function sendAction(url, payload = null, btn = null) {
    if (btn) {
      btn.disabled = true;
      btn.classList.add('loading');
    }
    try {
      const res = await fetch(url, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: payload ? JSON.stringify(payload) : null
      });
      const data = await res.json();
      if (!res.ok) {
        throw new Error(data.message || `HTTP ${res.status}`);
      }
    } catch (err) {
      appendLogLine(tr('inst.web.action_failed', { error: err.message }, `[!] Thao tác thất bại: ${err.message}`));
    } finally {
      if (btn) {
        btn.disabled = false;
        btn.classList.remove('loading');
      }
      fetchStatus();
    }
  }

  // Bind Standard Action Buttons (Deduplicated event registration)
  const actionRegistry = [
    { id: 'btnUnlockNow', url: '/api/unlock-now', log: '[PCIe] Bắt đầu kích hoạt mở khóa Gen2 ngay lập tức...' },
    { id: 'btnForceRootGen2', url: '/api/force-root-gen2', log: '[PCIe] ⚡ Bắt đầu Ép Mở Khoá Gen2 qua Root Port (-force-root-gen2)...' },
    { id: 'btnFullInstall', url: '/api/full-install', log: '[INSTALL] Bắt đầu quy trình triển khai toàn diện một chạm...' },
    { id: 'btnGen2AndTask', url: '/api/gen2-and-task', log: '[PCIe] Mở khoá và đăng ký tác vụ tự khởi động...' },
    { id: 'btnRiotOptimize', url: '/api/riot/launch-gui', log: '[RIOT] Mở UnlockRiotGame để xem cảnh báo và xác nhận tối ưu hóa...' },
    { id: 'btnRiotOptimizeInner', url: '/api/riot/launch-gui', log: '[RIOT] Mở UnlockRiotGame để xem cảnh báo và xác nhận tối ưu hóa...' },
    { id: 'btnLaunchUnlockRiotExe', url: '/api/riot/launch-gui', log: '[EXE] Khởi chạy ứng dụng chuyên sâu UnlockRiotGame.exe...' },
    { id: 'btnLaunchClassicGui', url: '/api/launch-classic-gui', log: '[GUI] Khởi chạy Giao diện Cổ điển (Go Walk GUI)...' },
    { id: 'btnModalRebootBios', url: '/api/riot/reboot-bios', log: '[BIOS] Đang khởi động lại vào BIOS Setup...' }
  ];

  actionRegistry.forEach(({ id, url, log }) => {
    const btn = $(id);
    if (btn) {
      btn.addEventListener('click', () => {
        appendLogLine(log);
        sendAction(url, null, btn);
      });
    }
  });

  const btnExpXp3g = $('btnExpXp3g30hx');
  const modalXp3g = $('modalXp3gConfirm');
  if (btnExpXp3g && modalXp3g) {
    const xp3gCancel = $('btnXp3gCancel');
    const xp3gClose = $('btnXp3gClose');
    const xp3gConfirm = $('btnXp3gConfirm');
    const closeXp3gModal = () => {
      modalXp3g.setAttribute('hidden', '');
      modalXp3g.classList.remove('active');
      if (btnExpXp3g && !btnExpXp3g.hidden) btnExpXp3g.focus();
    };
    btnExpXp3g.addEventListener('click', () => {
      modalXp3g.removeAttribute('hidden');
      modalXp3g.classList.add('active');
      if (xp3gCancel) xp3gCancel.focus();
    });
    if (xp3gCancel) xp3gCancel.addEventListener('click', closeXp3gModal);
    if (xp3gClose) xp3gClose.addEventListener('click', closeXp3gModal);
    modalXp3g.addEventListener('click', (ev) => { if (ev.target === modalXp3g) closeXp3gModal(); });
    document.addEventListener('keydown', (ev) => {
      if (ev.key === 'Escape' && !modalXp3g.hidden && !modalXp3g.hasAttribute('hidden')) closeXp3gModal();
    });
    if (xp3gConfirm) {
      xp3gConfirm.addEventListener('click', () => {
        closeXp3gModal();
        appendLogLine('[XP3G-30HX] ' + tr('aio.xp3g.warn', null, 'Chạy thử nhánh thử nghiệm XP3G (1 lần)...'));
        sendAction('/api/exp-xp3g-30hx', { confirmed: true }, btnExpXp3g);
      });
    }
  }

  const btnInstallSelected = $('btnInstallSelected');
  if (btnInstallSelected) {
    btnInstallSelected.addEventListener('click', () => {
      const sel = {
        gsp: $('ckGsp')?.checked ?? true,
        drv: $('ckDrv')?.checked ?? true,
        efi: $('ckEfi')?.checked ?? false,
        task: $('ckTask')?.checked ?? true,
        fast: $('ckFast')?.checked ?? false,
        aspm: $('ckAspm')?.checked ?? false,
        perf: $('ckPerf')?.checked ?? false,
        defoff: $('ckDefOff')?.checked ?? false
      };
      appendLogLine("[INSTALL] Áp dụng các mục đã chọn...");
      sendAction('/api/install', sel, btnInstallSelected);
    });
  }

  const btnSavePolicy = $('btnSavePolicy');
  if (btnSavePolicy) {
    btnSavePolicy.addEventListener('click', () => {
      const stratEl = document.querySelector('input[name="driverStrategy"]:checked');
      const strat = stratEl ? parseInt(stratEl.value, 10) : 0;
      const payload = {
        strategy: strat,
        autoHard: $('ckAutoHard')?.checked ? 1 : 0,
        retryCount: parseInt($('neRetryCnt')?.value, 10) || 3,
        retryInterval: parseInt($('neRetryMin')?.value, 10) || 5
      };
      appendLogLine(`[CONFIG] Save policy: Strategy=${strat}, Stage2=${payload.autoHard}...`);
      sendAction('/api/save-policy', payload, btnSavePolicy);
    });
  }

  const btnRefresh = $('btnRefresh');
  if (btnRefresh) {
    btnRefresh.addEventListener('click', () => {
      appendLogLine("[SYS] Quét lại môi trường hệ thống...");
      fetchStatus();
    });
  }

  // --- Fetch Riot Vanguard & MSHybrid Status ---
  async function fetchRiotStatus() {
    try {
      const res = await fetch('/api/riot/status');
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = await res.json();
      renderRiotStatus(data);
    } catch {
      // Bỏ qua lỗi kết nối Riot API nếu daemon chạy độc lập
    }
  }

  function renderRiotStatus(data) {
    if (!data) return;
    lastRiotData = data;
    const chip = $('riotSummaryChip');
    if (chip) {
      if (data.canPlayValorant && data.canPlayLeagueOfLegends) {
        chip.textContent = tr('inst.web.riot_chip_perfect', null, "Hoàn Hảo");
        chip.className = "riot-summary-chip chip-ok";
      } else if (data.canPlayLeagueOfLegends) {
        chip.textContent = tr('inst.web.riot_chip_lol', null, "Sẵn sàng (LMHT)");
        chip.className = "riot-summary-chip chip-ready";
      } else {
        chip.textContent = tr('inst.web.riot_chip_warn', null, "Cần thiết lập");
        chip.className = "riot-summary-chip chip-warn";
      }
    }

    if ($('riotLolStatus')) $('riotLolStatus').textContent = tr('inst.web.riot_lol_ok', null, "✓ TƯƠNG THÍCH");
    if ($('riotLolDetail') && data.lolDesc) $('riotLolDetail').textContent = data.lolDesc;

    const anticheatEl = $('specAnticheat');
    if (anticheatEl) {
      if (data.canPlayValorant && data.canPlayLeagueOfLegends) {
        anticheatEl.textContent = tr('inst.web.riot_ac_perfect', null, "Hoàn hảo (Vanguard + LMHT)");
        anticheatEl.className = "spec-value highlight-cyan";
      } else if (data.canPlayLeagueOfLegends) {
        anticheatEl.textContent = tr('inst.web.riot_ac_lol', null, "Sẵn sàng (LMHT / Anti-Cheat)");
        anticheatEl.className = "spec-value highlight-cyan";
      } else {
        anticheatEl.textContent = tr('inst.web.riot_ac_bios', null, "Cần thiết lập BIOS");
        anticheatEl.className = "spec-value";
        anticheatEl.style.color = "var(--accent-amber)";
      }
    }

    const valStatus = $('riotValorantStatus');
    if (valStatus) {
      if (data.canPlayValorant) {
        valStatus.textContent = tr('inst.web.riot_val_ok', null, "✓ TƯƠNG THÍCH");
        valStatus.style.color = "var(--color-success)";
      } else {
        valStatus.textContent = tr('inst.web.riot_val_bios', null, "⚠️ CẦN THIẾT LẬP BIOS");
        valStatus.style.color = "var(--color-amber)";
      }
    }
    if ($('riotValorantDetail') && data.valorantDesc) $('riotValorantDetail').textContent = data.valorantDesc;
    if ($('riotRecText') && data.recommendation) $('riotRecText').textContent = data.recommendation;
    if ($('riotDisplayHost')) $('riotDisplayHost').textContent = data.displayHostDesc || tr('inst.web.topo_display_default', null, "iGPU / Màn hình chính");

    const btnSign = $('btnRiotSignEfi');
    if (btnSign) {
      const is40HX = data.model === "CMP 40HX" || data.hasTensorCore;
      btnSign.style.display = is40HX ? "inline-flex" : "none";
    }
  }

  // --- Modal Helpers ---
  function openBiosModal() {
    const modal = $('modalBiosGuide');
    if (modal) {
      modal.removeAttribute('hidden');
      modal.classList.add('active');
    }
  }

  function closeBiosModal() {
    const modal = $('modalBiosGuide');
    if (modal) {
      modal.setAttribute('hidden', '');
      modal.classList.remove('active');
    }
  }

  $('btnRiotGuide')?.addEventListener('click', openBiosModal);
  $('btnModalClose')?.addEventListener('click', closeBiosModal);
  $('btnModalDismiss')?.addEventListener('click', closeBiosModal);
  $('modalBiosGuide')?.addEventListener('click', (e) => {
    if (e.target === $('modalBiosGuide')) closeBiosModal();
  });
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') closeBiosModal();
  });

  const btnSignEfi = $('btnRiotSignEfi');
  if (btnSignEfi) {
    btnSignEfi.addEventListener('click', async () => {
      appendLogLine("[UEFI] Bắt đầu tạo chứng chỉ cá nhân và ký Authenticode cho 40HXUNLK.EFI...");
      await sendAction('/api/riot/sign-efi', null, btnSignEfi);
      openBiosModal();
    });
  }

  // --- Failure Diagnostics Modal ---
  const failureLabels = {
    vi: { sent: 'Đã gửi báo cáo lỗi:', duplicate: 'Báo cáo đã tồn tại:', offline: 'Mất mạng/timeout. Đã lưu bản chờ gửi lại:', retryLater: 'Máy chủ bận. Đã lưu bản chờ gửi lại:', rejected: 'Máy chủ từ chối. Giữ ZIP cục bộ:', retryBtn: 'Thử gửi lại', saved: 'Đã lưu ZIP cục bộ:', failed: 'Không thể lưu gói chẩn đoán.', skipped: 'Đã bỏ qua; không gửi mạng.', done: 'Đóng' },
    en: { sent: 'Failure report sent:', duplicate: 'Report already exists:', offline: 'Offline/timeout. Saved pending report:', retryLater: 'Server busy. Saved pending report:', rejected: 'Server rejected. Keep local ZIP:', retryBtn: 'Retry sending', saved: 'Diagnostic ZIP saved:', failed: 'Could not save diagnostic package.', skipped: 'Skipped; no network request.', done: 'Close' },
    zh: { sent: '已发送错误报告：', duplicate: '报告已存在：', offline: '离线/超时，已保存待重发文件：', retryLater: '服务器繁忙，已保存待重发文件：', rejected: '服务器拒绝，请保留本地 ZIP：', retryBtn: '重试发送', saved: '已保存本地 ZIP：', failed: '无法保存诊断包。', skipped: '已跳过；未发起网络请求。', done: '关闭' }
  };

  function formatFailureOutcome(res, lang) {
    const t = failureLabels[lang] || failureLabels.vi;
    if (!res || res.status === 'skipped') return t.skipped;
    if (res.status === 'sent' || res.status === 'duplicate') {
      return [res.status === 'duplicate' ? t.duplicate : t.sent, res.issue_url, res.zip_path ? `${t.saved} ${res.zip_path}` : ''].filter(Boolean).join('\n');
    }
    if (res.status === 'offline' || res.status === 'retry_later') {
      return [res.status === 'retry_later' ? t.retryLater : t.offline, res.pending_path, res.zip_path, res.error].filter(Boolean).join('\n');
    }
    if (res.status === 'rejected') return [t.rejected, res.zip_path, res.error].filter(Boolean).join('\n');
    if (res.status === 'saved' && res.zip_path) return `${t.saved}\n${res.zip_path}`;
    return res.error || res.zip_error || t.failed;
  }

  function showFailureModal(payload) {
    const modal = $('failureModal');
    if (!modal || !payload?.texts) return;
    let lang = payload.defaultLang || 'vi';
    let savedPath = '';
    let pendingPath = '';
    const promptView = $('failurePromptView');
    const resultView = $('failureResultView');
    const promptActions = $('failurePromptActions');
    const resultActions = $('failureResultActions');
    const retryBtn = $('failureRetry');
    const openBtn = $('failureOpenFolder');
    const sendBtn = $('failureSend');
    const saveBtn = $('failureSave');
    const skipBtn = $('failureSkip');
    const doneBtn = $('failureDone');
    const langSel = $('failureLang');

    const render = () => {
      const text = payload.texts[lang] || payload.texts.vi || payload.texts.en || {};
      const labels = failureLabels[lang] || failureLabels.vi;
      $('failureTitle').textContent = text.title || '';
      $('failureSummary').textContent = text.summary || '';
      $('failureBody').textContent = text.body || '';
      $('failureDisclosure').textContent = text.disclosure || '';
      sendBtn.textContent = text.sendLabel || 'Send';
      saveBtn.textContent = text.saveLabel || 'Save';
      skipBtn.textContent = text.skipLabel || 'Skip';
      openBtn.textContent = text.openFolderLabel || 'Open';
      retryBtn.textContent = labels.retryBtn;
      doneBtn.textContent = labels.done;
    };

    const closeModal = () => {
      modal.setAttribute('hidden', '');
      modal.classList.remove('active');
    };

    const runChoice = async (action) => {
      if (action === 'skip') {
        closeModal();
        try {
          await fetch('/api/failure-action', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ sessionId: payload.sessionId, action: 'skip', lang, pendingPath: '' })
          });
        } catch {}
        return;
      }
      sendBtn.disabled = saveBtn.disabled = retryBtn.disabled = true;
      try {
        const res = await fetch('/api/failure-action', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ sessionId: payload.sessionId, action, lang, pendingPath: action === 'resend' ? pendingPath : '' })
        });
        const outcome = await res.json();
        $('failureResult').textContent = formatFailureOutcome(outcome, lang);
        savedPath = outcome?.zip_path || outcome?.pending_path || (outcome?.saved_files && outcome.saved_files[0]) || '';
        const canRetry = Boolean(outcome?.pending_path && (outcome.status === 'offline' || outcome.status === 'retry_later'));
        pendingPath = canRetry ? outcome.pending_path : '';
        promptView.hidden = true;
        promptActions.hidden = true;
        resultView.hidden = false;
        resultActions.hidden = false;
        retryBtn.hidden = !canRetry;
        openBtn.hidden = !savedPath;
      } catch (err) {
        $('failureResult').textContent = err.message || (failureLabels[lang] || failureLabels.vi).failed;
        promptView.hidden = true;
        promptActions.hidden = true;
        resultView.hidden = false;
        resultActions.hidden = false;
        retryBtn.hidden = true;
      } finally {
        sendBtn.disabled = saveBtn.disabled = retryBtn.disabled = false;
      }
    };

    langSel.value = lang;
    langSel.onchange = () => { lang = payload.texts[langSel.value] ? langSel.value : 'vi'; render(); };
    sendBtn.onclick = () => runChoice('send');
    saveBtn.onclick = () => runChoice('save');
    skipBtn.onclick = () => runChoice('skip');
    $('failureClose').onclick = () => runChoice('skip');
    doneBtn.onclick = closeModal;
    retryBtn.onclick = () => runChoice('resend');
    openBtn.onclick = async () => {
      if (!savedPath) return;
      await fetch('/api/open-path', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ path: savedPath })
      });
    };

    promptView.hidden = false;
    promptActions.hidden = false;
    resultView.hidden = true;
    resultActions.hidden = true;
    render();
    modal.removeAttribute('hidden');
    modal.classList.add('active');
  }

  async function checkPendingFailurePrompt() {
    try {
      const langRes = await fetch('/api/default-language', { method: 'POST' });
      const lang = langRes.ok ? await langRes.json() : 'vi';
      const res = await fetch('/api/pending-prompt', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ lang })
      });
      if (!res.ok) return;
      const payload = await res.json();
      if (payload && payload.sessionId) showFailureModal(payload);
    } catch {}
  }

  // --- Initialization ---
  (async function bootstrap() {
    initLaneMatrix(0);
    await initI18n();
    initLogStream();
    fetchStatus();
    checkPendingFailurePrompt();
  })();

})();
