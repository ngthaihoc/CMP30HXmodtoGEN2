use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::error::{CmpError, CmpResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegHive {
    LocalMachine,
    CurrentUser,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub status_code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn success(&self) -> bool {
        self.status_code == 0
    }

    pub fn combined(&self) -> String {
        if self.stderr.is_empty() {
            self.stdout.clone()
        } else if self.stdout.is_empty() {
            self.stderr.clone()
        } else {
            format!("{}\n{}", self.stdout, self.stderr)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathConfig {
    pub program_data: PathBuf,
    pub program_files: PathBuf,
    pub system_root: PathBuf,
    pub local_app_data: PathBuf,
}

impl PathConfig {
    pub fn from_env() -> Self {
        let program_data = std::env::var_os("ProgramData")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        let program_files = std::env::var_os("ProgramFiles")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
        let system_root = std::env::var_os("SystemRoot")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| program_data.join("LocalAppData"));
        Self {
            program_data,
            program_files,
            system_root,
            local_app_data,
        }
    }

    pub fn cmp_data_dir(&self) -> PathBuf {
        self.program_data.join("40HXUnlock")
    }

    pub fn cmp_install_dir(&self) -> PathBuf {
        self.program_files.join("CMP Unlock")
    }

    pub fn cmp_installed_exe(&self) -> PathBuf {
        self.cmp_install_dir().join("CMPUnlock.exe")
    }

    pub fn legacy_install_dir(&self) -> PathBuf {
        self.program_files.join("40HXUnlock")
    }

    pub fn drivers_dir(&self) -> PathBuf {
        self.system_root.join("System32").join("drivers")
    }

    pub fn fonts_dir(&self) -> PathBuf {
        self.system_root.join("Fonts")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Stopped,
    Running,
    Other(u32),
}

/// Abstract registry access so hardware/policy/recovery code runs 100% under mock tests.
pub trait RegistryStore: Send + Sync {
    fn get_dword(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<Option<u32>>;
    fn set_dword(&self, hive: RegHive, path: &str, name: &str, value: u32) -> CmpResult<()>;
    fn get_string(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<Option<String>>;
    fn set_string(&self, hive: RegHive, path: &str, name: &str, value: &str) -> CmpResult<()>;
    fn delete_value(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<bool>;
    fn delete_key(&self, hive: RegHive, path: &str) -> CmpResult<bool>;
    fn key_exists(&self, hive: RegHive, path: &str) -> CmpResult<bool>;
    fn enum_subkeys(&self, hive: RegHive, path: &str) -> CmpResult<Vec<String>>;
}

/// Abstract subprocess runner (schtasks, bcdedit, pnputil, mountvol, powercfg, mbr2gpt...).
pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput>;
}

/// Abstract HTTP GET client (used exclusively by non-intrusive update check).
pub trait HttpClient: Send + Sync {
    fn get(&self, url: &str, timeout_ms: u64) -> CmpResult<HttpResponse>;
}

/// Abstract EFI System Partition mounter.
pub trait EspMounter: Send + Sync {
    fn mount(&self) -> Option<PathBuf>;
    fn unmount(&self, mount_point: &Path);
}

/// Abstract Windows SCM driver service controller.
pub trait ServiceControl: Send + Sync {
    fn query_state(&self, name: &str) -> CmpResult<Option<ServiceState>>;
    fn create_or_update(&self, name: &str, display_name: &str, binary_path: &Path)
        -> CmpResult<()>;
    fn start(&self, name: &str) -> CmpResult<()>;
    fn stop(&self, name: &str) -> CmpResult<()>;
    fn delete(&self, name: &str) -> CmpResult<()>;
}

/// In-memory registry store for deterministic unit/integration tests.
#[derive(Default)]
pub struct MemoryRegistryStore {
    inner: Mutex<MemoryRegistryInner>,
}

#[derive(Default)]
struct MemoryRegistryInner {
    dwords: BTreeMap<(RegHive, String, String), u32>,
    strings: BTreeMap<(RegHive, String, String), String>,
    keys: BTreeMap<(RegHive, String), ()>,
}

impl MemoryRegistryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn norm(path: &str) -> String {
        path.trim_matches('\\').to_ascii_lowercase()
    }

    fn norm_name(name: &str) -> String {
        name.to_ascii_lowercase()
    }

    fn record_key(inner: &mut MemoryRegistryInner, hive: RegHive, norm_path: &str) {
        inner.keys.insert((hive, norm_path.to_string()), ());
        let mut current = norm_path;
        while let Some(pos) = current.rfind('\\') {
            current = &current[..pos];
            inner.keys.insert((hive, current.to_string()), ());
        }
    }

    pub fn insert_key(&self, hive: RegHive, path: &str) {
        let mut inner = self.inner.lock().unwrap();
        let norm = Self::norm(path);
        Self::record_key(&mut inner, hive, &norm);
    }

    /// Preserves original casing of subkey names via an extra lookup helper.
    pub fn snapshot_dwords(&self) -> Vec<(RegHive, String, String, u32)> {
        let inner = self.inner.lock().unwrap();
        inner
            .dwords
            .iter()
            .map(|((h, p, n), v)| (*h, p.clone(), n.clone(), *v))
            .collect()
    }
}

impl RegistryStore for MemoryRegistryStore {
    fn get_dword(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<Option<u32>> {
        let inner = self.inner.lock().unwrap();
        Ok(inner
            .dwords
            .get(&(hive, Self::norm(path), Self::norm_name(name)))
            .copied())
    }

    fn set_dword(&self, hive: RegHive, path: &str, name: &str, value: u32) -> CmpResult<()> {
        let mut inner = self.inner.lock().unwrap();
        let p = Self::norm(path);
        Self::record_key(&mut inner, hive, &p);
        inner.dwords.insert((hive, p, Self::norm_name(name)), value);
        Ok(())
    }

    fn get_string(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<Option<String>> {
        let inner = self.inner.lock().unwrap();
        Ok(inner
            .strings
            .get(&(hive, Self::norm(path), Self::norm_name(name)))
            .cloned())
    }

    fn set_string(&self, hive: RegHive, path: &str, name: &str, value: &str) -> CmpResult<()> {
        let mut inner = self.inner.lock().unwrap();
        let p = Self::norm(path);
        Self::record_key(&mut inner, hive, &p);
        inner
            .strings
            .insert((hive, p, Self::norm_name(name)), value.to_string());
        Ok(())
    }

    fn delete_value(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<bool> {
        let mut inner = self.inner.lock().unwrap();
        let key = (hive, Self::norm(path), Self::norm_name(name));
        let d = inner.dwords.remove(&key).is_some();
        let s = inner.strings.remove(&key).is_some();
        Ok(d || s)
    }

    fn delete_key(&self, hive: RegHive, path: &str) -> CmpResult<bool> {
        let mut inner = self.inner.lock().unwrap();
        let p = Self::norm(path);
        let prefix = format!("{p}\\");
        let removed_key = inner.keys.remove(&(hive, p.clone())).is_some();
        let keys_to_drop: Vec<_> = inner
            .keys
            .keys()
            .filter(|(h, k)| *h == hive && k.starts_with(&prefix))
            .cloned()
            .collect();
        for k in &keys_to_drop {
            inner.keys.remove(k);
        }
        inner
            .dwords
            .retain(|(h, k, _), _| !(*h == hive && (k == &p || k.starts_with(&prefix))));
        inner
            .strings
            .retain(|(h, k, _), _| !(*h == hive && (k == &p || k.starts_with(&prefix))));
        Ok(removed_key || !keys_to_drop.is_empty())
    }

    fn key_exists(&self, hive: RegHive, path: &str) -> CmpResult<bool> {
        let inner = self.inner.lock().unwrap();
        Ok(inner.keys.contains_key(&(hive, Self::norm(path))))
    }

    fn enum_subkeys(&self, hive: RegHive, path: &str) -> CmpResult<Vec<String>> {
        let inner = self.inner.lock().unwrap();
        let p = Self::norm(path);
        let prefix = format!("{p}\\");
        let mut out = BTreeMap::new();
        for (h, k) in inner.keys.keys() {
            if *h == hive && k.starts_with(&prefix) {
                let rest = &k[prefix.len()..];
                let child = rest.split('\\').next().unwrap_or("");
                if !child.is_empty() {
                    out.insert(child.to_string(), ());
                }
            }
        }
        Ok(out.into_keys().collect())
    }
}

/// Scriptable mock command runner that records every call for assertions.
#[derive(Default)]
pub struct MockCommandRunner {
    calls: Mutex<Vec<(String, Vec<String>)>>,
    responses: Mutex<BTreeMap<String, CommandOutput>>,
}

impl MockCommandRunner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_response(&self, program: &str, args: &[&str], output: CommandOutput) {
        let key = Self::key(program, args);
        self.responses.lock().unwrap().insert(key, output);
    }

    pub fn calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.lock().unwrap().clone()
    }

    fn key(program: &str, args: &[&str]) -> String {
        format!("{} {}", program.to_ascii_lowercase(), args.join(" "))
    }
}

impl CommandRunner for MockCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
        self.calls.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        let key = Self::key(program, args);
        if let Some(resp) = self.responses.lock().unwrap().get(&key).cloned() {
            return Ok(resp);
        }
        Err(CmpError::Command {
            program: program.to_string(),
            message: format!("unmocked command: {key}"),
        })
    }
}

/// Mock ESP mounter backed by a caller-owned temp directory.
pub struct MockEspMounter {
    root: Option<PathBuf>,
    unmounted: Mutex<usize>,
}

impl MockEspMounter {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self {
            root,
            unmounted: Mutex::new(0),
        }
    }

    pub fn unmount_count(&self) -> usize {
        *self.unmounted.lock().unwrap()
    }
}

impl EspMounter for MockEspMounter {
    fn mount(&self) -> Option<PathBuf> {
        self.root.clone()
    }

    fn unmount(&self, _mount_point: &Path) {
        *self.unmounted.lock().unwrap() += 1;
    }
}

/// Returns current Unix timestamp in nanoseconds (0 if clock precedes epoch).
pub fn unix_now_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Formats a UTC Unix timestamp in seconds using Howard Hinnant's civil date algorithm.
fn format_unix_utc(secs: i64, sep: char, suffix: &str) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}{sep}{hour:02}:{minute:02}:{second:02}{suffix}")
}

/// Returns the current UTC timestamp in RFC3339 format (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn utc_now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_unix_utc(secs, 'T', "Z")
}

/// Returns the current UTC timestamp in readable log format (`YYYY-MM-DD HH:MM:SS`).
pub fn utc_now_display() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_unix_utc(secs, ' ', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_output_success_and_combined() {
        let out_only = CommandOutput {
            status_code: 0,
            stdout: "hello".to_string(),
            stderr: String::new(),
        };
        assert!(out_only.success());
        assert_eq!(out_only.combined(), "hello");

        let err_only = CommandOutput {
            status_code: 2,
            stdout: String::new(),
            stderr: "boom".to_string(),
        };
        assert!(!err_only.success());
        assert_eq!(err_only.combined(), "boom");

        let both = CommandOutput {
            status_code: 1,
            stdout: "out".to_string(),
            stderr: "err".to_string(),
        };
        assert!(!both.success());
        assert_eq!(both.combined(), "out\nerr");
    }

    #[test]
    fn path_config_helpers_and_from_env() {
        let cfg = PathConfig {
            program_data: PathBuf::from("pd"),
            program_files: PathBuf::from("pf"),
            system_root: PathBuf::from("win"),
            local_app_data: PathBuf::from("lad"),
        };
        assert_eq!(cfg.cmp_data_dir(), PathBuf::from("pd").join("40HXUnlock"));
        assert_eq!(
            cfg.cmp_install_dir(),
            PathBuf::from("pf").join("CMP Unlock")
        );
        assert_eq!(
            cfg.cmp_installed_exe(),
            PathBuf::from("pf").join("CMP Unlock").join("CMPUnlock.exe")
        );
        assert_eq!(
            cfg.legacy_install_dir(),
            PathBuf::from("pf").join("40HXUnlock")
        );
        assert_eq!(
            cfg.drivers_dir(),
            PathBuf::from("win").join("System32").join("drivers")
        );
        assert_eq!(cfg.fonts_dir(), PathBuf::from("win").join("Fonts"));

        let env_cfg = PathConfig::from_env();
        assert!(!env_cfg.program_data.as_os_str().is_empty());
        assert!(!env_cfg.program_files.as_os_str().is_empty());
        assert!(!env_cfg.system_root.as_os_str().is_empty());
        assert!(!env_cfg.local_app_data.as_os_str().is_empty());
    }

    #[test]
    fn memory_registry_store_crud_and_subkeys() {
        let reg = MemoryRegistryStore::new();
        reg.insert_key(RegHive::LocalMachine, r"\SOFTWARE\Root\Empty\");
        assert!(reg
            .key_exists(RegHive::LocalMachine, r"software\root")
            .unwrap());
        assert!(!reg
            .key_exists(RegHive::CurrentUser, r"software\root")
            .unwrap());

        reg.set_dword(RegHive::LocalMachine, r"SOFTWARE\Root\ChildA", "Val", 42)
            .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            r"SOFTWARE\Root\ChildB\GrandChild",
            "Name",
            "CMP",
        )
        .unwrap();
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, r"software\root\childa", "val")
                .unwrap(),
            Some(42)
        );
        assert_eq!(
            reg.get_string(
                RegHive::LocalMachine,
                r"software\root\childb\grandchild",
                "name"
            )
            .unwrap(),
            Some("CMP".to_string())
        );
        assert_eq!(reg.snapshot_dwords().len(), 1);
        assert_eq!(
            reg.enum_subkeys(RegHive::LocalMachine, r"SOFTWARE\Root")
                .unwrap(),
            vec!["childa", "childb", "empty"]
        );
        assert!(reg
            .delete_value(RegHive::LocalMachine, r"SOFTWARE\Root\ChildA", "VAL")
            .unwrap());
        assert!(!reg
            .delete_value(RegHive::LocalMachine, r"SOFTWARE\Root\ChildA", "VAL")
            .unwrap());
        assert!(reg
            .delete_key(RegHive::LocalMachine, r"SOFTWARE\Root\ChildB")
            .unwrap());
        assert!(!reg
            .delete_key(RegHive::LocalMachine, r"SOFTWARE\Root\Missing")
            .unwrap());
        assert!(!reg
            .key_exists(RegHive::LocalMachine, r"SOFTWARE\Root\ChildB\GrandChild")
            .unwrap());
    }

    #[test]
    fn mock_command_runner_and_esp_mounter() {
        let cmd = MockCommandRunner::new();
        cmd.set_response(
            "Tool.exe",
            &["--flag"],
            CommandOutput {
                status_code: 0,
                stdout: "ok".to_string(),
                stderr: String::new(),
            },
        );
        let out = cmd.run("tool.exe", &["--flag"]).unwrap();
        assert!(out.success());
        let err = cmd.run("tool.exe", &["--missing"]).unwrap_err();
        assert!(matches!(err, CmpError::Command { .. }));
        assert_eq!(cmd.calls().len(), 2);

        let esp = MockEspMounter::new(Some(PathBuf::from("esp")));
        let p = esp.mount().unwrap();
        esp.unmount(&p);
        assert_eq!(esp.unmount_count(), 1);
        assert!(MockEspMounter::new(None).mount().is_none());
    }

    #[test]
    fn unix_time_and_utc_formatting() {
        assert!(unix_now_nanos() > 0);
        assert_eq!(format_unix_utc(0, 'T', "Z"), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_unix_utc(1_709_251_199, ' ', ""),
            "2024-02-29 23:59:59"
        );
        assert_eq!(
            format_unix_utc(951_782_400, 'T', "Z"),
            "2000-02-29T00:00:00Z"
        );
        assert_eq!(format_unix_utc(-1, 'T', "Z"), "1969-12-31T23:59:59Z");
        assert_eq!(
            format_unix_utc(-62_167_219_200, 'T', "Z"),
            "0000-01-01T00:00:00Z"
        );

        let rfc = utc_now_rfc3339();
        assert_eq!(rfc.len(), 20);
        assert!(rfc.ends_with('Z'));
        assert_eq!(&rfc[10..11], "T");

        let disp = utc_now_display();
        assert_eq!(disp.len(), 19);
        assert_eq!(&disp[10..11], " ");
    }
}
