pub mod screens;
pub mod state;
pub mod theme;

use std::sync::mpsc;
use std::thread;

use egui::{CornerRadius, Margin, RichText, Stroke};

use crate::benchmark::compare::{compare_snapshots, save_snapshot, BenchmarkSnapshot};
use crate::cli::{BenchmarkOpts, CliBackend, RealCliBackend, RunStartupOpts};
use crate::cmp40hx::gsp::set_gsp_enabled;
use crate::config;
use crate::diagnostics::{export_report_offline, RedactionContext};
use crate::error::{CmpError, CmpResult};
use crate::hardware::probe;
#[cfg(windows)]
use crate::hardware::win_platform::{WinCommandRunner, WinRegistryStore};
use crate::i18n::{fonts::configure_egui_fonts, tr, tr_args, Lang};
use crate::installer::autostart::uninstall_autostart;
use crate::installer::legacy_migrate::{detect_legacy_install, migrate_legacy_to_unified};
use crate::platform::{CommandRunner, PathConfig, RegistryStore};
use crate::resources::APP_VERSION_TAG;
use crate::ui::state::{AppState, ConfirmModal, JobEvent, NavTab, UiAction, UiSnapshot};
use crate::ui::theme::{
    apply_theme, banner_frame, status_pill, Palette, PAD_MD, PAD_SM, SIDEBAR_WIDTH,
};
use crate::update::{
    check_for_update, default_dismissed_update_path, save_dismissed_update_tag,
    DEFAULT_RELEASES_API_URL, DEFAULT_UPDATE_TIMEOUT_MS,
};

pub struct CmpUnlockApp {
    pub state: AppState,
    live_mode: bool,
}

impl CmpUnlockApp {
    /// Creates an offline/mock-backed app instance (never touches hardware, disk, or network).
    pub fn new_offline(state: AppState) -> Self {
        Self {
            state,
            live_mode: false,
        }
    }

    /// Creates a live desktop app populated with safe read-only environment probes.
    pub fn new_live(lang: Lang, paths: PathConfig) -> Self {
        let mut snap = UiSnapshot {
            is_admin: probe::is_admin(),
            legacy_firmware: probe::firmware_is_legacy(),
            secure_boot_on: probe::secure_boot_on(),
            is_win11: probe::is_windows_11(),
            ..UiSnapshot::default()
        };

        #[cfg(windows)]
        {
            let reg = WinRegistryStore;
            let cmd = WinCommandRunner;
            snap.driver_strategy = config::driver_strategy(&reg);
            snap.retry_policy = config::gen2_retry_policy(&reg);
            snap.legacy_state = detect_legacy_install(&reg, &cmd, &paths);
            if let Some(tel) = probe::query_gpu_telemetry() {
                snap.diag_report.os_version = if snap.is_win11 {
                    "Windows 11".to_string()
                } else {
                    "Windows 10".to_string()
                };
                let profile = probe::find_gpu_with_profile(&reg);
                let name = tel
                    .name
                    .clone()
                    .or_else(|| profile.as_ref().map(|p| p.name.to_string()))
                    .unwrap_or_else(|| "NVIDIA GPU".to_string());
                let (vendor_id, device_id) = profile
                    .as_ref()
                    .map(|p| (p.vendor_id, p.device_id))
                    .unwrap_or((0x10DE, 0));
                snap.gpus.push(crate::ui::state::GpuEntry {
                    bdf: "0000:00:00.0".to_string(),
                    name,
                    vendor_id,
                    device_id,
                    profile,
                    pcie_current_gen: tel.pcie_gen_current,
                    pcie_current_width: tel.pcie_width_current,
                    pcie_max_gen: tel.pcie_gen_max,
                    pcie_max_width: tel.pcie_width_max,
                    pcie_tls_target: None,
                    mrrs_bytes: None,
                    aspm: None,
                    idle_gen1_needs_load_check: false,
                    compute_status: None,
                    ss0: None,
                    ss1: None,
                    gsp_enabled: None,
                    telemetry: tel,
                });
            }
        }

        snap.diag_report.is_admin = snap.is_admin;
        snap.diag_report.firmware_mode = if snap.legacy_firmware {
            "Legacy/CSM".to_string()
        } else {
            "UEFI".to_string()
        };
        snap.refresh_riot_status(lang);

        let mut state = AppState::from_snapshot(lang, paths, snap);
        state.persist_lang = true;
        state.push_log(tr(lang, "rust.status.hardware_unverified").to_string());

        Self {
            state,
            live_mode: true,
        }
    }

    /// Renders a single UI frame; directly callable by headless `egui::Context::run` tests.
    pub fn render_frame(&mut self, ctx: &egui::Context) {
        self.state.poll_jobs();
        let palette = apply_theme(ctx, self.state.theme);

        // Top header bar
        egui::TopBottomPanel::top("top_header")
            .frame(
                egui::Frame::new()
                    .fill(palette.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::symmetric(PAD_MD as i8, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(tr(self.state.lang, "rust.app.title"))
                                .size(17.0)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(tr(self.state.lang, "rust.app.subtitle"))
                                .size(11.0)
                                .color(palette.text_muted),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        status_pill(
                            ui,
                            tr(
                                self.state.lang,
                                if self.state.snapshot.is_admin {
                                    "rust.admin.badge"
                                } else {
                                    "rust.admin.missing_badge"
                                },
                            ),
                            if self.state.snapshot.is_admin {
                                palette.pill_ok
                            } else {
                                palette.pill_warn
                            },
                        );
                        status_pill(ui, APP_VERSION_TAG, palette.pill_info);

                        if ui
                            .button(tr(self.state.lang, self.state.theme.label_key()))
                            .clicked()
                        {
                            self.state.toggle_theme();
                        }

                        egui::ComboBox::from_id_salt("header_lang")
                            .selected_text(self.state.lang.display_name())
                            .width(108.0)
                            .show_ui(ui, |ui| {
                                let mut next = self.state.lang;
                                for lang in Lang::ALL {
                                    if ui
                                        .selectable_label(
                                            self.state.lang == lang,
                                            lang.display_name(),
                                        )
                                        .clicked()
                                    {
                                        next = lang;
                                    }
                                }
                                if next != self.state.lang {
                                    self.state.set_lang(next);
                                }
                            });
                    });
                });
            });

        // Left navigation sidebar (8 tabs)
        egui::SidePanel::left("sidebar")
            .exact_width(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(palette.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::same(PAD_SM as i8 + 4)),
            )
            .show(ctx, |ui| {
                ui.add_space(4.0);
                for tab in NavTab::ALL {
                    let selected = self.state.tab == tab;
                    let text = RichText::new(tr(self.state.lang, tab.label_key()))
                        .size(13.5)
                        .strong();
                    let btn = egui::Button::new(text)
                        .selected(selected)
                        .min_size(egui::vec2(ui.available_width(), 34.0))
                        .corner_radius(CornerRadius::same(6));
                    if ui.add(btn).clicked() {
                        self.state.tab = tab;
                    }
                    ui.add_space(2.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(
                        RichText::new(tr(self.state.lang, "rust.status.hardware_unverified"))
                            .size(10.5)
                            .color(palette.text_muted),
                    );
                    ui.add_space(4.0);
                    status_pill(
                        ui,
                        tr(
                            self.state.lang,
                            if self.state.busy {
                                "rust.status.busy"
                            } else {
                                "rust.status.ready"
                            },
                        ),
                        if self.state.busy {
                            palette.pill_warn
                        } else {
                            palette.pill_ok
                        },
                    );
                });
            });

        // Central workspace + banners
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.bg_base)
                    .inner_margin(Margin::same(PAD_MD as i8)),
            )
            .show(ctx, |ui| {
                render_banners(ui, &mut self.state, &palette);

                egui::ScrollArea::vertical()
                    .id_salt("main_screen_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.state.tab {
                        NavTab::Overview => {
                            screens::overview::render(ui, &mut self.state, &palette)
                        }
                        NavTab::Unlock => screens::unlock::render(ui, &mut self.state, &palette),
                        NavTab::PcieRebar => {
                            screens::pcie_rebar::render(ui, &mut self.state, &palette)
                        }
                        NavTab::Riot => screens::riot::render(ui, &mut self.state, &palette),
                        NavTab::Benchmark => {
                            screens::benchmark::render(ui, &mut self.state, &palette)
                        }
                        NavTab::Diagnostics => {
                            screens::diagnostics::render(ui, &mut self.state, &palette)
                        }
                        NavTab::Recovery => {
                            screens::recovery::render(ui, &mut self.state, &palette)
                        }
                        NavTab::Settings => {
                            screens::settings::render(ui, &mut self.state, &palette)
                        }
                    });
            });

        // Confirmation modals overlay
        render_modal(ctx, &mut self.state, &palette);
    }

    fn process_live_actions(&mut self) {
        let mut sink = RealLiveActionSink;
        self.process_actions_with(&mut sink);
    }

    fn process_actions_with(&mut self, sink: &mut impl LiveActionSink) {
        if !self.live_mode || self.state.pending_actions.is_empty() {
            return;
        }
        let actions = std::mem::take(&mut self.state.pending_actions);
        for action in actions {
            match action {
                UiAction::ElevateAdmin => {
                    if let Err(err) = sink.elevate() {
                        self.state.push_log(format!("[ADMIN ERR] {err}"));
                    }
                }
                UiAction::DismissUpdate => {
                    if let Some(latest) = self
                        .state
                        .snapshot
                        .update_result
                        .as_ref()
                        .and_then(|u| u.latest_version.clone())
                    {
                        let path = default_dismissed_update_path(&self.state.paths.local_app_data);
                        let _ = save_dismissed_update_tag(&path, &latest);
                    }
                }
                UiAction::CheckUpdate => {
                    sink.spawn_update(self);
                }
                UiAction::ExportOfflineReport => {
                    sink.export_report(self);
                }
                UiAction::SavePolicy => {
                    let strat = self.state.snapshot.driver_strategy;
                    let retry = self.state.snapshot.retry_policy;
                    let msg = sink.save_policy(strat, retry);
                    self.state.push_log(msg);
                }
                UiAction::SaveBaseline => {
                    let gpu = self.state.primary_gpu();
                    let snap = BenchmarkSnapshot::new(
                        gpu.map(|g| g.bdf.clone()).unwrap_or_default(),
                        gpu.map(|g| g.name.clone()).unwrap_or_default(),
                        gpu.and_then(|g| g.pcie_current_gen).map(|v| v as u8),
                        gpu.and_then(|g| g.pcie_current_width).map(|v| v as u8),
                        self.state.snapshot.cuda_last.clone(),
                        self.state.snapshot.opencl_last.clone(),
                    );
                    match save_snapshot(&self.state.paths.cmp_data_dir(), "baseline", &snap) {
                        Ok(path) => {
                            self.state.snapshot.baseline_snapshot = Some(snap);
                            self.state
                                .push_log(format!("[OK] Baseline saved: {}", path.display()));
                        }
                        Err(err) => {
                            self.state.push_log(format!("[ERR] Save baseline: {err}"));
                        }
                    }
                }
                UiAction::CompareBaseline => {
                    let Some(before) = self.state.snapshot.baseline_snapshot.as_ref() else {
                        self.state
                            .push_log("[ERR] No baseline snapshot loaded".to_string());
                        continue;
                    };
                    let gpu = self.state.primary_gpu();
                    let after = BenchmarkSnapshot::new(
                        gpu.map(|g| g.bdf.clone()).unwrap_or_default(),
                        gpu.map(|g| g.name.clone()).unwrap_or_default(),
                        gpu.and_then(|g| g.pcie_current_gen).map(|v| v as u8),
                        gpu.and_then(|g| g.pcie_current_width).map(|v| v as u8),
                        self.state.snapshot.cuda_last.clone(),
                        self.state.snapshot.opencl_last.clone(),
                    );
                    self.state.snapshot.benchmark_diff = Some(compare_snapshots(before, &after));
                    self.state
                        .push_log("[OK] Updated benchmark comparison".to_string());
                }
                UiAction::SetGsp40hx(enabled) => {
                    if !self.state.can_use_40hx_firmware() {
                        self.state.push_log(
                            "[ERR] GSP is restricted to CMP 40HX (10DE:1F0B)".to_string(),
                        );
                        continue;
                    }
                    let profile = self.state.primary_gpu().and_then(|g| g.profile.clone());
                    let msg = sink.set_gsp(profile.as_ref(), enabled);
                    self.state.push_log(msg);
                }
                UiAction::SetAutostart(false) => {
                    let msg = sink.uninstall_autostart(&self.state.paths);
                    self.state.push_log(msg);
                }
                UiAction::MigrateLegacy => {
                    let msg = sink.migrate_legacy(&self.state.paths);
                    self.state.push_log(msg);
                }
                UiAction::RebootBios => {
                    let msg = sink.reboot_bios();
                    self.state.push_log(msg);
                }
                backend_action @ (UiAction::Refresh
                | UiAction::UnlockGen2 { .. }
                | UiAction::TryXp3g30hx
                | UiAction::InstallEfi40hx
                | UiAction::SetGen3Experimental(_)
                | UiAction::SetupRebar
                | UiAction::RevertRebar
                | UiAction::RiotOptimize
                | UiAction::RiotRevert
                | UiAction::RiotSignEfi40hx
                | UiAction::RunCudaBench
                | UiAction::RunOpenClBench
                | UiAction::ScanDiagnostics
                | UiAction::CsmFix30hx
                | UiAction::UninstallAll
                | UiAction::SetAutostart(true)) => {
                    sink.spawn_backend(self, backend_action);
                }
            }
        }
    }

    fn save_policy_with(
        reg: &dyn RegistryStore,
        strat: config::DriverStrategy,
        retry: config::Gen2RetryPolicy,
    ) -> String {
        let r1 = config::set_config_int(reg, config::KEY_DRIVER_STRATEGY, strat.as_u32());
        let r2 = config::set_config_int(reg, config::KEY_GEN2_RETRY_COUNT, retry.count);
        let r3 =
            config::set_config_int(reg, config::KEY_GEN2_RETRY_INTERVAL_MIN, retry.interval_min);
        match r1.and(r2).and(r3) {
            Ok(()) => format!(
                "[OK] Saved policy: strategy={strat:?}, retries={}, interval={}m",
                retry.count, retry.interval_min
            ),
            Err(err) => format!("[ERR] Save policy failed: {err}"),
        }
    }

    fn save_policy_live(strat: config::DriverStrategy, retry: config::Gen2RetryPolicy) -> String {
        #[cfg(windows)]
        {
            Self::save_policy_with(&WinRegistryStore, strat, retry)
        }
        #[cfg(not(windows))]
        {
            let _ = (strat, retry);
            "[OK] Policy updated (non-Windows stub)".to_string()
        }
    }

    fn spawn_update_check_with<F>(&mut self, check: F)
    where
        F: FnOnce(std::path::PathBuf) -> crate::update::UpdateCheckResult + Send + 'static,
    {
        if self.state.busy {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.state.job_rx = Some(rx);
        self.state.busy = true;
        let dismissed_path = default_dismissed_update_path(&self.state.paths.local_app_data);
        thread::spawn(move || {
            let res = check(dismissed_path);
            let _ = tx.send(JobEvent::UpdateChecked(res));
        });
    }

    fn spawn_update_check(&mut self) {
        self.spawn_update_check_with(|dismissed_path| {
            #[cfg(windows)]
            {
                let client = crate::update::WinHttpClient;
                check_for_update(
                    &client,
                    APP_VERSION_TAG,
                    DEFAULT_RELEASES_API_URL,
                    &dismissed_path,
                    DEFAULT_UPDATE_TIMEOUT_MS,
                )
            }
            #[cfg(not(windows))]
            {
                let _ = (
                    check_for_update,
                    DEFAULT_RELEASES_API_URL,
                    DEFAULT_UPDATE_TIMEOUT_MS,
                    dismissed_path,
                );
                crate::update::UpdateCheckResult {
                    current_version: APP_VERSION_TAG.to_string(),
                    available: false,
                    latest_version: None,
                    is_prerelease: false,
                }
            }
        });
    }

    fn spawn_export_report(&mut self) {
        if self.state.busy {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.state.job_rx = Some(rx);
        self.state.busy = true;
        let report = self.state.snapshot.diag_report.clone();
        let out_dir = self.state.paths.cmp_data_dir().join("diagnostics");
        thread::spawn(move || {
            let ctx = RedactionContext::from_env();
            match export_report_offline(&out_dir, &report, &ctx) {
                Ok(exported) => {
                    let _ = tx.send(JobEvent::Finished {
                        message: format!("Exported: {}", exported.txt_path.display()),
                        ok: true,
                    });
                }
                Err(err) => {
                    let _ = tx.send(JobEvent::Finished {
                        message: err.to_string(),
                        ok: false,
                    });
                }
            }
        });
    }
}

fn render_banners(ui: &mut egui::Ui, state: &mut AppState, palette: &Palette) {
    if !state.snapshot.is_admin {
        banner_frame(ui, palette.pill_warn, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(state.lang, "rust.admin.warning_banner"));
                if ui
                    .button(tr(state.lang, "rust.admin.elevate_btn"))
                    .clicked()
                {
                    state.queue_action(UiAction::ElevateAdmin);
                }
            });
        });
        ui.add_space(PAD_SM);
    }

    if state.snapshot.dry_run {
        banner_frame(ui, palette.pill_info, |ui| {
            ui.label(tr(state.lang, "rust.status.dry_run"));
        });
        ui.add_space(PAD_SM);
    }

    if state.snapshot.update_banner_visible() {
        let (latest, current, is_pre) = match &state.snapshot.update_result {
            Some(u) => (
                u.latest_version.clone().unwrap_or_default(),
                u.current_version.clone(),
                u.is_prerelease,
            ),
            None => (String::new(), String::new(), false),
        };
        let key = if is_pre {
            "rust.update.banner_rc"
        } else {
            "rust.update.banner_stable"
        };
        banner_frame(ui, palette.pill_info, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tr_args(
                        state.lang,
                        key,
                        &[("version", &latest), ("current", &current)],
                    ))
                    .strong(),
                );
                ui.label(
                    RichText::new(tr(state.lang, "aio.update.advice_strong"))
                        .size(12.0)
                        .color(palette.text_muted),
                );
                if ui
                    .button(tr(state.lang, "rust.update.dismiss_btn"))
                    .clicked()
                {
                    state.dismiss_update();
                }
            });
        });
        ui.add_space(PAD_SM);
    }

    if state.snapshot.has_legacy_items() && state.tab == NavTab::Overview {
        banner_frame(ui, palette.pill_warn, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(state.lang, "rust.migration.banner"));
                if ui
                    .add_enabled(
                        state.snapshot.is_admin && !state.busy,
                        egui::Button::new(tr(state.lang, "rust.migration.migrate_btn")),
                    )
                    .clicked()
                {
                    state.open_modal(ConfirmModal::LegacyMigrate);
                }
            });
        });
        ui.add_space(PAD_SM);
    }
}

fn render_modal(ctx: &egui::Context, state: &mut AppState, palette: &Palette) {
    let Some(modal) = state.modal else {
        return;
    };

    let title_key = match modal {
        ConfirmModal::Gen3Enable40hx => "rust.gen3.warning_title",
        ConfirmModal::UninstallAll => "aio.action.uninstall.title",
        ConfirmModal::AutoStartInstall => "rust.autostart.confirm_title",
        ConfirmModal::LegacyMigrate => "rust.migration.title",
        ConfirmModal::RiotOptimize => "riot.gui.confirm_opt_title",
    };

    egui::Window::new(tr(state.lang, title_key))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .fixed_size(egui::vec2(480.0, 0.0))
        .show(ctx, |ui| {
            match modal {
                ConfirmModal::Gen3Enable40hx => {
                    ui.label(
                        RichText::new(tr(state.lang, "rust.gen3.warning_body"))
                            .color(palette.pill_warn),
                    );
                    ui.add_space(PAD_SM);
                    ui.label(
                        RichText::new(tr(state.lang, "rust.gen3.rollback_hint"))
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                    ui.add_space(PAD_SM);
                    ui.checkbox(
                        &mut state.gen3_risk_ack,
                        tr(state.lang, "rust.gen3.confirm_checkbox"),
                    );
                }
                ConfirmModal::UninstallAll => {
                    ui.label(tr(state.lang, "aio.action.uninstall.desc"));
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(state.lang, "aio.action.uninstall.rollback"))
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                }
                ConfirmModal::AutoStartInstall => {
                    ui.label(tr(state.lang, "rust.autostart.confirm_body"));
                }
                ConfirmModal::LegacyMigrate => {
                    ui.label(tr(state.lang, "rust.migration.desc"));
                }
                ConfirmModal::RiotOptimize => {
                    ui.label(tr(state.lang, "riot.gui.confirm_opt_body"));
                }
            }

            ui.add_space(PAD_MD);
            ui.horizontal(|ui| {
                if ui
                    .button(tr(state.lang, "rust.autostart.confirm_cancel"))
                    .clicked()
                {
                    state.close_modal();
                }

                let confirm_allowed = match modal {
                    ConfirmModal::Gen3Enable40hx => {
                        state.gen3_risk_ack && state.can_use_40hx_firmware()
                    }
                    _ => true,
                };
                let confirm_key = match modal {
                    ConfirmModal::Gen3Enable40hx => "rust.gen3.enable_btn",
                    ConfirmModal::AutoStartInstall => "rust.autostart.confirm_accept",
                    ConfirmModal::LegacyMigrate => "rust.migration.migrate_btn",
                    ConfirmModal::UninstallAll | ConfirmModal::RiotOptimize => "aio.modal.confirm",
                };

                if ui
                    .add_enabled(
                        confirm_allowed,
                        egui::Button::new(tr(state.lang, confirm_key)),
                    )
                    .clicked()
                {
                    let _ = state.confirm_modal();
                }
            });
        });
}

trait LiveActionSink {
    fn elevate(&mut self) -> CmpResult<()>;
    fn spawn_update(&mut self, app: &mut CmpUnlockApp);
    fn export_report(&mut self, app: &mut CmpUnlockApp);
    fn save_policy(
        &mut self,
        strat: config::DriverStrategy,
        retry: config::Gen2RetryPolicy,
    ) -> String;
    fn set_gsp(&mut self, profile: Option<&crate::hardware::GpuProfile>, enabled: bool) -> String;
    fn uninstall_autostart(&mut self, paths: &PathConfig) -> String;
    fn migrate_legacy(&mut self, paths: &PathConfig) -> String;
    fn reboot_bios(&mut self) -> String;
    fn spawn_backend(&mut self, app: &mut CmpUnlockApp, action: UiAction);
}

fn dispatch_backend_action(
    action: UiAction,
    lang: Lang,
    can_use_40hx: bool,
    gpu_bdf: Option<String>,
    backend: &mut dyn CliBackend,
) -> JobEvent {
    let finish = |res: CmpResult<String>| match res {
        Ok(message) => JobEvent::Finished { message, ok: true },
        Err(err) => JobEvent::Finished {
            message: err.to_string(),
            ok: false,
        },
    };

    match action {
        UiAction::Refresh | UiAction::ScanDiagnostics => {
            match (backend.diagnose(true, None), backend.status(lang, false)) {
                (Ok((report, _)), Ok(st)) => JobEvent::Finished {
                    message: format!(
                        "Refresh OK: {} GPU(s), gen2={}",
                        st.gpus.len(),
                        report.gen2_status.is_some()
                    ),
                    ok: true,
                },
                (Err(e), _) | (_, Err(e)) => JobEvent::Finished {
                    message: e.to_string(),
                    ok: false,
                },
            }
        }
        UiAction::UnlockGen2 { force_root } => finish(backend.run_startup(&RunStartupOpts {
            silent: false,
            gen2_30hx: false,
            batch: false,
            force_root_gen2: force_root,
            exp_xp3g_30hx: false,
        })),
        UiAction::TryXp3g30hx => finish(backend.run_startup(&RunStartupOpts {
            silent: false,
            gen2_30hx: true,
            batch: false,
            force_root_gen2: false,
            exp_xp3g_30hx: true,
        })),
        UiAction::InstallEfi40hx => {
            if !can_use_40hx {
                return JobEvent::Finished {
                    message: "EFI unlock is restricted to CMP 40HX (10DE:1F0B)".to_string(),
                    ok: false,
                };
            }
            finish(backend.install(false, true))
        }
        UiAction::SetGen3Experimental(true) => {
            if !can_use_40hx {
                return JobEvent::Finished {
                    message: "PCIe Gen3 experimental is restricted to CMP 40HX (10DE:1F0B)"
                        .to_string(),
                    ok: false,
                };
            }
            finish(backend.gen3_enable(true))
        }
        UiAction::SetGen3Experimental(false) => finish(backend.gen3_disable()),
        UiAction::SetupRebar => match backend.rebar_setup(lang, 8, true) {
            Ok(r) => JobEvent::Finished {
                message: r.message,
                ok: r.success,
            },
            Err(err) => JobEvent::Finished {
                message: err.to_string(),
                ok: false,
            },
        },
        UiAction::RevertRebar => match backend.rebar_remove(lang, true) {
            Ok(r) => JobEvent::Finished {
                message: r.message,
                ok: r.success,
            },
            Err(err) => JobEvent::Finished {
                message: err.to_string(),
                ok: false,
            },
        },
        UiAction::RiotOptimize => finish(backend.riot_optimize(true)),
        UiAction::RiotRevert => finish(backend.riot_restore(true)),
        UiAction::RiotSignEfi40hx => {
            if !can_use_40hx {
                return JobEvent::Finished {
                    message: "EFI signing is restricted to CMP 40HX (10DE:1F0B)".to_string(),
                    ok: false,
                };
            }
            finish(backend.riot_sign_efi(lang, true))
        }
        UiAction::RunCudaBench => {
            let opts = BenchmarkOpts {
                cuda: true,
                opencl: false,
                bdf: gpu_bdf,
                save_baseline: false,
                compare: None,
            };
            match backend.benchmark(&opts) {
                Ok(out) => match out.snapshot.cuda {
                    Some(res) => JobEvent::CudaBenchDone(Ok(res)),
                    None => {
                        JobEvent::CudaBenchDone(Err("CUDA benchmark produced no result".into()))
                    }
                },
                Err(err) => JobEvent::CudaBenchDone(Err(err.to_string())),
            }
        }
        UiAction::RunOpenClBench => {
            let opts = BenchmarkOpts {
                cuda: false,
                opencl: true,
                bdf: gpu_bdf,
                save_baseline: false,
                compare: None,
            };
            match backend.benchmark(&opts) {
                Ok(out) => match out.snapshot.opencl {
                    Some(res) => JobEvent::OpenClBenchDone(Ok(res)),
                    None => {
                        JobEvent::OpenClBenchDone(Err("OpenCL benchmark produced no result".into()))
                    }
                },
                Err(err) => JobEvent::OpenClBenchDone(Err(err.to_string())),
            }
        }
        UiAction::CsmFix30hx => finish(backend.csm_fix(true).map(|lines| lines.join(" | "))),
        UiAction::UninstallAll => finish(backend.uninstall(true)),
        UiAction::SetAutostart(true) => finish(backend.install(true, true)),
        other => JobEvent::Finished {
            message: format!("Handled outside backend dispatcher: {other:?}"),
            ok: false,
        },
    }
}

fn set_gsp_with(
    reg: &dyn RegistryStore,
    profile: Option<&crate::hardware::GpuProfile>,
    enabled: bool,
) -> String {
    match set_gsp_enabled(reg, profile, enabled) {
        Ok(msg) => format!("[OK] {msg}"),
        Err(err) => format!("[ERR] {err}"),
    }
}

fn uninstall_autostart_with(paths: &PathConfig, cmd: &dyn CommandRunner) -> String {
    match uninstall_autostart(paths, cmd) {
        Ok(true) => "[OK] AutoStart task removed".to_string(),
        Ok(false) => "[OK] AutoStart task not installed".to_string(),
        Err(err) => format!("[ERR] {err}"),
    }
}

fn migrate_legacy_with(
    reg: &dyn RegistryStore,
    cmd: &dyn CommandRunner,
    paths: &PathConfig,
) -> String {
    match migrate_legacy_to_unified(true, reg, cmd, paths) {
        Ok(rep) => format!(
            "[OK] Migrated legacy: {} task(s), {} run key(s), lang={}",
            rep.removed_tasks.len(),
            rep.removed_run_keys.len(),
            rep.migrated_lang.as_deref().unwrap_or("none")
        ),
        Err(err) => format!("[ERR] {err}"),
    }
}

fn reboot_bios_with(cmd: &dyn CommandRunner) -> String {
    match cmd.run("shutdown.exe", &["/r", "/fw", "/t", "0"]) {
        Ok(out) if out.success() => "[OK] Rebooting to UEFI firmware".to_string(),
        Ok(out) => format!("[ERR] shutdown /r /fw: {}", out.combined()),
        Err(err) => format!("[ERR] {err}"),
    }
}

struct RealLiveActionSink;

impl LiveActionSink for RealLiveActionSink {
    fn elevate(&mut self) -> CmpResult<()> {
        #[cfg(windows)]
        {
            crate::hardware::win_platform::self_elevate("CMP Unlock", &[])
        }
        #[cfg(not(windows))]
        {
            Ok(())
        }
    }

    fn spawn_update(&mut self, app: &mut CmpUnlockApp) {
        app.spawn_update_check();
    }

    fn export_report(&mut self, app: &mut CmpUnlockApp) {
        app.spawn_export_report();
    }

    fn save_policy(
        &mut self,
        strat: config::DriverStrategy,
        retry: config::Gen2RetryPolicy,
    ) -> String {
        CmpUnlockApp::save_policy_live(strat, retry)
    }

    fn set_gsp(&mut self, profile: Option<&crate::hardware::GpuProfile>, enabled: bool) -> String {
        #[cfg(windows)]
        {
            set_gsp_with(&WinRegistryStore, profile, enabled)
        }
        #[cfg(not(windows))]
        {
            let _ = (set_gsp_with, profile, enabled);
            "[ERR] GSP change unsupported on non-Windows host".to_string()
        }
    }

    fn uninstall_autostart(&mut self, paths: &PathConfig) -> String {
        #[cfg(windows)]
        {
            uninstall_autostart_with(paths, &WinCommandRunner)
        }
        #[cfg(not(windows))]
        {
            let _ = (uninstall_autostart_with, paths);
            "[ERR] AutoStart unsupported on non-Windows host".to_string()
        }
    }

    fn migrate_legacy(&mut self, paths: &PathConfig) -> String {
        #[cfg(windows)]
        {
            migrate_legacy_with(&WinRegistryStore, &WinCommandRunner, paths)
        }
        #[cfg(not(windows))]
        {
            let _ = (migrate_legacy_with, paths);
            "[ERR] Legacy migration unsupported on non-Windows host".to_string()
        }
    }

    fn reboot_bios(&mut self) -> String {
        #[cfg(windows)]
        {
            reboot_bios_with(&WinCommandRunner)
        }
        #[cfg(not(windows))]
        {
            let _ = reboot_bios_with;
            "[ERR] Reboot to firmware unsupported on non-Windows host".to_string()
        }
    }

    fn spawn_backend(&mut self, app: &mut CmpUnlockApp, action: UiAction) {
        if app.state.busy {
            return;
        }
        let (tx, rx) = mpsc::channel();
        app.state.job_rx = Some(rx);
        app.state.busy = true;
        let lang = app.state.lang;
        let can_use_40hx = app.state.can_use_40hx_firmware();
        let gpu_bdf = app.state.primary_gpu().map(|g| g.bdf.clone());
        let paths = app.state.paths.clone();
        thread::spawn(move || {
            let mut backend = RealCliBackend::new(paths);
            let ev = dispatch_backend_action(action, lang, can_use_40hx, gpu_bdf, &mut backend);
            let _ = tx.send(ev);
        });
    }
}

impl eframe::App for CmpUnlockApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_frame(ctx);
        self.process_live_actions();
    }
}

/// Launches the unified CMP Unlock 4.0 Control Center desktop GUI.
pub fn run_gui(initial_lang: Lang, paths: PathConfig) -> CmpResult<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([940.0, 640.0])
            .with_title("CMP Unlock Control Center"),
        ..Default::default()
    };

    let fonts_dir = paths.fonts_dir();
    eframe::run_native(
        "CMP Unlock Control Center",
        options,
        Box::new(move |cc| {
            configure_egui_fonts(&cc.egui_ctx, &fonts_dir);
            Ok(Box::new(CmpUnlockApp::new_live(initial_lang, paths)))
        }),
    )
    .map_err(|err| CmpError::Other(format!("failed to start GUI: {err}")))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::config::{DriverStrategy, Gen2RetryPolicy};
    use crate::platform::{MemoryRegistryStore, RegHive};
    use crate::update::UpdateCheckResult;

    struct MockSink {
        elevate_err: Option<String>,
        calls: Vec<&'static str>,
        policy_msg: String,
    }

    impl LiveActionSink for MockSink {
        fn elevate(&mut self) -> CmpResult<()> {
            self.calls.push("elevate");
            match self.elevate_err.take() {
                Some(msg) => Err(CmpError::AccessDenied(msg)),
                None => Ok(()),
            }
        }

        fn spawn_update(&mut self, _app: &mut CmpUnlockApp) {
            self.calls.push("check_update");
        }

        fn export_report(&mut self, _app: &mut CmpUnlockApp) {
            self.calls.push("export_report");
        }

        fn save_policy(&mut self, _strat: DriverStrategy, _retry: Gen2RetryPolicy) -> String {
            self.calls.push("save_policy");
            self.policy_msg.clone()
        }

        fn set_gsp(
            &mut self,
            _profile: Option<&crate::hardware::GpuProfile>,
            _enabled: bool,
        ) -> String {
            self.calls.push("set_gsp");
            "[OK] gsp".to_string()
        }

        fn uninstall_autostart(&mut self, _paths: &PathConfig) -> String {
            self.calls.push("uninstall_autostart");
            "[OK] autostart removed".to_string()
        }

        fn migrate_legacy(&mut self, _paths: &PathConfig) -> String {
            self.calls.push("migrate_legacy");
            "[OK] migrated".to_string()
        }

        fn reboot_bios(&mut self) -> String {
            self.calls.push("reboot_bios");
            "[OK] reboot".to_string()
        }

        fn spawn_backend(&mut self, _app: &mut CmpUnlockApp, _action: UiAction) {
            self.calls.push("spawn_backend");
        }
    }

    struct StubCliBackend {
        fail_writes: bool,
    }

    impl CliBackend for StubCliBackend {
        fn lang_file_path(&self) -> PathBuf {
            PathBuf::from("lang.txt")
        }
        fn is_admin(&self) -> bool {
            !self.fail_writes
        }
        fn detected_profile(&self) -> Option<crate::hardware::GpuProfile> {
            None
        }
        fn status(&self, lang: Lang, offline: bool) -> CmpResult<crate::cli::StatusSnapshot> {
            Ok(crate::cli::StatusSnapshot {
                version: APP_VERSION_TAG.to_string(),
                lang: lang.code().to_string(),
                is_admin: true,
                is_windows_11: true,
                legacy_firmware: false,
                secure_boot_on: false,
                offline,
                detected_profile: Some("CMP 40HX".to_string()),
                device_id: Some(0x1F0B),
                firmware_allowed: true,
                gpus: vec![crate::cli::CliGpuSummary {
                    device_key: String::new(),
                    bdf: Some("0000:05:00.0".into()),
                    vendor_id: Some(0x10de),
                    device_id: Some(0x1f0b),
                    profile_name: Some("CMP 40HX".into()),
                }],
                gen2_status: crate::diagnostics::status_contract::StatusContract::default(),
                gen3_status: String::new(),
                gsp_enabled: Some(true),
                rebar: crate::rebar::RebarStatus::default(),
            })
        }
        fn diagnose(
            &self,
            _offline: bool,
            _out_dir: Option<&std::path::Path>,
        ) -> CmpResult<(
            crate::diagnostics::report::DiagnosticReport,
            Option<crate::diagnostics::report::ExportedReportPaths>,
        )> {
            if self.fail_writes {
                return Err(CmpError::Other("diag failed".to_string()));
            }
            Ok((
                crate::diagnostics::report::DiagnosticReport::default(),
                None,
            ))
        }
        fn benchmark(&mut self, opts: &BenchmarkOpts) -> CmpResult<crate::cli::BenchmarkOutput> {
            if self.fail_writes {
                return Err(CmpError::Unavailable("no runtime".to_string()));
            }
            Ok(crate::cli::BenchmarkOutput {
                snapshot: BenchmarkSnapshot::new(
                    opts.bdf.clone().unwrap_or_default(),
                    "CMP 40HX".to_string(),
                    Some(2),
                    Some(16),
                    opts.cuda
                        .then_some(crate::benchmark::cuda::BenchResult::default()),
                    opts.opencl
                        .then_some(crate::benchmark::opencl::OpenClBenchResult::default()),
                ),
                baseline_path: None,
                diff: None,
            })
        }
        fn install(&mut self, autostart: bool, confirmed: bool) -> CmpResult<String> {
            assert!(confirmed);
            assert!(!autostart, "autostart must never invoke EFI installation");
            Ok("installed".into())
        }
        fn install_autostart(&mut self, confirmed: bool) -> CmpResult<String> {
            assert!(confirmed);
            Ok("autostart only".into())
        }
        fn uninstall(&mut self, confirmed: bool) -> CmpResult<String> {
            assert!(confirmed);
            Ok("uninstalled".to_string())
        }
        fn restore(&mut self, _r: bool, _g: bool, _a: bool, _c: bool) -> CmpResult<String> {
            Ok("restored".to_string())
        }
        fn gen3_status(&self) -> CmpResult<crate::cli::Gen3StatusOutput> {
            Ok(crate::cli::Gen3StatusOutput {
                supported: true,
                reg_link_speed: Some(5),
                task_installed: true,
                last_status: String::new(),
                risk_warning: String::new(),
            })
        }
        fn gen3_enable(&mut self, confirmed: bool) -> CmpResult<String> {
            assert!(confirmed);
            Ok("gen3 enabled".to_string())
        }
        fn gen3_apply(&mut self, _silent: bool) -> CmpResult<String> {
            Ok("gen3 applied".to_string())
        }
        fn gen3_disable(&mut self) -> CmpResult<String> {
            Ok("gen3 disabled".to_string())
        }
        fn csm_scan(&self) -> CmpResult<crate::cmp30hx::SystemDiagnostic> {
            unreachable!()
        }
        fn csm_fix(&mut self, confirmed: bool) -> CmpResult<Vec<String>> {
            assert!(confirmed);
            Ok(vec!["csm fixed".to_string()])
        }
        fn csm_watchdog_install(&mut self) -> CmpResult<Vec<String>> {
            Ok(vec![])
        }
        fn csm_watchdog_remove(&mut self) -> CmpResult<Vec<String>> {
            Ok(vec![])
        }
        fn riot_status(&self, _lang: Lang) -> CmpResult<crate::riot::policy::RiotStatus> {
            unreachable!()
        }
        fn riot_optimize(&mut self, confirmed: bool) -> CmpResult<String> {
            assert!(confirmed);
            Ok("riot optimized".to_string())
        }
        fn riot_restore(&mut self, confirmed: bool) -> CmpResult<String> {
            assert!(confirmed);
            Ok("riot restored".to_string())
        }
        fn riot_sign_efi(&mut self, _lang: Lang, confirmed: bool) -> CmpResult<String> {
            assert!(confirmed);
            Ok("efi signed".to_string())
        }
        fn rebar_status(&self) -> CmpResult<crate::rebar::RebarStatus> {
            Ok(crate::rebar::RebarStatus::default())
        }
        fn rebar_setup(
            &mut self,
            _lang: Lang,
            _size_gb: u32,
            confirmed: bool,
        ) -> CmpResult<crate::rebar::RebarOpResult> {
            assert!(confirmed);
            Ok(crate::rebar::RebarOpResult {
                success: true,
                message: "rebar setup".to_string(),
                ..Default::default()
            })
        }
        fn rebar_remove(
            &mut self,
            _lang: Lang,
            confirmed: bool,
        ) -> CmpResult<crate::rebar::RebarOpResult> {
            assert!(confirmed);
            Ok(crate::rebar::RebarOpResult {
                success: true,
                message: "rebar removed".to_string(),
                ..Default::default()
            })
        }
        fn run_startup(&mut self, opts: &RunStartupOpts) -> CmpResult<String> {
            Ok(format!(
                "startup force={} xp3g={}",
                opts.force_root_gen2, opts.exp_xp3g_30hx
            ))
        }
    }

    struct FailingRegistry;

    impl RegistryStore for FailingRegistry {
        fn get_dword(&self, _h: RegHive, _p: &str, _n: &str) -> CmpResult<Option<u32>> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
        fn set_dword(&self, _h: RegHive, _p: &str, _n: &str, _v: u32) -> CmpResult<()> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
        fn get_string(&self, _h: RegHive, _p: &str, _n: &str) -> CmpResult<Option<String>> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
        fn set_string(&self, _h: RegHive, _p: &str, _n: &str, _v: &str) -> CmpResult<()> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
        fn delete_value(&self, _h: RegHive, _p: &str, _n: &str) -> CmpResult<bool> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
        fn delete_key(&self, _h: RegHive, _p: &str) -> CmpResult<bool> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
        fn key_exists(&self, _h: RegHive, _p: &str) -> CmpResult<bool> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
        fn enum_subkeys(&self, _h: RegHive, _p: &str) -> CmpResult<Vec<String>> {
            Err(CmpError::AccessDenied("denied".to_string()))
        }
    }

    fn temp_paths(root: &std::path::Path) -> PathConfig {
        PathConfig {
            program_data: root.join("ProgramData"),
            program_files: root.join("ProgramFiles"),
            system_root: root.join("Windows"),
            local_app_data: root.join("LocalAppData"),
        }
    }

    fn wait_until_idle(app: &mut CmpUnlockApp) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.state.busy && Instant::now() < deadline {
            app.state.poll_jobs();
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.state.busy, "background job did not finish in time");
    }

    #[test]
    fn process_actions_respects_live_mode_and_dispatches_all_actions() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = temp_paths(tmp.path());
        let make_state = || {
            AppState::from_snapshot(
                Lang::Vi,
                paths.clone(),
                UiSnapshot::sample_30hx(Lang::Vi).with_update_banner("v4.9.9", false),
            )
        };
        let mut offline_app = CmpUnlockApp::new_offline(make_state());
        offline_app.state.queue_action(UiAction::CheckUpdate);
        let mut sink = MockSink {
            elevate_err: Some("cancelled".to_string()),
            calls: Vec::new(),
            policy_msg: "[OK] saved".to_string(),
        };
        offline_app.process_actions_with(&mut sink);
        assert!(sink.calls.is_empty());
        assert_eq!(offline_app.state.pending_actions.len(), 1);

        let mut app = CmpUnlockApp {
            state: make_state(),
            live_mode: true,
        };
        // Empty pending_actions early return
        app.process_actions_with(&mut sink);
        assert!(sink.calls.is_empty());

        app.state.pending_actions = vec![
            UiAction::ElevateAdmin,
            UiAction::ElevateAdmin,
            UiAction::DismissUpdate,
            UiAction::CheckUpdate,
            UiAction::ExportOfflineReport,
            UiAction::SavePolicy,
            UiAction::SaveBaseline,
            UiAction::CompareBaseline,
            UiAction::SetGsp40hx(true),
            UiAction::SetAutostart(false),
            UiAction::MigrateLegacy,
            UiAction::RebootBios,
            UiAction::UninstallAll,
        ];
        app.process_actions_with(&mut sink);

        assert_eq!(
            sink.calls,
            vec![
                "elevate",
                "elevate",
                "check_update",
                "export_report",
                "save_policy",
                "uninstall_autostart",
                "migrate_legacy",
                "reboot_bios",
                "spawn_backend",
            ]
        );
        assert!(app
            .state
            .snapshot
            .logs
            .iter()
            .any(|l| l.contains("[ADMIN ERR]")));
        assert!(app.state.snapshot.logs.iter().any(|l| l == "[OK] saved"));
        assert!(app
            .state
            .snapshot
            .logs
            .iter()
            .any(|l| l.contains("GSP is restricted to CMP 40HX")));
        assert!(app.state.snapshot.baseline_snapshot.is_some());
        assert!(app.state.snapshot.benchmark_diff.is_some());
        let dismissed = default_dismissed_update_path(&app.state.paths.local_app_data);
        assert!(dismissed.is_file());
    }

    #[test]
    fn dispatch_backend_action_covers_all_variants_and_30hx_guards() {
        let mut ok_backend = StubCliBackend { fail_writes: false };
        let bdf = Some("0000:01:00.0".to_string());

        // 30HX / unknown must reject EFI, Gen3 enable, and EFI signing before touching backend.
        for denied in [
            UiAction::InstallEfi40hx,
            UiAction::SetGen3Experimental(true),
            UiAction::RiotSignEfi40hx,
        ] {
            match dispatch_backend_action(denied, Lang::Vi, false, bdf.clone(), &mut ok_backend) {
                JobEvent::Finished { ok, message } => {
                    assert!(!ok, "expected 30HX rejection, got ok={ok}: {message}");
                    assert!(message.contains("CMP 40HX"));
                }
                other => panic!("unexpected event: {other:?}"),
            }
        }

        for action in [UiAction::Refresh, UiAction::ScanDiagnostics] {
            let JobEvent::SnapshotUpdated(snap) = dispatch_backend_action(
                action, Lang::En, true, bdf.clone(), &mut ok_backend
            ) else { panic!("scan must refresh the snapshot") };
            let gpu = snap.primary_gpu().unwrap();
            assert_eq!(gpu.bdf, "0000:05:00.0");
            assert!(gpu.is_40hx());
            assert!(snap.gen3_opt_in_active);
        }
        // Valid 40HX and common dispatches succeed.
        for action in [
            UiAction::UnlockGen2 { force_root: true },
            UiAction::TryXp3g30hx,
            UiAction::InstallEfi40hx,
            UiAction::SetGen3Experimental(true),
            UiAction::SetGen3Experimental(false),
            UiAction::SetupRebar,
            UiAction::RevertRebar,
            UiAction::RiotOptimize,
            UiAction::RiotRevert,
            UiAction::RiotSignEfi40hx,
            UiAction::CsmFix30hx,
            UiAction::UninstallAll,
            UiAction::SetAutostart(true),
        ] {
            match dispatch_backend_action(
                action.clone(),
                Lang::En,
                true,
                bdf.clone(),
                &mut ok_backend,
            ) {
                JobEvent::Finished { ok, message } => {
                    assert!(ok, "{action:?} failed unexpectedly: {message}");
                }
                other => panic!("unexpected event for {action:?}: {other:?}"),
            }
        }

        assert!(matches!(
            dispatch_backend_action(
                UiAction::RunCudaBench,
                Lang::En,
                true,
                bdf.clone(),
                &mut ok_backend
            ),
            JobEvent::CudaBenchDone(Ok(_))
        ));
        assert!(matches!(
            dispatch_backend_action(
                UiAction::RunOpenClBench,
                Lang::En,
                true,
                bdf.clone(),
                &mut ok_backend
            ),
            JobEvent::OpenClBenchDone(Ok(_))
        ));

        // Failure propagation for diagnostics & benchmarks
        let mut fail_backend = StubCliBackend { fail_writes: true };
        assert!(matches!(
            dispatch_backend_action(
                UiAction::Refresh,
                Lang::En,
                true,
                bdf.clone(),
                &mut fail_backend
            ),
            JobEvent::Finished { ok: false, .. }
        ));
        assert!(matches!(
            dispatch_backend_action(
                UiAction::RunCudaBench,
                Lang::En,
                true,
                bdf.clone(),
                &mut fail_backend
            ),
            JobEvent::CudaBenchDone(Err(_))
        ));
        assert!(matches!(
            dispatch_backend_action(
                UiAction::RunOpenClBench,
                Lang::En,
                true,
                bdf,
                &mut fail_backend
            ),
            JobEvent::OpenClBenchDone(Err(_))
        ));

        // Sink helper functions against in-memory mocks
        let tmp = tempfile::tempdir().unwrap();
        let paths = temp_paths(tmp.path());
        let reg = MemoryRegistryStore::new();
        let cmd = crate::platform::MockCommandRunner::new();
        assert!(set_gsp_with(&reg, None, true).starts_with("[ERR]"));
        assert!(uninstall_autostart_with(&paths, &cmd).starts_with("[ERR]"));
        assert!(migrate_legacy_with(&reg, &cmd, &paths).starts_with("[ERR]"));
        assert!(reboot_bios_with(&cmd).starts_with("[ERR]"));
    }

    #[test]
    fn save_policy_with_handles_ok_and_err_with_mock_registry() {
        let reg = MemoryRegistryStore::new();
        let ok = CmpUnlockApp::save_policy_with(
            &reg,
            DriverStrategy::Resident,
            Gen2RetryPolicy {
                count: 3,
                interval_min: 2,
            },
        );
        assert!(ok.starts_with("[OK]"));

        let err = CmpUnlockApp::save_policy_with(
            &FailingRegistry,
            DriverStrategy::Transient,
            Gen2RetryPolicy::default(),
        );
        assert!(err.starts_with("[ERR]"));
    }

    #[test]
    fn spawn_update_and_export_jobs_work_offline_and_guard_busy() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::from_snapshot(
            Lang::En,
            temp_paths(tmp.path()),
            UiSnapshot::sample_30hx(Lang::En),
        );
        let mut app = CmpUnlockApp::new_offline(state);

        // Busy guard skips spawning
        app.state.busy = true;
        app.spawn_update_check_with(|_| UpdateCheckResult {
            current_version: APP_VERSION_TAG.to_string(),
            available: false,
            latest_version: None,
            is_prerelease: false,
        });
        assert!(app.state.job_rx.is_none());
        app.spawn_export_report();
        assert!(app.state.job_rx.is_none());

        // Normal update check via mock closure
        app.state.busy = false;
        app.spawn_update_check_with(|_: PathBuf| UpdateCheckResult {
            current_version: APP_VERSION_TAG.to_string(),
            available: true,
            latest_version: Some("v4.5.0".to_string()),
            is_prerelease: false,
        });
        wait_until_idle(&mut app);
        assert!(app.state.snapshot.update_banner_visible());

        // Export report Ok path
        app.spawn_export_report();
        wait_until_idle(&mut app);
        assert!(app
            .state
            .snapshot
            .last_status_message
            .as_deref()
            .is_some_and(|m| m.starts_with("Exported:")));

        // Export report Err path (program_data is a regular file, so mkdir fails)
        let blocker = tmp.path().join("not_a_dir");
        std::fs::write(&blocker, b"x").unwrap();
        app.state.paths.program_data = blocker;
        app.spawn_export_report();
        wait_until_idle(&mut app);
        assert!(app
            .state
            .snapshot
            .last_status_message
            .as_deref()
            .is_some_and(|m| !m.starts_with("Exported:")));
    }
}
