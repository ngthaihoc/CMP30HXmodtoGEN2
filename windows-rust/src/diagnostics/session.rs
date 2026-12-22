use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::diagnostics::status_contract::StatusCode;
use crate::error::CmpResult;
use crate::platform::{unix_now_nanos, utc_now_rfc3339, PathConfig};

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagSession {
    pub session_id: String,
    pub started_utc: String,
    pub finished_utc: String,
    pub tool_name: String,
    pub tool_version: String,
    pub run_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub last_step: String,
    pub exit_code: i32,
    pub status_code: String,
    pub error_code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_error: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub log_paths: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_file: Option<String>,
}

fn new_session_uuid() -> String {
    let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = unix_now_nanos();
    let pid = std::process::id();
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hasher.update(seq.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    let digest = hasher.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&digest[..16]);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn utc_now_str() -> String {
    utc_now_rfc3339()
}

pub fn diag_root_dir(paths: &PathConfig) -> PathBuf {
    paths.cmp_data_dir().join("diagnostics")
}

/// Rotates an existing non-empty log file to `<path>.prev` before opening a fresh log file.
pub fn rotate_and_open_log(path: &Path) -> CmpResult<(File, Option<PathBuf>)> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut prev_path = None;
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_file() && meta.len() > 0 {
            let mut prev_os = path.as_os_str().to_os_string();
            prev_os.push(".prev");
            let cand_prev = PathBuf::from(prev_os);
            let _ = fs::remove_file(&cand_prev);
            if fs::rename(path, &cand_prev).is_ok() {
                prev_path = Some(cand_prev);
            } else if let Ok(raw) = fs::read(path) {
                if fs::write(&cand_prev, raw).is_ok() {
                    prev_path = Some(cand_prev);
                }
            }
        }
    }
    let file = File::create(path)?;
    Ok((file, prev_path))
}

impl DiagSession {
    pub fn new(tool_name: &str, tool_version: &str, run_mode: &str) -> Self {
        let mode = match run_mode.trim().to_ascii_lowercase().as_str() {
            "gui" => "gui",
            "web" => "web",
            "cli" => "cli",
            "batch" => "batch",
            "system" => "system",
            _ => "cli",
        };
        Self {
            session_id: new_session_uuid(),
            started_utc: utc_now_str(),
            finished_utc: String::new(),
            tool_name: tool_name.to_string(),
            tool_version: tool_version.to_string(),
            run_mode: mode.to_string(),
            device_id: None,
            last_step: "init".to_string(),
            exit_code: 0,
            status_code: String::new(),
            error_code: String::new(),
            raw_error: None,
            log_paths: BTreeMap::new(),
            session_file: None,
        }
    }

    pub fn record_step(&mut self, step: &str) {
        let trimmed = step.trim();
        if !trimmed.is_empty() {
            self.last_step = trimmed.to_string();
        }
    }

    pub fn add_log_path(&mut self, key: &str, path: &Path) {
        let key = key.trim();
        if key.is_empty() || path.as_os_str().is_empty() {
            return;
        }
        let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.log_paths
            .insert(key.to_string(), resolved.display().to_string());
    }

    pub fn is_failure(&self) -> bool {
        if self.exit_code != 0 {
            return true;
        }
        let sc = self.status_code.trim().to_ascii_uppercase();
        !sc.is_empty()
            && sc != StatusCode::Gen2Success.as_str()
            && sc != StatusCode::Gen2Skipped.as_str()
            && sc != "OK"
            && sc != "UNINSTALLED"
    }

    /// Persists `<id>.json`, `latest_session.json`, and `pending_prompt.json` (only when `system` mode failed).
    pub fn save_outcome(
        &mut self,
        paths: &PathConfig,
        exit_code: i32,
        status_code: &str,
        error_code: &str,
        raw_error: &str,
    ) -> CmpResult<PathBuf> {
        self.finished_utc = utc_now_str();
        self.exit_code = exit_code;
        let sc = status_code.trim();
        self.status_code = if !sc.is_empty() {
            sc.to_string()
        } else if exit_code == 0 {
            StatusCode::Gen2Success.as_str().to_string()
        } else {
            "FAILED".to_string()
        };
        let ec = error_code.trim();
        self.error_code = if !ec.is_empty() {
            ec.to_string()
        } else if exit_code != 0 {
            "EXECUTION_FAILED".to_string()
        } else {
            "NONE".to_string()
        };
        let raw = raw_error.trim();
        self.raw_error = if raw.is_empty() {
            None
        } else {
            Some(raw.to_string())
        };

        let gen2_path = paths.cmp_data_dir().join("gen2_status.txt");
        if gen2_path.is_file() {
            self.add_log_path("gen2_status", &gen2_path);
        }
        let batch_path = paths.cmp_data_dir().join("cmp30hx_batch_status.txt");
        if batch_path.is_file() {
            self.add_log_path("batch_status", &batch_path);
        }

        let root = diag_root_dir(paths);
        let sess_dir = root.join("sessions");
        fs::create_dir_all(&sess_dir)?;
        let sess_file = sess_dir.join(format!("{}.json", self.session_id));
        self.session_file = Some(sess_file.display().to_string());

        let data = serde_json::to_vec_pretty(self)?;
        fs::write(&sess_file, &data)?;
        fs::write(root.join("latest_session.json"), &data)?;

        // Background SYSTEM failures only leave a local marker for the next interactive GUI launch.
        if self.is_failure() && self.run_mode == "system" {
            fs::write(root.join("pending_prompt.json"), &data)?;
        }
        Ok(sess_file)
    }
}

pub fn load_latest_session(paths: &PathConfig) -> CmpResult<Option<DiagSession>> {
    read_session_file(&diag_root_dir(paths).join("latest_session.json"))
}

pub fn read_pending_prompt(paths: &PathConfig) -> CmpResult<Option<DiagSession>> {
    read_session_file(&diag_root_dir(paths).join("pending_prompt.json"))
}

pub fn clear_pending_prompt(paths: &PathConfig) -> CmpResult<bool> {
    let path = diag_root_dir(paths).join("pending_prompt.json");
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn read_session_file(path: &Path) -> CmpResult<Option<DiagSession>> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let sess: DiagSession = serde_json::from_slice(&bytes)?;
    Ok(Some(sess))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn test_paths(base: &Path) -> PathConfig {
        PathConfig {
            program_data: base.join("ProgramData"),
            program_files: base.join("ProgramFiles"),
            system_root: base.join("Windows"),
            local_app_data: base.join("LocalAppData"),
        }
    }

    #[test]
    fn rotate_and_open_log_preserves_previous_run() {
        let tmp = tempfile::tempdir().unwrap();
        let log_path = tmp.path().join("logs").join("unlock.log");

        let (mut f1, prev1) = rotate_and_open_log(&log_path).unwrap();
        assert!(prev1.is_none());
        writeln!(f1, "run-1").unwrap();
        drop(f1);

        let (mut f2, prev2) = rotate_and_open_log(&log_path).unwrap();
        let prev2 = prev2.expect("non-empty previous log should rotate");
        assert_eq!(prev2, tmp.path().join("logs").join("unlock.log.prev"));
        assert_eq!(fs::read_to_string(&prev2).unwrap().trim(), "run-1");
        writeln!(f2, "run-2").unwrap();
        drop(f2);
        assert_eq!(fs::read_to_string(&log_path).unwrap().trim(), "run-2");
    }

    #[test]
    fn save_outcome_writes_session_latest_and_system_pending_prompt() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        fs::create_dir_all(paths.cmp_data_dir()).unwrap();
        fs::write(
            paths.cmp_data_dir().join("gen2_status.txt"),
            "STATUS_CODE=GEN1_STUCK\n",
        )
        .unwrap();

        // CLI failure must NOT create pending_prompt.json.
        let mut cli = DiagSession::new("CMPUnlock", "v4.0.0-alpha.1", "cli");
        cli.record_step("apply_gen2");
        let cli_path = cli
            .save_outcome(&paths, 1, "GEN1_STUCK", "RETRAIN_FAILED", "timeout")
            .unwrap();
        assert!(cli_path.is_file());
        assert!(read_pending_prompt(&paths).unwrap().is_none());
        assert_eq!(
            load_latest_session(&paths).unwrap().unwrap().session_id,
            cli.session_id
        );

        // SYSTEM failure writes pending_prompt.json and records gen2_status log path.
        let mut sys = DiagSession::new("CMPUnlock", "v4.0.0-alpha.1", "system");
        sys.record_step("startup_gen2");
        let sys_path = sys
            .save_outcome(&paths, 1, "", "", "access denied")
            .unwrap();
        assert!(sys_path.is_file());
        assert!(sys.log_paths.contains_key("gen2_status"));
        assert_eq!(sys.status_code, "FAILED");
        assert_eq!(sys.error_code, "EXECUTION_FAILED");

        let pending = read_pending_prompt(&paths)
            .unwrap()
            .expect("pending prompt expected");
        assert_eq!(pending.session_id, sys.session_id);
        assert!(clear_pending_prompt(&paths).unwrap());
        assert!(!clear_pending_prompt(&paths).unwrap());
        assert!(read_pending_prompt(&paths).unwrap().is_none());
    }

    #[test]
    fn save_outcome_defaults_and_non_failure_system_run() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let mut sys_ok = DiagSession::new("CMPUnlock", "v4.0.0-alpha.1", "system");
        sys_ok.save_outcome(&paths, 0, "", "", "").unwrap();
        assert!(!sys_ok.is_failure());
        assert_eq!(sys_ok.status_code, "GEN2_SUCCESS");
        assert_eq!(sys_ok.error_code, "NONE");
        assert!(read_pending_prompt(&paths).unwrap().is_none());

        let unknown_mode = DiagSession::new("CMPUnlock", "v4.0.0-alpha.1", "mystery");
        assert_eq!(unknown_mode.run_mode, "cli");
    }
}
