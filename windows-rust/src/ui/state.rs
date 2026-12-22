use std::sync::mpsc::Receiver;

use crate::benchmark::compare::{BenchmarkDiff, BenchmarkSnapshot};
use crate::benchmark::cuda::BenchResult;
use crate::benchmark::opencl::OpenClBenchResult;
use crate::cmp40hx::compute::ComputeStatus;
use crate::config::{DriverStrategy, Gen2RetryPolicy};
use crate::diagnostics::report::{
    ComputeReportSummary, DiagnosticReport, EfiEspSummary, GpuReportEntry, GspReportSummary,
    MmioRegReport, PcieLinkEntry, TaskReportEntry,
};
use crate::diagnostics::status_contract::{StatusCode, StatusContract};
use crate::hardware::probe::GpuTelemetry;
use crate::hardware::{
    firmware_allowed, lookup_gpu_profile, GpuProfile, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX,
    PCI_VENDOR_NVIDIA,
};
use crate::i18n::{save_lang, tr, Lang};
use crate::installer::legacy_migrate::LegacyInstallState;
use crate::platform::{PathConfig, RegHive};
use crate::rebar::{LaptopCheck, RebarStatus};
use crate::recovery::leftover::{LeftoverItem, LeftoverKind};
use crate::resources::APP_VERSION_TAG;
use crate::riot::policy::{evaluate_riot_status, RiotStatus};
use crate::ui::theme::ThemeMode;
use crate::update::UpdateCheckResult;

const MAX_LOG_LINES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NavTab {
    #[default]
    Overview,
    Unlock,
    PcieRebar,
    Riot,
    Benchmark,
    Diagnostics,
    Recovery,
    Settings,
}

impl NavTab {
    pub const ALL: [NavTab; 8] = [
        Self::Overview,
        Self::Unlock,
        Self::PcieRebar,
        Self::Riot,
        Self::Benchmark,
        Self::Diagnostics,
        Self::Recovery,
        Self::Settings,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Overview => "rust.tab.overview",
            Self::Unlock => "rust.tab.unlock",
            Self::PcieRebar => "rust.tab.pcie_rebar",
            Self::Riot => "rust.tab.riot",
            Self::Benchmark => "rust.tab.benchmark",
            Self::Diagnostics => "rust.tab.diagnostics",
            Self::Recovery => "rust.tab.recovery",
            Self::Settings => "rust.tab.settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmModal {
    Gen3Enable40hx,
    UninstallAll,
    AutoStartInstall,
    LegacyMigrate,
    RiotOptimize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuEntry {
    pub bdf: String,
    pub name: String,
    pub vendor_id: u16,
    pub device_id: u16,
    pub profile: Option<GpuProfile>,
    pub telemetry: GpuTelemetry,
    pub pcie_current_gen: Option<u32>,
    pub pcie_current_width: Option<u32>,
    pub pcie_max_gen: Option<u32>,
    pub pcie_max_width: Option<u32>,
    pub pcie_tls_target: Option<u32>,
    pub mrrs_bytes: Option<u32>,
    pub aspm: Option<u8>,
    pub idle_gen1_needs_load_check: bool,
    pub compute_status: Option<ComputeStatus>,
    pub ss0: Option<u32>,
    pub ss1: Option<u32>,
    pub gsp_enabled: Option<bool>,
}

impl GpuEntry {
    pub fn firmware_allowed(&self) -> bool {
        firmware_allowed(self.profile.as_ref())
    }

    pub fn is_30hx(&self) -> bool {
        self.profile.as_ref().is_some_and(GpuProfile::is_30hx)
    }

    pub fn is_40hx(&self) -> bool {
        self.profile.as_ref().is_some_and(GpuProfile::is_40hx)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiSnapshot {
    pub is_admin: bool,
    pub dry_run: bool,
    pub is_win11: bool,
    pub legacy_firmware: bool,
    pub secure_boot_on: bool,
    pub test_signing_on: bool,
    pub hvci_on: bool,
    pub gpus: Vec<GpuEntry>,
    pub selected_gpu_idx: usize,
    pub driver_strategy: DriverStrategy,
    pub retry_policy: Gen2RetryPolicy,
    pub autostart_enabled: bool,
    pub gen3_opt_in_active: bool,
    pub gen3_status_note: Option<String>,
    pub rebar_status: RebarStatus,
    pub laptop_check: LaptopCheck,
    pub riot_status: Option<RiotStatus>,
    pub cuda_last: Option<BenchResult>,
    pub opencl_last: Option<OpenClBenchResult>,
    pub baseline_snapshot: Option<BenchmarkSnapshot>,
    pub benchmark_diff: Option<BenchmarkDiff>,
    pub diag_report: DiagnosticReport,
    pub leftovers: Vec<LeftoverItem>,
    pub legacy_state: LegacyInstallState,
    pub update_result: Option<UpdateCheckResult>,
    pub update_dismissed: bool,
    pub logs: Vec<String>,
    pub last_status_message: Option<String>,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            is_admin: false,
            dry_run: false,
            is_win11: true,
            legacy_firmware: false,
            secure_boot_on: false,
            test_signing_on: false,
            hvci_on: false,
            gpus: Vec::new(),
            selected_gpu_idx: 0,
            driver_strategy: DriverStrategy::default(),
            retry_policy: Gen2RetryPolicy::default(),
            autostart_enabled: false,
            gen3_opt_in_active: false,
            gen3_status_note: None,
            rebar_status: RebarStatus::default(),
            laptop_check: LaptopCheck {
                is_laptop: false,
                details: String::new(),
            },
            riot_status: None,
            cuda_last: None,
            opencl_last: None,
            baseline_snapshot: None,
            benchmark_diff: None,
            diag_report: DiagnosticReport::default(),
            leftovers: Vec::new(),
            legacy_state: LegacyInstallState::default(),
            update_result: None,
            update_dismissed: false,
            logs: Vec::new(),
            last_status_message: None,
        }
    }
}

impl UiSnapshot {
    pub fn primary_gpu(&self) -> Option<&GpuEntry> {
        if self.gpus.is_empty() {
            return None;
        }
        let idx = self.selected_gpu_idx.min(self.gpus.len() - 1);
        self.gpus.get(idx)
    }

    pub fn has_legacy_items(&self) -> bool {
        !self.legacy_state.tasks.is_empty()
            || !self.legacy_state.run_keys.is_empty()
            || self.legacy_state.legacy_dir_exists
            || self.legacy_state.legacy_lang_path.is_some()
    }

    pub fn update_banner_visible(&self) -> bool {
        !self.update_dismissed
            && self
                .update_result
                .as_ref()
                .is_some_and(|u| u.available && u.latest_version.is_some())
    }

    /// Recomputes localized Riot status from the active GPU and OS/Secure Boot flags.
    pub fn refresh_riot_status(&mut self, lang: Lang) {
        let (dev_id, name) = self
            .primary_gpu()
            .map(|g| (g.device_id, g.name.as_str()))
            .unwrap_or((0, ""));
        self.riot_status = Some(evaluate_riot_status(
            lang,
            dev_id,
            name,
            self.secure_boot_on,
            self.is_win11,
            None,
        ));
    }

    pub fn sample_30hx(lang: Lang) -> Self {
        let p30 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX);
        let mut s = Self {
            is_admin: true,
            dry_run: true,
            is_win11: true,
            legacy_firmware: false,
            secure_boot_on: true,
            gpus: vec![GpuEntry {
                bdf: "0000:01:00.0".to_string(),
                name: "NVIDIA CMP 30HX".to_string(),
                vendor_id: PCI_VENDOR_NVIDIA,
                device_id: PCI_DEV_CMP_30HX,
                profile: p30,
                telemetry: GpuTelemetry {
                    name: Some("NVIDIA CMP 30HX".to_string()),
                    driver_version: Some("566.36".to_string()),
                    temp_c: Some(41),
                    power_w: Some(24.5),
                    power_limit_w: Some(125.0),
                    clock_gpu_mhz: Some(1530),
                    clock_mem_mhz: Some(7000),
                    vram_used_mb: Some(512),
                    vram_total_mb: Some(6144),
                    pcie_gen_current: Some(1),
                    pcie_width_current: Some(16),
                    pcie_gen_max: Some(2),
                    pcie_width_max: Some(16),
                    source: "mock".to_string(),
                },
                pcie_current_gen: Some(1),
                pcie_current_width: Some(16),
                pcie_max_gen: Some(2),
                pcie_max_width: Some(16),
                pcie_tls_target: Some(2),
                mrrs_bytes: Some(512),
                aspm: Some(0),
                idle_gen1_needs_load_check: true,
                compute_status: Some(ComputeStatus::NotApplicable),
                ss0: None,
                ss1: None,
                gsp_enabled: None,
            }],
            laptop_check: LaptopCheck {
                is_laptop: false,
                details: "Desktop ATX".to_string(),
            },
            rebar_status: RebarStatus {
                cap_found: true,
                bar1_mib: Some(256),
                rebar_enabled: false,
                supported_max_mib: Some(8192),
                entries: Vec::new(),
            },
            diag_report: sample_diag_report("NVIDIA CMP 30HX", PCI_DEV_CMP_30HX, false),
            logs: vec!["[MOCK] Loaded CMP 30HX (TU116) offline sample".to_string()],
            ..Self::default()
        };
        s.refresh_riot_status(lang);
        s
    }

    pub fn sample_40hx(lang: Lang) -> Self {
        let p40 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX);
        let mut s = Self {
            is_admin: true,
            dry_run: true,
            is_win11: true,
            legacy_firmware: false,
            secure_boot_on: false,
            gpus: vec![GpuEntry {
                bdf: "0000:01:00.0".to_string(),
                name: "NVIDIA CMP 40HX".to_string(),
                vendor_id: PCI_VENDOR_NVIDIA,
                device_id: PCI_DEV_CMP_40HX,
                profile: p40,
                telemetry: GpuTelemetry {
                    name: Some("NVIDIA CMP 40HX".to_string()),
                    driver_version: Some("566.36".to_string()),
                    temp_c: Some(46),
                    power_w: Some(48.0),
                    power_limit_w: Some(185.0),
                    clock_gpu_mhz: Some(1710),
                    clock_mem_mhz: Some(7000),
                    vram_used_mb: Some(1024),
                    vram_total_mb: Some(8192),
                    pcie_gen_current: Some(2),
                    pcie_width_current: Some(16),
                    pcie_gen_max: Some(3),
                    pcie_width_max: Some(16),
                    source: "mock".to_string(),
                },
                pcie_current_gen: Some(2),
                pcie_current_width: Some(16),
                pcie_max_gen: Some(3),
                pcie_max_width: Some(16),
                pcie_tls_target: Some(2),
                mrrs_bytes: Some(512),
                aspm: Some(0),
                idle_gen1_needs_load_check: false,
                compute_status: Some(ComputeStatus::Unlocked),
                ss0: Some(0x8888_8888),
                ss1: Some(0x1111_1111),
                gsp_enabled: Some(true),
            }],
            laptop_check: LaptopCheck {
                is_laptop: false,
                details: "Desktop ATX".to_string(),
            },
            rebar_status: RebarStatus {
                cap_found: true,
                bar1_mib: Some(256),
                rebar_enabled: false,
                supported_max_mib: Some(8192),
                entries: Vec::new(),
            },
            diag_report: sample_diag_report("NVIDIA CMP 40HX", PCI_DEV_CMP_40HX, true),
            logs: vec!["[MOCK] Loaded CMP 40HX (TU106) offline sample".to_string()],
            ..Self::default()
        };
        s.refresh_riot_status(lang);
        s
    }

    pub fn sample_multi_gpu(lang: Lang) -> Self {
        let mut s = Self::sample_30hx(lang);
        let s40 = Self::sample_40hx(lang);
        if let Some(mut g40) = s40.gpus.into_iter().next() {
            g40.bdf = "0000:05:00.0".to_string();
            s.gpus.push(g40);
        }
        s.selected_gpu_idx = 0;
        s.refresh_riot_status(lang);
        s
    }

    pub fn sample_unsupported_gpu(lang: Lang) -> Self {
        let mut s = Self {
            is_admin: true,
            dry_run: true,
            gpus: vec![GpuEntry {
                bdf: "0000:02:00.0".to_string(),
                name: "NVIDIA GeForce RTX 2080".to_string(),
                vendor_id: PCI_VENDOR_NVIDIA,
                device_id: 0x1E87,
                profile: None,
                telemetry: GpuTelemetry {
                    name: Some("NVIDIA GeForce RTX 2080".to_string()),
                    driver_version: Some("566.36".to_string()),
                    temp_c: Some(38),
                    vram_total_mb: Some(8192),
                    ..GpuTelemetry::default()
                },
                pcie_current_gen: Some(3),
                pcie_current_width: Some(16),
                pcie_max_gen: Some(3),
                pcie_max_width: Some(16),
                pcie_tls_target: Some(3),
                mrrs_bytes: Some(256),
                aspm: Some(0),
                idle_gen1_needs_load_check: false,
                compute_status: Some(ComputeStatus::NotApplicable),
                ss0: None,
                ss1: None,
                gsp_enabled: None,
            }],
            laptop_check: LaptopCheck {
                is_laptop: true,
                details: "Laptop chassis".to_string(),
            },
            ..Self::default()
        };
        s.refresh_riot_status(lang);
        s
    }

    pub fn sample_no_gpu(lang: Lang) -> Self {
        let mut s = Self {
            is_admin: true,
            dry_run: true,
            ..Self::default()
        };
        s.refresh_riot_status(lang);
        s
    }

    pub fn sample_non_admin(lang: Lang) -> Self {
        let mut s = Self::sample_30hx(lang);
        s.is_admin = false;
        s
    }

    pub fn with_update_banner(mut self, latest: &str, is_prerelease: bool) -> Self {
        self.update_result = Some(UpdateCheckResult {
            current_version: APP_VERSION_TAG.to_string(),
            available: true,
            latest_version: Some(latest.to_string()),
            is_prerelease,
        });
        self.update_dismissed = false;
        self
    }

    pub fn with_legacy_migration(mut self) -> Self {
        self.legacy_state = LegacyInstallState {
            tasks: vec!["40HXGen2".to_string(), "CMP30HX_Gen2_Unlock".to_string()],
            run_keys: vec![RegHive::CurrentUser],
            legacy_dir_exists: true,
            legacy_lang_path: None,
        };
        self
    }

    pub fn with_benchmark_data(mut self) -> Self {
        let cuda_before = BenchResult {
            status: "ok".to_string(),
            bdf: "0000:01:00.0".to_string(),
            device_name: "CMP 30HX".to_string(),
            h2d_bandwidth_gbps: 3.12,
            d2h_bandwidth_gbps: 3.05,
            fp32_kernel_ok: true,
            fp32_gflops: 4120.0,
            ..BenchResult::default()
        };
        let cuda_after = BenchResult {
            h2d_bandwidth_gbps: 6.24,
            d2h_bandwidth_gbps: 6.10,
            fp32_gflops: 4250.0,
            ..cuda_before.clone()
        };
        let opencl_before = OpenClBenchResult {
            status: "ok".to_string(),
            device_name: "CMP 30HX".to_string(),
            h2d_bandwidth_gbps: 2.90,
            d2h_bandwidth_gbps: 2.88,
            fp32_kernel_ok: true,
            fp32_gflops: 3980.0,
            fp16_supported: true,
            fp16_kernel_ok: true,
            fp16_gflops: 7900.0,
            ..OpenClBenchResult::default()
        };
        let opencl_after = OpenClBenchResult {
            h2d_bandwidth_gbps: 5.80,
            d2h_bandwidth_gbps: 5.75,
            fp32_gflops: 4090.0,
            fp16_gflops: 8120.0,
            ..opencl_before.clone()
        };
        let before = BenchmarkSnapshot::new(
            "0000:01:00.0".to_string(),
            "CMP 30HX".to_string(),
            Some(1),
            Some(16),
            Some(cuda_before),
            Some(opencl_before),
        );
        let after = BenchmarkSnapshot::new(
            "0000:01:00.0".to_string(),
            "CMP 30HX".to_string(),
            Some(2),
            Some(16),
            Some(cuda_after.clone()),
            Some(opencl_after.clone()),
        );
        self.benchmark_diff = Some(crate::benchmark::compare::compare_snapshots(
            &before, &after,
        ));
        self.baseline_snapshot = Some(before);
        self.cuda_last = Some(cuda_after);
        self.opencl_last = Some(opencl_after);
        self
    }

    pub fn with_leftovers(mut self) -> Self {
        self.leftovers = vec![
            LeftoverItem {
                kind: LeftoverKind::ScheduledTask,
                target: "40HXGen2".to_string(),
                detail: "legacy task".to_string(),
            },
            LeftoverItem {
                kind: LeftoverKind::PolicyKey,
                target: r"HKLM\SOFTWARE\40HXUnlock".to_string(),
                detail: "policy key".to_string(),
            },
        ];
        self
    }
}

fn sample_diag_report(gpu_name: &str, device_id: u16, is_40hx: bool) -> DiagnosticReport {
    let regs = [
        ("PRIV_MISC_1", 0x8841C, Some(0x0000_0001)),
        ("XVE_OVR", 0x8872C, Some(0x0000_0002)),
        ("LINK_CONFIG_0", 0x8C040, Some(0x0000_0002)),
        ("PL_LINK_RATE", 0x8C1C0, Some(0x0000_0002)),
        ("CYA_0", 0x8C2C0, None),
        ("XVE_LNKCAP", 0x88084, Some(0x0000_0102)),
        ("XVE_LNKCAP2", 0x880A4, Some(0x0000_0006)),
        ("XVE_LNKCTL2", 0x880A8, Some(0x0000_0002)),
    ];
    DiagnosticReport {
        version: APP_VERSION_TAG.to_string(),
        timestamp_utc: "2026-01-01T00:00:00Z".to_string(),
        os_version: "Windows 11".to_string(),
        firmware_mode: "UEFI".to_string(),
        is_admin: true,
        gpus: vec![GpuReportEntry {
            name: gpu_name.to_string(),
            vendor_id: PCI_VENDOR_NVIDIA,
            device_id,
            bdf: "0000:01:00.0".to_string(),
            profile_name: Some(if is_40hx { "CMP 40HX" } else { "CMP 30HX" }.to_string()),
            driver_version: Some("566.36".to_string()),
            vbios_version: Some("90.06.00.00.00".to_string()),
        }],
        pcie_links: vec![PcieLinkEntry {
            role: "GPU".to_string(),
            bdf: "0000:01:00.0".to_string(),
            current_speed: if is_40hx { 2 } else { 1 },
            current_width: 16,
            max_speed: if is_40hx { 3 } else { 2 },
            max_width: 16,
            tls: 2,
            mrrs_bytes: 512,
            aspm: 0,
        }],
        mmio_shadow_regs: regs
            .into_iter()
            .map(|(name, offset, value)| MmioRegReport {
                name: name.to_string(),
                offset,
                value,
                priv_masked: value.is_none(),
                error: None,
            })
            .collect(),
        compute: ComputeReportSummary {
            applicable: is_40hx,
            ss0: is_40hx.then_some(0x8888_8888),
            ss1: is_40hx.then_some(0x1111_1111),
            unlocked: is_40hx.then_some(true),
            verdict: if is_40hx { "UNLOCKED" } else { "N/A" }.to_string(),
        },
        gsp: GspReportSummary {
            applicable: is_40hx,
            class_subkey: is_40hx.then(|| "0000".to_string()),
            enable_gpu_firmware: is_40hx.then_some(1),
            enabled: is_40hx,
        },
        efi_esp: EfiEspSummary {
            esp_mounted: false,
            efi_present: is_40hx,
            boot_bak_present: is_40hx,
            gen3_cfg: None,
            boot_entry_present: is_40hx,
            secure_boot_on: !is_40hx,
            test_signing_on: false,
        },
        gen2_status: Some(StatusContract {
            status_code: StatusCode::Gen2Success,
            speed_current: 2,
            width_current: 16,
            tls_target: 2,
            error_code: "NONE".to_string(),
            details: vec!["OK".to_string()],
            device_id,
            mrrs: 512,
            observed_at: None,
        }),
        scheduled_tasks: vec![TaskReportEntry {
            name: "CMPUnlock_AutoStart".to_string(),
            exists: false,
            state: None,
            last_result: None,
        }],
        error_codes: Vec::new(),
        ..DiagnosticReport::default()
    }
}

#[derive(Debug)]
pub enum JobEvent {
    Log(String),
    Finished { message: String, ok: bool },
    SnapshotUpdated(Box<UiSnapshot>),
    UpdateChecked(UpdateCheckResult),
    CudaBenchDone(Result<BenchResult, String>),
    OpenClBenchDone(Result<OpenClBenchResult, String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    Refresh,
    UnlockGen2 { force_root: bool },
    TryXp3g30hx,
    InstallEfi40hx,
    SetGsp40hx(bool),
    SavePolicy,
    SetGen3Experimental(bool),
    SetupRebar,
    RevertRebar,
    RiotOptimize,
    RiotRevert,
    RiotSignEfi40hx,
    RebootBios,
    RunCudaBench,
    RunOpenClBench,
    SaveBaseline,
    CompareBaseline,
    ScanDiagnostics,
    ExportOfflineReport,
    CsmFix30hx,
    UninstallAll,
    MigrateLegacy,
    SetAutostart(bool),
    CheckUpdate,
    DismissUpdate,
    ElevateAdmin,
}

pub struct AppState {
    pub lang: Lang,
    pub theme: ThemeMode,
    pub tab: NavTab,
    pub modal: Option<ConfirmModal>,
    /// Explicit risk acknowledgement checkbox inside `ConfirmModal::Gen3Enable40hx`.
    /// Always defaults to `false` and resets when opening/closing/canceling.
    pub gen3_risk_ack: bool,
    pub busy: bool,
    pub snapshot: UiSnapshot,
    pub paths: PathConfig,
    pub persist_lang: bool,
    pub job_rx: Option<Receiver<JobEvent>>,
    pub pending_actions: Vec<UiAction>,
}

impl AppState {
    pub fn new(lang: Lang, paths: PathConfig) -> Self {
        Self {
            lang,
            theme: ThemeMode::Dark,
            tab: NavTab::Overview,
            modal: None,
            gen3_risk_ack: false,
            busy: false,
            snapshot: UiSnapshot::default(),
            paths,
            persist_lang: false,
            job_rx: None,
            pending_actions: Vec::new(),
        }
    }

    pub fn from_snapshot(lang: Lang, paths: PathConfig, snapshot: UiSnapshot) -> Self {
        let mut s = Self::new(lang, paths);
        s.snapshot = snapshot;
        s
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        if self.snapshot.riot_status.is_some() {
            self.snapshot.refresh_riot_status(lang);
        }
        if self.persist_lang {
            let _ = save_lang(&self.paths.cmp_data_dir().join("lang.txt"), lang);
        }
    }

    pub fn toggle_theme(&mut self) {
        self.theme = self.theme.toggle();
    }

    pub fn primary_gpu(&self) -> Option<&GpuEntry> {
        self.snapshot.primary_gpu()
    }

    /// Strict safety gate: EFI, GSP, and experimental Gen3 require a positively identified CMP 40HX.
    pub fn can_use_40hx_firmware(&self) -> bool {
        self.primary_gpu().is_some_and(GpuEntry::firmware_allowed)
    }

    pub fn queue_action(&mut self, action: UiAction) {
        self.pending_actions.push(action);
    }

    pub fn open_modal(&mut self, modal: ConfirmModal) {
        self.gen3_risk_ack = false;
        self.modal = Some(modal);
    }

    pub fn close_modal(&mut self) {
        self.gen3_risk_ack = false;
        self.modal = None;
    }

    /// Confirms the active modal only when all safety checks pass.
    pub fn confirm_modal(&mut self) -> bool {
        let Some(modal) = self.modal else {
            return false;
        };
        match modal {
            ConfirmModal::Gen3Enable40hx => {
                if !self.gen3_risk_ack || !self.can_use_40hx_firmware() {
                    return false;
                }
                self.close_modal();
                self.queue_action(UiAction::SetGen3Experimental(true));
                true
            }
            ConfirmModal::UninstallAll => {
                self.close_modal();
                self.queue_action(UiAction::UninstallAll);
                true
            }
            ConfirmModal::AutoStartInstall => {
                self.close_modal();
                self.queue_action(UiAction::SetAutostart(true));
                true
            }
            ConfirmModal::LegacyMigrate => {
                self.close_modal();
                self.queue_action(UiAction::MigrateLegacy);
                true
            }
            ConfirmModal::RiotOptimize => {
                self.close_modal();
                self.queue_action(UiAction::RiotOptimize);
                true
            }
        }
    }

    pub fn dismiss_update(&mut self) {
        self.snapshot.update_dismissed = true;
        self.queue_action(UiAction::DismissUpdate);
    }

    pub fn push_log(&mut self, line: impl Into<String>) {
        self.snapshot.logs.push(line.into());
        if self.snapshot.logs.len() > MAX_LOG_LINES {
            let overflow = self.snapshot.logs.len() - MAX_LOG_LINES;
            self.snapshot.logs.drain(0..overflow);
        }
    }

    pub fn poll_jobs(&mut self) {
        let mut disconnected = false;
        let mut events = Vec::new();
        if let Some(rx) = &self.job_rx {
            loop {
                match rx.try_recv() {
                    Ok(ev) => events.push(ev),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.job_rx = None;
            self.busy = false;
        }
        for ev in events {
            match ev {
                JobEvent::Log(line) => self.push_log(line),
                JobEvent::Finished { message, ok } => {
                    self.busy = false;
                    self.snapshot.last_status_message = Some(message.clone());
                    let tag = if ok { "OK" } else { "ERR" };
                    self.push_log(format!("[{tag}] {message}"));
                }
                JobEvent::SnapshotUpdated(snap) => {
                    let keep_logs = std::mem::take(&mut self.snapshot.logs);
                    let keep_dismissed = self.snapshot.update_dismissed;
                    let keep_update = self.snapshot.update_result.take();
                    self.snapshot = *snap;
                    if self.snapshot.logs.is_empty() {
                        self.snapshot.logs = keep_logs;
                    }
                    if self.snapshot.update_result.is_none() {
                        self.snapshot.update_result = keep_update;
                        self.snapshot.update_dismissed = keep_dismissed;
                    }
                    if self.snapshot.riot_status.is_none() {
                        self.snapshot.refresh_riot_status(self.lang);
                    }
                }
                JobEvent::UpdateChecked(res) => {
                    self.busy = false;
                    self.snapshot.update_dismissed = false;
                    if !res.available {
                        self.snapshot.last_status_message = Some(
                            tr(self.lang, "rust.update.up_to_date")
                                .replace("{current}", &res.current_version),
                        );
                    }
                    self.snapshot.update_result = Some(res);
                }
                JobEvent::CudaBenchDone(res) => {
                    self.busy = false;
                    match res {
                        Ok(r) => {
                            self.push_log(format!(
                                "[CUDA] H2D {:.2} GB/s | D2H {:.2} GB/s | FP32 {:.1} GFLOPS",
                                r.h2d_bandwidth_gbps, r.d2h_bandwidth_gbps, r.fp32_gflops
                            ));
                            self.snapshot.cuda_last = Some(r);
                        }
                        Err(err) => {
                            self.push_log(format!("[CUDA ERR] {err}"));
                            self.snapshot.last_status_message = Some(err);
                        }
                    }
                }
                JobEvent::OpenClBenchDone(res) => {
                    self.busy = false;
                    match res {
                        Ok(r) => {
                            self.push_log(format!(
                                "[OpenCL] H2D {:.2} GB/s | D2H {:.2} GB/s | FP32 {:.1} GFLOPS",
                                r.h2d_bandwidth_gbps, r.d2h_bandwidth_gbps, r.fp32_gflops
                            ));
                            self.snapshot.opencl_last = Some(r);
                        }
                        Err(err) => {
                            self.push_log(format!("[OpenCL ERR] {err}"));
                            self.snapshot.last_status_message = Some(err);
                        }
                    }
                }
            }
        }
    }
}
