use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};
use serde::{Deserialize, Serialize};

use crate::benchmark::cuda::normalize_and_validate_bdf;
use crate::benchmark::{
    compare_snapshots, load_snapshot, run_benchmark, run_opencl_benchmark, save_snapshot,
    BenchConfig, BenchResult, BenchmarkDiff, BenchmarkSnapshot, OpenClBenchConfig,
    OpenClBenchResult, RealCudaDriver, RealOpenClRuntime,
};
use crate::cmp30hx::{
    collect_system_diagnostic, fix_csm_power_settings, fix_error43_and_caso,
    install_watchdog_tasks, remove_watchdog_tasks, LinkNegotiator, NegotiationOptions,
    SystemDiagnostic,
};
use crate::cmp40hx::gen3_boot::GEN3_ARGS;
use crate::cmp40hx::rm_windows::{train_target, RmTarget};
use crate::cmp40hx::{
    acquire_gen3_single_instance, apply_gen3_boot_option_40hx, gsp_enabled,
    install_default_40hx_efi, pcie_link_speed_registry_setting, read_gen3_status, set_gsp_enabled,
    write_gen3_status, GEN3_40HX_RISK_WARNING_VI, GEN3_TASK_NAME,
};
use crate::config::{driver_strategy, gen2_retry_policy, DriverStrategy};
use crate::diagnostics::{
    export_report_offline, format_text_report, load_latest_session, read_structured_gen2_status,
    write_structured_gen2_status, DiagSession, DiagnosticReport, ExportedReportPaths,
    GpuReportEntry, GspReportSummary, PcieLinkEntry, RedactionContext, StatusCode, StatusContract,
    TaskReportEntry,
};
use crate::error::{CmpError, CmpResult};
use crate::hardware::driver::{
    classify_driver_load_error, DriverSession, LoadedDriver, SessionDriverOps, FILE_THROTTLESTOP,
    FILE_WINRING0,
};
use crate::hardware::pcie::{
    find_gpu_pci_with_bus, find_root_port_with_bus, format_bdf, read_link_speed, read_link_width,
};
use crate::hardware::probe::{
    find_all_enum_gpus, find_gpu_bdf_from_registry, find_gpu_with_profile, firmware_is_legacy,
    has_symlink_component, is_admin, is_windows_11, secure_boot_on,
};
use crate::hardware::win_bus::ProductionBus;
use crate::hardware::win_platform::{
    WinCommandRunner, WinEspMounter, WinRegistryStore, WinServiceControl,
};
use crate::hardware::{firmware_allowed, GpuProfile, HardwareBus};
use crate::i18n::{detect_lang, Lang};
use crate::installer::autostart::{ensure_fixed_exe, is_owned_task_xml, query_task_xml};
use crate::installer::{
    install_fixed_exe_and_autostart, is_autostart_installed, validate_install_preconditions,
    InstallSelection,
};
use crate::platform::{
    CommandRunner, EspMounter, PathConfig, RegHive, RegistryStore, ServiceControl, ServiceState,
};
use crate::rebar::{
    check_laptop_via_cmd, query_rebar_via_nvidia_smi, remove_rebar, setup_rebar, RebarOpResult,
    RebarStatus,
};
use crate::recovery::uninstall::UNINSTALL_TASK_NAMES;
use crate::recovery::{uninstall_all, UninstallDeps};
use crate::resources::{EmbeddedAsset, APP_VERSION_TAG};
use crate::riot::{
    configure_league_config, configure_riot_registry, evaluate_riot_status, find_league_configs,
    prepare_and_sign_efi, restore_league_config, restore_riot_registry, scan_gpu_topology,
    RiotStatus,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Gui { lang: Option<String> },
    Command(Cli),
}

#[derive(Debug, Clone, PartialEq, Eq, Parser)]
#[command(
    name = "CMPUnlock",
    version = APP_VERSION_TAG,
    about = "CMP Unlock 4.0 — Unified Control Center & CLI for CMP 30HX / 40HX"
)]
pub struct Cli {
    #[arg(long, global = true, value_name = "vi|en|zh")]
    pub lang: Option<String>,

    #[arg(long, global = true)]
    pub json: bool,

    #[arg(long, global = true)]
    pub silent: bool,

    #[arg(long, global = true)]
    pub offline: bool,

    #[arg(short = 'y', long, global = true)]
    pub yes: bool,

    #[arg(long, global = true, hide = true)]
    pub elevated: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Show detected GPU, firmware, Gen2/Gen3, GSP, and ReBAR status (read-only)
    Status,
    /// Collect offline/read-only diagnostic report
    Diagnose(DiagnoseArgs),
    /// Run CUDA and/or OpenCL GPU benchmarks (read-only)
    Benchmark(BenchmarkArgs),
    /// Install CMP Unlock components and optional SYSTEM autostart task
    Install(InstallArgs),
    /// Remove CMP Unlock artifacts, tasks, boot entry, and project-owned drivers
    Uninstall,
    /// Restore Riot settings, disable Gen3, or restore all
    Restore(RestoreArgs),
    /// PCIe Gen3: 40HX EFI opt-in or a live 30HX driver request.
    Gen3(Gen3Args),
    /// CMP 30HX CSM / Error 43 scanner and watchdog helper
    Csm(CsmArgs),
    /// Riot Vanguard / Valorant / League of Legends compatibility tools
    Riot(RiotArgs),
    /// Resizable BAR inspection and setup (desktop safety gate enforced)
    Rebar(RebarArgs),
    /// Run silent startup PCIe Gen2 negotiation
    RunStartup(RunStartupArgs),
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct DiagnoseArgs {
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct BenchmarkArgs {
    #[arg(long)]
    pub cuda: bool,
    #[arg(long)]
    pub opencl: bool,
    #[arg(long, value_name = "BDF")]
    pub bdf: Option<String>,
    #[arg(long = "save-baseline")]
    pub save_baseline: bool,
    #[arg(long, value_name = "PATH")]
    pub compare: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct InstallArgs {
    #[arg(long)]
    pub autostart: bool,
    #[arg(long = "autostart-only")]
    pub autostart_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct RestoreArgs {
    #[arg(long)]
    pub riot: bool,
    #[arg(long)]
    pub gen3: bool,
    #[arg(long)]
    pub all: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct Gen3Args {
    #[command(subcommand)]
    pub action: Gen3Command,
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Gen3Command {
    Status,
    Enable {
        #[arg(long = "confirm-gen3-40hx")]
        confirm_gen3_40hx: bool,
    },
    Apply,
    /// Request Gen3 on a single CMP 30HX via NVIDIA RM, without changing boot files.
    #[command(name = "apply-30hx")]
    Apply30hx,
    Disable,
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct CsmArgs {
    #[command(subcommand)]
    pub action: CsmCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum CsmCommand {
    Scan,
    Fix,
    WatchdogInstall,
    WatchdogRemove,
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct RiotArgs {
    #[command(subcommand)]
    pub action: RiotCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum RiotCommand {
    Status,
    Optimize,
    Restore,
    SignEfi,
}

#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct RebarArgs {
    #[command(subcommand)]
    pub action: RebarCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum RebarCommand {
    Status,
    Setup {
        #[arg(long = "size-gb", value_name = "N")]
        size_gb: u32,
    },
    Remove,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Args)]
pub struct RunStartupArgs {
    #[arg(long = "gen2-30hx")]
    pub gen2_30hx: bool,
    #[arg(long)]
    pub batch: bool,
    #[arg(long = "force-root-gen2")]
    pub force_root_gen2: bool,
    #[arg(long = "exp-xp3g-30hx")]
    pub exp_xp3g_30hx: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CliOutput {
    fn ok_text(stdout: impl Into<String>) -> Self {
        Self {
            exit_code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    fn ok_json<T: Serialize>(value: &T) -> CmpResult<Self> {
        Ok(Self::ok_text(serde_json::to_string_pretty(value)?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliGpuSummary {
    pub device_key: String,
    pub bdf: Option<String>,
    pub vendor_id: Option<u16>,
    pub device_id: Option<u16>,
    pub profile_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusSnapshot {
    pub version: String,
    pub lang: String,
    pub is_admin: bool,
    pub is_windows_11: bool,
    pub legacy_firmware: bool,
    pub secure_boot_on: bool,
    pub offline: bool,
    pub detected_profile: Option<String>,
    pub device_id: Option<u16>,
    pub firmware_allowed: bool,
    pub gpus: Vec<CliGpuSummary>,
    pub gen2_status: StatusContract,
    pub gen3_status: String,
    pub gsp_enabled: Option<bool>,
    pub rebar: RebarStatus,
    #[serde(default)]
    pub autostart_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gen3StatusOutput {
    pub supported: bool,
    pub reg_link_speed: Option<u32>,
    pub task_installed: bool,
    pub last_status: String,
    pub risk_warning: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkOutput {
    pub snapshot: BenchmarkSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<BenchmarkDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchmarkOpts {
    pub cuda: bool,
    pub opencl: bool,
    pub bdf: Option<String>,
    pub save_baseline: bool,
    pub compare: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStartupOpts {
    pub silent: bool,
    pub gen2_30hx: bool,
    pub batch: bool,
    pub force_root_gen2: bool,
    pub exp_xp3g_30hx: bool,
}

#[derive(Serialize)]
struct JsonActionResult {
    ok: bool,
    command: String,
    lang: String,
    message: String,
}

#[derive(Serialize)]
struct DiagnoseJsonOutput<'a> {
    report: &'a DiagnosticReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    txt_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    json_path: Option<String>,
}

/// Backend seam so CLI dispatch, safety gates, JSON output, and legacy flags are 100% mock-testable.
pub trait CliBackend {
    fn lang_file_path(&self) -> PathBuf;
    fn is_admin(&self) -> bool;
    fn detected_profile(&self) -> Option<GpuProfile>;
    fn status(&self, lang: Lang, offline: bool) -> CmpResult<StatusSnapshot>;
    fn diagnose(
        &self,
        offline: bool,
        out_dir: Option<&Path>,
    ) -> CmpResult<(DiagnosticReport, Option<ExportedReportPaths>)>;
    fn benchmark(&mut self, opts: &BenchmarkOpts) -> CmpResult<BenchmarkOutput>;
    fn install(&mut self, autostart: bool, confirmed: bool) -> CmpResult<String>;
    fn install_autostart(&mut self, confirmed: bool) -> CmpResult<String>;
    fn uninstall(&mut self, confirmed: bool) -> CmpResult<String>;
    fn restore(&mut self, riot: bool, gen3: bool, all: bool, confirmed: bool) -> CmpResult<String>;
    fn gen3_status(&self) -> CmpResult<Gen3StatusOutput>;
    fn gen3_enable(&mut self, confirmed: bool) -> CmpResult<String>;
    fn gen3_apply(&mut self, silent: bool) -> CmpResult<String>;
    fn gen3_apply_30hx(&mut self, silent: bool) -> CmpResult<String>;
    fn gen3_disable(&mut self) -> CmpResult<String>;
    fn csm_scan(&self) -> CmpResult<SystemDiagnostic>;
    fn csm_fix(&mut self, confirmed: bool) -> CmpResult<Vec<String>>;
    fn csm_watchdog_install(&mut self) -> CmpResult<Vec<String>>;
    fn csm_watchdog_remove(&mut self) -> CmpResult<Vec<String>>;
    fn riot_status(&self, lang: Lang) -> CmpResult<RiotStatus>;
    fn riot_optimize(&mut self, confirmed: bool) -> CmpResult<String>;
    fn riot_restore(&mut self, confirmed: bool) -> CmpResult<String>;
    fn riot_sign_efi(&mut self, lang: Lang, confirmed: bool) -> CmpResult<String>;
    fn rebar_status(&self) -> CmpResult<RebarStatus>;
    fn rebar_setup(
        &mut self,
        lang: Lang,
        size_gb: u32,
        confirmed: bool,
    ) -> CmpResult<RebarOpResult>;
    fn rebar_remove(&mut self, lang: Lang, confirmed: bool) -> CmpResult<RebarOpResult>;
    fn run_startup(&mut self, opts: &RunStartupOpts) -> CmpResult<String>;
}

const MODERN_SUBCOMMANDS: &[&str] = &[
    "status",
    "diagnose",
    "benchmark",
    "install",
    "uninstall",
    "restore",
    "gen3",
    "csm",
    "riot",
    "rebar",
    "run-startup",
    "help",
];

fn normalize_flag_token(tok: &str) -> String {
    if let Some(rest) = tok.strip_prefix("--") {
        rest.to_ascii_lowercase()
    } else if let Some(rest) = tok.strip_prefix('-') {
        rest.to_ascii_lowercase()
    } else if let Some(rest) = tok.strip_prefix('/') {
        rest.to_ascii_lowercase()
    } else {
        tok.to_string()
    }
}

/// Converts legacy Go / batch CLI switches into canonical clap subcommands and flags
/// before parsing. Never silently injects confirmation flags (`--yes` / `--confirm-gen3-40hx`).
pub fn normalize_legacy_args(args: &[String]) -> Vec<String> {
    let mut subcmd: Vec<String> = Vec::new();
    let mut sub_flags: Vec<String> = Vec::new();
    let mut globals: Vec<String> = Vec::new();
    let mut rest: Vec<String> = Vec::new();
    let mut has_modern = false;
    let mut has_confirm_riot = false;
    let mut has_confirm_gen3 = false;
    let mut legacy_csm_scan = false;
    let mut legacy_csm_fix = false;

    let mut i = 0usize;
    while i < args.len() {
        let raw = &args[i];
        let low = raw.to_ascii_lowercase();

        // Help / version pass straight through.
        if low == "-h" || low == "--help" || low == "-v" || low == "--version" {
            rest.push(raw.clone());
            i += 1;
            continue;
        }

        // Handle -lang / /lang / --lang (with '=' or separate token).
        if let Some(val) = low
            .strip_prefix("-lang=")
            .or_else(|| low.strip_prefix("--lang="))
            .or_else(|| low.strip_prefix("/lang="))
        {
            let offset = raw.len() - val.len();
            globals.push("--lang".to_string());
            globals.push(raw[offset..].to_string());
            i += 1;
            continue;
        }
        if low == "-lang" || low == "--lang" || low == "/lang" {
            globals.push("--lang".to_string());
            if i + 1 < args.len() {
                globals.push(args[i + 1].clone());
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        if !has_modern && subcmd.is_empty() && MODERN_SUBCOMMANDS.contains(&low.as_str()) {
            has_modern = true;
            rest.push(low);
            i += 1;
            continue;
        }

        if raw.starts_with('-') || raw.starts_with('/') {
            let key = normalize_flag_token(raw);
            match key.as_str() {
                "silent" => globals.push("--silent".to_string()),
                "json" => globals.push("--json".to_string()),
                "offline" => globals.push("--offline".to_string()),
                "y" | "yes" => globals.push("--yes".to_string()),
                "elevated" => globals.push("--elevated".to_string()),
                "confirm-riot" => has_confirm_riot = true,
                "confirm-gen3-40hx" => has_confirm_gen3 = true,
                "batch" => sub_flags.push("--batch".to_string()),
                "force-root-gen2" => sub_flags.push("--force-root-gen2".to_string()),
                "exp-xp3g-30hx" => sub_flags.push("--exp-xp3g-30hx".to_string()),
                "gen2" if !has_modern => {
                    subcmd = vec!["run-startup".to_string()];
                }
                "gen2-30hx" if !has_modern => {
                    subcmd = vec!["run-startup".to_string()];
                    sub_flags.push("--gen2-30hx".to_string());
                }
                "optimize" if !has_modern => {
                    subcmd = vec!["riot".to_string(), "optimize".to_string()];
                }
                "json-status" if !has_modern => {
                    subcmd = vec!["status".to_string()];
                    globals.push("--json".to_string());
                }
                "status" if !has_modern => {
                    subcmd = vec!["status".to_string()];
                }
                "uninstall" if !has_modern => {
                    subcmd = vec!["uninstall".to_string()];
                }
                "gen3-status-40hx" if !has_modern => {
                    subcmd = vec!["gen3".to_string(), "status".to_string()];
                }
                "gen3-enable-40hx" if !has_modern => {
                    subcmd = vec!["gen3".to_string(), "enable".to_string()];
                }
                "gen3-40hx" if !has_modern => {
                    subcmd = vec!["gen3".to_string(), "apply".to_string()];
                }
                "gen3-disable-40hx" if !has_modern => {
                    subcmd = vec!["gen3".to_string(), "disable".to_string()];
                }
                "scan" if !has_modern => legacy_csm_scan = true,
                "fix" if !has_modern => legacy_csm_fix = true,
                _ => rest.push(raw.clone()),
            }
            i += 1;
            continue;
        }

        rest.push(raw.clone());
        i += 1;
    }

    if !has_modern && subcmd.is_empty() {
        if legacy_csm_fix {
            subcmd = vec!["csm".to_string(), "fix".to_string()];
        } else if legacy_csm_scan {
            subcmd = vec!["csm".to_string(), "scan".to_string()];
        }
    }

    let is_riot_optimize = subcmd.len() == 2 && subcmd[0] == "riot" && subcmd[1] == "optimize";
    let is_gen3_enable = subcmd.len() == 2 && subcmd[0] == "gen3" && subcmd[1] == "enable";

    if has_confirm_riot {
        if is_riot_optimize {
            globals.push("--yes".to_string());
        } else {
            // Preserve unknown token so clap rejects mis-scoped confirmation safely.
            rest.push("--confirm-riot".to_string());
        }
    }
    if has_confirm_gen3 {
        if is_gen3_enable {
            sub_flags.push("--confirm-gen3-40hx".to_string());
        } else {
            rest.push("--confirm-gen3-40hx".to_string());
        }
    }

    let mut out = Vec::with_capacity(subcmd.len() + sub_flags.len() + rest.len() + globals.len());
    if has_modern {
        out.extend(rest);
        out.extend(sub_flags);
        out.extend(globals);
    } else {
        out.extend(subcmd);
        out.extend(sub_flags);
        out.extend(rest);
        out.extend(globals);
    }
    out
}

/// Parses CLI arguments (excluding argv[0]), applying legacy normalization first.
pub fn parse_cli(args: &[String]) -> Result<CliAction, clap::Error> {
    let normalized = normalize_legacy_args(args);
    let mut argv = Vec::with_capacity(normalized.len() + 1);
    argv.push("CMPUnlock".to_string());
    argv.extend(normalized);

    let cli = Cli::try_parse_from(argv)?;
    match cli.command {
        None => Ok(CliAction::Gui { lang: cli.lang }),
        Some(_) => Ok(CliAction::Command(cli)),
    }
}

fn require_admin(deps: &dyn CliBackend, action: &str, lang: Lang) -> CmpResult<()> {
    if deps.is_admin() {
        return Ok(());
    }
    let msg = match lang {
        Lang::Vi => format!("Cần quyền Administrator để thực hiện '{action}'."),
        Lang::En => format!("Administrator privileges are required for '{action}'."),
        Lang::Zh => format!("执行 '{action}' 需要管理员权限。"),
    };
    Err(CmpError::AccessDenied(msg))
}

fn require_confirm(confirmed: bool, detail: impl Into<String>) -> CmpResult<()> {
    if confirmed {
        Ok(())
    } else {
        Err(CmpError::ConfirmationRequired(detail.into()))
    }
}

fn require_40hx_firmware(deps: &dyn CliBackend, action: &str, lang: Lang) -> CmpResult<GpuProfile> {
    let profile = deps.detected_profile();
    if firmware_allowed(profile.as_ref()) {
        return Ok(profile.expect("firmware_allowed implies Some(profile)"));
    }
    let name = profile
        .as_ref()
        .map(|p| p.name)
        .unwrap_or("unknown/missing GPU");
    let msg = match lang {
        Lang::Vi => {
            format!("TỪ CHỐI: '{action}' chỉ dành cho CMP 40HX (10DE:1F0B), không dùng cho {name}.")
        }
        Lang::En => {
            format!("REFUSED: '{action}' is strictly for CMP 40HX (10DE:1F0B), blocked on {name}.")
        }
        Lang::Zh => format!("拒绝：'{action}' 仅限 CMP 40HX (10DE:1F0B)，禁止用于 {name}。"),
    };
    Err(CmpError::SafetyRejected(msg))
}

fn confirm_msg(lang: Lang, flag: &str, action: &str) -> String {
    match lang {
        Lang::Vi => format!(
            "CẢNH BÁO: '{action}' có thể thay đổi cấu hình hệ thống/boot/dịch vụ. Cần cờ '{flag}' để xác nhận trước khi thực hiện."
        ),
        Lang::En => format!(
            "WARNING: '{action}' may modify system, boot, or service state. Flag '{flag}' is required to confirm."
        ),
        Lang::Zh => format!(
            "警告：'{action}' 可能修改系统、启动或服务状态。运行前必须传入 '{flag}' 确认。"
        ),
    }
}

fn format_status_text(lang: Lang, st: &StatusSnapshot) -> String {
    let (hdr, fw, sb, adm, prof, gen2, gen3, gsp, rebar) = match lang {
        Lang::Vi => (
            "Trạng thái CMP Unlock",
            "Firmware",
            "Secure Boot",
            "Quyền Admin",
            "GPU nhận diện",
            "Trạng thái Gen2",
            "Trạng thái Gen3",
            "GSP 40HX",
            "ReBAR",
        ),
        Lang::En => (
            "CMP Unlock Status",
            "Firmware",
            "Secure Boot",
            "Admin",
            "Detected GPU",
            "Gen2 status",
            "Gen3 status",
            "40HX GSP",
            "ReBAR",
        ),
        Lang::Zh => (
            "CMP Unlock 状态",
            "固件",
            "安全启动",
            "管理员权限",
            "检测到 GPU",
            "Gen2 状态",
            "Gen3 状态",
            "40HX GSP",
            "ReBAR",
        ),
    };
    let fw_mode = if st.legacy_firmware {
        "Legacy/CSM"
    } else {
        "UEFI"
    };
    let prof_str = st.detected_profile.as_deref().unwrap_or("-");
    let gsp_str = match st.gsp_enabled {
        Some(true) => "on",
        Some(false) => "off",
        None => "n/a",
    };
    let rebar_str = if st.rebar.rebar_enabled {
        "enabled"
    } else {
        "disabled"
    };
    format!(
        "{hdr} {}\n  {prof}: {prof_str}\n  {fw}: {fw_mode}\n  {sb}: {}\n  {adm}: {}\n  {gen2}: {} (Gen{} x{})\n  {gen3}: {}\n  {gsp}: {gsp_str}\n  {rebar}: {rebar_str}\n",
        st.version,
        st.secure_boot_on,
        st.is_admin,
        st.gen2_status.status_code,
        st.gen2_status.speed_current,
        st.gen2_status.width_current,
        if st.gen3_status.is_empty() {
            "disabled"
        } else {
            st.gen3_status.trim()
        },
    )
}

fn format_action(cli: &Cli, lang: Lang, command: &str, message: String) -> CmpResult<CliOutput> {
    if cli.json {
        CliOutput::ok_json(&JsonActionResult {
            ok: true,
            command: command.to_string(),
            lang: lang.code().to_string(),
            message,
        })
    } else if cli.silent {
        Ok(CliOutput::ok_text(String::new()))
    } else {
        let mut out = message;
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        Ok(CliOutput::ok_text(out))
    }
}

/// Dispatches a parsed `Cli` command against `CliBackend` enforcing all safety gates.
pub fn execute_cli(cli: &Cli, deps: &mut dyn CliBackend) -> CmpResult<CliOutput> {
    let lang = detect_lang(cli.lang.as_deref(), Some(&deps.lang_file_path()));
    let Some(cmd) = &cli.command else {
        return Ok(CliOutput::ok_text(String::new()));
    };

    match cmd {
        Command::Status => {
            let st = deps.status(lang, cli.offline)?;
            if cli.json {
                CliOutput::ok_json(&st)
            } else {
                Ok(CliOutput::ok_text(format_status_text(lang, &st)))
            }
        }
        Command::Diagnose(args) => {
            let (report, exported) = deps.diagnose(cli.offline, args.out.as_deref())?;
            if cli.json {
                let payload = DiagnoseJsonOutput {
                    report: &report,
                    txt_path: exported.as_ref().map(|p| p.txt_path.display().to_string()),
                    json_path: exported.as_ref().map(|p| p.json_path.display().to_string()),
                };
                CliOutput::ok_json(&payload)
            } else {
                let mut text = format_text_report(&report);
                if let Some(paths) = exported {
                    text.push_str(&format!(
                        "\nExported:\n  txt: {}\n  json: {}\n",
                        paths.txt_path.display(),
                        paths.json_path.display()
                    ));
                }
                Ok(CliOutput::ok_text(text))
            }
        }
        Command::Benchmark(args) => {
            let opts = BenchmarkOpts {
                cuda: args.cuda || !args.opencl,
                opencl: args.opencl || !args.cuda,
                bdf: args.bdf.clone(),
                save_baseline: args.save_baseline,
                compare: args.compare.clone(),
            };
            let out = deps.benchmark(&opts)?;
            if cli.json {
                CliOutput::ok_json(&out)
            } else {
                let mut text = format!(
                    "Benchmark ({}, {})\n",
                    out.snapshot.gpu_model, out.snapshot.gpu_bdf
                );
                if let Some(c) = &out.snapshot.cuda {
                    text.push_str(&format!(
                        "  CUDA: status={} H2D={:.2} GB/s D2H={:.2} GB/s FP32={:.2} GFLOPS\n",
                        c.status, c.h2d_bandwidth_gbps, c.d2h_bandwidth_gbps, c.fp32_gflops
                    ));
                }
                if let Some(o) = &out.snapshot.opencl {
                    text.push_str(&format!(
                        "  OpenCL: status={} H2D={:.2} GB/s D2H={:.2} GB/s FP32={:.2} GFLOPS FP16={}\n",
                        o.status,
                        o.h2d_bandwidth_gbps,
                        o.d2h_bandwidth_gbps,
                        o.fp32_gflops,
                        if o.fp16_supported {
                            format!("{:.2} GFLOPS", o.fp16_gflops)
                        } else {
                            "unsupported".to_string()
                        }
                    ));
                }
                if let Some(path) = &out.baseline_path {
                    text.push_str(&format!("  baseline: {path}\n"));
                }
                if out.diff.is_some() {
                    text.push_str("  compare: attached\n");
                }
                Ok(CliOutput::ok_text(text))
            }
        }
        Command::Install(args) => {
            require_admin(deps, "install", lang)?;
            require_confirm(cli.yes, confirm_msg(lang, "--yes", "install"))?;
            let msg = if args.autostart_only {
                deps.install_autostart(true)?
            } else {
                deps.install(args.autostart, true)?
            };
            format_action(cli, lang, "install", msg)
        }
        Command::Uninstall => {
            require_admin(deps, "uninstall", lang)?;
            require_confirm(cli.yes, confirm_msg(lang, "--yes", "uninstall"))?;
            let msg = deps.uninstall(true)?;
            format_action(cli, lang, "uninstall", msg)
        }
        Command::Restore(args) => {
            require_admin(deps, "restore", lang)?;
            if !args.riot && !args.gen3 && !args.all {
                return Err(CmpError::Other(
                    "restore requires at least one of --riot, --gen3, or --all".to_string(),
                ));
            }
            require_confirm(cli.yes, confirm_msg(lang, "--yes", "restore"))?;
            let msg = deps.restore(args.riot, args.gen3, args.all, true)?;
            format_action(cli, lang, "restore", msg)
        }
        Command::Gen3(args) => match &args.action {
            Gen3Command::Status => {
                let st = deps.gen3_status()?;
                if cli.json {
                    CliOutput::ok_json(&st)
                } else {
                    Ok(CliOutput::ok_text(format!(
                        "Gen3 supported={} reg={:?} task={} status={}\n{}\n",
                        st.supported,
                        st.reg_link_speed,
                        st.task_installed,
                        st.last_status.trim(),
                        st.risk_warning
                    )))
                }
            }
            Gen3Command::Enable { confirm_gen3_40hx } => {
                let _ = require_40hx_firmware(deps, "gen3 enable", lang)?;
                require_admin(deps, "gen3 enable", lang)?;
                if !*confirm_gen3_40hx {
                    return Err(CmpError::ConfirmationRequired(format!(
                        "{GEN3_40HX_RISK_WARNING_VI}\n{}",
                        confirm_msg(lang, "--confirm-gen3-40hx", "gen3 enable")
                    )));
                }
                let msg = deps.gen3_enable(true)?;
                format_action(cli, lang, "gen3 enable", msg)
            }
            Gen3Command::Apply30hx => {
                if !deps.detected_profile().is_some_and(|p| p.is_30hx()) {
                    return Err(CmpError::SafetyRejected(
                        "gen3 apply-30hx requires CMP 30HX (10DE:2189)".into(),
                    ));
                }
                require_admin(deps, "gen3 apply-30hx", lang)?;
                let msg = deps.gen3_apply_30hx(cli.silent)?;
                format_action(cli, lang, "gen3 apply-30hx", msg)
            }
            Gen3Command::Apply => {
                let _ = require_40hx_firmware(deps, "gen3 apply", lang)?;
                require_admin(deps, "gen3 apply", lang)?;
                let msg = deps.gen3_apply(cli.silent)?;
                format_action(cli, lang, "gen3 apply", msg)
            }
            Gen3Command::Disable => {
                require_admin(deps, "gen3 disable", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "gen3 disable"))?;
                let msg = deps.gen3_disable()?;
                format_action(cli, lang, "gen3 disable", msg)
            }
        },
        Command::Csm(args) => match &args.action {
            CsmCommand::Scan => {
                let diag = deps.csm_scan()?;
                if cli.json {
                    CliOutput::ok_json(&diag)
                } else {
                    Ok(CliOutput::ok_text(format!(
                        "CSM firmware={} gpu_detected={} problem={} watchdog={}\n",
                        diag.firmware.mode_name,
                        diag.gpu.detected,
                        diag.gpu.problem_code,
                        diag.watchdog
                    )))
                }
            }
            CsmCommand::Fix => {
                require_admin(deps, "csm fix", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "csm fix"))?;
                let logs = deps.csm_fix(true)?;
                format_action(cli, lang, "csm fix", logs.join("\n"))
            }
            CsmCommand::WatchdogInstall => {
                require_admin(deps, "csm watchdog-install", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "csm watchdog-install"))?;
                let logs = deps.csm_watchdog_install()?;
                format_action(cli, lang, "csm watchdog-install", logs.join("\n"))
            }
            CsmCommand::WatchdogRemove => {
                require_admin(deps, "csm watchdog-remove", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "csm watchdog-remove"))?;
                let logs = deps.csm_watchdog_remove()?;
                format_action(cli, lang, "csm watchdog-remove", logs.join("\n"))
            }
        },
        Command::Riot(args) => match &args.action {
            RiotCommand::Status => {
                let st = deps.riot_status(lang)?;
                if cli.json {
                    CliOutput::ok_json(&st)
                } else {
                    Ok(CliOutput::ok_text(format!(
                        "{}\n  model: {}\n  valorant: {}\n  lol: {}\n  {}\n",
                        st.banner_text,
                        st.model,
                        st.can_play_valorant,
                        st.can_play_league_of_legends,
                        st.recommendation
                    )))
                }
            }
            RiotCommand::Optimize => {
                require_admin(deps, "riot optimize", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "riot optimize"))?;
                let msg = deps.riot_optimize(true)?;
                format_action(cli, lang, "riot optimize", msg)
            }
            RiotCommand::Restore => {
                require_admin(deps, "riot restore", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "riot restore"))?;
                let msg = deps.riot_restore(true)?;
                format_action(cli, lang, "riot restore", msg)
            }
            RiotCommand::SignEfi => {
                let _ = require_40hx_firmware(deps, "riot sign-efi", lang)?;
                require_admin(deps, "riot sign-efi", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "riot sign-efi"))?;
                let msg = deps.riot_sign_efi(lang, true)?;
                format_action(cli, lang, "riot sign-efi", msg)
            }
        },
        Command::Rebar(args) => match &args.action {
            RebarCommand::Status => {
                let st = deps.rebar_status()?;
                if cli.json {
                    CliOutput::ok_json(&st)
                } else {
                    Ok(CliOutput::ok_text(format!(
                        "ReBAR enabled={} bar1_mib={:?} cap_found={}\n",
                        st.rebar_enabled, st.bar1_mib, st.cap_found
                    )))
                }
            }
            RebarCommand::Setup { size_gb } => {
                require_admin(deps, "rebar setup", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "rebar setup"))?;
                let res = deps.rebar_setup(lang, *size_gb, true)?;
                if cli.json {
                    let mut val = serde_json::to_value(&res)?;
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("ok".to_string(), serde_json::Value::Bool(res.success));
                    }
                    let mut out = CliOutput::ok_json(&val)?;
                    if !res.success {
                        out.exit_code = 1;
                    }
                    Ok(out)
                } else if res.success {
                    Ok(CliOutput::ok_text(format!("{}\n", res.message)))
                } else {
                    Err(CmpError::Other(res.error.unwrap_or(res.message)))
                }
            }
            RebarCommand::Remove => {
                require_admin(deps, "rebar remove", lang)?;
                require_confirm(cli.yes, confirm_msg(lang, "--yes", "rebar remove"))?;
                let res = deps.rebar_remove(lang, true)?;
                if cli.json {
                    let mut val = serde_json::to_value(&res)?;
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert("ok".to_string(), serde_json::Value::Bool(res.success));
                    }
                    let mut out = CliOutput::ok_json(&val)?;
                    if !res.success {
                        out.exit_code = 1;
                    }
                    Ok(out)
                } else if res.success {
                    Ok(CliOutput::ok_text(format!("{}\n", res.message)))
                } else {
                    Err(CmpError::Other(res.error.unwrap_or(res.message)))
                }
            }
        },
        Command::RunStartup(args) => {
            require_admin(deps, "run-startup", lang)?;
            let opts = RunStartupOpts {
                silent: cli.silent,
                gen2_30hx: args.gen2_30hx,
                batch: args.batch,
                force_root_gen2: args.force_root_gen2,
                exp_xp3g_30hx: args.exp_xp3g_30hx,
            };
            let msg = deps.run_startup(&opts)?;
            format_action(cli, lang, "run-startup", msg)
        }
    }
}

/// Formats a `CmpError` into a `CliOutput` respecting `--json`.
pub fn format_cli_error(json: bool, err: &CmpError) -> CliOutput {
    let stderr = if json {
        serde_json::json!({
            "ok": false,
            "error": err.to_string(),
        })
        .to_string()
    } else {
        format!("{err}\n")
    };
    CliOutput {
        exit_code: 1,
        stdout: String::new(),
        stderr,
    }
}

struct RealSessionDriverOps<'a> {
    reg: &'a dyn RegistryStore,
    paths: PathConfig,
}

impl RealSessionDriverOps<'_> {
    fn load_driver_with(
        &self,
        service: &str,
        file: &str,
        scm: &dyn ServiceControl,
    ) -> CmpResult<LoadedDriver> {
        let asset = match file {
            FILE_WINRING0 => EmbeddedAsset::WinRing0,
            FILE_THROTTLESTOP => EmbeddedAsset::ThrottleStop,
            other => {
                return Err(CmpError::Driver {
                    code: 2,
                    message: format!("unknown driver asset: {other}"),
                })
            }
        };
        let drv_path = self.paths.drivers_dir().join(file);
        if has_symlink_component(&drv_path) {
            return Err(CmpError::SafetyRejected(format!(
                "refusing driver path with symlink/reparse component: {}",
                drv_path.display()
            )));
        }
        let state = scm.query_state(service)?;
        let owned_service = state.is_none();
        let owned_file = !drv_path.try_exists()?;
        if !owned_service {
            let key = format!(r"SYSTEM\CurrentControlSet\Services\{service}");
            let image = self
                .reg
                .get_string(RegHive::LocalMachine, &key, "ImagePath")?
                .unwrap_or_default();
            let image = image.strip_prefix(r"\??\").unwrap_or(&image);
            if state != Some(ServiceState::Running)
                || owned_file
                || !image.eq_ignore_ascii_case(&drv_path.to_string_lossy())
                || self.reg.get_dword(RegHive::LocalMachine, &key, "Type")? != Some(1)
            {
                return Err(CmpError::SafetyRejected(format!(
                    "SHARED_DRIVER_FOUND: {service} is not a verified bundled driver"
                )));
            }
        }
        if owned_file {
            asset.extract_verified(&drv_path)?;
        } else {
            use std::io::Read;
            let mut data = Vec::new();
            std::fs::File::open(&drv_path)?
                .take(asset.bytes().len() as u64 + 1)
                .read_to_end(&mut data)?;
            crate::resources::verify_asset_bytes(asset, &data)?;
        }
        if owned_service {
            if let Err(err) = scm.create_or_update(service, service, &drv_path) {
                if owned_file && !matches!(err, CmpError::Driver { code: 1073, .. }) {
                    let _ = std::fs::remove_file(&drv_path);
                }
                return Err(err);
            }
        }
        if state != Some(ServiceState::Running) {
            if let Err(err) = scm.start(service) {
                let code = match &err {
                    CmpError::Driver { code, .. } => *code,
                    _ => 0,
                };
                if owned_service {
                    scm.delete(service).map_err(|cleanup| {
                        CmpError::Other(format!("{err}; cleanup failed: {cleanup}"))
                    })?;
                }
                if owned_file {
                    let _ = std::fs::remove_file(&drv_path);
                }
                return Err(CmpError::Driver {
                    code,
                    message: classify_driver_load_error(code, &err.to_string()),
                });
            }
        }
        Ok(LoadedDriver {
            service_name: service.to_string(),
            file_name: file.to_string(),
            owned_service,
            owned_file,
        })
    }

    fn cleanup_driver_with(
        &self,
        driver: LoadedDriver,
        keep: bool,
        scm: &dyn ServiceControl,
    ) -> CmpResult<()> {
        if keep {
            return Ok(());
        }
        if driver.owned_service {
            scm.stop(&driver.service_name)?;
            scm.delete(&driver.service_name)?;
        }
        if driver.owned_file {
            let drv_path = self.paths.drivers_dir().join(&driver.file_name);
            if has_symlink_component(&drv_path) {
                return Err(CmpError::SafetyRejected(
                    "Unsafe driver path during cleanup".into(),
                ));
            }
            if let Err(err) = std::fs::remove_file(drv_path) {
                if err.kind() != std::io::ErrorKind::NotFound {
                    return Err(err.into());
                }
            }
        }
        Ok(())
    }
}

impl SessionDriverOps for RealSessionDriverOps<'_> {
    fn load_driver(
        &self,
        service: &str,
        file: &str,
        _bundled_only: bool,
    ) -> CmpResult<LoadedDriver> {
        self.load_driver_with(service, file, &WinServiceControl)
    }

    fn open_bus(
        &self,
        _wr_loaded: bool,
        ts_loaded: bool,
        ts_init_err: Option<String>,
    ) -> CmpResult<Box<dyn HardwareBus>> {
        let bus = ProductionBus::open(ts_loaded, false)?.with_ts_init_error(None, ts_init_err);
        Ok(Box::new(bus))
    }

    fn cleanup_driver(&self, driver: LoadedDriver, keep: bool) -> CmpResult<()> {
        self.cleanup_driver_with(driver, keep, &WinServiceControl)
    }
}

trait CliHostProbes {
    fn is_admin(&self) -> bool;
    fn is_windows_11(&self) -> bool;
    fn legacy_firmware(&self) -> bool;
    fn secure_boot_on(&self) -> bool;
    fn current_exe(&self, paths: &PathConfig) -> PathBuf;
    fn league_roots(&self) -> Vec<PathBuf>;
    fn desktop_dir(&self, paths: &PathConfig) -> PathBuf;
    fn efi_sign_dir(&self) -> PathBuf;
    fn run_cuda_bench(&self, bdf: &str) -> BenchResult;
    fn run_opencl_bench(&self, bdf: Option<&str>) -> OpenClBenchResult;
    fn run_gen3_apply(
        &self,
        paths: &PathConfig,
        silent: bool,
        target: RmTarget,
    ) -> CmpResult<String>;
}

struct RealHostProbes;

impl CliHostProbes for RealHostProbes {
    fn is_admin(&self) -> bool {
        is_admin()
    }

    fn is_windows_11(&self) -> bool {
        is_windows_11()
    }

    fn legacy_firmware(&self) -> bool {
        firmware_is_legacy()
    }

    fn secure_boot_on(&self) -> bool {
        secure_boot_on()
    }

    fn current_exe(&self, paths: &PathConfig) -> PathBuf {
        std::env::current_exe().unwrap_or_else(|_| paths.cmp_installed_exe())
    }

    fn league_roots(&self) -> Vec<PathBuf> {
        ["C:\\", "D:\\", "E:\\"]
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .collect()
    }

    fn desktop_dir(&self, paths: &PathConfig) -> PathBuf {
        std::env::var_os("USERPROFILE")
            .map(|u| PathBuf::from(u).join("Desktop"))
            .unwrap_or_else(|| paths.cmp_data_dir().join("desktop"))
    }

    fn efi_sign_dir(&self) -> PathBuf {
        PathBuf::from(r"C:\CMP40HX")
    }

    fn run_cuda_bench(&self, bdf: &str) -> BenchResult {
        let mut drv = RealCudaDriver::new();
        let cfg = BenchConfig {
            bdf: bdf.to_string(),
            ..BenchConfig::default()
        };
        run_benchmark(&mut drv, cfg)
    }

    fn run_opencl_bench(&self, bdf: Option<&str>) -> OpenClBenchResult {
        let mut rt = RealOpenClRuntime::new();
        let bus = bdf.and_then(crate::benchmark::parse_pci_bus_id);
        let cfg = OpenClBenchConfig {
            target_pci_bus: bus,
            ..OpenClBenchConfig::default()
        };
        run_opencl_benchmark(&mut rt, cfg)
    }

    fn run_gen3_apply(
        &self,
        paths: &PathConfig,
        silent: bool,
        target: RmTarget,
    ) -> CmpResult<String> {
        let _guard = acquire_gen3_single_instance().ok_or_else(|| {
            CmpError::Other("another Gen3 apply instance is already running".to_string())
        })?;
        let report = train_target(target, |line| {
            if !silent {
                tracing::info!("{line}");
            }
        })?;
        if matches!(target, RmTarget::Cmp30hx(_)) {
            let link = &report.gpus[0].link;
            return Ok(format!(
                "CMP 30HX: Gen{} x{}",
                link.cur_speed, link.cur_width
            ));
        }
        let summary = format!("found={} trained={}", report.found, report.trained);
        let _ = write_gen3_status(paths, &summary);
        Ok(summary)
    }
}

struct CliBackendHost<'a> {
    paths: &'a PathConfig,
    reg: &'a dyn RegistryStore,
    cmd: &'a dyn CommandRunner,
    esp: &'a dyn EspMounter,
    svc: &'a dyn ServiceControl,
    ops: &'a dyn SessionDriverOps,
    probes: &'a dyn CliHostProbes,
}

impl CliBackendHost<'_> {
    fn uninstall_deps(&self) -> UninstallDeps<'_> {
        UninstallDeps {
            reg: self.reg,
            cmd: self.cmd,
            esp: self.esp,
            svc: self.svc,
            paths: self.paths,
            legacy_firmware: self.probes.legacy_firmware(),
        }
    }

    fn record_system_change_log(&self, action: &str, before: &str, after: &str) {
        use std::io::Write;
        let log_dir = self.paths.cmp_data_dir().join("logs");
        let log_file = log_dir.join("system_changes.log");
        if has_symlink_component(&log_dir) || has_symlink_component(&log_file) {
            return;
        }
        if std::fs::create_dir_all(&log_dir).is_err() {
            return;
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_file)
        {
            let ts = crate::platform::utc_now_rfc3339();
            let _ = writeln!(file, "[{ts}] action={action} before={before} after={after}");
        }
    }

    fn cmp_gpu_profiles(&self) -> Vec<GpuProfile> {
        find_all_enum_gpus(self.reg)
            .into_iter()
            .filter_map(|g| g.profile)
            .collect()
    }

    fn unique_cmp_profile(&self) -> CmpResult<GpuProfile> {
        let mut cmps = self.cmp_gpu_profiles();
        match cmps.len() {
            0 => Err(CmpError::UnsupportedGpu(
                "no supported CMP 30HX/40HX GPU detected".to_string(),
            )),
            1 => Ok(cmps.remove(0)),
            n => Err(CmpError::SafetyRejected(format!(
                "phát hiện {n} GPU CMP cùng lúc; từ chối thao tác không chỉ định rõ mục tiêu"
            ))),
        }
    }

    fn gen3_30hx_bdf(&self) -> Option<u32> {
        let mut cmps = find_all_enum_gpus(self.reg)
            .into_iter()
            .filter(|g| g.profile.is_some());
        let target = cmps.next()?;
        if cmps.next().is_some() || !target.profile?.is_30hx() {
            return None;
        }
        target.bdf.filter(|bdf| *bdf != 0 && bdf & 7 == 0)
    }

    fn resolve_primary_bdf(&self) -> Option<String> {
        let gpus = find_all_enum_gpus(self.reg);
        gpus.iter()
            .find(|g| g.profile.is_some() && g.bdf.is_some())
            .and_then(|g| g.bdf.map(format_bdf))
            .or_else(|| find_gpu_bdf_from_registry(self.reg).map(format_bdf))
    }

    fn gen3_task_installed(&self) -> bool {
        matches!(
            query_task_xml(self.cmd, GEN3_TASK_NAME),
            Ok(Some(xml)) if is_owned_task_xml(&xml, &self.paths.cmp_installed_exe(), GEN3_ARGS)
        )
    }

    fn save_startup_session(
        &self,
        opts: &RunStartupOpts,
        exit_code: i32,
        status: StatusCode,
        error_code: &str,
        raw_error: &str,
    ) {
        let mode = if opts.silent { "system" } else { "cli" };
        let mut sess = DiagSession::new("CMPUnlock", APP_VERSION_TAG, mode);
        sess.record_step("run_startup");
        let _ = sess.save_outcome(
            self.paths,
            exit_code,
            status.as_str(),
            error_code,
            raw_error,
        );
    }

    fn restore_league_configs(&self) -> usize {
        let mut count = 0usize;
        for cfg in find_league_configs(&self.probes.league_roots()) {
            if restore_league_config(&cfg).unwrap_or(false) {
                count += 1;
            }
        }
        count
    }

    fn collect_riot_status(&self, lang: Lang) -> CmpResult<RiotStatus> {
        let topo = scan_gpu_topology(self.reg)?;
        let (device_id, name) = topo
            .render_gpus
            .first()
            .map(|g| {
                let did = u16::from_str_radix(g.did.trim_start_matches("0x"), 16).unwrap_or(0);
                (did, g.desc.clone())
            })
            .unwrap_or((0, String::new()));
        Ok(evaluate_riot_status(
            lang,
            device_id,
            &name,
            self.probes.secure_boot_on(),
            self.probes.is_windows_11(),
            Some(&topo),
        ))
    }
}

impl CliBackend for CliBackendHost<'_> {
    fn lang_file_path(&self) -> PathBuf {
        self.paths.cmp_data_dir().join("lang.txt")
    }

    fn is_admin(&self) -> bool {
        self.probes.is_admin()
    }

    fn detected_profile(&self) -> Option<GpuProfile> {
        find_gpu_with_profile(self.reg)
    }

    fn status(&self, lang: Lang, offline: bool) -> CmpResult<StatusSnapshot> {
        let profile = find_gpu_with_profile(self.reg);
        let fw_ok = firmware_allowed(profile.as_ref());
        let gpus = find_all_enum_gpus(self.reg)
            .into_iter()
            .map(|g| CliGpuSummary {
                device_key: g.device_key,
                bdf: g.bdf.map(format_bdf),
                vendor_id: g.vendor_id,
                device_id: g.device_id,
                profile_name: g.profile.map(|p| p.name.to_string()),
            })
            .collect();
        let gen2_status = read_structured_gen2_status(self.paths);
        let gen3_status = read_gen3_status(self.paths);
        let gsp = if fw_ok {
            Some(gsp_enabled(self.reg))
        } else {
            None
        };
        let rebar = if offline {
            RebarStatus::default()
        } else {
            self.rebar_status().unwrap_or_default()
        };
        let autostart_enabled = is_autostart_installed(self.paths, self.cmd);
        Ok(StatusSnapshot {
            version: APP_VERSION_TAG.to_string(),
            lang: lang.code().to_string(),
            is_admin: self.probes.is_admin(),
            is_windows_11: self.probes.is_windows_11(),
            legacy_firmware: self.probes.legacy_firmware(),
            secure_boot_on: self.probes.secure_boot_on(),
            offline,
            detected_profile: profile.as_ref().map(|p| p.name.to_string()),
            device_id: profile.as_ref().map(|p| p.device_id),
            firmware_allowed: fw_ok,
            gpus,
            gen2_status,
            gen3_status,
            gsp_enabled: gsp,
            rebar,
            autostart_enabled,
        })
    }

    fn diagnose(
        &self,
        offline: bool,
        out_dir: Option<&Path>,
    ) -> CmpResult<(DiagnosticReport, Option<ExportedReportPaths>)> {
        let enum_gpus = find_all_enum_gpus(self.reg);
        let gpus = enum_gpus
            .iter()
            .map(|g| GpuReportEntry {
                name: g
                    .profile
                    .as_ref()
                    .map(|p| p.name.to_string())
                    .unwrap_or_else(|| g.device_key.clone()),
                vendor_id: g.vendor_id.unwrap_or(0),
                device_id: g.device_id.unwrap_or(0),
                bdf: g.bdf.map(format_bdf).unwrap_or_default(),
                profile_name: g.profile.as_ref().map(|p| p.name.to_string()),
                driver_version: None,
                vbios_version: None,
            })
            .collect();
        let profile = find_gpu_with_profile(self.reg);
        let fw_ok = firmware_allowed(profile.as_ref());
        let gsp = GspReportSummary {
            applicable: fw_ok,
            enabled: fw_ok && gsp_enabled(self.reg),
            ..GspReportSummary::default()
        };
        let gen2 = read_structured_gen2_status(self.paths);
        let mut pcie_links = Vec::new();
        if gen2.speed_current > 0 || gen2.width_current > 0 {
            pcie_links.push(PcieLinkEntry {
                role: "gpu".to_string(),
                bdf: self.resolve_primary_bdf().unwrap_or_default(),
                current_speed: gen2.speed_current,
                current_width: gen2.width_current,
                max_speed: 0,
                max_width: 0,
                tls: gen2.tls_target,
                mrrs_bytes: gen2.mrrs,
                aspm: 0,
            });
        }
        let mut scheduled_tasks = Vec::new();
        for task in UNINSTALL_TASK_NAMES {
            if let Ok(Some(_)) = query_task_xml(self.cmd, task) {
                scheduled_tasks.push(TaskReportEntry {
                    name: (*task).to_string(),
                    exists: true,
                    state: Some("present".to_string()),
                    last_result: None,
                });
            }
        }
        let rebar_status = if offline {
            None
        } else {
            self.rebar_status()
                .ok()
                .map(|r| format!("enabled={} bar1_mib={:?}", r.rebar_enabled, r.bar1_mib))
        };
        let mut notes = Vec::new();
        if let Ok(Some(session)) = load_latest_session(self.paths) {
            notes.push(format!(
                "latest_session: id={} code={} mode={}",
                session.session_id, session.error_code, session.run_mode
            ));
        }
        if offline {
            notes.push("offline_mode=true (no live driver/MMIO/ESP/network probes)".to_string());
        }
        let report = DiagnosticReport {
            version: APP_VERSION_TAG.to_string(),
            timestamp_utc: crate::platform::utc_now_rfc3339(),
            os_version: if self.probes.is_windows_11() {
                "Windows 11".to_string()
            } else {
                "Windows 10 / Other".to_string()
            },
            firmware_mode: if self.probes.legacy_firmware() {
                "Legacy/CSM".to_string()
            } else {
                "UEFI".to_string()
            },
            is_admin: self.probes.is_admin(),
            gpus,
            pcie_links,
            gsp,
            gen2_status: Some(gen2),
            gen3_status: Some(read_gen3_status(self.paths).trim().to_string()),
            rebar_status,
            scheduled_tasks,
            notes,
            ..DiagnosticReport::default()
        };
        let exported = match out_dir {
            Some(dir) => Some(export_report_offline(
                dir,
                &report,
                &RedactionContext::from_env(),
            )?),
            None => None,
        };
        Ok((report, exported))
    }

    fn benchmark(&mut self, opts: &BenchmarkOpts) -> CmpResult<BenchmarkOutput> {
        let all_gpus = find_all_enum_gpus(self.reg);
        let run_bench = opts.cuda || opts.opencl;
        let resolved_bdf = match opts.bdf.as_deref() {
            Some(raw) => {
                let norm = normalize_and_validate_bdf(raw).map_err(CmpError::SafetyRejected)?;
                if norm == "0000:00:00.0" {
                    return Err(CmpError::SafetyRejected(
                        "BDF 0000:00:00.0 không hợp lệ cho benchmark".to_string(),
                    ));
                }
                if !all_gpus
                    .iter()
                    .any(|g| g.bdf.map(format_bdf).as_deref() == Some(norm.as_str()))
                {
                    return Err(CmpError::UnsupportedGpu(format!(
                        "không tìm thấy GPU với BDF {norm}"
                    )));
                }
                norm
            }
            None if !run_bench && opts.compare.is_some() => String::new(),
            None => {
                let bdfs: Vec<String> = all_gpus
                    .iter()
                    .filter_map(|g| g.bdf.map(format_bdf))
                    .collect();
                match bdfs.len() {
                    0 => {
                        return Err(CmpError::UnsupportedGpu(
                            "không tìm thấy GPU hợp lệ để benchmark".to_string(),
                        ))
                    }
                    1 => bdfs[0].clone(),
                    _ => {
                        return Err(CmpError::SafetyRejected(
                            "phát hiện nhiều GPU; hãy truyền --bdf rõ ràng cho benchmark"
                                .to_string(),
                        ))
                    }
                }
            }
        };
        let before = match &opts.compare {
            Some(path) => Some(load_snapshot(path)?),
            None => None,
        };
        if let Some(ref prev) = before {
            if run_bench && !prev.gpu_bdf.is_empty() && prev.gpu_bdf != resolved_bdf {
                return Err(CmpError::SafetyRejected(format!(
                    "baseline BDF ({}) không khớp GPU hiện tại ({resolved_bdf})",
                    prev.gpu_bdf
                )));
            }
        }
        let cuda: Option<BenchResult> = if opts.cuda {
            Some(self.probes.run_cuda_bench(&resolved_bdf))
        } else {
            None
        };
        let opencl: Option<OpenClBenchResult> = if opts.opencl {
            Some(self.probes.run_opencl_bench(Some(&resolved_bdf)))
        } else {
            None
        };
        let model = all_gpus
            .iter()
            .find(|g| g.bdf.map(format_bdf).as_deref() == Some(resolved_bdf.as_str()))
            .and_then(|g| g.profile.as_ref().map(|p| p.name.to_string()))
            .or_else(|| self.detected_profile().map(|p| p.name.to_string()))
            .unwrap_or_else(|| "Unknown GPU".to_string());
        let snapshot = BenchmarkSnapshot::new(resolved_bdf, model, None, None, cuda, opencl);
        let baseline_path = if opts.save_baseline {
            Some(
                save_snapshot(&self.paths.cmp_data_dir(), "baseline", &snapshot)?
                    .display()
                    .to_string(),
            )
        } else {
            None
        };
        let diff = before
            .as_ref()
            .map(|prev| compare_snapshots(prev, &snapshot));
        Ok(BenchmarkOutput {
            snapshot,
            baseline_path,
            diff,
        })
    }

    fn install(&mut self, autostart: bool, confirmed: bool) -> CmpResult<String> {
        let profile = self.detected_profile();
        let legacy_fw = self.probes.legacy_firmware();
        let fw_ok = firmware_allowed(profile.as_ref());
        let sel = InstallSelection {
            gen2: true,
            gsp: fw_ok,
            efi: fw_ok && !legacy_fw,
            csm_fix: legacy_fw,
            autostart,
            gen3_opt_in: false,
        };
        let plan = validate_install_preconditions(
            self.probes.is_admin(),
            profile.as_ref(),
            sel,
            legacy_fw,
            confirmed,
        )?;
        let unique_profile = self.unique_cmp_profile()?;
        let before = format!(
            "profile={} autostart={} gsp={:?}",
            plan.profile_name,
            is_autostart_installed(self.paths, self.cmd),
            if fw_ok {
                Some(gsp_enabled(self.reg))
            } else {
                None
            }
        );
        let mut msgs = vec![format!("Plan validated: {}", plan.profile_name)];
        if plan.selection.efi {
            let efi = install_default_40hx_efi(
                Some(&unique_profile),
                self.esp,
                self.cmd,
                legacy_fw,
                self.probes.secure_boot_on(),
            )?;
            msgs.push(format!(
                "EFI installed (boot_entry_verified={})",
                efi.boot_entry_verified
            ));
        }
        if plan.selection.gsp {
            let gsp_key = set_gsp_enabled(self.reg, Some(&unique_profile), true)?;
            msgs.push(format!("GSP enabled at {gsp_key}"));
        }
        if !plan.firmware_allowed {
            let startup = self.run_startup(&RunStartupOpts {
                silent: false,
                gen2_30hx: true,
                batch: false,
                force_root_gen2: false,
                exp_xp3g_30hx: false,
            })?;
            msgs.push(startup);
            if plan.selection.csm_fix {
                let csm_logs = self.csm_fix(true)?;
                msgs.push(format!("CSM fix steps={}", csm_logs.len()));
            }
        }
        if plan.selection.autostart {
            let installed = install_fixed_exe_and_autostart(
                &self.probes.current_exe(self.paths),
                self.paths,
                self.cmd,
                confirmed,
            )?;
            msgs.push(format!("autostart installed at {}", installed.display()));
        }
        let after = format!(
            "autostart={} gsp={:?}",
            is_autostart_installed(self.paths, self.cmd),
            if fw_ok {
                Some(gsp_enabled(self.reg))
            } else {
                None
            }
        );
        self.record_system_change_log("install", &before, &after);
        Ok(msgs.join("\n"))
    }

    fn install_autostart(&mut self, confirmed: bool) -> CmpResult<String> {
        require_admin(self, "install --autostart-only", Lang::Vi)?;
        require_confirm(
            confirmed,
            "CẢNH BÁO: Tự khởi động sẽ cài CMPUnlock.exe cố định và đăng ký tác vụ SYSTEM 'CMPUnlock_AutoStart'. Cần xác nhận riêng.",
        )?;
        let _profile = self.unique_cmp_profile()?;
        let before = format!(
            "autostart_installed={}",
            is_autostart_installed(self.paths, self.cmd)
        );
        let installed = install_fixed_exe_and_autostart(
            &self.probes.current_exe(self.paths),
            self.paths,
            self.cmd,
            true,
        )?;
        let after = format!(
            "autostart_installed={} exe={}",
            is_autostart_installed(self.paths, self.cmd),
            installed.display()
        );
        self.record_system_change_log("install_autostart", &before, &after);
        Ok(format!("autostart installed at {}", installed.display()))
    }

    fn uninstall(&mut self, _confirmed: bool) -> CmpResult<String> {
        let before = format!(
            "autostart_installed={} gen3_task={}",
            is_autostart_installed(self.paths, self.cmd),
            self.gen3_task_installed()
        );
        let report = uninstall_all(self.uninstall_deps());
        let after = format!(
            "removed_tasks={} removed_drivers={} esp_restored={} errors={}",
            report.removed_tasks.len(),
            report.removed_driver_services.len(),
            report.esp_restored,
            report.errors.len()
        );
        self.record_system_change_log("uninstall", &before, &after);
        if !report.errors.is_empty() {
            return Err(CmpError::Other(report.errors.join("; ")));
        }
        Ok(format!(
            "removed tasks={} drivers={} esp_restored={}",
            report.removed_tasks.len(),
            report.removed_driver_services.len(),
            report.esp_restored
        ))
    }

    fn restore(&mut self, riot: bool, gen3: bool, all: bool, confirmed: bool) -> CmpResult<String> {
        let mut msgs = Vec::new();
        if riot || all {
            msgs.push(self.riot_restore(confirmed)?);
        }
        if gen3 || all {
            msgs.push(self.gen3_disable()?);
        }
        Ok(msgs.join("\n"))
    }

    fn gen3_status(&self) -> CmpResult<Gen3StatusOutput> {
        let profile = self.detected_profile();
        if profile.as_ref().is_some_and(GpuProfile::is_30hx) {
            return Ok(Gen3StatusOutput {
                supported: self.gen3_30hx_bdf().is_some(),
                reg_link_speed: None,
                task_installed: false,
                last_status: String::new(),
                risk_warning: "CMP 30HX: gen3 apply-30hx requests Gen3 through NVIDIA RM for this session only; no EFI changes.".into(),
            });
        }
        Ok(Gen3StatusOutput {
            supported: firmware_allowed(profile.as_ref()),
            reg_link_speed: pcie_link_speed_registry_setting(self.reg),
            task_installed: self.gen3_task_installed(),
            last_status: read_gen3_status(self.paths),
            risk_warning: GEN3_40HX_RISK_WARNING_VI.to_string(),
        })
    }

    fn gen3_enable(&mut self, confirmed: bool) -> CmpResult<String> {
        let profile = self.detected_profile();
        if !firmware_allowed(profile.as_ref()) {
            return Err(CmpError::SafetyRejected(
                "TỪ CHỐI: EFI Gen3 chỉ dành cho CMP 40HX (10DE:1F0B).".into(),
            ));
        }
        require_confirm(confirmed, GEN3_40HX_RISK_WARNING_VI)?;
        let before = format!(
            "reg={:?} task={}",
            pcie_link_speed_registry_setting(self.reg),
            self.gen3_task_installed()
        );
        let installed = ensure_fixed_exe(&self.probes.current_exe(self.paths), self.paths)?;
        let report = apply_gen3_boot_option_40hx(
            true,
            confirmed,
            profile.as_ref(),
            self.reg,
            self.esp,
            self.cmd,
            self.paths,
            self.probes.legacy_firmware(),
            self.probes.secure_boot_on(),
            &installed,
        )?;
        let after = format!(
            "esp={} reg={} task={}",
            report.esp_updated, report.registry_updated, report.task_updated
        );
        self.record_system_change_log("gen3_enable", &before, &after);
        Ok(format!(
            "Gen3 enabled (esp={} reg={} task={})",
            report.esp_updated, report.registry_updated, report.task_updated
        ))
    }

    fn gen3_apply(&mut self, silent: bool) -> CmpResult<String> {
        self.probes
            .run_gen3_apply(self.paths, silent, RmTarget::Cmp40hx)
    }

    fn gen3_apply_30hx(&mut self, silent: bool) -> CmpResult<String> {
        let bdf = self.gen3_30hx_bdf().ok_or_else(|| {
            CmpError::SafetyRejected("Gen3 requires one CMP 30HX with a known PCI address".into())
        })?;
        if !self.probes.is_admin() {
            return Err(CmpError::AccessDenied(
                "gen3 apply-30hx requires administrator rights".into(),
            ));
        }
        self.probes
            .run_gen3_apply(self.paths, silent, RmTarget::Cmp30hx(bdf))
    }

    fn gen3_disable(&mut self) -> CmpResult<String> {
        let profile = self.detected_profile();
        let before = format!(
            "reg={:?} task={}",
            pcie_link_speed_registry_setting(self.reg),
            self.gen3_task_installed()
        );
        let report = apply_gen3_boot_option_40hx(
            false,
            true,
            profile.as_ref(),
            self.reg,
            self.esp,
            self.cmd,
            self.paths,
            self.probes.legacy_firmware(),
            self.probes.secure_boot_on(),
            &self.probes.current_exe(self.paths),
        )?;
        let after = format!(
            "esp={} reg={} task={}",
            report.esp_updated, report.registry_updated, report.task_updated
        );
        self.record_system_change_log("gen3_disable", &before, &after);
        Ok(format!(
            "Gen3 disabled (esp={} reg={} task={})",
            report.esp_updated, report.registry_updated, report.task_updated
        ))
    }

    fn csm_scan(&self) -> CmpResult<SystemDiagnostic> {
        Ok(collect_system_diagnostic(
            self.reg,
            self.cmd,
            self.probes.secure_boot_on(),
        ))
    }

    fn csm_fix(&mut self, _confirmed: bool) -> CmpResult<Vec<String>> {
        let mut logs = Vec::new();
        let diag = collect_system_diagnostic(self.reg, self.cmd, self.probes.secure_boot_on());
        let before = format!(
            "csm={} problem={}",
            diag.firmware.is_csm, diag.gpu.problem_code
        );
        fix_csm_power_settings(self.reg, self.cmd, &diag.gpu, &mut logs)?;
        fix_error43_and_caso(self.reg, self.cmd, &diag.gpu, &mut logs)?;
        self.record_system_change_log("csm_fix", &before, &format!("steps={}", logs.len()));
        Ok(logs)
    }

    fn csm_watchdog_install(&mut self) -> CmpResult<Vec<String>> {
        let mut logs = Vec::new();
        let installed = ensure_fixed_exe(&self.probes.current_exe(self.paths), self.paths)?;
        install_watchdog_tasks(self.cmd, &installed, &mut logs)?;
        self.record_system_change_log(
            "csm_watchdog_install",
            "watchdog=before",
            &format!("watchdog=installed exe={}", installed.display()),
        );
        Ok(logs)
    }

    fn csm_watchdog_remove(&mut self) -> CmpResult<Vec<String>> {
        let mut logs = Vec::new();
        remove_watchdog_tasks(self.cmd, &self.paths.cmp_installed_exe(), &mut logs)?;
        self.record_system_change_log("csm_watchdog_remove", "watchdog=before", "watchdog=removed");
        Ok(logs)
    }

    fn riot_status(&self, lang: Lang) -> CmpResult<RiotStatus> {
        self.collect_riot_status(lang)
    }

    fn riot_optimize(&mut self, _confirmed: bool) -> CmpResult<String> {
        let reg_res = configure_riot_registry(self.reg, true)?;
        let mut cfgs = 0usize;
        for cfg in find_league_configs(&self.probes.league_roots()) {
            if configure_league_config(&cfg).is_ok() {
                cfgs += 1;
            }
        }
        let msg = format!(
            "Riot optimized (did={} backup={} league_configs={cfgs})",
            reg_res.high_perf_did, reg_res.backup_saved
        );
        self.record_system_change_log("riot_optimize", "riot=before", &msg);
        Ok(msg)
    }

    fn riot_restore(&mut self, _confirmed: bool) -> CmpResult<String> {
        let reg_res = restore_riot_registry(self.reg)?;
        let cfgs = self.restore_league_configs();
        let msg = format!(
            "Riot restored (used_backup={} dwords={} strings={} league_configs={cfgs})",
            reg_res.used_backup, reg_res.restored_dwords, reg_res.restored_strings
        );
        self.record_system_change_log("riot_restore", "riot=before", &msg);
        Ok(msg)
    }

    fn riot_sign_efi(&mut self, _lang: Lang, confirmed: bool) -> CmpResult<String> {
        let profile = self.detected_profile();
        let desktop = self.probes.desktop_dir(self.paths);
        let efi_dir = self.probes.efi_sign_dir();
        let res = prepare_and_sign_efi(
            profile.as_ref(),
            self.probes.is_windows_11(),
            confirmed,
            self.esp,
            self.cmd,
            &efi_dir,
            &desktop,
        )?;
        let msg = format!(
            "EFI signed: cert={} efi={}",
            res.cert_path_c.display(),
            res.signed_efi_path.display()
        );
        self.record_system_change_log("riot_sign_efi", "efi=unsigned", &msg);
        Ok(msg)
    }

    fn rebar_status(&self) -> CmpResult<RebarStatus> {
        let Some(bdf) = self.resolve_primary_bdf() else {
            return Ok(RebarStatus::default());
        };
        Ok(query_rebar_via_nvidia_smi(self.cmd, &bdf).unwrap_or_default())
    }

    fn rebar_setup(
        &mut self,
        lang: Lang,
        size_gb: u32,
        _confirmed: bool,
    ) -> CmpResult<RebarOpResult> {
        let laptop = check_laptop_via_cmd(self.cmd);
        let res = setup_rebar(
            lang,
            size_gb,
            &laptop,
            self.cmd,
            &self.paths.cmp_install_dir(),
        );
        self.record_system_change_log(
            "rebar_setup",
            &format!("size_gb={size_gb}"),
            &format!(
                "success={} pending_reboot={}",
                res.success, res.pending_reboot
            ),
        );
        Ok(res)
    }

    fn rebar_remove(&mut self, lang: Lang, _confirmed: bool) -> CmpResult<RebarOpResult> {
        let res = remove_rebar(lang, self.cmd, &self.paths.cmp_install_dir());
        self.record_system_change_log(
            "rebar_remove",
            "rebar=before",
            &format!(
                "success={} pending_reboot={}",
                res.success, res.pending_reboot
            ),
        );
        Ok(res)
    }

    fn run_startup(&mut self, opts: &RunStartupOpts) -> CmpResult<String> {
        let report_error = |err: CmpError| {
            let (status_code, error_code) = match &err {
                CmpError::UnsupportedGpu(_) => (StatusCode::NoGpu, "GPU_NOT_FOUND"),
                CmpError::SafetyRejected(msg) if msg.starts_with("SHARED_DRIVER_FOUND:") => {
                    (StatusCode::DrvFail, "SHARED_DRIVER_FOUND")
                }
                CmpError::SafetyRejected(_) => (StatusCode::Unknown, "SAFETY_REJECTED"),
                CmpError::Driver { code: 2, .. } => (StatusCode::DrvFail, "DRIVER_FILE_NOT_FOUND"),
                CmpError::Driver {
                    code: 183 | 1073, ..
                } => (StatusCode::DrvFail, "SHARED_DRIVER_FOUND"),
                CmpError::Driver { message, .. } if message.starts_with("ThrottleStop error:") => {
                    (StatusCode::DrvFail, "THROTTLESTOP_DRIVER_FAILED")
                }
                CmpError::Driver { message, .. } if message.starts_with("WinRing0 error:") => {
                    (StatusCode::DrvFail, "WINRING0_DRIVER_FAILED")
                }
                CmpError::Driver { .. } => (StatusCode::DrvFail, "DRIVER_FAILED"),
                _ => (StatusCode::Unknown, "NEGOTIATION_ERROR"),
            };
            let err = match err {
                CmpError::Driver { code, message } => CmpError::Driver {
                    code,
                    message: format!("{status_code}: {error_code}: {message}"),
                },
                other => other,
            };
            let msg = err.to_string();
            let write_result = write_structured_gen2_status(
                self.paths,
                &StatusContract {
                    status_code,
                    error_code: error_code.into(),
                    details: vec![msg.clone()],
                    ..StatusContract::default()
                },
            );
            self.save_startup_session(opts, 1, status_code, error_code, &msg);
            if let Err(write_err) = write_result {
                return CmpError::Other(format!(
                    "{msg}; cannot update gen2_status.txt: {write_err}"
                ));
            }
            err
        };
        let profile = self.unique_cmp_profile().map_err(report_error)?;
        if find_gpu_with_profile(self.reg).is_none_or(|p| p.device_id != profile.device_id) {
            return Err(report_error(CmpError::SafetyRejected(
                "Conflicting CMP registry profiles".into(),
            )));
        }
        let strategy = driver_strategy(self.reg);
        let retry = gen2_retry_policy(self.reg);
        let keep = matches!(strategy, DriverStrategy::Resident);
        let mut session = DriverSession::new();
        let reg_bdf = find_gpu_bdf_from_registry(self.reg);
        let attempts = retry.count.max(1);
        let mut attempt = 0;
        let neg = loop {
            attempt += 1;
            let res = session.run_scoped(&profile, keep, true, self.ops, |bus| {
                let (gpu_bdf, detected) = find_gpu_pci_with_bus(bus, reg_bdf).ok_or_else(|| {
                    CmpError::SafetyRejected("CMP GPU not verified on PCI bus".into())
                })?;
                if detected.device_id != profile.device_id
                    || reg_bdf.is_some_and(|bdf| bdf != gpu_bdf)
                {
                    return Err(CmpError::SafetyRejected(
                        "PCI device does not match CMP registry entry".into(),
                    ));
                }
                let root_bdf = find_root_port_with_bus(bus, gpu_bdf);
                let cur_spd = read_link_speed(bus, gpu_bdf);
                let cur_wid = read_link_width(bus, gpu_bdf);
                crate::cmp30hx::link::validate_link(cur_spd, cur_wid)?;
                if cur_spd >= 2 && !opts.force_root_gen2 {
                    return Ok(crate::cmp30hx::NegotiationResult {
                        current_speed: cur_spd,
                        current_width: cur_wid,
                        target_gen: 2,
                        target_tls: cur_spd,
                        success: true,
                        verdict: "already at Gen2+".to_string(),
                        ..Default::default()
                    });
                }
                let neg_opts = NegotiationOptions {
                    target_gen: 2,
                    allow_stage2: false,
                    skip_display_restart: opts.silent || opts.batch,
                    experimental_xp3g: opts.exp_xp3g_30hx,
                };
                LinkNegotiator::new(BorrowedBus(bus))
                    .negotiate(gpu_bdf, &profile, root_bdf, &neg_opts)
            });

            let retryable = match &res {
                Ok(neg) => {
                    !neg.success
                        && !matches!(
                            neg.diagnostic_code.as_str(),
                            "XVE_PLM_LOCKED" | "XVE_CAP_LOCKED_GEN1"
                        )
                }
                Err(CmpError::Driver { code, .. }) => {
                    !matches!(code, 2 | 5 | 183 | 225 | 226 | 577 | 1058 | 1073 | 1275)
                }
                _ => false,
            };
            if !retryable || attempt >= attempts || strategy == DriverStrategy::Transient {
                break res.map_err(report_error)?;
            }
            std::thread::sleep(std::time::Duration::from_secs(
                u64::from(retry.interval_min) * 60,
            ));
        };

        let status_code = if !neg.success {
            StatusCode::Gen1Stuck
        } else if neg.verdict.contains("already") {
            StatusCode::Gen2Skipped
        } else {
            StatusCode::Gen2Success
        };
        let mut details = vec![neg.verdict.clone()];
        if !neg.diagnostic_report.is_empty() {
            details.push(neg.diagnostic_report);
        }
        let error_code = match neg.diagnostic_code.as_str() {
            "MMIO_UNAVAILABLE" if !neg.success && session.last_ts_init_err.is_some() => {
                "THROTTLESTOP_DRIVER_FAILED"
            }
            "" if !neg.success => "GEN1_STUCK",
            "" => "NONE",
            code => code,
        };
        if let Some(reason) = session.last_ts_init_err {
            details.push(format!("ThrottleStop: {reason}"));
        }
        let write_result = write_structured_gen2_status(
            self.paths,
            &StatusContract {
                status_code,
                speed_current: neg.current_speed,
                width_current: neg.current_width,
                tls_target: neg.target_tls,
                error_code: error_code.into(),
                details,
                device_id: profile.device_id,
                ..StatusContract::default()
            },
        );
        let summary = format!(
            "{status_code} (Gen{} x{}): {}",
            neg.current_speed, neg.current_width, neg.verdict
        );
        if let Err(err) = write_result {
            let msg = format!("{summary}; cannot update gen2_status.txt: {err}");
            self.save_startup_session(opts, 1, status_code, "STATUS_WRITE_FAILED", &msg);
            return Err(CmpError::Other(msg));
        }
        if neg.success {
            self.save_startup_session(opts, 0, status_code, error_code, "");
            Ok(summary)
        } else {
            let summary = format!("{summary} [{error_code}]");
            self.save_startup_session(opts, 1, status_code, error_code, &summary);
            Err(CmpError::Pcie(summary))
        }
    }
}

/// Production CLI backend wiring the real Rust modules without external legacy EXEs
/// or HTTP update calls.
pub struct RealCliBackend {
    paths: PathConfig,
}

impl RealCliBackend {
    pub fn new(paths: PathConfig) -> Self {
        Self { paths }
    }

    pub(crate) fn check_leftovers(&self) -> Vec<crate::recovery::leftover::LeftoverItem> {
        self.with_host(|h| crate::recovery::leftover::check_leftovers(h.uninstall_deps()))
    }

    fn with_host<T>(&self, f: impl FnOnce(&mut CliBackendHost<'_>) -> T) -> T {
        let ops = RealSessionDriverOps {
            reg: &WinRegistryStore,
            paths: self.paths.clone(),
        };
        let mut host = CliBackendHost {
            paths: &self.paths,
            reg: &WinRegistryStore,
            cmd: &WinCommandRunner,
            esp: &WinEspMounter,
            svc: &WinServiceControl,
            ops: &ops,
            probes: &RealHostProbes,
        };
        f(&mut host)
    }
}

impl CliBackend for RealCliBackend {
    fn lang_file_path(&self) -> PathBuf {
        self.with_host(|h| h.lang_file_path())
    }

    fn is_admin(&self) -> bool {
        self.with_host(|h| h.is_admin())
    }

    fn detected_profile(&self) -> Option<GpuProfile> {
        self.with_host(|h| h.detected_profile())
    }

    fn status(&self, lang: Lang, offline: bool) -> CmpResult<StatusSnapshot> {
        self.with_host(|h| h.status(lang, offline))
    }

    fn diagnose(
        &self,
        offline: bool,
        out_dir: Option<&Path>,
    ) -> CmpResult<(DiagnosticReport, Option<ExportedReportPaths>)> {
        self.with_host(|h| h.diagnose(offline, out_dir))
    }

    fn benchmark(&mut self, opts: &BenchmarkOpts) -> CmpResult<BenchmarkOutput> {
        self.with_host(|h| h.benchmark(opts))
    }

    fn install(&mut self, autostart: bool, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.install(autostart, confirmed))
    }

    fn install_autostart(&mut self, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.install_autostart(confirmed))
    }

    fn uninstall(&mut self, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.uninstall(confirmed))
    }

    fn restore(&mut self, riot: bool, gen3: bool, all: bool, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.restore(riot, gen3, all, confirmed))
    }

    fn gen3_status(&self) -> CmpResult<Gen3StatusOutput> {
        self.with_host(|h| h.gen3_status())
    }

    fn gen3_enable(&mut self, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.gen3_enable(confirmed))
    }

    fn gen3_apply(&mut self, silent: bool) -> CmpResult<String> {
        self.with_host(|h| h.gen3_apply(silent))
    }

    fn gen3_apply_30hx(&mut self, silent: bool) -> CmpResult<String> {
        self.with_host(|h| h.gen3_apply_30hx(silent))
    }

    fn gen3_disable(&mut self) -> CmpResult<String> {
        self.with_host(|h| h.gen3_disable())
    }

    fn csm_scan(&self) -> CmpResult<SystemDiagnostic> {
        self.with_host(|h| h.csm_scan())
    }

    fn csm_fix(&mut self, confirmed: bool) -> CmpResult<Vec<String>> {
        self.with_host(|h| h.csm_fix(confirmed))
    }

    fn csm_watchdog_install(&mut self) -> CmpResult<Vec<String>> {
        self.with_host(|h| h.csm_watchdog_install())
    }

    fn csm_watchdog_remove(&mut self) -> CmpResult<Vec<String>> {
        self.with_host(|h| h.csm_watchdog_remove())
    }

    fn riot_status(&self, lang: Lang) -> CmpResult<RiotStatus> {
        self.with_host(|h| h.riot_status(lang))
    }

    fn riot_optimize(&mut self, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.riot_optimize(confirmed))
    }

    fn riot_restore(&mut self, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.riot_restore(confirmed))
    }

    fn riot_sign_efi(&mut self, lang: Lang, confirmed: bool) -> CmpResult<String> {
        self.with_host(|h| h.riot_sign_efi(lang, confirmed))
    }

    fn rebar_status(&self) -> CmpResult<RebarStatus> {
        self.with_host(|h| h.rebar_status())
    }

    fn rebar_setup(
        &mut self,
        lang: Lang,
        size_gb: u32,
        confirmed: bool,
    ) -> CmpResult<RebarOpResult> {
        self.with_host(|h| h.rebar_setup(lang, size_gb, confirmed))
    }

    fn rebar_remove(&mut self, lang: Lang, confirmed: bool) -> CmpResult<RebarOpResult> {
        self.with_host(|h| h.rebar_remove(lang, confirmed))
    }

    fn run_startup(&mut self, opts: &RunStartupOpts) -> CmpResult<String> {
        self.with_host(|h| h.run_startup(opts))
    }
}

struct BorrowedBus<'a>(&'a dyn HardwareBus);

impl HardwareBus for BorrowedBus<'_> {
    fn read_pci_config(&self, bdf: u32, reg: u32) -> CmpResult<u32> {
        self.0.read_pci_config(bdf, reg)
    }

    fn write_pci_config(&self, bdf: u32, reg: u32, data: &[u8]) -> CmpResult<()> {
        self.0.write_pci_config(bdf, reg, data)
    }

    fn read_mmio(&self, phys_addr: u64) -> CmpResult<u32> {
        self.0.read_mmio(phys_addr)
    }

    fn write_mmio(&self, phys_addr: u64, val: u32) -> CmpResult<()> {
        self.0.write_mmio(phys_addr, val)
    }

    fn pnp_reset_device(&self, gpu_bdf: u32) -> bool {
        self.0.pnp_reset_device(gpu_bdf)
    }

    fn restart_nv_display(&self) -> CmpResult<()> {
        self.0.restart_nv_display()
    }

    fn link_speed(&self, bdf: u32) -> u32 {
        self.0.link_speed(bdf)
    }

    fn link_width(&self, bdf: u32) -> u32 {
        self.0.link_width(bdf)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;
    use crate::hardware::pcie::bdf_make;
    use crate::hardware::{
        lookup_gpu_profile, MockHardwareBus, GPU_CLASS_GUID, GPU_CLASS_PATH, GPU_ENABLE_FW,
        GPU_ENUM_BASE, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
    };
    use crate::platform::{CommandOutput, MemoryRegistryStore, MockEspMounter};

    struct MockServiceControl {
        states: Mutex<BTreeMap<String, ServiceState>>,
        fail_start: Mutex<Option<CmpError>>,
        fail_stop: Mutex<bool>,
        ops: Mutex<Vec<String>>,
    }

    impl MockServiceControl {
        fn new() -> Self {
            Self {
                states: Mutex::new(BTreeMap::new()),
                fail_start: Mutex::new(None),
                fail_stop: Mutex::new(false),
                ops: Mutex::new(Vec::new()),
            }
        }
    }

    impl ServiceControl for MockServiceControl {
        fn query_state(&self, name: &str) -> CmpResult<Option<ServiceState>> {
            Ok(self.states.lock().unwrap().get(name).copied())
        }

        fn create_or_update(
            &self,
            name: &str,
            _display_name: &str,
            _binary_path: &Path,
        ) -> CmpResult<()> {
            self.ops.lock().unwrap().push(format!("create:{name}"));
            self.states
                .lock()
                .unwrap()
                .insert(name.to_string(), ServiceState::Stopped);
            Ok(())
        }

        fn start(&self, name: &str) -> CmpResult<()> {
            self.ops.lock().unwrap().push(format!("start:{name}"));
            if let Some(err) = self.fail_start.lock().unwrap().take() {
                return Err(err);
            }
            self.states
                .lock()
                .unwrap()
                .insert(name.to_string(), ServiceState::Running);
            Ok(())
        }

        fn stop(&self, name: &str) -> CmpResult<()> {
            if *self.fail_stop.lock().unwrap() {
                return Err(CmpError::Other("stop failed".into()));
            }
            self.ops.lock().unwrap().push(format!("stop:{name}"));
            self.states
                .lock()
                .unwrap()
                .insert(name.to_string(), ServiceState::Stopped);
            Ok(())
        }

        fn delete(&self, name: &str) -> CmpResult<()> {
            self.ops.lock().unwrap().push(format!("delete:{name}"));
            self.states.lock().unwrap().remove(name);
            Ok(())
        }
    }

    struct MockSessionDriverOps {
        fail_load: bool,
        bus_speed: u32,
        bus_width: u32,
        bus_bdf: Option<u32>,
    }

    impl SessionDriverOps for MockSessionDriverOps {
        fn load_driver(
            &self,
            service: &str,
            file: &str,
            _bundled_only: bool,
        ) -> CmpResult<LoadedDriver> {
            if self.fail_load {
                return Err(CmpError::Driver {
                    code: 5,
                    message: "mock load denied".to_string(),
                });
            }
            Ok(LoadedDriver {
                service_name: service.to_string(),
                file_name: file.to_string(),
                owned_service: false,
                owned_file: false,
            })
        }

        fn open_bus(
            &self,
            _wr_loaded: bool,
            _ts_loaded: bool,
            _ts_init_err: Option<String>,
        ) -> CmpResult<Box<dyn HardwareBus>> {
            let bus = MockHardwareBus::new();
            if let Some(bdf) = self.bus_bdf {
                bus.set_pci(bdf, 0x00, 0x2189_10DE);
                bus.set_pci(bdf, 0x34, 0x60);
                bus.set_pci(bdf, 0x60, 0x0000_0010);
                bus.set_pci(bdf, 0x6C, 0x0000_0102);
                bus.set_pci(bdf, 0x72, (self.bus_width << 4) | self.bus_speed);
                bus.set_link_speed(bdf, self.bus_speed);
                bus.set_link_width(bdf, self.bus_width);
            }
            Ok(Box::new(bus))
        }

        fn cleanup_driver(&self, _driver: LoadedDriver, _keep: bool) -> CmpResult<()> {
            Ok(())
        }
    }

    #[derive(Clone)]
    struct MockHostProbes {
        admin: bool,
        win11: bool,
        legacy_fw: bool,
        secure_boot: bool,
        exe_path: PathBuf,
        league_roots: Vec<PathBuf>,
        desktop_dir: PathBuf,
        efi_sign_dir: PathBuf,
        gen3_apply_calls: Cell<usize>,
    }

    impl CliHostProbes for MockHostProbes {
        fn is_admin(&self) -> bool {
            self.admin
        }

        fn is_windows_11(&self) -> bool {
            self.win11
        }

        fn legacy_firmware(&self) -> bool {
            self.legacy_fw
        }

        fn secure_boot_on(&self) -> bool {
            self.secure_boot
        }

        fn current_exe(&self, _paths: &PathConfig) -> PathBuf {
            self.exe_path.clone()
        }

        fn league_roots(&self) -> Vec<PathBuf> {
            self.league_roots.clone()
        }

        fn desktop_dir(&self, _paths: &PathConfig) -> PathBuf {
            self.desktop_dir.clone()
        }

        fn efi_sign_dir(&self) -> PathBuf {
            self.efi_sign_dir.clone()
        }

        fn run_cuda_bench(&self, bdf: &str) -> BenchResult {
            BenchResult {
                status: "ok".to_string(),
                bdf: bdf.to_string(),
                h2d_bandwidth_gbps: 6.2,
                d2h_bandwidth_gbps: 6.1,
                fp32_gflops: 4000.0,
                ..BenchResult::default()
            }
        }

        fn run_opencl_bench(&self, bdf: Option<&str>) -> OpenClBenchResult {
            OpenClBenchResult {
                status: "ok".to_string(),
                device_name: bdf.unwrap_or("mock-ocl").to_string(),
                fp16_supported: true,
                fp16_gflops: 8000.0,
                fp32_gflops: 4000.0,
                ..OpenClBenchResult::default()
            }
        }

        fn run_gen3_apply(
            &self,
            _paths: &PathConfig,
            _silent: bool,
            _target: RmTarget,
        ) -> CmpResult<String> {
            self.gen3_apply_calls.set(self.gen3_apply_calls.get() + 1);
            Ok("found=1 trained=1".to_string())
        }
    }

    struct AutostartCmdRunner {
        dst_exe: PathBuf,
        created: Mutex<bool>,
        desktop_laptop: bool,
        task_present: Mutex<bool>,
        watchdog_boot: Mutex<bool>,
        watchdog_logon: Mutex<bool>,
        fail_delete: bool,
    }

    impl CommandRunner for AutostartCmdRunner {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            let low = program.to_ascii_lowercase();
            if low == "schtasks.exe" && args.first() == Some(&"/query") {
                use crate::cmp30hx::csm::{
                    KEEP_ALIVE_BOOT_ARGS, KEEP_ALIVE_LOGON_ARGS, KEEP_ALIVE_TASK_BOOT,
                    KEEP_ALIVE_TASK_LOGON,
                };
                let entry = if args.contains(&GEN3_TASK_NAME) {
                    Some((*self.task_present.lock().unwrap(), GEN3_ARGS))
                } else if args.contains(&crate::installer::AUTOSTART_TASK_NAME) {
                    Some((
                        *self.created.lock().unwrap(),
                        crate::installer::AUTOSTART_ARGS,
                    ))
                } else if args.contains(&KEEP_ALIVE_TASK_BOOT) {
                    Some((*self.watchdog_boot.lock().unwrap(), KEEP_ALIVE_BOOT_ARGS))
                } else if args.contains(&KEEP_ALIVE_TASK_LOGON) {
                    Some((*self.watchdog_logon.lock().unwrap(), KEEP_ALIVE_LOGON_ARGS))
                } else {
                    None
                };
                if let Some((present, arguments)) = entry {
                    if present {
                        let xml = format!(
                            "<Task><Actions><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions></Task>",
                            self.dst_exe.display(),
                            arguments
                        );
                        return Ok(CommandOutput {
                            status_code: 0,
                            stdout: xml,
                            stderr: String::new(),
                        });
                    }
                }
                return Ok(CommandOutput {
                    status_code: 1,
                    stdout: String::new(),
                    stderr: "ERROR: The system cannot find the file specified.".to_string(),
                });
            }
            if low == "schtasks.exe" && args.first() == Some(&"/create") {
                use crate::cmp30hx::csm::{KEEP_ALIVE_TASK_BOOT, KEEP_ALIVE_TASK_LOGON};
                if args.contains(&GEN3_TASK_NAME) {
                    *self.task_present.lock().unwrap() = true;
                } else if args.contains(&KEEP_ALIVE_TASK_BOOT) {
                    *self.watchdog_boot.lock().unwrap() = true;
                } else if args.contains(&KEEP_ALIVE_TASK_LOGON) {
                    *self.watchdog_logon.lock().unwrap() = true;
                } else {
                    *self.created.lock().unwrap() = true;
                }
                return Ok(CommandOutput {
                    status_code: 0,
                    stdout: "SUCCESS".to_string(),
                    stderr: String::new(),
                });
            }
            if low == "schtasks.exe" && args.first() == Some(&"/delete") {
                use crate::cmp30hx::csm::{KEEP_ALIVE_TASK_BOOT, KEEP_ALIVE_TASK_LOGON};
                if !self.fail_delete {
                    if args.contains(&GEN3_TASK_NAME) {
                        *self.task_present.lock().unwrap() = false;
                    } else if args.contains(&KEEP_ALIVE_TASK_BOOT) {
                        *self.watchdog_boot.lock().unwrap() = false;
                    } else if args.contains(&KEEP_ALIVE_TASK_LOGON) {
                        *self.watchdog_logon.lock().unwrap() = false;
                    } else if args.contains(&crate::installer::AUTOSTART_TASK_NAME) {
                        *self.created.lock().unwrap() = false;
                    }
                }
                return Ok(CommandOutput {
                    status_code: if self.fail_delete { 5 } else { 0 },
                    stdout: String::new(),
                    stderr: if self.fail_delete {
                        "Access is denied".to_string()
                    } else {
                        String::new()
                    },
                });
            }
            if low == "bcdedit.exe" {
                if args.first() == Some(&"/create") {
                    return Ok(CommandOutput {
                        status_code: 0,
                        stdout: "The entry {11111111-2222-3333-4444-555555555555} was successfully created.\n".to_string(),
                        stderr: String::new(),
                    });
                }
                if args.first() == Some(&"/enum") {
                    return Ok(CommandOutput {
                        status_code: 0,
                        stdout: "displayorder {11111111-2222-3333-4444-555555555555}\nidentifier {11111111-2222-3333-4444-555555555555}\ndescription 40HX Unlock\n".to_string(),
                        stderr: String::new(),
                    });
                }
                if args.first() == Some(&"/delete") {
                    return Ok(CommandOutput {
                        status_code: if self.fail_delete { 5 } else { 0 },
                        stdout: String::new(),
                        stderr: if self.fail_delete {
                            "Access is denied".to_string()
                        } else {
                            String::new()
                        },
                    });
                }
            }
            if low == "nvidia-smi" {
                assert!(args.contains(&"0000:01:00.0"));
                return Ok(CommandOutput {
                    status_code: 0,
                    stdout: "FB Memory Usage\n  Total : 8192 MiB\nBAR1 Memory Usage\n  Total : 4096 MiB\n".into(),
                    stderr: String::new(),
                });
            }
            if low == "powershell.exe" {
                let joined = args.join(" ");
                if joined.contains("Win32_Battery") {
                    let stdout = if self.desktop_laptop {
                        "True|ThinkPad X1".to_string()
                    } else {
                        "False|ASUS PRIME Z390".to_string()
                    };
                    return Ok(CommandOutput {
                        status_code: 0,
                        stdout,
                        stderr: String::new(),
                    });
                }
            }
            Ok(CommandOutput {
                status_code: 0,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    fn temp_paths(root: &Path) -> PathConfig {
        PathConfig {
            program_data: root.join("ProgramData"),
            program_files: root.join("ProgramFiles"),
            system_root: root.join("Windows"),
            local_app_data: root.join("LocalAppData"),
        }
    }

    fn seed_gpu(reg: &MemoryRegistryStore, dev_key: &str, inst: &str, loc: &str, idx: &str) {
        let inst_path = format!(r"{GPU_ENUM_BASE}\{dev_key}\{inst}");
        reg.set_string(
            RegHive::LocalMachine,
            &inst_path,
            "LocationInformation",
            loc,
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &inst_path,
            "Driver",
            &format!(r"{GPU_CLASS_GUID}\{idx}"),
        )
        .unwrap();
        let cls_path = format!(r"{GPU_CLASS_PATH}\{idx}");
        reg.set_string(
            RegHive::LocalMachine,
            &cls_path,
            "MatchingDeviceId",
            dev_key,
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &cls_path, "ProviderName", "NVIDIA")
            .unwrap();
    }

    #[test]
    fn format_status_action_and_error_cover_all_variants() {
        let base = StatusSnapshot {
            version: APP_VERSION_TAG.to_string(),
            lang: "vi".to_string(),
            is_admin: true,
            is_windows_11: true,
            legacy_firmware: true,
            secure_boot_on: true,
            offline: false,
            detected_profile: None,
            device_id: None,
            firmware_allowed: false,
            gpus: Vec::new(),
            gen2_status: StatusContract {
                status_code: StatusCode::Gen2Success,
                speed_current: 2,
                width_current: 16,
                ..StatusContract::default()
            },
            gen3_status: String::new(),
            gsp_enabled: Some(true),
            rebar: RebarStatus {
                rebar_enabled: true,
                ..RebarStatus::default()
            },
            autostart_enabled: false,
        };
        let vi = format_status_text(Lang::Vi, &base);
        assert!(vi.contains("Legacy/CSM") && vi.contains(": -") && vi.contains("on"));
        assert!(vi.contains("enabled") && vi.contains("disabled"));

        let mut st2 = base;
        st2.legacy_firmware = false;
        st2.detected_profile = Some("CMP 40HX".to_string());
        st2.gsp_enabled = Some(false);
        st2.gen3_status = "  trained=1\n".to_string();
        st2.rebar.rebar_enabled = false;
        let en = format_status_text(Lang::En, &st2);
        assert!(en.contains("UEFI") && en.contains("CMP 40HX") && en.contains("off"));
        assert!(en.contains("trained=1") && en.contains("disabled"));

        st2.gsp_enabled = None;
        let zh = format_status_text(Lang::Zh, &st2);
        assert!(zh.contains("CMP Unlock 状态") && zh.contains("n/a"));

        let cli_text = Cli {
            lang: None,
            json: false,
            silent: false,
            offline: false,
            yes: false,
            elevated: false,
            command: None,
        };
        assert_eq!(
            format_action(&cli_text, Lang::Vi, "test", "ok".to_string())
                .unwrap()
                .stdout,
            "ok\n"
        );
        assert_eq!(
            format_action(&cli_text, Lang::Vi, "test", "ok\n".to_string())
                .unwrap()
                .stdout,
            "ok\n"
        );
        assert_eq!(
            format_action(&cli_text, Lang::Vi, "test", String::new())
                .unwrap()
                .stdout,
            ""
        );
        let cli_silent = Cli {
            silent: true,
            ..cli_text.clone()
        };
        assert_eq!(
            format_action(&cli_silent, Lang::En, "test", "hidden".to_string())
                .unwrap()
                .stdout,
            ""
        );
        let cli_json = Cli {
            json: true,
            ..cli_text
        };
        let j = format_action(&cli_json, Lang::Zh, "test", "msg".to_string())
            .unwrap()
            .stdout;
        assert!(j.contains("\"ok\": true") && j.contains("\"lang\": \"zh\""));

        let err = CmpError::Other("boom".to_string());
        assert_eq!(format_cli_error(false, &err).stderr, "boom\n");
        let err_json = format_cli_error(true, &err);
        assert_eq!(err_json.exit_code, 1);
        assert!(err_json.stderr.contains("\"ok\":false"));
    }

    #[test]
    fn real_session_driver_ops_mocked_scm_covers_load_rollback_and_cleanup() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = temp_paths(tmp.path());
        let drv_dir = paths.drivers_dir();
        std::fs::create_dir_all(&drv_dir).unwrap();
        let wr_file = drv_dir.join(FILE_WINRING0);
        let mut tampered = EmbeddedAsset::WinRing0.bytes().to_vec();
        tampered[0x100] ^= 0xff;
        std::fs::write(&wr_file, &tampered).unwrap();

        let reg = MemoryRegistryStore::new();
        let ops = RealSessionDriverOps {
            reg: &reg,
            paths: paths.clone(),
        };
        let scm = MockServiceControl::new();

        let foreign = MockServiceControl::new();
        for state in [ServiceState::Stopped, ServiceState::Running] {
            foreign
                .states
                .lock()
                .unwrap()
                .insert("ThrottleStop".into(), state);
            let result = ops.load_driver_with("ThrottleStop", FILE_THROTTLESTOP, &foreign);
            assert!(
                matches!(result, Err(CmpError::SafetyRejected(_))),
                "{result:?}"
            );
            assert!(foreign.ops.lock().unwrap().is_empty());
            assert!(!drv_dir.join(FILE_THROTTLESTOP).exists());
        }

        // Unknown asset error
        assert!(ops.load_driver_with("svc", "nope.sys", &scm).is_err());

        assert!(matches!(
            ops.load_driver_with("WinRing0_1_2_0", FILE_WINRING0, &scm),
            Err(CmpError::AssetInvalid { .. })
        ));
        assert!(scm.ops.lock().unwrap().is_empty());
        assert_eq!(std::fs::read(&wr_file).unwrap(), tampered);

        std::fs::write(&wr_file, EmbeddedAsset::WinRing0.bytes()).unwrap();
        let loaded = ops
            .load_driver_with("WinRing0_1_2_0", FILE_WINRING0, &scm)
            .unwrap();
        assert!(loaded.owned_service && !loaded.owned_file);

        let key = r"SYSTEM\CurrentControlSet\Services\WinRing0_1_2_0";
        reg.set_dword(RegHive::LocalMachine, key, "Type", 1)
            .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            key,
            "ImagePath",
            r"C:\Other\WinRing0x64.sys",
        )
        .unwrap();
        assert!(matches!(
            ops.load_driver_with("WinRing0_1_2_0", FILE_WINRING0, &scm),
            Err(CmpError::SafetyRejected(_))
        ));
        reg.set_string(
            RegHive::LocalMachine,
            key,
            "ImagePath",
            &format!(r"\??\{}", wr_file.display()),
        )
        .unwrap();
        let reused = ops
            .load_driver_with("WinRing0_1_2_0", FILE_WINRING0, &scm)
            .unwrap();
        assert!(!reused.owned_service && !reused.owned_file);
        scm.stop("WinRing0_1_2_0").unwrap();
        assert!(matches!(
            ops.load_driver_with("WinRing0_1_2_0", FILE_WINRING0, &scm),
            Err(CmpError::SafetyRejected(_))
        ));
        assert_eq!(
            scm.query_state("WinRing0_1_2_0").unwrap(),
            Some(ServiceState::Stopped)
        );
        scm.start("WinRing0_1_2_0").unwrap();

        // Cleanup keep=true is a no-op
        ops.cleanup_driver_with(loaded.clone(), true, &scm).unwrap();
        assert!(scm.query_state("WinRing0_1_2_0").unwrap().is_some());

        // Start failure with Driver error cleans up owned service
        let scm_fail = MockServiceControl::new();
        *scm_fail.fail_start.lock().unwrap() = Some(CmpError::Driver {
            code: 5,
            message: "access denied".to_string(),
        });
        assert!(ops
            .load_driver_with("TempSvc", FILE_WINRING0, &scm_fail)
            .is_err());
        assert!(scm_fail.query_state("TempSvc").unwrap().is_none());

        // Start failure with non-Driver error maps code to 0
        *scm_fail.fail_start.lock().unwrap() = Some(CmpError::Other("other fail".to_string()));
        let err = ops
            .load_driver_with("TempSvc2", FILE_WINRING0, &scm_fail)
            .unwrap_err();
        assert!(matches!(err, CmpError::Driver { code: 0, .. }));

        // Cleanup keep=false stops/deletes owned service and removes owned file
        let owned = LoadedDriver {
            service_name: "WinRing0_1_2_0".to_string(),
            file_name: FILE_WINRING0.to_string(),
            owned_service: true,
            owned_file: true,
        };
        *scm.fail_stop.lock().unwrap() = true;
        assert!(ops.cleanup_driver_with(owned.clone(), false, &scm).is_err());
        assert!(wr_file.exists());
        assert_eq!(
            scm.query_state("WinRing0_1_2_0").unwrap(),
            Some(ServiceState::Running)
        );
        *scm.fail_stop.lock().unwrap() = false;
        ops.cleanup_driver_with(owned, false, &scm).unwrap();
        assert!(scm.query_state("WinRing0_1_2_0").unwrap().is_none());
        assert!(!wr_file.exists());
    }

    #[test]
    fn cli_backend_host_covers_all_safe_mocked_methods() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = temp_paths(tmp.path());
        std::fs::create_dir_all(paths.cmp_data_dir()).unwrap();
        let src_exe = tmp.path().join("src_cmp.exe");
        std::fs::write(&src_exe, b"fake-exe-bytes").unwrap();

        let league_root = tmp.path().join("games");
        let cfg_path = league_root.join(r"Riot Games\League of Legends\Config\game.cfg");
        std::fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
        std::fs::write(&cfg_path, "[General]\r\nWindowMode=0\r\n").unwrap();

        let esp_root = tmp.path().join("esp");
        std::fs::create_dir_all(&esp_root).unwrap();
        let efi_sign_dir = tmp.path().join("efi_sign");
        let desktop_dir = tmp.path().join("desktop");
        std::fs::create_dir_all(&efi_sign_dir).unwrap();
        std::fs::create_dir_all(&desktop_dir).unwrap();

        let reg = MemoryRegistryStore::new();
        seed_gpu(
            &reg,
            "PCI#VEN_10DE&DEV_1F0B&SUBSYS_000010DE",
            "4&1234",
            "PCI bus 1, device 0, function 0",
            "0000",
        );
        reg.set_dword(
            RegHive::LocalMachine,
            &format!(r"{GPU_CLASS_PATH}\0000"),
            GPU_ENABLE_FW,
            1,
        )
        .unwrap();

        let esp = MockEspMounter::new(Some(esp_root.clone()));
        let svc = MockServiceControl::new();
        let cmd = AutostartCmdRunner {
            dst_exe: paths.cmp_installed_exe(),
            created: Mutex::new(false),
            desktop_laptop: false,
            task_present: Mutex::new(false),
            watchdog_boot: Mutex::new(false),
            watchdog_logon: Mutex::new(false),
            fail_delete: false,
        };
        let ops = MockSessionDriverOps {
            fail_load: false,
            bus_speed: 2,
            bus_width: 16,
            bus_bdf: Some(bdf_make(1, 0, 0)),
        };
        let probes = MockHostProbes {
            admin: true,
            win11: true,
            legacy_fw: false,
            secure_boot: false,
            exe_path: src_exe,
            league_roots: vec![league_root],
            desktop_dir,
            efi_sign_dir,
            gen3_apply_calls: Cell::new(0),
        };
        let mut host = CliBackendHost {
            paths: &paths,
            reg: &reg,
            cmd: &cmd,
            esp: &esp,
            svc: &svc,
            ops: &ops,
            probes: &probes,
        };

        assert_eq!(host.lang_file_path(), paths.cmp_data_dir().join("lang.txt"));
        assert!(host.is_admin());
        assert_eq!(host.detected_profile().unwrap().device_id, PCI_DEV_CMP_40HX);

        let st = host.status(Lang::Vi, true).unwrap();
        assert!(st.firmware_allowed && st.offline && st.gsp_enabled == Some(true));
        assert_eq!(st.gpus.len(), 1);
        assert_eq!(st.rebar.bar1_mib, None);
        assert_eq!(
            host.status(Lang::Vi, false).unwrap().rebar.bar1_mib,
            Some(4096)
        );
        assert!(host.install_autostart(false).is_err());
        assert!(!paths.cmp_installed_exe().exists());
        assert!(host.install_autostart(true).is_ok());
        assert!(paths.cmp_installed_exe().exists());
        assert_eq!(std::fs::read_dir(&esp_root).unwrap().count(), 0);
        assert!(host
            .benchmark(&BenchmarkOpts {
                bdf: Some("0000:05:00.0".into()),
                cuda: true,
                opencl: false,
                save_baseline: false,
                compare: None,
            })
            .is_err());

        // Diagnose with & without export dir + offline note + latest session note
        let diag_dir = tmp.path().join("diag_out");
        let (rep, exp) = host.diagnose(true, Some(&diag_dir)).unwrap();
        assert_eq!(rep.os_version, "Windows 11");
        assert_eq!(rep.firmware_mode, "UEFI");
        assert!(rep.notes.iter().any(|n| n.contains("offline_mode=true")));
        assert!(exp.unwrap().json_path.is_file());
        let (_, no_exp) = host.diagnose(false, None).unwrap();
        assert!(no_exp.is_none());

        // Benchmark save baseline + compare + neither
        let b1 = host
            .benchmark(&BenchmarkOpts {
                cuda: true,
                opencl: true,
                bdf: Some("0000:01:00.0".to_string()),
                save_baseline: true,
                compare: None,
            })
            .unwrap();
        let baseline = PathBuf::from(b1.baseline_path.unwrap());
        let b2 = host
            .benchmark(&BenchmarkOpts {
                cuda: false,
                opencl: false,
                bdf: None,
                save_baseline: false,
                compare: Some(baseline),
            })
            .unwrap();
        assert!(b2.diff.is_some() && b2.snapshot.cuda.is_none() && b2.snapshot.opencl.is_none());

        // Install 40HX with EFI + autostart
        let inst = host.install(true, true).unwrap();
        assert!(inst.contains("EFI installed") && inst.contains("autostart installed"));

        // Gen3 status / enable / apply / disable
        let g3s = host.gen3_status().unwrap();
        assert!(g3s.supported && !g3s.task_installed);
        assert!(host.gen3_enable(true).unwrap().contains("Gen3 enabled"));
        assert_eq!(host.gen3_apply(true).unwrap(), "found=1 trained=1");
        assert_eq!(probes.gen3_apply_calls.get(), 1);
        assert!(host.gen3_disable().unwrap().contains("Gen3 disabled"));

        // CSM scan / fix / watchdog
        let _ = host.csm_scan().unwrap();
        let _ = host.csm_fix(true);
        assert!(host.csm_watchdog_install().is_ok());
        assert!(host.csm_watchdog_remove().is_ok());

        // Riot status / optimize / restore / sign-efi
        let _ = host.riot_status(Lang::Vi).unwrap();
        assert!(host.riot_optimize(true).unwrap().contains("Riot optimized"));
        assert!(host
            .restore(true, true, true, true)
            .unwrap()
            .contains("Riot restored"));
        let _ = host.riot_sign_efi(Lang::Vi, true);

        // ReBAR status / setup / remove
        assert!(host.rebar_status().unwrap().rebar_enabled);
        let _ = host.rebar_setup(Lang::En, 8, true).unwrap();
        let _ = host.rebar_remove(Lang::En, true).unwrap();

        // Uninstall success
        assert!(host.uninstall(true).unwrap().contains("removed tasks="));

        // Direct pure RealCliBackend accessors (side-effect-free)
        let real = RealCliBackend::new(paths.clone());
        assert_eq!(real.lang_file_path(), paths.cmp_data_dir().join("lang.txt"));
        assert_eq!(real.lang_file_path(), paths.cmp_data_dir().join("lang.txt"));
    }

    #[test]
    fn cli_backend_host_covers_30hx_startup_no_gpu_win10_legacy_and_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = temp_paths(tmp.path());
        std::fs::create_dir_all(paths.cmp_data_dir()).unwrap();
        let reg = MemoryRegistryStore::new();
        let esp = MockEspMounter::new(None);
        let svc = MockServiceControl::new();
        let cmd = AutostartCmdRunner {
            dst_exe: paths.cmp_installed_exe(),
            created: Mutex::new(false),
            desktop_laptop: true,
            task_present: Mutex::new(false),
            watchdog_boot: Mutex::new(false),
            watchdog_logon: Mutex::new(false),
            fail_delete: true,
        };
        let probes = MockHostProbes {
            admin: false,
            win11: false,
            legacy_fw: true,
            secure_boot: true,
            exe_path: tmp.path().join("missing.exe"),
            league_roots: Vec::new(),
            desktop_dir: tmp.path().join("desktop"),
            efi_sign_dir: tmp.path().join("efi"),
            gen3_apply_calls: Cell::new(0),
        };
        let ops_fail = MockSessionDriverOps {
            fail_load: true,
            bus_speed: 1,
            bus_width: 16,
            bus_bdf: None,
        };
        let mut host = CliBackendHost {
            paths: &paths,
            reg: &reg,
            cmd: &cmd,
            esp: &esp,
            svc: &svc,
            ops: &ops_fail,
            probes: &probes,
        };

        // No GPU paths
        assert!(host.detected_profile().is_none());
        let st = host.status(Lang::En, false).unwrap();
        assert!(st.gsp_enabled.is_none() && st.legacy_firmware && !st.is_windows_11);
        let (rep, _) = host.diagnose(false, None).unwrap();
        assert_eq!(rep.os_version, "Windows 10 / Other");
        assert_eq!(rep.firmware_mode, "Legacy/CSM");
        assert!(host.riot_status(Lang::En).is_ok());
        assert!(matches!(
            host.run_startup(&RunStartupOpts {
                silent: true,
                gen2_30hx: true,
                batch: true,
                force_root_gen2: false,
                exp_xp3g_30hx: false,
            }),
            Err(CmpError::UnsupportedGpu(_))
        ));
        assert_eq!(
            read_structured_gen2_status(&paths).error_code,
            "GPU_NOT_FOUND"
        );
        assert!(host.uninstall(true).is_err());

        // Laptop ReBAR refusal
        let rebar_res = host.rebar_setup(Lang::Vi, 8, true).unwrap();
        assert!(!rebar_res.success);

        // Seed 30HX and cover Gen2 skipped, driver failure, and Gen1 -> BorrowedBus path
        seed_gpu(
            &reg,
            "PCI#VEN_10DE&DEV_2189&SUBSYS_000010DE",
            "4&5678",
            "PCI bus 1, device 0, function 0",
            "0001",
        );
        assert!(matches!(
            host.gen3_apply_30hx(true),
            Err(CmpError::AccessDenied(_))
        ));
        assert_eq!(probes.gen3_apply_calls.get(), 0);
        let drv_err = host
            .run_startup(&RunStartupOpts {
                silent: true,
                gen2_30hx: true,
                batch: false,
                force_root_gen2: false,
                exp_xp3g_30hx: false,
            })
            .unwrap_err()
            .to_string();
        assert!(drv_err.contains("DRV_FAIL"));
        assert!(drv_err.contains("WINRING0_DRIVER_FAILED"), "{drv_err}");
        assert!(drv_err.contains("Driver error (5)"), "{drv_err}");
        assert!(!drv_err.contains("Gen0 x0"));
        assert_eq!(
            read_structured_gen2_status(&paths).error_code,
            "WINRING0_DRIVER_FAILED"
        );
        let admin = MockHostProbes {
            admin: true,
            ..probes.clone()
        };
        let mut host = CliBackendHost {
            probes: &admin,
            ..host
        };
        host.gen3_apply_30hx(true).unwrap();
        assert_eq!(admin.gen3_apply_calls.get(), 1);
        assert!(host.gen3_status().unwrap().supported);
        let err = host.install(false, true).unwrap_err();
        let out = format_cli_error(true, &err);
        assert_ne!(out.exit_code, 0);
        assert!(out.stderr.contains("DRV_FAIL") && out.stderr.contains("\"ok\":false"));

        let ops_gen2 = MockSessionDriverOps {
            fail_load: false,
            bus_speed: 2,
            bus_width: 16,
            bus_bdf: Some(bdf_make(1, 0, 0)),
        };
        let mut host2 = CliBackendHost {
            ops: &ops_gen2,
            ..host
        };
        let skipped = host2
            .run_startup(&RunStartupOpts {
                silent: true,
                gen2_30hx: true,
                batch: true,
                force_root_gen2: false,
                exp_xp3g_30hx: false,
            })
            .unwrap();
        assert!(skipped.contains("Gen2 x16") && skipped.contains("already at Gen2+"));
        assert!(host2
            .install(false, true)
            .unwrap()
            .contains("already at Gen2+"));

        let status_path = paths.cmp_data_dir().join("gen2_status.txt");
        std::fs::remove_file(&status_path).unwrap();
        std::fs::create_dir(&status_path).unwrap();
        let persistence = host2
            .run_startup(&RunStartupOpts {
                silent: true,
                gen2_30hx: true,
                batch: true,
                force_root_gen2: false,
                exp_xp3g_30hx: false,
            })
            .unwrap_err();
        assert!(persistence.to_string().contains("gen2_status.txt"));
        std::fs::remove_dir(&status_path).unwrap();

        let ops_gen1 = MockSessionDriverOps {
            fail_load: false,
            bus_speed: 1,
            bus_width: 16,
            bus_bdf: Some(bdf_make(1, 0, 0)),
        };
        let mut host3 = CliBackendHost {
            ops: &ops_gen1,
            ..host2
        };
        let gen1 = host3
            .run_startup(&RunStartupOpts {
                silent: true,
                gen2_30hx: true,
                batch: true,
                force_root_gen2: false,
                exp_xp3g_30hx: false,
            })
            .unwrap_err()
            .to_string();
        assert!(gen1.contains("GEN1_STUCK"));
        let status = read_structured_gen2_status(&paths);
        assert_ne!(status.error_code, "NONE");
        assert!(gen1.contains(&status.error_code), "{gen1}");

        let opts = RunStartupOpts {
            silent: true,
            gen2_30hx: true,
            batch: true,
            force_root_gen2: false,
            exp_xp3g_30hx: false,
        };
        for (bdf, speed, width) in [
            (None, 2, 16),
            (Some(bdf_make(2, 0, 0)), 2, 16),
            (Some(bdf_make(1, 0, 0)), 15, 63),
        ] {
            let invalid = MockSessionDriverOps {
                fail_load: false,
                bus_bdf: bdf,
                bus_speed: speed,
                bus_width: width,
            };
            let mut invalid_host = CliBackendHost {
                ops: &invalid,
                ..host3
            };
            assert!(
                matches!(
                    invalid_host.run_startup(&opts),
                    Err(CmpError::SafetyRejected(_))
                ),
                "{bdf:?} Gen{speed} x{width}"
            );
            let status = read_structured_gen2_status(&paths);
            assert_eq!(status.error_code, "SAFETY_REJECTED");
            assert_eq!((status.speed_current, status.width_current), (0, 0));
        }
        seed_gpu(
            &reg,
            "PCI#VEN_10DE&DEV_1F0B&SUBSYS_000010DE",
            "4&2222",
            "PCI bus 2, device 0, function 0",
            "0002",
        );
        assert!(!host3.gen3_status().unwrap().supported);
        assert!(matches!(
            host3.gen3_apply_30hx(true),
            Err(CmpError::SafetyRejected(_))
        ));
        assert_eq!(admin.gen3_apply_calls.get(), 1);
        assert!(matches!(
            host3.run_startup(&opts),
            Err(CmpError::SafetyRejected(_))
        ));
        // Direct 30HX / unknown-profile safety checks
        let p30 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX);
        assert!(require_40hx_firmware(&MockSingleProfile(&p30), "gen3 enable", Lang::Zh).is_err());
        assert!(require_admin(&MockSingleProfile(&None), "install", Lang::En).is_err());
        assert!(require_admin(&MockSingleProfile(&None), "install", Lang::Zh).is_err());
        assert!(confirm_msg(Lang::En, "--yes", "x").contains("--yes"));
        assert!(confirm_msg(Lang::Zh, "--yes", "x").contains("--yes"));
    }

    struct MockSingleProfile<'a>(&'a Option<GpuProfile>);

    impl CliBackend for MockSingleProfile<'_> {
        fn lang_file_path(&self) -> PathBuf {
            PathBuf::from("lang.txt")
        }
        fn is_admin(&self) -> bool {
            false
        }
        fn detected_profile(&self) -> Option<GpuProfile> {
            self.0.clone()
        }
        fn status(&self, _lang: Lang, _offline: bool) -> CmpResult<StatusSnapshot> {
            unimplemented!()
        }
        fn diagnose(
            &self,
            _offline: bool,
            _out_dir: Option<&Path>,
        ) -> CmpResult<(DiagnosticReport, Option<ExportedReportPaths>)> {
            unimplemented!()
        }
        fn benchmark(&mut self, _opts: &BenchmarkOpts) -> CmpResult<BenchmarkOutput> {
            unimplemented!()
        }
        fn install(&mut self, _autostart: bool, _confirmed: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn install_autostart(&mut self, _confirmed: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn uninstall(&mut self, _confirmed: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn restore(&mut self, _r: bool, _g: bool, _a: bool, _c: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn gen3_status(&self) -> CmpResult<Gen3StatusOutput> {
            unimplemented!()
        }
        fn gen3_enable(&mut self, _confirmed: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn gen3_apply(&mut self, _silent: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn gen3_apply_30hx(&mut self, _silent: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn gen3_disable(&mut self) -> CmpResult<String> {
            unimplemented!()
        }
        fn csm_scan(&self) -> CmpResult<SystemDiagnostic> {
            unimplemented!()
        }
        fn csm_fix(&mut self, _confirmed: bool) -> CmpResult<Vec<String>> {
            unimplemented!()
        }
        fn csm_watchdog_install(&mut self) -> CmpResult<Vec<String>> {
            unimplemented!()
        }
        fn csm_watchdog_remove(&mut self) -> CmpResult<Vec<String>> {
            unimplemented!()
        }
        fn riot_status(&self, _lang: Lang) -> CmpResult<RiotStatus> {
            unimplemented!()
        }
        fn riot_optimize(&mut self, _confirmed: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn riot_restore(&mut self, _confirmed: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn riot_sign_efi(&mut self, _lang: Lang, _confirmed: bool) -> CmpResult<String> {
            unimplemented!()
        }
        fn rebar_status(&self) -> CmpResult<RebarStatus> {
            unimplemented!()
        }
        fn rebar_setup(
            &mut self,
            _lang: Lang,
            _size_gb: u32,
            _confirmed: bool,
        ) -> CmpResult<RebarOpResult> {
            unimplemented!()
        }
        fn rebar_remove(&mut self, _lang: Lang, _confirmed: bool) -> CmpResult<RebarOpResult> {
            unimplemented!()
        }
        fn run_startup(&mut self, _opts: &RunStartupOpts) -> CmpResult<String> {
            unimplemented!()
        }
    }

    #[test]
    fn borrowed_bus_delegates_all_methods() {
        let inner = MockHardwareBus::new();
        let bdf = bdf_make(1, 0, 0);
        inner.set_pci(bdf, 0x00, 0x2189_10DE);
        inner.set_mmio(0x1000, 0xDEAD_BEEF);
        inner.set_link_speed(bdf, 2);
        inner.set_link_width(bdf, 16);
        inner.set_pnp_reset_result(true);

        let wrapped = BorrowedBus(&inner);
        assert_eq!(wrapped.read_pci_config(bdf, 0x00).unwrap(), 0x2189_10DE);
        wrapped.write_pci_config(bdf, 0x04, &[0x07, 0x00]).unwrap();
        assert_eq!(wrapped.read_mmio(0x1000).unwrap(), 0xDEAD_BEEF);
        wrapped.write_mmio(0x1000, 0x1234).unwrap();
        assert!(wrapped.pnp_reset_device(bdf));
        wrapped.restart_nv_display().unwrap();
        assert_eq!(wrapped.link_speed(bdf), 2);
        assert_eq!(wrapped.link_width(bdf), 16);
    }
}
