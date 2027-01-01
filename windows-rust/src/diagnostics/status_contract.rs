use std::fmt;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::CmpResult;
use crate::platform::{utc_now_display, utc_now_rfc3339, PathConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusCode {
    Gen2Success,
    Gen2Skipped,
    Gen1Stuck,
    Gen2HardwareLimit,
    DrvFail,
    NoGpu,
    #[default]
    Unknown,
}

impl StatusCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gen2Success => "GEN2_SUCCESS",
            Self::Gen2Skipped => "GEN2_SKIPPED",
            Self::Gen1Stuck => "GEN1_STUCK",
            Self::Gen2HardwareLimit => "GEN2_HARDWARE_LIMIT",
            Self::DrvFail => "DRV_FAIL",
            Self::NoGpu => "NO_GPU",
            Self::Unknown => "UNKNOWN",
        }
    }

    pub fn parse_code(raw: &str) -> Self {
        match raw.trim() {
            "GEN2_SUCCESS" => Self::Gen2Success,
            "GEN2_SKIPPED" => Self::Gen2Skipped,
            "GEN1_STUCK" => Self::Gen1Stuck,
            "GEN2_HARDWARE_LIMIT" => Self::Gen2HardwareLimit,
            "DRV_FAIL" => Self::DrvFail,
            "NO_GPU" => Self::NoGpu,
            _ => Self::Unknown,
        }
    }
}

impl fmt::Display for StatusCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Typed status contract shared between the unlock engine, CLI, and GUI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusContract {
    pub status_code: StatusCode,
    pub speed_current: u32,
    pub width_current: u32,
    pub tls_target: u32,
    pub error_code: String,
    pub details: Vec<String>,
    pub device_id: u16,
    pub mrrs: u32,
    pub observed_at: Option<String>,
}

impl Default for StatusContract {
    fn default() -> Self {
        Self {
            status_code: StatusCode::Unknown,
            speed_current: 0,
            width_current: 0,
            tls_target: 0,
            error_code: "NONE".to_string(),
            details: Vec::new(),
            device_id: 0,
            mrrs: 0,
            observed_at: None,
        }
    }
}

/// Interpreted link evidence from the last recorded run (not a live hardware probe).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LinkState {
    pub configured: bool,
    pub speed: u32,
    pub width: u32,
    pub mrrs: u32,
    pub throughput_mbs: u32,
    pub observed_at: Option<String>,
}

impl StatusContract {
    /// Mirrors `40hxcore/status.go` LinkState interpretation, keeping `0` for unknown fields.
    pub fn link_state(&self, device_id: u16) -> LinkState {
        if (self.device_id != 0 && self.device_id != device_id)
            || matches!(
                self.status_code,
                StatusCode::Unknown | StatusCode::NoGpu | StatusCode::Gen2Skipped
            )
        {
            return LinkState::default();
        }

        let speed = if self.speed_current <= 6 {
            self.speed_current
        } else {
            0
        };
        let width = if self.width_current <= 16 {
            self.width_current
        } else {
            0
        };
        let mrrs = if (128..=4096).contains(&self.mrrs) && self.mrrs.is_power_of_two() {
            self.mrrs
        } else {
            0
        };
        let configured = self.status_code == StatusCode::Gen2Success
            && ((2..=6).contains(&self.tls_target) || speed >= 2);
        // One-way theoretical bandwidth after 8b/10b encoding (Gen1/Gen2 only).
        let throughput_mbs = if speed == 1 || speed == 2 {
            250 * speed * width
        } else {
            0
        };

        LinkState {
            configured,
            speed,
            width,
            mrrs,
            throughput_mbs,
            observed_at: self.observed_at.clone(),
        }
    }
}

pub fn format_status(c: &StatusContract) -> String {
    let mut out = String::new();
    out.push_str(&format!("STATUS_CODE={}\n", c.status_code.as_str()));
    out.push_str(&format!("SPEED_CURRENT={}\n", c.speed_current));
    out.push_str(&format!("WIDTH_CURRENT={}\n", c.width_current));
    out.push_str(&format!("TLS_TARGET={}\n", c.tls_target));
    let err_code = if c.error_code.is_empty() {
        "NONE"
    } else {
        c.error_code.as_str()
    };
    out.push_str(&format!("ERROR_CODE={err_code}\n"));
    if c.device_id != 0 {
        out.push_str(&format!("DEVICE_ID={:04X}\n", c.device_id));
    }
    if c.mrrs != 0 {
        out.push_str(&format!("MRRS_BYTES={}\n", c.mrrs));
    }
    if let Some(ts) = &c.observed_at {
        out.push_str(&format!("OBSERVED_AT={ts}\n"));
    }

    let now_utc = utc_now_display();
    out.push_str(&format!("==== 40HX Gen2 Ket qua {now_utc} UTC ====\n"));
    for detail in &c.details {
        out.push_str(detail);
        out.push('\n');
    }
    out
}

pub fn parse_status(content: &str) -> StatusContract {
    let mut res = StatusContract::default();
    let mut has_header = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(val) = line.strip_prefix("STATUS_CODE=") {
            has_header = true;
            res.status_code = StatusCode::parse_code(val);
        } else if let Some(val) = line.strip_prefix("SPEED_CURRENT=") {
            if let Ok(v) = val.parse::<u32>() {
                res.speed_current = v;
            }
        } else if let Some(val) = line.strip_prefix("WIDTH_CURRENT=") {
            if let Ok(v) = val.parse::<u32>() {
                res.width_current = v;
            }
        } else if let Some(val) = line.strip_prefix("TLS_TARGET=") {
            if let Ok(v) = val.parse::<u32>() {
                res.tls_target = v;
            }
        } else if let Some(val) = line.strip_prefix("ERROR_CODE=") {
            res.error_code = val.to_string();
        } else if let Some(val) = line.strip_prefix("DEVICE_ID=") {
            res.device_id = u16::from_str_radix(val, 16).unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("MRRS_BYTES=") {
            res.mrrs = val.parse::<u32>().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("OBSERVED_AT=") {
            let trimmed = val.trim();
            res.observed_at = (!trimmed.is_empty()).then(|| trimmed.to_string());
        } else {
            res.details.push(line.to_string());
        }
    }

    // Legacy free-text fallback applies strictly when no STATUS_CODE= header exists.
    if !has_header {
        let low = content.to_lowercase();
        if low.contains("winring0")
            || low.contains("throttlestop")
            || low.contains("loi 5")
            || low.contains("error 5")
            || low.contains("error_access_denied")
        {
            res.status_code = StatusCode::DrvFail;
            res.error_code = "ACCESS_DENIED_OR_DRIVER_BLOCKED".to_string();
        } else if low.contains("khong tim thay")
            || low.contains("not found")
            || low.contains("bus pci")
        {
            res.status_code = StatusCode::NoGpu;
            res.error_code = "GPU_NOT_FOUND".to_string();
        } else if low.contains("da dat muc tieu gen2 thanh cong")
            || low.contains("đã đạt mục tiêu gen2 thành công")
        {
            res.status_code = StatusCode::Gen2Success;
            res.speed_current = 2;
        } else if low.contains("gpu tls=gen1")
            || low.contains("chua dat")
            || low.contains("chưa đạt")
        {
            res.status_code = StatusCode::Gen1Stuck;
            res.speed_current = 1;
        } else if content
            .lines()
            .any(|line| matches!(line.trim(), "TLS=Gen2" | "GPU TLS=Gen2"))
        {
            res.status_code = StatusCode::Gen2Success;
            res.tls_target = 2;
        }
    }

    res
}

pub fn gen2_status_path(paths: &PathConfig) -> PathBuf {
    paths.cmp_data_dir().join("gen2_status.txt")
}

pub fn write_structured_gen2_status(
    paths: &PathConfig,
    contract: &StatusContract,
) -> CmpResult<PathBuf> {
    let mut normalized = contract.clone();
    if normalized.observed_at.is_none() {
        normalized.observed_at = Some(utc_now_rfc3339());
    }
    let path = gen2_status_path(paths);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, format_status(&normalized))?;
    Ok(path)
}

pub fn read_structured_gen2_status(paths: &PathConfig) -> StatusContract {
    let content = fs::read_to_string(gen2_status_path(paths)).unwrap_or_default();
    parse_status(&content)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_paths(base: &std::path::Path) -> PathConfig {
        PathConfig {
            program_data: base.join("ProgramData"),
            program_files: base.join("ProgramFiles"),
            system_root: base.join("Windows"),
            local_app_data: base.join("LocalAppData"),
        }
    }

    #[test]
    fn format_and_parse_roundtrip() {
        let ts = "2026-04-01T10:20:30Z".to_string();
        let original = StatusContract {
            status_code: StatusCode::Gen2Success,
            speed_current: 2,
            width_current: 16,
            tls_target: 2,
            error_code: "NONE".to_string(),
            details: vec!["Link stable at Gen2 x16".to_string()],
            device_id: 0x1F0B,
            mrrs: 512,
            observed_at: Some(ts.clone()),
        };
        let encoded = format_status(&original);
        assert!(encoded.contains("STATUS_CODE=GEN2_SUCCESS\n"));
        assert!(encoded.contains("DEVICE_ID=1F0B\n"));
        assert!(encoded.contains("MRRS_BYTES=512\n"));

        let parsed = parse_status(&encoded);
        assert_eq!(parsed.status_code, StatusCode::Gen2Success);
        assert_eq!(parsed.speed_current, 2);
        assert_eq!(parsed.width_current, 16);
        assert_eq!(parsed.tls_target, 2);
        assert_eq!(parsed.error_code, "NONE");
        assert_eq!(parsed.device_id, 0x1F0B);
        assert_eq!(parsed.mrrs, 512);
        assert_eq!(parsed.observed_at, Some(ts));
        assert!(parsed
            .details
            .iter()
            .any(|d| d == "Link stable at Gen2 x16"));
    }

    #[test]
    fn parse_status_legacy_fallback_and_header_precedence() {
        let drv = parse_status("WinRing0 error 5 access denied");
        assert_eq!(drv.status_code, StatusCode::DrvFail);
        assert_eq!(drv.error_code, "ACCESS_DENIED_OR_DRIVER_BLOCKED");

        let no_gpu = parse_status("Khong tim thay GPU tren bus PCI");
        assert_eq!(no_gpu.status_code, StatusCode::NoGpu);
        assert_eq!(no_gpu.error_code, "GPU_NOT_FOUND");

        let ok_vi = parse_status("Đã đạt mục tiêu Gen2 thành công");
        assert_eq!(ok_vi.status_code, StatusCode::Gen2Success);
        assert_eq!(ok_vi.speed_current, 2);

        let tls = parse_status("TLS=Gen2");
        assert_eq!(tls.status_code, StatusCode::Gen2Success);
        assert_eq!(tls.tls_target, 2);

        let stuck = parse_status("GPU TLS=Gen1 chua dat");
        assert_eq!(stuck.status_code, StatusCode::Gen1Stuck);
        assert_eq!(stuck.speed_current, 1);

        let report =
            parse_status("Gen2 chưa đạt: Vẫn đang ở Gen1 x16 (GPU TLS=Gen1, Root TLS=Gen2)");
        assert_eq!(report.status_code, StatusCode::Gen1Stuck);
        assert_eq!(
            parse_status("Root TLS=Gen2").status_code,
            StatusCode::Unknown
        );
        assert_eq!(
            parse_status("GPU TLS=Gen2").status_code,
            StatusCode::Gen2Success
        );
        let header_wins = parse_status("STATUS_CODE=GEN1_STUCK\nWinRing0 error 5");
        assert_eq!(header_wins.status_code, StatusCode::Gen1Stuck);

        let unknown = parse_status("STATUS_CODE=BOGUS_CODE\n");
        assert_eq!(unknown.status_code, StatusCode::Unknown);
    }

    #[test]
    fn link_state_bandwidth_and_validation() {
        let c = StatusContract {
            status_code: StatusCode::Gen2Success,
            speed_current: 2,
            width_current: 16,
            tls_target: 2,
            device_id: 0x2189,
            mrrs: 512,
            ..StatusContract::default()
        };
        let s = c.link_state(0x2189);
        assert!(s.configured);
        assert_eq!(s.throughput_mbs, 8000);
        assert_eq!(s.mrrs, 512);

        // Wrong device ID yields empty LinkState.
        assert_eq!(c.link_state(0x1F0B), LinkState::default());

        // Gen1 throughput = 250 * 1 * 8 = 2000 MB/s.
        let gen1 = StatusContract {
            status_code: StatusCode::Gen1Stuck,
            speed_current: 1,
            width_current: 8,
            mrrs: 300, // not power of 2 -> cleared to 0
            ..StatusContract::default()
        };
        let s1 = gen1.link_state(0x2189);
        assert!(!s1.configured);
        assert_eq!(s1.throughput_mbs, 2000);
        assert_eq!(s1.mrrs, 0);

        // Gen3 does not use 250 * speed * width (8b/10b formula applies strictly to Gen1/Gen2).
        let gen3 = StatusContract {
            status_code: StatusCode::Gen2Success,
            speed_current: 3,
            width_current: 16,
            tls_target: 3,
            ..StatusContract::default()
        };
        let s3 = gen3.link_state(0x1F0B);
        assert!(s3.configured);
        assert_eq!(s3.throughput_mbs, 0);
        assert_eq!(
            StatusContract {
                status_code: StatusCode::Gen2Skipped,
                speed_current: 2,
                width_current: 16,
                ..StatusContract::default()
            }
            .link_state(0x1F0B),
            LinkState::default()
        );
    }

    #[test]
    fn write_and_read_structured_status_under_cmp_data_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        assert_eq!(
            read_structured_gen2_status(&paths).status_code,
            StatusCode::Unknown
        );

        let c = StatusContract {
            status_code: StatusCode::Gen2HardwareLimit,
            speed_current: 1,
            width_current: 16,
            tls_target: 2,
            error_code: "HW_LIMIT".to_string(),
            device_id: 0x2189,
            mrrs: 256,
            ..StatusContract::default()
        };
        let written = write_structured_gen2_status(&paths, &c).unwrap();
        assert_eq!(written, gen2_status_path(&paths));

        let loaded = read_structured_gen2_status(&paths);
        assert_eq!(loaded.status_code, StatusCode::Gen2HardwareLimit);
        assert_eq!(loaded.error_code, "HW_LIMIT");
        assert!(loaded.observed_at.is_some());
    }
}
