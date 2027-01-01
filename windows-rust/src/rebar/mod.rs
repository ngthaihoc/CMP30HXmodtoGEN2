use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::hardware::HardwareBus;
use crate::i18n::{tr, tr_args, Lang};
use crate::platform::CommandRunner;

pub const PCIE_EXT_CAP_START: u32 = 0x100;
pub const PCIE_EXT_CAP_ID_REBAR: u16 = 0x0015;
pub const REBAR_MIN_ENABLED_MIB: u64 = 257;

const MAX_EXT_CAP_HOPS: usize = 64;
const PROFILE_INSPECTOR_EXE: &str = "nvidiaProfileInspector.exe";
const REBAR_NIP_FILE: &str = "Enable_ReBAR_Turing.nip";
const NVSTRAPS_EXE: &str = "NvStrapsReBar.exe";

const LAPTOP_KEYWORDS: [&str; 20] = [
    "laptop",
    "notebook",
    "book",
    "portable",
    "nitro",
    "legion",
    "victus",
    "tuf",
    "rog",
    "zephyrus",
    "blade",
    "omen",
    "pavilion",
    "inspiron",
    "latitude",
    "precision",
    "xps",
    "yoga",
    "thinkpad",
    "ideapad",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaptopCheck {
    pub is_laptop: bool,
    pub details: String,
}

impl LaptopCheck {
    /// Hard safety gate: blocks unless explicitly verified as non-laptop with non-empty chassis info.
    pub fn is_safe_desktop(&self) -> bool {
        !self.is_laptop && !self.details.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebarBarEntry {
    pub bar_index: u8,
    pub size_mib: u64,
    pub supported_max_mib: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebarStatus {
    pub cap_found: bool,
    pub bar1_mib: Option<u64>,
    pub rebar_enabled: bool,
    pub supported_max_mib: Option<u64>,
    pub entries: Vec<RebarBarEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebarOpResult {
    pub success: bool,
    pub attempted: bool,
    pub pending_reboot: bool,
    pub verified: bool,
    pub message: String,
    pub error: Option<String>,
    pub bar1_mib: Option<u64>,
    pub rebar_enabled: bool,
    pub rollback_attempted: bool,
    pub rollback_succeeded: bool,
    pub rollback_error: Option<String>,
}

/// Evaluates whether a reported BAR1 aperture size indicates Resizable BAR is active
/// (non-ReBAR Turing CMP cards expose `<= 256 MiB`).
pub fn evaluate_rebar_status(bar1_mib: u64) -> RebarStatus {
    RebarStatus {
        cap_found: false,
        bar1_mib: Some(bar1_mib),
        rebar_enabled: bar1_mib >= REBAR_MIN_ENABLED_MIB,
        supported_max_mib: None,
        entries: Vec::new(),
    }
}

fn parse_nvidia_smi_section_total_mib(output: &str, section: &str) -> Option<u64> {
    let mut in_section = false;
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case(section) {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if trimmed.is_empty() {
            break;
        }
        if let Some((key, val)) = trimmed.split_once(':') {
            if key.trim().eq_ignore_ascii_case("Total") {
                let mut tokens = val.split_whitespace();
                let num = tokens.next()?.parse::<u64>().ok()?;
                let unit = tokens.next()?;
                if tokens.next().is_some() {
                    return None;
                }
                if unit.eq_ignore_ascii_case("MiB") {
                    return Some(num);
                }
                if unit.eq_ignore_ascii_case("GiB") {
                    return num.checked_mul(1024);
                }
                return None;
            }
        } else {
            break;
        }
    }
    None
}

/// Parses `BAR1 Memory Usage -> Total : <N> MiB` from `nvidia-smi -q -d MEMORY`.
pub fn parse_nvidia_smi_bar1_mib(output: &str) -> Option<u64> {
    parse_nvidia_smi_section_total_mib(output, "BAR1 Memory Usage")
}

/// Queries ReBAR status for a validated PCI BDF via `nvidia-smi -i <bdf> -q -d MEMORY`.
pub fn query_rebar_via_nvidia_smi(cmd: &dyn CommandRunner, bdf: &str) -> Option<RebarStatus> {
    let norm = crate::benchmark::cuda::normalize_and_validate_bdf(bdf).ok()?;
    let out = cmd
        .run("nvidia-smi", &["-i", &norm, "-q", "-d", "MEMORY"])
        .ok()?;
    if !out.success() {
        return None;
    }
    let bar1_mib = parse_nvidia_smi_bar1_mib(&out.stdout)?;
    let mut status = evaluate_rebar_status(bar1_mib);
    status.supported_max_mib = parse_nvidia_smi_section_total_mib(&out.stdout, "FB Memory Usage");
    Some(status)
}

/// Walks PCIe Extended Capabilities starting at `0x100` to inspect Resizable BAR (`0x0015`).
pub fn inspect_rebar_from_pcie_ext_cap(bus: &dyn HardwareBus, bdf: u32) -> RebarStatus {
    let mut visited = [false; 1024];
    let mut offset = PCIE_EXT_CAP_START;

    for _ in 0..MAX_EXT_CAP_HOPS {
        if !(PCIE_EXT_CAP_START..=0xFFC).contains(&offset) || (offset & 0x3) != 0 {
            break;
        }
        let slot = (offset >> 2) as usize;
        if visited[slot] {
            break;
        }
        visited[slot] = true;

        let Ok(header) = bus.read_pci_config(bdf, offset) else {
            break;
        };
        if header == 0 || header == 0xFFFF_FFFF {
            break;
        }

        let cap_id = (header & 0xFFFF) as u16;
        if cap_id == PCIE_EXT_CAP_ID_REBAR {
            return parse_rebar_cap(bus, bdf, offset);
        }

        let next = (header >> 20) & 0xFFC;
        if next == 0 {
            break;
        }
        offset = next;
    }

    RebarStatus::default()
}

fn parse_rebar_cap(bus: &dyn HardwareBus, bdf: u32, cap_off: u32) -> RebarStatus {
    let Ok(ctrl0) = bus.read_pci_config(bdf, cap_off + 0x08) else {
        return RebarStatus::default();
    };
    let num_bars = ((ctrl0 >> 5) & 0x7).clamp(1, 6);

    let mut entries = Vec::with_capacity(num_bars as usize);
    let mut bar1_mib = None;
    let mut bar1_max_mib = None;

    for i in 0..num_bars {
        let cap_reg = bus
            .read_pci_config(bdf, cap_off + 0x04 + i * 8)
            .unwrap_or(0);
        let ctrl_reg = if i == 0 {
            ctrl0
        } else {
            match bus.read_pci_config(bdf, cap_off + 0x08 + i * 8) {
                Ok(v) => v,
                Err(_) => continue,
            }
        };

        let bar_index = (ctrl_reg & 0x7) as u8;
        let size_code = (ctrl_reg >> 8) & 0x3F;
        let size_mib = 1u64.checked_shl(size_code).unwrap_or(0);
        let supported_mask = (cap_reg >> 4) & 0x00FF_FFFF;
        let max_mib = if supported_mask != 0 {
            let highest_bit = 31 - supported_mask.leading_zeros();
            1u64.checked_shl(highest_bit)
        } else {
            None
        };

        if bar_index == 1 {
            bar1_mib = Some(size_mib);
            bar1_max_mib = max_mib;
        }
        entries.push(RebarBarEntry {
            bar_index,
            size_mib,
            supported_max_mib: max_mib,
        });
    }

    let rebar_enabled = bar1_mib.is_some_and(|mib| mib >= REBAR_MIN_ENABLED_MIB);
    RebarStatus {
        cap_found: true,
        bar1_mib,
        rebar_enabled,
        supported_max_mib: bar1_max_mib,
        entries,
    }
}

const CHASSIS_QUERY: &str = "$hasBattery = (Get-CimInstance Win32_Battery -ErrorAction Stop | Measure-Object).Count -gt 0\n\
$cs = Get-CimInstance Win32_ComputerSystem -ErrorAction Stop\n\
if ([string]::IsNullOrWhiteSpace($cs.Model)) { exit 1 }\n\
$model = \"$($cs.Manufacturer) $($cs.Model)\"\n\
Write-Output \"$hasBattery|$model\"";

/// Checks chassis type via PowerShell CIM query; fails closed (`is_laptop = true`) on any error.
pub fn check_laptop_via_cmd(cmd: &dyn CommandRunner) -> LaptopCheck {
    let Ok(output) = cmd.run("powershell.exe", &["-NoProfile", "-Command", CHASSIS_QUERY]) else {
        return LaptopCheck {
            is_laptop: true,
            details: "Unable to query hardware chassis via PowerShell".to_string(),
        };
    };
    if !output.success() || !output.stderr.trim().is_empty() {
        return LaptopCheck {
            is_laptop: true,
            details: format!("Chassis query failed: {}", output.combined().trim()),
        };
    }

    parse_laptop_output(&output.stdout)
}

pub fn parse_laptop_output(raw: &str) -> LaptopCheck {
    let trimmed = raw.trim();
    let Some((battery_raw, model_raw)) = trimmed.split_once('|').filter(|(battery, model)| {
        !trimmed.contains(['\r', '\n'])
            && !model.contains('|')
            && (battery.trim().eq_ignore_ascii_case("true")
                || battery.trim().eq_ignore_ascii_case("false"))
    }) else {
        return LaptopCheck {
            is_laptop: true,
            details: "Unrecognized chassis query output".to_string(),
        };
    };
    let model = model_raw.trim();
    if model.is_empty() {
        return LaptopCheck {
            is_laptop: true,
            details: "Empty computer system model".to_string(),
        };
    }
    if battery_raw.trim().eq_ignore_ascii_case("true") {
        return LaptopCheck {
            is_laptop: true,
            details: format!("{model} (Battery detected)"),
        };
    }
    let lower = model.to_ascii_lowercase();
    if LAPTOP_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        return LaptopCheck {
            is_laptop: true,
            details: model.to_string(),
        };
    }
    LaptopCheck {
        is_laptop: false,
        details: model.to_string(),
    }
}

/// Applies Resizable BAR profile and `NvStrapsReBar.exe <bar_size_gb>`.
/// Always enforces the hard laptop safety gate and marks `pending_reboot = true, verified = false`
/// until verified post-reboot by hardware readback.
pub fn setup_rebar(
    lang: Lang,
    bar_size_gb: u32,
    laptop: &LaptopCheck,
    cmd: &dyn CommandRunner,
    tools_dir: &Path,
) -> RebarOpResult {
    if !laptop.is_laptop && laptop.details.trim().is_empty() {
        return RebarOpResult {
            message: tr(lang, "aio.be.sub.rebar_unverified_msg").to_string(),
            error: Some(tr(lang, "aio.be.sub.rebar_unverified_err").to_string()),
            ..Default::default()
        };
    }
    if laptop.is_laptop {
        return RebarOpResult {
            message: tr_args(
                lang,
                "aio.be.sub.rebar_laptop_msg",
                &[("details", &laptop.details)],
            ),
            error: Some(tr(lang, "aio.be.sub.rebar_laptop_err").to_string()),
            ..Default::default()
        };
    }
    if bar_size_gb == 0 {
        return RebarOpResult {
            message: tr(lang, "aio.be.sub.rebar_bad_size_msg").to_string(),
            error: Some(tr(lang, "aio.be.sub.rebar_bad_size_err").to_string()),
            ..Default::default()
        };
    }

    let inspector = tools_dir.join(PROFILE_INSPECTOR_EXE);
    let nip = tools_dir.join(REBAR_NIP_FILE);
    let nvstraps = tools_dir.join(NVSTRAPS_EXE);
    let missing: Vec<&str> = [
        (&inspector, PROFILE_INSPECTOR_EXE),
        (&nip, REBAR_NIP_FILE),
        (&nvstraps, NVSTRAPS_EXE),
    ]
    .into_iter()
    .filter(|(p, _)| !p.is_file())
    .map(|(_, name)| name)
    .collect();

    if !missing.is_empty() {
        let files = missing.join(", ");
        return RebarOpResult {
            message: tr(lang, "aio.be.sub.rebar_missing_msg").to_string(),
            error: Some(tr_args(
                lang,
                "aio.be.sub.rebar_missing_err",
                &[("files", &files)],
            )),
            ..Default::default()
        };
    }

    let inspector_str = inspector.to_string_lossy().into_owned();
    let nip_str = nip.to_string_lossy().into_owned();
    let nvstraps_str = nvstraps.to_string_lossy().into_owned();
    let size_arg = bar_size_gb.to_string();

    match cmd.run(&inspector_str, &[&nip_str, "-silent"]) {
        Ok(out) if out.success() => {}
        Ok(out) => {
            let combined = out.combined();
            let err_text = format!("exit {}", out.status_code);
            return RebarOpResult {
                attempted: true,
                message: tr(lang, "aio.be.sub.rebar_prof_msg").to_string(),
                error: Some(tr_args(
                    lang,
                    "aio.be.sub.rebar_prof_err",
                    &[("out", combined.trim()), ("error", &err_text)],
                )),
                ..Default::default()
            };
        }
        Err(err) => {
            let err_text = err.to_string();
            return RebarOpResult {
                attempted: true,
                message: tr(lang, "aio.be.sub.rebar_prof_msg").to_string(),
                error: Some(tr_args(
                    lang,
                    "aio.be.sub.rebar_prof_err",
                    &[("out", ""), ("error", &err_text)],
                )),
                ..Default::default()
            };
        }
    }

    let nv_err = match cmd.run(&nvstraps_str, &[&size_arg]) {
        Ok(out) if out.success() => {
            return RebarOpResult {
                success: true,
                attempted: true,
                pending_reboot: true,
                verified: false,
                message: tr(lang, "aio.be.sub.rebar_ok_msg").to_string(),
                ..Default::default()
            };
        }
        Ok(out) => tr_args(
            lang,
            "aio.be.sub.rebar_nv_err",
            &[
                ("out", out.combined().trim()),
                ("error", &format!("exit {}", out.status_code)),
            ],
        ),
        Err(err) => tr_args(
            lang,
            "aio.be.sub.rebar_nv_err",
            &[("out", ""), ("error", &err.to_string())],
        ),
    };

    let (rb_ok, rb_err) = match cmd.run(&nvstraps_str, &["0"]) {
        Ok(out) if out.success() => (true, None),
        Ok(out) => (
            false,
            Some(tr_args(
                lang,
                "aio.be.sub.rebar_rb_err",
                &[
                    ("out", out.combined().trim()),
                    ("error", &format!("exit {}", out.status_code)),
                ],
            )),
        ),
        Err(err) => (
            false,
            Some(tr_args(
                lang,
                "aio.be.sub.rebar_rb_err",
                &[("out", ""), ("error", &err.to_string())],
            )),
        ),
    };

    RebarOpResult {
        success: false,
        attempted: true,
        pending_reboot: false,
        verified: false,
        message: tr(lang, "aio.be.sub.rebar_fail_msg").to_string(),
        error: Some(nv_err),
        rollback_attempted: true,
        rollback_succeeded: rb_ok,
        rollback_error: rb_err,
        ..Default::default()
    }
}

/// Reverts Resizable BAR by running `NvStrapsReBar.exe 0`.
/// Always reports `pending_reboot = true, verified = false` on command success.
pub fn remove_rebar(lang: Lang, cmd: &dyn CommandRunner, tools_dir: &Path) -> RebarOpResult {
    let nvstraps = tools_dir.join(NVSTRAPS_EXE);
    if !nvstraps.is_file() {
        return RebarOpResult {
            message: tr(lang, "aio.be.sub.rebar_rev_missing_msg").to_string(),
            error: Some(tr(lang, "aio.be.sub.rebar_rev_missing_err").to_string()),
            ..Default::default()
        };
    }

    let nvstraps_str = nvstraps.to_string_lossy().into_owned();
    match cmd.run(&nvstraps_str, &["0"]) {
        Ok(out) if out.success() => RebarOpResult {
            success: true,
            attempted: true,
            pending_reboot: true,
            verified: false,
            message: tr(lang, "aio.be.sub.rebar_rev_ok_msg").to_string(),
            ..Default::default()
        },
        Ok(out) => RebarOpResult {
            attempted: true,
            message: tr(lang, "aio.be.sub.rebar_rev_fail_msg").to_string(),
            error: Some(tr_args(
                lang,
                "aio.be.sub.rebar_rev_err",
                &[
                    ("out", out.combined().trim()),
                    ("error", &format!("exit {}", out.status_code)),
                ],
            )),
            ..Default::default()
        },
        Err(err) => RebarOpResult {
            attempted: true,
            message: tr(lang, "aio.be.sub.rebar_rev_fail_msg").to_string(),
            error: Some(tr_args(
                lang,
                "aio.be.sub.rebar_rev_err",
                &[("out", ""), ("error", &err.to_string())],
            )),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::hardware::pcie::bdf_make;
    use crate::hardware::MockHardwareBus;
    use crate::platform::{CommandOutput, MockCommandRunner};

    fn create_rebar_tools(dir: &Path) {
        for name in [PROFILE_INSPECTOR_EXE, REBAR_NIP_FILE, NVSTRAPS_EXE] {
            fs::write(dir.join(name), b"stub").unwrap();
        }
    }

    #[test]
    fn evaluate_rebar_status_threshold() {
        let off = evaluate_rebar_status(256);
        assert!(!off.rebar_enabled);
        assert_eq!(off.bar1_mib, Some(256));

        let on = evaluate_rebar_status(8192);
        assert!(on.rebar_enabled);
        assert_eq!(on.bar1_mib, Some(8192));
    }

    #[test]
    fn inspect_rebar_from_pcie_ext_cap_walks_chain_and_decodes_bar1() {
        let bus = MockHardwareBus::new();
        let bdf = bdf_make(1, 0, 0);

        // 0x100: cap ID 0x0001 (AER), next = 0x150
        bus.set_pci(bdf, 0x100, (0x150 << 20) | 0x0001);
        // 0x150: cap ID 0x0015 (Resizable BAR), version 1, next = 0
        bus.set_pci(bdf, 0x150, (1 << 16) | 0x0015);
        // Entry 0 (BAR0): 16 MiB (code 4), 2 resizable BARs (bits [7:5] = 2)
        bus.set_pci(bdf, 0x154, 1 << (4 + 4)); // supports 16 MiB
        bus.set_pci(bdf, 0x158, (4 << 8) | (2 << 5));
        // Entry 1 (BAR1): 8192 MiB (code 13), supports up to 8192 MiB (bit 4+13=17)
        bus.set_pci(bdf, 0x15C, (1 << 17) | (1 << 12));
        bus.set_pci(bdf, 0x160, (13 << 8) | 1);

        let st = inspect_rebar_from_pcie_ext_cap(&bus, bdf);
        assert!(st.cap_found);
        assert_eq!(st.bar1_mib, Some(8192));
        assert!(st.rebar_enabled);
        assert_eq!(st.supported_max_mib, Some(8192));
        assert_eq!(st.entries.len(), 2);

        // Loop protection returns default cleanly.
        let loop_bdf = bdf_make(2, 0, 0);
        bus.set_pci(loop_bdf, 0x100, (0x100 << 20) | 0x0001);
        let loop_st = inspect_rebar_from_pcie_ext_cap(&bus, loop_bdf);
        assert!(!loop_st.cap_found);
        assert!(!loop_st.rebar_enabled);
    }

    #[test]
    fn laptop_safety_gate_blocks_laptop_and_unverified_chassis() {
        let dir = tempfile::tempdir().unwrap();
        create_rebar_tools(dir.path());
        let cmd = MockCommandRunner::new();

        let laptop = LaptopCheck {
            is_laptop: true,
            details: "Dell XPS 15 (Battery detected)".to_string(),
        };
        let res1 = setup_rebar(Lang::Vi, 8, &laptop, &cmd, dir.path());
        assert!(!res1.success);
        assert!(!res1.attempted);
        assert!(res1.error.is_some());

        let unverified = LaptopCheck {
            is_laptop: false,
            details: "   ".to_string(),
        };
        let res2 = setup_rebar(Lang::En, 8, &unverified, &cmd, dir.path());
        assert!(!res2.success);
        assert!(!res2.attempted);
        assert!(res2.error.is_some());
        assert!(cmd.calls().is_empty());

        assert!(parse_laptop_output("True|ASUSTeK Desktop").is_laptop);
        assert!(parse_laptop_output("False|Lenovo ThinkPad T14").is_laptop);
        assert!(parse_laptop_output("False|  ").is_laptop);
        assert!(!parse_laptop_output("False|Gigabyte B550 AORUS").is_laptop);
    }

    #[test]
    fn setup_and_remove_rebar_always_pending_reboot_and_unverified() {
        let dir = tempfile::tempdir().unwrap();
        create_rebar_tools(dir.path());
        let desktop = LaptopCheck {
            is_laptop: false,
            details: "MSI B650M Desktop".to_string(),
        };

        let inspector = dir
            .path()
            .join(PROFILE_INSPECTOR_EXE)
            .to_string_lossy()
            .into_owned();
        let nip = dir
            .path()
            .join(REBAR_NIP_FILE)
            .to_string_lossy()
            .into_owned();
        let nvstraps = dir.path().join(NVSTRAPS_EXE).to_string_lossy().into_owned();

        let cmd = MockCommandRunner::new();
        let ok_out = CommandOutput {
            status_code: 0,
            stdout: "ok".to_string(),
            stderr: String::new(),
        };
        cmd.set_response(&inspector, &[&nip, "-silent"], ok_out.clone());
        cmd.set_response(&nvstraps, &["8"], ok_out.clone());
        cmd.set_response(&nvstraps, &["0"], ok_out);

        let setup_res = setup_rebar(Lang::Vi, 8, &desktop, &cmd, dir.path());
        assert!(setup_res.success);
        assert!(setup_res.attempted);
        assert!(setup_res.pending_reboot);
        assert!(!setup_res.verified);

        let rm_res = remove_rebar(Lang::Vi, &cmd, dir.path());
        assert!(rm_res.success);
        assert!(rm_res.attempted);
        assert!(rm_res.pending_reboot);
        assert!(!rm_res.verified);
    }

    #[test]
    fn setup_rebar_rolls_back_when_nvstraps_fails() {
        let dir = tempfile::tempdir().unwrap();
        create_rebar_tools(dir.path());
        let desktop = LaptopCheck {
            is_laptop: false,
            details: "ASUS Prime Z690".to_string(),
        };

        let inspector = dir
            .path()
            .join(PROFILE_INSPECTOR_EXE)
            .to_string_lossy()
            .into_owned();
        let nip = dir
            .path()
            .join(REBAR_NIP_FILE)
            .to_string_lossy()
            .into_owned();
        let nvstraps = dir.path().join(NVSTRAPS_EXE).to_string_lossy().into_owned();

        let cmd = MockCommandRunner::new();
        cmd.set_response(
            &inspector,
            &[&nip, "-silent"],
            CommandOutput {
                status_code: 0,
                stdout: "ok".to_string(),
                stderr: String::new(),
            },
        );
        cmd.set_response(
            &nvstraps,
            &["8"],
            CommandOutput {
                status_code: 1,
                stdout: String::new(),
                stderr: "write failed".to_string(),
            },
        );
        cmd.set_response(
            &nvstraps,
            &["0"],
            CommandOutput {
                status_code: 0,
                stdout: "reverted".to_string(),
                stderr: String::new(),
            },
        );

        let res = setup_rebar(Lang::En, 8, &desktop, &cmd, dir.path());
        assert!(!res.success);
        assert!(res.attempted);
        assert!(!res.pending_reboot);
        assert!(!res.verified);
        assert!(res.rollback_attempted);
        assert!(res.rollback_succeeded);
        assert!(res.rollback_error.is_none());
    }

    #[test]
    fn inspect_rebar_handles_missing_invalid_and_partial_caps() {
        let bus = MockHardwareBus::new();

        // No extended capability (0 / 0xFFFF_FFFF).
        let empty = bdf_make(3, 0, 0);
        bus.set_pci(empty, 0x100, 0);
        assert!(!inspect_rebar_from_pcie_ext_cap(&bus, empty).cap_found);

        // Read error stops walk cleanly.
        let rd_err = bdf_make(4, 0, 0);
        bus.set_pci_read_error(rd_err, 0x100, "err");
        assert!(!inspect_rebar_from_pcie_ext_cap(&bus, rd_err).cap_found);

        // Non-ReBAR cap with next == 0.
        let no_next = bdf_make(5, 0, 0);
        bus.set_pci(no_next, 0x100, 0x0001);
        assert!(!inspect_rebar_from_pcie_ext_cap(&bus, no_next).cap_found);

        // Out-of-range next pointer (< 0x100) breaks walk.
        let bad_next = bdf_make(6, 0, 0);
        bus.set_pci(bad_next, 0x100, (0x040 << 20) | 0x0001);
        assert!(!inspect_rebar_from_pcie_ext_cap(&bus, bad_next).cap_found);

        // ReBAR cap with missing ctrl0 returns default.
        let bad_ctrl = bdf_make(7, 0, 0);
        bus.set_pci(bad_ctrl, 0x100, 0x0015);
        bus.set_pci_read_error(bad_ctrl, 0x108, "ctrl fail");
        assert!(!inspect_rebar_from_pcie_ext_cap(&bus, bad_ctrl).cap_found);

        // ReBAR cap with 2 entries where entry 1 ctrl read fails and entry 0 has 0 supported mask.
        let partial = bdf_make(8, 0, 0);
        bus.set_pci(partial, 0x100, 0x0015);
        bus.set_pci(partial, 0x104, 0);
        bus.set_pci(partial, 0x108, (8 << 8) | (2 << 5)); // BAR0 = 256 MiB, num_bars = 2
        bus.set_pci_read_error(partial, 0x110, "entry1 fail");
        let st = inspect_rebar_from_pcie_ext_cap(&bus, partial);
        assert!(st.cap_found);
        assert_eq!(st.entries.len(), 1);
        assert_eq!(st.entries[0].supported_max_mib, None);
        assert_eq!(st.bar1_mib, None);
        assert!(!st.rebar_enabled);
    }

    #[test]
    fn check_laptop_and_parse_edge_cases() {
        assert!(LaptopCheck {
            is_laptop: false,
            details: "ASUS B550".to_string(),
        }
        .is_safe_desktop());
        assert!(!LaptopCheck {
            is_laptop: true,
            details: "Dell XPS".to_string(),
        }
        .is_safe_desktop());
        assert!(!LaptopCheck {
            is_laptop: false,
            details: "  ".to_string(),
        }
        .is_safe_desktop());

        for raw in [
            "no pipe delimiter",
            "Unknown|Desktop",
            "|Desktop",
            "False|Desktop|extra",
            "False|Desktop\r\nwarning",
            "warning\nFalse|Desktop",
        ] {
            assert!(!parse_laptop_output(raw).is_safe_desktop(), "{raw:?}");
        }

        // Command runner returning Err fails closed.
        let cmd_err = MockCommandRunner::new();
        let res_err = check_laptop_via_cmd(&cmd_err);
        assert!(res_err.is_laptop);

        // Non-zero exit fails closed.
        let cmd_fail = MockCommandRunner::new();
        cmd_fail.set_response(
            "powershell.exe",
            &["-NoProfile", "-Command", CHASSIS_QUERY],
            CommandOutput {
                status_code: 1,
                stdout: String::new(),
                stderr: "cim denied".to_string(),
            },
        );
        let res_fail = check_laptop_via_cmd(&cmd_fail);
        assert!(res_fail.is_laptop);
        assert!(res_fail.details.contains("cim denied"));

        // Desktop output succeeds.
        let cmd_ok = MockCommandRunner::new();
        cmd_ok.set_response(
            "powershell.exe",
            &["-NoProfile", "-Command", CHASSIS_QUERY],
            CommandOutput {
                status_code: 0,
                stdout: "False|ASRock B650M Pro RS\r\n".to_string(),
                stderr: String::new(),
            },
        );
        let res_ok = check_laptop_via_cmd(&cmd_ok);
        assert!(res_ok.is_safe_desktop());
        assert_eq!(res_ok.details, "ASRock B650M Pro RS");
    }

    #[test]
    fn chassis_query_errors_block_desktop_even_with_success_exit() {
        let cmd = MockCommandRunner::new();
        cmd.set_response(
            "powershell.exe",
            &["-NoProfile", "-Command", CHASSIS_QUERY],
            CommandOutput {
                status_code: 0,
                stdout: "False|Desktop".into(),
                stderr: "Win32_Battery: Access denied".into(),
            },
        );
        assert!(!check_laptop_via_cmd(&cmd).is_safe_desktop());
    }

    #[test]
    fn setup_and_remove_rebar_error_and_rollback_failure_paths() {
        let dir = tempfile::tempdir().unwrap();
        let desktop = LaptopCheck {
            is_laptop: false,
            details: "Gigabyte Z790".to_string(),
        };
        let cmd = MockCommandRunner::new();

        // bar_size_gb == 0 rejected.
        let bad_sz = setup_rebar(Lang::Vi, 0, &desktop, &cmd, dir.path());
        assert!(!bad_sz.success);
        assert!(!bad_sz.attempted);

        // Missing tools rejected for both setup and remove.
        let missing_setup = setup_rebar(Lang::En, 8, &desktop, &cmd, dir.path());
        assert!(!missing_setup.success);
        assert!(missing_setup.error.unwrap().contains(NVSTRAPS_EXE));
        let missing_rm = remove_rebar(Lang::Vi, &cmd, dir.path());
        assert!(!missing_rm.success);
        assert!(!missing_rm.attempted);

        create_rebar_tools(dir.path());
        let inspector = dir
            .path()
            .join(PROFILE_INSPECTOR_EXE)
            .to_string_lossy()
            .into_owned();
        let nip = dir
            .path()
            .join(REBAR_NIP_FILE)
            .to_string_lossy()
            .into_owned();
        let nvstraps = dir.path().join(NVSTRAPS_EXE).to_string_lossy().into_owned();

        // Inspector command Err.
        let prof_err = setup_rebar(Lang::En, 8, &desktop, &cmd, dir.path());
        assert!(!prof_err.success);
        assert!(prof_err.attempted);

        // Inspector non-zero exit.
        let cmd_prof_fail = MockCommandRunner::new();
        cmd_prof_fail.set_response(
            &inspector,
            &[&nip, "-silent"],
            CommandOutput {
                status_code: 2,
                stdout: String::new(),
                stderr: "bad profile".to_string(),
            },
        );
        let prof_exit = setup_rebar(Lang::Vi, 8, &desktop, &cmd_prof_fail, dir.path());
        assert!(!prof_exit.success);
        assert!(prof_exit.error.unwrap().contains("bad profile"));

        // NvStraps Err + rollback Err.
        let cmd_nv_err = MockCommandRunner::new();
        cmd_nv_err.set_response(
            &inspector,
            &[&nip, "-silent"],
            CommandOutput {
                status_code: 0,
                stdout: "ok".to_string(),
                stderr: String::new(),
            },
        );
        let nv_err_res = setup_rebar(Lang::En, 8, &desktop, &cmd_nv_err, dir.path());
        assert!(!nv_err_res.success);
        assert!(nv_err_res.rollback_attempted);
        assert!(!nv_err_res.rollback_succeeded);
        assert!(nv_err_res.rollback_error.is_some());

        // NvStraps non-zero + rollback non-zero.
        cmd_nv_err.set_response(
            &nvstraps,
            &["8"],
            CommandOutput {
                status_code: 1,
                stdout: String::new(),
                stderr: "nv err".to_string(),
            },
        );
        cmd_nv_err.set_response(
            &nvstraps,
            &["0"],
            CommandOutput {
                status_code: 3,
                stdout: String::new(),
                stderr: "rb err".to_string(),
            },
        );
        let rb_fail = setup_rebar(Lang::Vi, 8, &desktop, &cmd_nv_err, dir.path());
        assert!(!rb_fail.rollback_succeeded);
        assert!(rb_fail.rollback_error.unwrap().contains("rb err"));

        // remove_rebar Err and non-zero exit.
        let rm_err = remove_rebar(Lang::En, &cmd, dir.path());
        assert!(!rm_err.success);
        assert!(rm_err.attempted);
        let rm_exit = remove_rebar(Lang::Vi, &cmd_nv_err, dir.path());
        assert!(!rm_exit.success);
        assert!(rm_exit.error.unwrap().contains("rb err"));
    }

    #[test]
    fn bar1_does_not_borrow_totals_from_another_section() {
        let text = "    BAR1 Memory Usage\n        Used : 4 MiB\n    FB Memory Usage\n        Total : 8192 MiB";
        assert_eq!(parse_nvidia_smi_bar1_mib(text), None);
    }

    #[test]
    fn bar1_rejects_missing_units_and_trailing_garbage() {
        for val in ["8192", "8192 MiB invalid"] {
            let text = format!("BAR1 Memory Usage\n    Total : {val}");
            assert_eq!(parse_nvidia_smi_bar1_mib(&text), None);
        }
    }

    #[test]
    fn parses_nvidia_smi_bar1_and_queries_by_bdf() {
        let sample = "FB Memory Usage\n  Total : 8192 MiB\n  Used : 512 MiB\nBAR1 Memory Usage\n  Total : 4096 MiB\n  Used : 4 MiB\n";
        assert_eq!(parse_nvidia_smi_bar1_mib(sample), Some(4096));
        assert_eq!(
            parse_nvidia_smi_bar1_mib("FB Memory Usage\n  Total : 8192 MiB\n"),
            None
        );
        assert_eq!(
            parse_nvidia_smi_bar1_mib("BAR1 Memory Usage\n  Total : 8 GiB\n"),
            Some(8192)
        );
        assert_eq!(
            parse_nvidia_smi_bar1_mib("BAR1 Memory Usage\n  Total : 4 KB\n"),
            None
        );

        let cmd = MockCommandRunner::new();
        cmd.set_response(
            "nvidia-smi",
            &["-i", "0000:01:00.0", "-q", "-d", "MEMORY"],
            CommandOutput {
                status_code: 0,
                stdout: sample.to_string(),
                stderr: String::new(),
            },
        );
        let st = query_rebar_via_nvidia_smi(&cmd, "0000:01:00.0").unwrap();
        assert!(st.rebar_enabled);
        assert_eq!(st.bar1_mib, Some(4096));
        assert_eq!(st.supported_max_mib, Some(8192));
        assert!(query_rebar_via_nvidia_smi(&cmd, "invalid-bdf").is_none());
        assert!(query_rebar_via_nvidia_smi(&cmd, "0000:09:00.0").is_none());
    }
}
