use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::diagnostics::redact::{redact_json_value, redact_text, RedactionContext};
use crate::diagnostics::status_contract::StatusContract;
use crate::error::CmpResult;
use crate::resources::APP_VERSION_TAG;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuReportEntry {
    pub name: String,
    pub vendor_id: u16,
    pub device_id: u16,
    pub bdf: String,
    pub profile_name: Option<String>,
    pub driver_version: Option<String>,
    pub vbios_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcieLinkEntry {
    pub role: String,
    pub bdf: String,
    pub current_speed: u32,
    pub current_width: u32,
    pub max_speed: u32,
    pub max_width: u32,
    pub tls: u32,
    pub mrrs_bytes: u32,
    pub aspm: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MmioRegReport {
    pub name: String,
    pub offset: u64,
    pub value: Option<u32>,
    pub priv_masked: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeReportSummary {
    pub applicable: bool,
    pub ss0: Option<u32>,
    pub ss1: Option<u32>,
    pub unlocked: Option<bool>,
    pub verdict: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GspReportSummary {
    pub applicable: bool,
    pub class_subkey: Option<String>,
    pub enable_gpu_firmware: Option<u32>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EfiEspSummary {
    pub esp_mounted: bool,
    pub efi_present: bool,
    pub boot_bak_present: bool,
    pub gen3_cfg: Option<String>,
    pub boot_entry_present: bool,
    pub secure_boot_on: bool,
    pub test_signing_on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskReportEntry {
    pub name: String,
    pub exists: bool,
    pub state: Option<String>,
    pub last_result: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub version: String,
    pub timestamp_utc: String,
    pub os_version: String,
    pub firmware_mode: String,
    pub is_admin: bool,
    pub gpus: Vec<GpuReportEntry>,
    pub pcie_links: Vec<PcieLinkEntry>,
    pub mmio_shadow_regs: Vec<MmioRegReport>,
    pub compute: ComputeReportSummary,
    pub gsp: GspReportSummary,
    pub efi_esp: EfiEspSummary,
    pub gen2_status: Option<StatusContract>,
    pub gen3_status: Option<String>,
    pub csm_status: Option<String>,
    pub riot_status: Option<String>,
    pub rebar_status: Option<String>,
    pub scheduled_tasks: Vec<TaskReportEntry>,
    pub notes: Vec<String>,
    pub error_codes: Vec<String>,
}

impl Default for DiagnosticReport {
    fn default() -> Self {
        Self {
            version: APP_VERSION_TAG.to_string(),
            timestamp_utc: String::new(),
            os_version: String::new(),
            firmware_mode: "Unknown".to_string(),
            is_admin: false,
            gpus: Vec::new(),
            pcie_links: Vec::new(),
            mmio_shadow_regs: Vec::new(),
            compute: ComputeReportSummary::default(),
            gsp: GspReportSummary::default(),
            efi_esp: EfiEspSummary::default(),
            gen2_status: None,
            gen3_status: None,
            csm_status: None,
            riot_status: None,
            rebar_status: None,
            scheduled_tasks: Vec::new(),
            notes: Vec::new(),
            error_codes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedReportPaths {
    pub txt_path: PathBuf,
    pub json_path: PathBuf,
}

pub fn format_text_report(report: &DiagnosticReport) -> String {
    let mut out = String::new();
    out.push_str("==============================================\n");
    out.push_str(&format!(
        "CMP Unlock Diagnostic Report {}\n",
        report.version
    ));
    out.push_str(&format!("timestamp_utc: {}\n", report.timestamp_utc));
    out.push_str("==============================================\n");
    out.push_str(&format!("os_version: {}\n", report.os_version));
    out.push_str(&format!("firmware_mode: {}\n", report.firmware_mode));
    out.push_str(&format!("is_admin: {}\n", report.is_admin));

    out.push_str("\n[GPUs]\n");
    if report.gpus.is_empty() {
        out.push_str("  (none)\n");
    } else {
        for g in &report.gpus {
            out.push_str(&format!(
                "  - {} ({:04X}:{:04X}) BDF={} profile={}\n",
                g.name,
                g.vendor_id,
                g.device_id,
                g.bdf,
                g.profile_name.as_deref().unwrap_or("unsupported")
            ));
            if let Some(dv) = &g.driver_version {
                out.push_str(&format!("    driver_version: {dv}\n"));
            }
            if let Some(vv) = &g.vbios_version {
                out.push_str(&format!("    vbios_version: {vv}\n"));
            }
        }
    }

    out.push_str("\n[PCIe Links]\n");
    for l in &report.pcie_links {
        out.push_str(&format!(
            "  - {} BDF={}: Gen{} x{} (max Gen{} x{}), TLS=Gen{}, MRRS={}B, ASPM={}\n",
            l.role,
            l.bdf,
            l.current_speed,
            l.current_width,
            l.max_speed,
            l.max_width,
            l.tls,
            l.mrrs_bytes,
            l.aspm
        ));
    }

    out.push_str("\n[MMIO Shadow Registers]\n");
    for r in &report.mmio_shadow_regs {
        match (r.value, &r.error) {
            (Some(v), _) if r.priv_masked => {
                out.push_str(&format!(
                    "  - {} (+0x{:05X}) = 0x{:08X} [PRIV_MASKED]\n",
                    r.name, r.offset, v
                ));
            }
            (Some(v), _) => {
                out.push_str(&format!(
                    "  - {} (+0x{:05X}) = 0x{:08X}\n",
                    r.name, r.offset, v
                ));
            }
            (None, Some(err)) => {
                out.push_str(&format!(
                    "  - {} (+0x{:05X}) ERROR: {err}\n",
                    r.name, r.offset
                ));
            }
            (None, None) => {
                out.push_str(&format!(
                    "  - {} (+0x{:05X}) = (unreadable)\n",
                    r.name, r.offset
                ));
            }
        }
    }

    out.push_str("\n[Compute]\n");
    if !report.compute.applicable {
        out.push_str("  applicable: false\n");
    } else {
        out.push_str(&format!(
            "  SS0={} SS1={} unlocked={:?} verdict={}\n",
            report
                .compute
                .ss0
                .map(|v| format!("0x{v:08X}"))
                .unwrap_or_else(|| "N/A".to_string()),
            report
                .compute
                .ss1
                .map(|v| format!("0x{v:08X}"))
                .unwrap_or_else(|| "N/A".to_string()),
            report.compute.unlocked,
            report.compute.verdict
        ));
    }

    out.push_str("\n[GSP]\n");
    out.push_str(&format!(
        "  applicable={} class_subkey={} EnableGpuFirmware={:?} enabled={}\n",
        report.gsp.applicable,
        report.gsp.class_subkey.as_deref().unwrap_or("none"),
        report.gsp.enable_gpu_firmware,
        report.gsp.enabled
    ));

    out.push_str("\n[EFI / ESP]\n");
    out.push_str(&format!(
        "  esp_mounted={} efi_present={} boot_bak_present={} boot_entry_present={} secure_boot={} test_signing={} gen3_cfg={}\n",
        report.efi_esp.esp_mounted,
        report.efi_esp.efi_present,
        report.efi_esp.boot_bak_present,
        report.efi_esp.boot_entry_present,
        report.efi_esp.secure_boot_on,
        report.efi_esp.test_signing_on,
        report.efi_esp.gen3_cfg.as_deref().unwrap_or("none")
    ));

    out.push_str("\n[Statuses]\n");
    if let Some(g2) = &report.gen2_status {
        out.push_str(&format!(
            "  gen2: {} (speed=Gen{} width=x{} tls=Gen{} err={})\n",
            g2.status_code, g2.speed_current, g2.width_current, g2.tls_target, g2.error_code
        ));
    }
    if let Some(g3) = &report.gen3_status {
        out.push_str(&format!("  gen3: {g3}\n"));
    }
    if let Some(csm) = &report.csm_status {
        out.push_str(&format!("  csm: {csm}\n"));
    }
    if let Some(riot) = &report.riot_status {
        out.push_str(&format!("  riot: {riot}\n"));
    }
    if let Some(rebar) = &report.rebar_status {
        out.push_str(&format!("  rebar: {rebar}\n"));
    }

    out.push_str("\n[Scheduled Tasks]\n");
    for t in &report.scheduled_tasks {
        out.push_str(&format!(
            "  - {} exists={} state={} last_result={}\n",
            t.name,
            t.exists,
            t.state.as_deref().unwrap_or("-"),
            t.last_result.as_deref().unwrap_or("-")
        ));
    }

    if !report.error_codes.is_empty() {
        out.push_str("\n[Error Codes]\n");
        for code in &report.error_codes {
            out.push_str(&format!("  - {code}\n"));
        }
    }
    if !report.notes.is_empty() {
        out.push_str("\n[Notes]\n");
        for note in &report.notes {
            out.push_str(&format!("  - {note}\n"));
        }
    }
    out
}

/// Exports redacted `.txt` and `.json` diagnostic snapshots offline (no network calls).
pub fn export_report_offline(
    dir: &Path,
    report: &DiagnosticReport,
    redaction_ctx: &RedactionContext,
) -> CmpResult<ExportedReportPaths> {
    fs::create_dir_all(dir)?;
    let stem_ts: String = report
        .timestamp_utc
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let stem = if stem_ts.is_empty() {
        "cmp_diagnostic".to_string()
    } else {
        format!("cmp_diagnostic_{stem_ts}")
    };

    let txt_path = dir.join(format!("{stem}.txt"));
    let json_path = dir.join(format!("{stem}.json"));

    let txt = redact_text(&format_text_report(report), redaction_ctx);
    let mut json_val = serde_json::to_value(report)?;
    redact_json_value(&mut json_val, redaction_ctx);
    let json_bytes = serde_json::to_vec_pretty(&json_val)?;

    fs::write(&txt_path, txt)?;
    fs::write(&json_path, json_bytes)?;
    Ok(ExportedReportPaths {
        txt_path,
        json_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::status_contract::StatusCode;

    fn sample_report() -> DiagnosticReport {
        DiagnosticReport {
            version: "v4.0.0-alpha.1".to_string(),
            timestamp_utc: "2026-04-01T12:00:00Z".to_string(),
            os_version: "10.0.226.100".to_string(),
            firmware_mode: "UEFI".to_string(),
            is_admin: true,
            gpus: vec![GpuReportEntry {
                name: "CMP 40HX".to_string(),
                vendor_id: 0x10DE,
                device_id: 0x1F0B,
                bdf: "0000:01:00.0".to_string(),
                profile_name: Some("CMP 40HX".to_string()),
                driver_version: Some("31.0.15.5186".to_string()),
                vbios_version: Some("90.06.45.00".to_string()),
            }],
            pcie_links: vec![PcieLinkEntry {
                role: "GPU".to_string(),
                bdf: "0000:01:00.0".to_string(),
                current_speed: 2,
                current_width: 16,
                max_speed: 3,
                max_width: 16,
                tls: 2,
                mrrs_bytes: 512,
                aspm: 0,
            }],
            mmio_shadow_regs: (0..8)
                .map(|i| MmioRegReport {
                    name: format!("REG_{i}"),
                    offset: 0x8841C + i * 4,
                    value: Some(if i == 1 {
                        0xBADF_0001
                    } else {
                        0x100 + i as u32
                    }),
                    priv_masked: i == 1,
                    error: None,
                })
                .collect(),
            compute: ComputeReportSummary {
                applicable: true,
                ss0: Some(0x8888_8888),
                ss1: Some(0x0000_0001),
                unlocked: Some(true),
                verdict: "UNLOCKED".to_string(),
            },
            gsp: GspReportSummary {
                applicable: true,
                class_subkey: Some("0001".to_string()),
                enable_gpu_firmware: Some(1),
                enabled: true,
            },
            efi_esp: EfiEspSummary {
                esp_mounted: true,
                efi_present: true,
                boot_bak_present: true,
                gen3_cfg: Some("0".to_string()),
                boot_entry_present: true,
                secure_boot_on: false,
                test_signing_on: false,
            },
            gen2_status: Some(StatusContract {
                status_code: StatusCode::Gen2Success,
                speed_current: 2,
                width_current: 16,
                tls_target: 2,
                ..StatusContract::default()
            }),
            gen3_status: Some("disabled".to_string()),
            csm_status: Some("n/a".to_string()),
            riot_status: Some("ready".to_string()),
            rebar_status: Some("disabled".to_string()),
            scheduled_tasks: vec![TaskReportEntry {
                name: "CMPUnlock_AutoStart".to_string(),
                exists: true,
                state: Some("Ready".to_string()),
                last_result: Some("0".to_string()),
            }],
            notes: vec![r"log=C:\Users\Alice\cmp.log host=LAB-PC ip=192.168.1.50".to_string()],
            error_codes: vec!["NONE".to_string()],
        }
    }

    #[test]
    fn export_report_offline_writes_redacted_txt_and_json() {
        let tmp = tempfile::tempdir().unwrap();
        let report = sample_report();
        let ctx = RedactionContext::new(["Alice"], ["LAB-PC"]);

        let exported = export_report_offline(tmp.path(), &report, &ctx).unwrap();
        assert!(exported.txt_path.is_file());
        assert!(exported.json_path.is_file());

        let txt = fs::read_to_string(&exported.txt_path).unwrap();
        assert!(txt.contains("driver_version: 31.0.15.5186"));
        assert!(txt.contains("os_version: 10.0.226.100"));
        assert!(txt.contains("vbios_version: 90.06.45.00"));
        assert!(txt.contains("SS0=0x88888888"));
        assert!(txt.contains("[PRIV_MASKED]"));
        assert!(txt.contains(r"C:\Users\<REDACTED>\cmp.log"));
        assert!(txt.contains("host=<HOST>"));
        assert!(txt.contains("ip=<IP>"));
        assert!(!txt.contains("192.168.1.50"));

        let raw_json = fs::read_to_string(&exported.json_path).unwrap();
        let parsed: DiagnosticReport = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed.mmio_shadow_regs.len(), 8);
        assert_eq!(
            parsed.gpus[0].driver_version.as_deref(),
            Some("31.0.15.5186")
        );
        assert_eq!(parsed.os_version, "10.0.226.100");
        assert_eq!(parsed.gpus[0].vbios_version.as_deref(), Some("90.06.45.00"));
        assert!(!raw_json.contains("Alice"));
        assert!(!raw_json.contains("LAB-PC"));
        assert!(!raw_json.contains("192.168.1.50"));
    }
}
