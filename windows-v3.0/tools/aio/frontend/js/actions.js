// User Actions, Tabs & Go Bindings Dispatcher
function actionT(key, params, fallback) {
  if (typeof window !== 'undefined' && window.AioI18n && typeof window.AioI18n.t === 'function') {
    return window.AioI18n.t(key, params, fallback);
  }
  if (!params || typeof fallback !== 'string') return fallback;
  return fallback.replace(/\{([a-zA-Z0-9_.-]+)\}/g, (m, k) => (Object.prototype.hasOwnProperty.call(params, k) ? String(params[k]) : m));
}

const Actions = {
  lastAudit: null,
  lastHvci: null,
  lastRiot: null,

  init() {
    this.bindTabs();
    this.bindButtons();
    this.refreshAudit();
    this.checkPendingFailurePrompt();
  },

  rerender() {
    if (this.lastAudit) this.renderAudit(this.lastAudit);
    if (this.lastHvci) this.renderHVCI(this.lastHvci);
    if (this.lastRiot) this.renderRiot(this.lastRiot);
  },

  async getFailureLanguage() {
    if (typeof window !== 'undefined' && window.AioI18n && typeof window.AioI18n.getLang === 'function') {
      return window.AioI18n.getLang();
    }
    const api = window.go?.main?.App;
    try {
      return api?.GetDefaultLanguage ? await api.GetDefaultLanguage() : 'vi';
    } catch {
      return 'vi';
    }
  },

  async presentFailurePrompt(payload, options = {}) {
    if (!payload) return;
    const api = window.go?.main?.App;
    Modal.showFailure(payload, (action, lang, pendingPath) => api.HandleFailureReportAction(payload.sessionId, action, lang, pendingPath || ''),
      targetPath => api.OpenDiagnosticPath(targetPath), options);
  },

  async showFailureForSession(sessionId, opts = {}) {
    const api = window.go?.main?.App;
    try {
      const lang = await this.getFailureLanguage();
      const canRetryXP3G = Boolean(opts.canRetryXP3G && api?.RetryGen2WithXP3G);
      const modalOpts = canRetryXP3G ? {
        canRetryXP3G: true,
        xp3gLabel: actionT('aio.xp3g.btn_label', null, 'Thử XP3G (1 lần)'),
        onRetryXP3G: () => {
          Modal.show({
            title: actionT('aio.xp3g.title', null, 'Thử khôi phục thử nghiệm XP3G (CMP 30HX)'),
            subtitle: actionT('aio.xp3g.subtitle', null, 'Chạy thử đúng 1 lần — mặc định tắt, không lưu tự khởi động'),
            level: 'crimson',
            description: actionT('aio.xp3g.warn', null, 'CẢNH BÁO RỦI RO 30HX: Chức năng thử nghiệm này kiểm tra XP3G_PLM (0x0008E1B0) và có thể ghi bảng XP3G slots 0 & 3 trước XVE_OVR trên CMP 30HX (chỉ nhắm Gen2, tắt Stage 2/PnP reset, không lưu vào tác vụ khởi động). Chưa nghiệm thu trên phần cứng thật và có thể gây treo máy hoặc mất hình.'),
            rollback: actionT('aio.xp3g.rollback', null, 'Nếu máy treo hoặc mất hình, hãy tắt nguồn hoàn toàn (cold boot) để khôi phục mặc định.'),
            onConfirm: () => {
              api.RetryGen2WithXP3G(true).then(res => this.handleUnlockResult(res)).catch(error => Logger.append(`[!] ${error.message || error}`));
            }
          });
        }
      } : {};
      await this.presentFailurePrompt(await api.GetFailurePromptBySession(sessionId, lang), modalOpts);
    } catch (error) {
      Logger.append(actionT('aio.msg.diag_session_load_err', { error: error.message || error }, `[CHẨN ĐOÁN] Không thể tải thông tin phiên lỗi: ${error.message || error}`));
    }
  },

  async checkPendingFailurePrompt() {
    const api = window.go?.main?.App;
    if (!api?.GetPendingFailurePrompt) return;
    try {
      const lang = await this.getFailureLanguage();
      await this.presentFailurePrompt(await api.GetPendingFailurePrompt(lang));
    } catch (error) {
      Logger.append(actionT('aio.msg.diag_pending_load_err', { error: error.message || error }, `[CHẨN ĐOÁN] Không thể tải thông báo lỗi đang chờ: ${error.message || error}`));
    }
  },

  async handleUnlockResult(res) {
    const prefix = actionT('aio.msg.result_prefix', null, '[KẾT QUẢ]');
    const fallbackMsg = actionT('aio.msg.no_result', null, 'Không có kết quả từ thao tác.');
    Logger.append(`${prefix} ${res?.message || fallbackMsg}`);
    this.refreshAudit();
    if (res && !res.success && res.sessionId) {
      await this.showFailureForSession(res.sessionId, { canRetryXP3G: Boolean(res.canRetryXP3G) });
    }
  },

  bindTabs() {
    const tabs = document.querySelectorAll('.tab-btn');
    tabs.forEach(tab => {
      tab.addEventListener('click', () => {
        tabs.forEach(t => t.classList.remove('active'));
        tab.classList.add('active');
        const target = tab.getAttribute('data-tab');
        document.querySelectorAll('.tool-panel').forEach(p => p.classList.remove('active'));
        const panel = document.getElementById(`panel_${target}`);
        if (panel) panel.classList.add('active');
      });
    });
  },

  bindButtons() {
    // 1. Quét lại môi trường
    const btnScan = document.getElementById('btnRefreshScan');
    if (btnScan) {
      btnScan.addEventListener('click', () => this.refreshAudit());
    }

    // 2. Mở khoá Gen2 ngay
    const btnUnlock = document.getElementById('btnUnlockGen2');
    if (btnUnlock) {
      btnUnlock.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.unlock.title', null, "Mở Khóa PCIe Gen2 x16"),
          subtitle: actionT('aio.action.unlock.subtitle', null, "Thiết lập tốc độ Gen2 cho phiên làm việc hiện tại"),
          level: "amber",
          description: actionT('aio.action.unlock.desc', null, "Thao tác sẽ nạp chuỗi thanh ghi MMIO và ép cổng Root Port huấn luyện lại liên kết lên Gen2 x16.\nMàn hình có thể nhấp nháy nhẹ trong 0.5 giây."),
          rollback: actionT('aio.action.unlock.rollback', null, "Khởi động lại máy tính sẽ khôi phục liên kết mặc định của phần cứng."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.UnlockGen2Now().then(res => this.handleUnlockResult(res)).catch(error => Logger.append(`[!] ${error.message || error}`));
            }
          }
        });
      });
    }

    // 2b. Ép mở khoá Root Gen2
    const btnForceRoot = document.getElementById('btnForceRootGen2');
    if (btnForceRoot) {
      btnForceRoot.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.force_root.title', null, "Ép Mở Khóa Gen2 Qua Root Port"),
          subtitle: actionT('aio.action.force_root.subtitle', null, "Bỏ qua trạng thái LNKCAP và ghi đè thanh ghi bóng MMIO"),
          level: "amber",
          description: actionT('aio.action.force_root.desc', null, "Sử dụng khi card đang bị kẹt ở Gen1 sau khi khởi động lại hoặc khi driver nạp trễ.\nCơ chế sẽ ghi đè TU106/TU116 Shadow Sequence và phát xung retrain trực tiếp."),
          rollback: actionT('aio.action.force_root.rollback', null, "Khởi động lại máy tính để hoàn tác."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.ForceRootGen2().then(res => this.handleUnlockResult(res)).catch(error => Logger.append(`[!] ${error.message || error}`));
            }
          }
        });
      });
    }

    // 3. Tác vụ tự khởi động khi đăng nhập
    const btnTaskReg = document.getElementById('btnRegisterTask');
    if (btnTaskReg) {
      btnTaskReg.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.register_task.title', null, "Đăng Ký Tự Khởi Động Khi Đăng Nhập"),
          subtitle: actionT('aio.action.register_task.subtitle', null, "Tạo tác vụ Scheduled Task SYSTEM và Registry Run Key"),
          level: "amber",
          description: actionT('aio.action.register_task.desc', null, "Đăng ký tác vụ tự động mở khóa Gen2 mỗi khi đăng nhập Windows (chạy ẩn quyền SYSTEM, không hiện cửa sổ console)."),
          rollback: actionT('aio.action.register_task.rollback', null, "Có thể gỡ bỏ bất kỳ lúc nào bằng nút [Gỡ tác vụ] bên cạnh."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.RegisterAutostartTask().then(() => this.refreshAudit());
            }
          }
        });
      });
    }

    const btnTaskUnreg = document.getElementById('btnUnregisterTask');
    if (btnTaskUnreg) {
      btnTaskUnreg.addEventListener('click', () => {
        if (window.go && window.go.main && window.go.main.App) {
          window.go.main.App.UnregisterAutostartTask().then(() => this.refreshAudit());
        }
      });
    }

    // 4. Riot Games Optimize
    const btnRiotOpt = document.getElementById('btnRiotOptimize');
    if (btnRiotOpt) {
      btnRiotOpt.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.riot_opt.title', null, "Tối Ưu Hoá Riot Games (1-Chạm)"),
          subtitle: actionT('aio.action.riot_opt.subtitle', null, "Cấu hình MSHybrid CASO, DirectX Router và LMHT"),
          level: "amber",
          description: actionT('aio.action.riot_opt.desc', null, "CÁC THAY ĐỔI HỆ THỐNG:\n1. Cập nhật cấu hình đồ họa và ưu tiên card CMP cho DirectX.\n2. Cấu hình game.cfg Liên Minh Huyền Thoại sang WindowMode=2 và DX11Support=1."),
          rollback: actionT('aio.action.riot_opt.rollback', null, "Bấm [Hoàn tác tối ưu] để gỡ định tuyến DirectX toàn cục trỏ tới card CMP."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.RiotOptimize(true).then(() => this.refreshRiot());
            }
          }
        });
      });
    }

    const btnRiotRevert = document.getElementById('btnRiotRevert');
    if (btnRiotRevert) {
      btnRiotRevert.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.riot_revert.title', null, "Hoàn Tác Cấu Hình Riot Games"),
          subtitle: actionT('aio.action.riot_revert.subtitle', null, "Gỡ định tuyến DirectX toàn cục trỏ tới card CMP"),
          level: "amber",
          description: actionT('aio.action.riot_revert.desc', null, "Thao tác sẽ kiểm tra lựa chọn GPU hiện tại và gỡ định tuyến nếu đang trỏ tới CMP 30HX hoặc CMP 40HX."),
          rollback: actionT('aio.action.riot_revert.rollback', null, "Có thể bấm [1-Click Tối Ưu Riot] để cấu hình lại bất cứ lúc nào."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.RiotRevertOptimization().then(() => this.refreshRiot());
            }
          }
        });
      });
    }

    // 5. Ký Chữ Ký Số EFI (Yêu cầu gõ cụm từ xác nhận)
    const btnRiotSign = document.getElementById('btnRiotSignEFI');
    if (btnRiotSign) {
      btnRiotSign.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.riot_sign.title', null, "Ký Chữ Ký Số UEFI Cho 40HXUNLK.EFI"),
          subtitle: actionT('aio.action.riot_sign.subtitle', null, "Tạo chứng chỉ cá nhân và ký Authenticode PE"),
          level: "crimson",
          description: actionT('aio.action.riot_sign.desc', null, "CẢNH BÁO NGUY HIỂM:\nThao tác này dành cho CMP 40HX trên Windows 11 khi bật Secure Boot.\nNạp chứng chỉ vào BIOS db nếu cấu hình sai có thể gây từ chối khởi động.\nYêu cầu gõ chính xác cụm từ xác nhận bên dưới để mở khóa thực hiện."),
          rollback: actionT('aio.action.riot_sign.rollback', null, "Xoá file C:\\CMP40HX_Key.cer và xoá Key khỏi BIOS Key Management."),
          requiresPhrase: true,
          phrase: "XAC NHAN KY EFI",
          onConfirm: (typed) => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.RiotSignEFI(typed);
            }
          }
        });
      });
    }

    // 6. Khởi động lại BIOS
    const btnRebootBios = document.getElementById('btnRebootBIOS');
    if (btnRebootBios) {
      btnRebootBios.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.reboot_bios.title', null, "Khởi Động Lại Vào BIOS Setup"),
          subtitle: actionT('aio.action.reboot_bios.subtitle', null, "Chuyển thẳng vào màn hình cấu hình UEFI Firmware"),
          level: "amber",
          description: actionT('aio.action.reboot_bios.desc', null, "Máy tính sẽ tự động khởi động lại sau 3 giây và vào thẳng giao diện BIOS Setup."),
          rollback: actionT('aio.action.reboot_bios.rollback', null, "Không có rủi ro dữ liệu."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.RebootToBIOS();
            }
          }
        });
      });
    }

    // 7. Sửa lỗi CSM Code 43
    const btnFixCsm = document.getElementById('btnFixCSM');
    if (btnFixCsm) {
      btnFixCsm.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.fix_csm.title', null, "Khắc Phục Lỗi CSM Code 43"),
          subtitle: actionT('aio.action.fix_csm.subtitle', null, "Quét lại bus PCI & Khoá chống ngủ D3Cold"),
          level: "amber",
          description: actionT('aio.action.fix_csm.desc', null, "Sửa lỗi card đồ họa biến mất hoặc báo Code 43 trên bo mạch chủ bật CSM Legacy.\nVô hiệu hoá D3Cold và kéo dài thời gian chờ TDR lên 10 giây."),
          rollback: actionT('aio.action.fix_csm.rollback', null, "Có thể khôi phục từ cài đặt nguồn hoặc gỡ driver."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.FixCSMError43().then(res => {
                Logger.append(`${actionT('aio.msg.csm_prefix', null, '[CSM]')} ${res.message}`);
                this.refreshAudit();
              });
            }
          }
        });
      });
    }

    // 8. Setup ReBAR (Turing Resizable BAR)
    const btnSetupRebar = document.getElementById('btnSetupReBar');
    if (btnSetupRebar) {
      btnSetupRebar.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.setup_rebar.title', null, "Kích Hoạt Resizable BAR Cho CMP 30HX"),
          subtitle: actionT('aio.action.setup_rebar.subtitle', null, "Tối ưu hóa VRAM qua NvStrapsReBar & Profile Inspector"),
          level: "amber",
          description: actionT('aio.action.setup_rebar.desc', null, "Kích hoạt cờ Resizable BAR Turing trong profile driver và nạp NvStrapsReBar.\nLƯU Ý: Công cụ có khóa an toàn tự động phát hiện Laptop và CHẶN 100% để chống brick BIOS."),
          rollback: actionT('aio.action.setup_rebar.rollback', null, "Bấm nút [Hoàn tác ReBAR] để khôi phục cấu hình mặc định."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.SetupReBar(6).then(res => {
                const errPart = res.error ? ` | ${actionT('aio.msg.rebar_err', { error: res.error }, `Lỗi: ${res.error}`)}` : '';
                const rbPart = res.rollbackError ? ` | ${actionT('aio.msg.rebar_rollback_err', { error: res.rollbackError }, `Lỗi hoàn tác: ${res.rollbackError}`)}` : '';
                Logger.append(`${actionT('aio.msg.rebar_prefix', null, '[ReBAR]')} ${res.message}${errPart}${rbPart}`);
              });
            }
          }
        });
      });
    }

    const btnRevertRebar = document.getElementById('btnRevertReBar');
    if (btnRevertRebar) {
      btnRevertRebar.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.revert_rebar.title', null, "Hoàn Tác Resizable BAR"),
          subtitle: actionT('aio.action.revert_rebar.subtitle', null, "Xác nhận riêng trước khi đổi cấu hình hệ thống"),
          level: "crimson",
          description: actionT('aio.action.revert_rebar.desc', null, "Thao tác chạy NvStrapsReBar để khôi phục cấu hình ReBAR mặc định. Đây là thay đổi cấu hình hệ thống; kết quả lệnh không xác minh trạng thái phần cứng. Cần khởi động lại rồi kiểm tra bằng GPU-Z."),
          rollback: actionT('aio.action.revert_rebar.rollback', null, "Chạy lại thiết lập ReBAR sau khi xác minh tương thích."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.RevertReBar().then(res => {
                const errPart = res.error ? ` | ${actionT('aio.msg.rebar_err', { error: res.error }, `Lỗi: ${res.error}`)}` : '';
                const rbPart = res.rollbackError ? ` | ${actionT('aio.msg.rebar_rollback_err', { error: res.rollbackError }, `Lỗi hoàn tác: ${res.rollbackError}`)}` : '';
                Logger.append(`${actionT('aio.msg.rebar_prefix', null, '[ReBAR]')} ${res.message}${errPart}${rbPart}`);
              });
            }
          }
        });
      });
    }

    // 9. Gỡ cài đặt hoàn chỉnh
    const btnUninstall = document.getElementById('btnUninstallAll');
    if (btnUninstall) {
      btnUninstall.addEventListener('click', () => {
        Modal.show({
          title: actionT('aio.action.uninstall.title', null, "Gỡ Bỏ Toàn Bộ Cài Đặt (Uninstall All)"),
          subtitle: actionT('aio.action.uninstall.subtitle', null, "Xóa sạch tác vụ, khóa registry và khôi phục hệ thống"),
          level: "amber",
          description: actionT('aio.action.uninstall.desc', null, "Thao tác sẽ xoá bỏ toàn bộ:\n- Mọi tác vụ Scheduled Task đã đăng ký\n- Khóa tự chạy Registry Run và cấu hình HKLM\\SOFTWARE\\40HXUnlock\n- Mục khởi động UEFI '40HX Unlock' trong BIOS\n- Dừng và xóa driver kernel tạm thời khỏi System32\\drivers"),
          rollback: actionT('aio.action.uninstall.rollback', null, "Có thể chạy lại cài đặt bất kỳ lúc nào."),
          onConfirm: () => {
            if (window.go && window.go.main && window.go.main.App) {
              window.go.main.App.UninstallAll().then(res => {
                Logger.append(`${actionT('aio.msg.uninstall_prefix', null, '[GỠ CÀI ĐẶT]')} ${res.message}`);
                this.refreshAudit();
              });
            }
          }
        });
      });
    }

    // 10. HVCI Mở Core Isolation
    const btnOpenHvci = document.getElementById('btnOpenHvciSettings');
    if (btnOpenHvci) {
      btnOpenHvci.addEventListener('click', () => {
        if (window.go && window.go.main && window.go.main.App) {
          window.go.main.App.OpenCoreIsolationSettings();
        }
      });
    }
  },

  refreshAudit() {
    if (window.go && window.go.main && window.go.main.App) {
      window.go.main.App.ScanEnvironment().then(rep => this.renderAudit(rep));
      window.go.main.App.CheckHVCIStatus().then(hvci => this.renderHVCI(hvci));
      this.refreshRiot();
    }
  },

  renderAudit(rep) {
    if (!rep) return;
    this.lastAudit = rep;
    const listEl = document.getElementById('auditItemsList');
    if (!listEl) return;
    listEl.innerHTML = '';

    (rep.items || []).forEach(item => {
      const row = document.createElement('div');
      row.className = 'audit-row';
      const nameCol = document.createElement('div');
      nameCol.className = 'audit-name-col';
      const icon = document.createElement('div');
      icon.className = `audit-icon ${item.ok ? 'ok' : 'warn'}`;
      icon.textContent = item.ok ? '✓' : '!';
      const strong = document.createElement('strong');
      strong.textContent = item.name || '';
      nameCol.appendChild(icon);
      nameCol.appendChild(strong);
      const note = document.createElement('div');
      note.className = 'audit-note mono';
      note.textContent = item.note || '';
      row.appendChild(nameCol);
      row.appendChild(note);
      listEl.appendChild(row);
    });

    const guardStatus = document.getElementById('guardStatusText');
    if (guardStatus) {
      guardStatus.textContent = rep.isGen2
        ? actionT('aio.diag.guard_enabled', null, "Đang bật (Tự mở khóa khi Logon)")
        : actionT('aio.diag.guard_disabled', null, "Chưa đăng ký");
      guardStatus.style.color = rep.isGen2 ? "var(--accent-emerald)" : "var(--accent-muted)";
    }
  },

  renderHVCI(hvci) {
    this.lastHvci = hvci;
    const box = document.getElementById('hvciAlertBox');
    const text = document.getElementById('hvciStatusText');
    const desc = document.getElementById('hvciGuideText');
    if (!box) return;

    if (hvci && hvci.enabled) {
      box.style.display = 'flex';
      if (text) text.textContent = hvci.statusText || actionT('aio.diag.hvci_title', null, "Memory Integrity (HVCI) ĐANG BẬT");
      if (desc) desc.textContent = hvci.guideText || '';
    } else {
      box.style.display = 'none';
    }
  },

  renderRiot(st) {
    if (!st) return;
    this.lastRiot = st;
    const lolEl = document.getElementById('riotLolStatus');
    const valEl = document.getElementById('riotValStatus');
    const recEl = document.getElementById('riotRecText');

    if (lolEl) {
      lolEl.textContent = st.canPlayLeagueOfLegends
        ? actionT('aio.riot.ready', null, "✓ Sẵn sàng")
        : actionT('aio.riot.not_ready', null, "Chưa tương thích");
      lolEl.style.color = st.canPlayLeagueOfLegends ? "var(--accent-emerald)" : "var(--accent-amber)";
    }
    if (valEl) {
      valEl.textContent = st.canPlayValorant
        ? actionT('aio.riot.ready', null, "✓ Sẵn sàng")
        : actionT('aio.riot.need_check', null, "⚠️ Cần kiểm tra");
      valEl.style.color = st.canPlayValorant ? "var(--accent-emerald)" : "var(--accent-amber)";
    }
    if (recEl) {
      recEl.textContent = st.recommendation || "--";
    }
  },

  refreshRiot() {
    if (window.go && window.go.main && window.go.main.App) {
      window.go.main.App.GetRiotStatus().then(st => this.renderRiot(st));
    }
  }
};
