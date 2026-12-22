use std::path::{Path, PathBuf};

use crate::error::{CmpError, CmpResult};
use crate::platform::{
    CommandOutput, CommandRunner, EspMounter, RegHive, RegistryStore, ServiceControl, ServiceState,
};

const ESP_CANDIDATES: [&str; 7] = ["Y", "X", "W", "V", "U", "T", "S"];

/// Pure mount loop testable without touching real partitions or drive letters.
/// Never reuses a drive letter that already exists or holds an `\EFI` directory.
pub fn mount_esp_with(
    runner: &dyn CommandRunner,
    path_exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    for letter in ESP_CANDIDATES {
        let root = PathBuf::from(format!(r"{letter}:\"));
        let efi = PathBuf::from(format!(r"{letter}:\EFI"));
        if path_exists(&root) || path_exists(&efi) {
            continue;
        }
        let drive = format!("{letter}:");
        let Ok(out) = runner.run("mountvol.exe", &[&drive, "/S"]) else {
            continue;
        };
        if !out.success() {
            continue;
        }
        if path_exists(&efi) {
            return Some(root);
        }
        unmount_esp_with(runner, &root);
    }
    None
}

pub fn unmount_esp_with(runner: &dyn CommandRunner, mount_point: &Path) {
    let raw = mount_point.to_string_lossy();
    let trimmed = raw.trim().trim_end_matches('\\');
    if let Some(letter) = trimmed.chars().next() {
        if letter.is_ascii_alphabetic() {
            let drive = format!("{}:", letter.to_ascii_uppercase());
            let _ = runner.run("mountvol.exe", &[&drive, "/D"]);
        }
    }
}

/// Escapes command-line arguments and prevents infinite UAC re-elevation loops.
pub fn build_elevate_args(current_args: &[String], extra_args: &[&str]) -> CmpResult<String> {
    if current_args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("-elevated") || a.eq_ignore_ascii_case("--elevated"))
    {
        return Err(CmpError::AccessDenied(
            "UAC elevation loop detected (-elevated already set)".into(),
        ));
    }
    let mut parts = Vec::with_capacity(current_args.len() + extra_args.len() + 1);
    for arg in current_args {
        parts.push(escape_win_arg(arg));
    }
    for arg in extra_args {
        parts.push(escape_win_arg(arg));
    }
    parts.push("-elevated".to_string());
    Ok(parts.join(" "))
}

fn escape_win_arg(arg: &str) -> String {
    if arg.is_empty()
        || arg
            .chars()
            .any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"'))
    {
        format!("\"{}\"", arg.replace('"', "\\\""))
    } else {
        arg.to_string()
    }
}

/// Native Windows Registry store (`Win32_System_Registry`).
pub struct WinRegistryStore;

#[cfg(windows)]
mod win_reg {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW,
        RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_READ, KEY_WRITE,
        REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    };

    use super::*;

    struct OwnedHKey(HKEY);

    impl Drop for OwnedHKey {
        fn drop(&mut self) {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn root_hkey(hive: RegHive) -> HKEY {
        match hive {
            RegHive::LocalMachine => HKEY_LOCAL_MACHINE,
            RegHive::CurrentUser => HKEY_CURRENT_USER,
        }
    }

    fn open_key(
        hive: RegHive,
        path: &str,
        access: windows::Win32::System::Registry::REG_SAM_FLAGS,
    ) -> CmpResult<Option<OwnedHKey>> {
        let wpath = to_wide(path);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                root_hkey(hive),
                PCWSTR(wpath.as_ptr()),
                Some(0),
                access,
                &mut hkey,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status.is_err() {
            return Err(CmpError::Registry(format!(
                "RegOpenKeyExW({path}) failed: Win32 {}",
                status.0
            )));
        }
        Ok(Some(OwnedHKey(hkey)))
    }

    fn create_key(hive: RegHive, path: &str) -> CmpResult<OwnedHKey> {
        let wpath = to_wide(path);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                root_hkey(hive),
                PCWSTR(wpath.as_ptr()),
                Some(0),
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
        };
        if status.is_err() {
            return Err(CmpError::Registry(format!(
                "RegCreateKeyExW({path}) failed: Win32 {}",
                status.0
            )));
        }
        Ok(OwnedHKey(hkey))
    }

    impl RegistryStore for WinRegistryStore {
        fn get_dword(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<Option<u32>> {
            let Some(key) = open_key(hive, path, KEY_QUERY_VALUE)? else {
                return Ok(None);
            };
            let wname = to_wide(name);
            let mut val = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let mut vtype = REG_VALUE_TYPE(0);
            let status = unsafe {
                RegQueryValueExW(
                    key.0,
                    PCWSTR(wname.as_ptr()),
                    None,
                    Some(&mut vtype),
                    Some((&mut val as *mut u32).cast()),
                    Some(&mut size),
                )
            };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if status.is_err() || vtype != REG_DWORD {
                return Err(CmpError::Registry(format!(
                    "RegQueryValueExW({path}\\{name}) failed: Win32 {} (type={})",
                    status.0, vtype.0
                )));
            }
            Ok(Some(val))
        }

        fn set_dword(&self, hive: RegHive, path: &str, name: &str, value: u32) -> CmpResult<()> {
            let key = create_key(hive, path)?;
            let wname = to_wide(name);
            let bytes = value.to_le_bytes();
            let status = unsafe {
                RegSetValueExW(
                    key.0,
                    PCWSTR(wname.as_ptr()),
                    Some(0),
                    REG_DWORD,
                    Some(&bytes),
                )
            };
            if status.is_err() {
                return Err(CmpError::Registry(format!(
                    "RegSetValueExW({path}\\{name}) failed: Win32 {}",
                    status.0
                )));
            }
            Ok(())
        }

        fn get_string(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<Option<String>> {
            let Some(key) = open_key(hive, path, KEY_QUERY_VALUE)? else {
                return Ok(None);
            };
            let wname = to_wide(name);
            let mut size = 0u32;
            let mut vtype = REG_VALUE_TYPE(0);
            let probe = unsafe {
                RegQueryValueExW(
                    key.0,
                    PCWSTR(wname.as_ptr()),
                    None,
                    Some(&mut vtype),
                    None,
                    Some(&mut size),
                )
            };
            if probe == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if probe.is_err() && probe != ERROR_MORE_DATA {
                return Err(CmpError::Registry(format!(
                    "RegQueryValueExW({path}\\{name}) probe failed: Win32 {}",
                    probe.0
                )));
            }
            if vtype != REG_SZ && vtype != REG_EXPAND_SZ {
                return Ok(None);
            }
            let mut buf = vec![0u8; size as usize];
            let status = unsafe {
                RegQueryValueExW(
                    key.0,
                    PCWSTR(wname.as_ptr()),
                    None,
                    Some(&mut vtype),
                    Some(buf.as_mut_ptr()),
                    Some(&mut size),
                )
            };
            if status.is_err() {
                return Err(CmpError::Registry(format!(
                    "RegQueryValueExW({path}\\{name}) read failed: Win32 {}",
                    status.0
                )));
            }
            let words_len = (size as usize) / 2;
            let mut words = Vec::with_capacity(words_len);
            for chunk in buf[..words_len * 2].as_chunks::<2>().0 {
                words.push(u16::from_le_bytes(*chunk));
            }
            while words.last() == Some(&0) {
                words.pop();
            }
            Ok(Some(
                std::ffi::OsString::from_wide(&words)
                    .to_string_lossy()
                    .into_owned(),
            ))
        }

        fn set_string(&self, hive: RegHive, path: &str, name: &str, value: &str) -> CmpResult<()> {
            let key = create_key(hive, path)?;
            let wname = to_wide(name);
            let wval = to_wide(value);
            let bytes: &[u8] = unsafe {
                std::slice::from_raw_parts(
                    wval.as_ptr().cast(),
                    wval.len() * std::mem::size_of::<u16>(),
                )
            };
            let status = unsafe {
                RegSetValueExW(key.0, PCWSTR(wname.as_ptr()), Some(0), REG_SZ, Some(bytes))
            };
            if status.is_err() {
                return Err(CmpError::Registry(format!(
                    "RegSetValueExW({path}\\{name}) failed: Win32 {}",
                    status.0
                )));
            }
            Ok(())
        }

        fn delete_value(&self, hive: RegHive, path: &str, name: &str) -> CmpResult<bool> {
            let Some(key) = open_key(hive, path, KEY_WRITE)? else {
                return Ok(false);
            };
            let wname = to_wide(name);
            let status = unsafe { RegDeleteValueW(key.0, PCWSTR(wname.as_ptr())) };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(false);
            }
            if status.is_err() {
                return Err(CmpError::Registry(format!(
                    "RegDeleteValueW({path}\\{name}) failed: Win32 {}",
                    status.0
                )));
            }
            Ok(true)
        }

        fn delete_key(&self, hive: RegHive, path: &str) -> CmpResult<bool> {
            let wpath = to_wide(path);
            let status = unsafe { RegDeleteTreeW(root_hkey(hive), PCWSTR(wpath.as_ptr())) };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(false);
            }
            if status.is_err() {
                return Err(CmpError::Registry(format!(
                    "RegDeleteTreeW({path}) failed: Win32 {}",
                    status.0
                )));
            }
            Ok(true)
        }

        fn key_exists(&self, hive: RegHive, path: &str) -> CmpResult<bool> {
            Ok(open_key(hive, path, KEY_READ)?.is_some())
        }

        fn enum_subkeys(&self, hive: RegHive, path: &str) -> CmpResult<Vec<String>> {
            let Some(key) = open_key(hive, path, KEY_ENUMERATE_SUB_KEYS)? else {
                return Ok(Vec::new());
            };
            let mut out = Vec::new();
            let mut name_buf = vec![0u16; 256];
            for idx in 0u32.. {
                let mut len = name_buf.len() as u32;
                let status = unsafe {
                    RegEnumKeyExW(
                        key.0,
                        idx,
                        Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                        &mut len,
                        None,
                        None,
                        None,
                        None,
                    )
                };
                if status == ERROR_NO_MORE_ITEMS {
                    break;
                }
                if status == ERROR_MORE_DATA {
                    name_buf.resize(name_buf.len() * 2, 0);
                    continue;
                }
                if status.is_err() {
                    return Err(CmpError::Registry(format!(
                        "RegEnumKeyExW({path}) failed: Win32 {}",
                        status.0
                    )));
                }
                out.push(
                    std::ffi::OsString::from_wide(&name_buf[..len as usize])
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            Ok(out)
        }
    }
}

#[cfg(not(windows))]
impl RegistryStore for WinRegistryStore {
    fn get_dword(&self, _hive: RegHive, _path: &str, _name: &str) -> CmpResult<Option<u32>> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
    fn set_dword(&self, _hive: RegHive, _path: &str, _name: &str, _value: u32) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
    fn get_string(&self, _hive: RegHive, _path: &str, _name: &str) -> CmpResult<Option<String>> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
    fn set_string(&self, _hive: RegHive, _path: &str, _name: &str, _value: &str) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
    fn delete_value(&self, _hive: RegHive, _path: &str, _name: &str) -> CmpResult<bool> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
    fn delete_key(&self, _hive: RegHive, _path: &str) -> CmpResult<bool> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
    fn key_exists(&self, _hive: RegHive, _path: &str) -> CmpResult<bool> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
    fn enum_subkeys(&self, _hive: RegHive, _path: &str) -> CmpResult<Vec<String>> {
        Err(CmpError::Unavailable("Windows registry only".into()))
    }
}

/// Subprocess runner that hides console windows (`CREATE_NO_WINDOW`) on Windows.
pub struct WinCommandRunner;

impl CommandRunner for WinCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
        let mut cmd = std::process::Command::new(program);
        cmd.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().map_err(|err| CmpError::Command {
            program: program.to_string(),
            message: err.to_string(),
        })?;
        Ok(CommandOutput {
            status_code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

/// Mounts the system ESP on a free drive letter (`Y..=S`), never reusing existing `\EFI` drives.
pub struct WinEspMounter;

impl EspMounter for WinEspMounter {
    fn mount(&self) -> Option<PathBuf> {
        mount_esp_with(&WinCommandRunner, |p| p.exists())
    }

    fn unmount(&self, mount_point: &Path) {
        unmount_esp_with(&WinCommandRunner, mount_point);
    }
}

/// Least-privilege Windows Service Control Manager wrapper for kernel driver services.
pub struct WinServiceControl;

#[cfg(windows)]
mod win_svc {
    use std::os::windows::ffi::OsStrExt;
    use std::time::{Duration, Instant};

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        GetLastError, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST,
        ERROR_SERVICE_MARKED_FOR_DELETE, ERROR_SERVICE_NOT_ACTIVE,
    };
    use windows::Win32::System::Services::{
        ChangeServiceConfigW, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
        OpenSCManagerW, OpenServiceW, QueryServiceStatus, StartServiceW, SC_HANDLE,
        SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP,
        SERVICE_DEMAND_START, SERVICE_ERROR_NORMAL, SERVICE_KERNEL_DRIVER, SERVICE_QUERY_STATUS,
        SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
        SERVICE_STOP_PENDING,
    };

    use super::*;

    const DELETE_ACCESS: u32 = 0x0001_0000;

    struct OwnedScHandle(SC_HANDLE);

    impl Drop for OwnedScHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseServiceHandle(self.0);
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn open_scm(access: u32) -> CmpResult<OwnedScHandle> {
        let h =
            unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access) }.map_err(|err| {
                let code = unsafe { GetLastError().0 };
                CmpError::Driver {
                    code,
                    message: format!("OpenSCManagerW failed (Win32 {code}): {err}"),
                }
            })?;
        Ok(OwnedScHandle(h))
    }

    fn open_service(scm: SC_HANDLE, name: &str, access: u32) -> CmpResult<Option<OwnedScHandle>> {
        let wname = to_wide(name);
        match unsafe { OpenServiceW(scm, PCWSTR(wname.as_ptr()), access) } {
            Ok(h) => Ok(Some(OwnedScHandle(h))),
            Err(err) => {
                let code = unsafe { GetLastError().0 };
                if code == ERROR_SERVICE_DOES_NOT_EXIST.0 {
                    Ok(None)
                } else {
                    Err(CmpError::Driver {
                        code,
                        message: format!("OpenServiceW({name}) failed (Win32 {code}): {err}"),
                    })
                }
            }
        }
    }

    fn query_status(svc: SC_HANDLE, name: &str) -> CmpResult<SERVICE_STATUS> {
        let mut status = SERVICE_STATUS::default();
        unsafe { QueryServiceStatus(svc, &mut status) }.map_err(|err| {
            let code = unsafe { GetLastError().0 };
            CmpError::Driver {
                code,
                message: format!("QueryServiceStatus({name}) failed (Win32 {code}): {err}"),
            }
        })?;
        Ok(status)
    }

    impl ServiceControl for WinServiceControl {
        fn query_state(&self, name: &str) -> CmpResult<Option<ServiceState>> {
            let scm = open_scm(SC_MANAGER_CONNECT)?;
            let Some(svc) = open_service(scm.0, name, SERVICE_QUERY_STATUS)? else {
                return Ok(None);
            };
            let st = query_status(svc.0, name)?;
            let state = match st.dwCurrentState {
                SERVICE_STOPPED => ServiceState::Stopped,
                SERVICE_RUNNING => ServiceState::Running,
                other => ServiceState::Other(other.0),
            };
            Ok(Some(state))
        }

        fn create_or_update(
            &self,
            name: &str,
            display_name: &str,
            binary_path: &Path,
        ) -> CmpResult<()> {
            let wname = to_wide(name);
            let wdisp = to_wide(display_name);
            let wbin = to_wide(&binary_path.to_string_lossy());

            let scm_conn = open_scm(SC_MANAGER_CONNECT)?;
            if let Some(svc) = open_service(scm_conn.0, name, SERVICE_CHANGE_CONFIG)? {
                unsafe {
                    ChangeServiceConfigW(
                        svc.0,
                        SERVICE_KERNEL_DRIVER,
                        SERVICE_DEMAND_START,
                        SERVICE_ERROR_NORMAL,
                        PCWSTR(wbin.as_ptr()),
                        PCWSTR::null(),
                        None,
                        PCWSTR::null(),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        PCWSTR(wdisp.as_ptr()),
                    )
                }
                .map_err(|err| {
                    let code = unsafe { GetLastError().0 };
                    CmpError::Driver {
                        code,
                        message: format!(
                            "ChangeServiceConfigW({name}) failed (Win32 {code}): {err}"
                        ),
                    }
                })?;
                return Ok(());
            }
            drop(scm_conn);

            let scm = open_scm(SC_MANAGER_CREATE_SERVICE)?;
            let h = unsafe {
                CreateServiceW(
                    scm.0,
                    PCWSTR(wname.as_ptr()),
                    PCWSTR(wdisp.as_ptr()),
                    SERVICE_CHANGE_CONFIG | SERVICE_QUERY_STATUS,
                    SERVICE_KERNEL_DRIVER,
                    SERVICE_DEMAND_START,
                    SERVICE_ERROR_NORMAL,
                    PCWSTR(wbin.as_ptr()),
                    PCWSTR::null(),
                    None,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                )
            }
            .map_err(|err| {
                let code = unsafe { GetLastError().0 };
                CmpError::Driver {
                    code,
                    message: format!("CreateServiceW({name}) failed (Win32 {code}): {err}"),
                }
            })?;
            let _owned = OwnedScHandle(h);
            Ok(())
        }

        fn start(&self, name: &str) -> CmpResult<()> {
            let scm = open_scm(SC_MANAGER_CONNECT)?;
            let Some(svc) = open_service(scm.0, name, SERVICE_START)? else {
                return Err(CmpError::Driver {
                    code: ERROR_SERVICE_DOES_NOT_EXIST.0,
                    message: format!("service {name} does not exist"),
                });
            };
            if let Err(err) = unsafe { StartServiceW(svc.0, None) } {
                let code = unsafe { GetLastError().0 };
                if code != ERROR_SERVICE_ALREADY_RUNNING.0 {
                    return Err(CmpError::Driver {
                        code,
                        message: format!("StartServiceW({name}) failed (Win32 {code}): {err}"),
                    });
                }
            }
            Ok(())
        }

        fn stop(&self, name: &str) -> CmpResult<()> {
            let scm = open_scm(SC_MANAGER_CONNECT)?;
            let Some(svc) = open_service(scm.0, name, SERVICE_STOP | SERVICE_QUERY_STATUS)? else {
                return Ok(());
            };
            let mut status = SERVICE_STATUS::default();
            if let Err(err) = unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &mut status) } {
                let code = unsafe { GetLastError().0 };
                if code == ERROR_SERVICE_NOT_ACTIVE.0 {
                    return Ok(());
                }
                return Err(CmpError::Driver {
                    code,
                    message: format!("ControlService(STOP, {name}) failed (Win32 {code}): {err}"),
                });
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while status.dwCurrentState == SERVICE_STOP_PENDING && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(25));
                status = query_status(svc.0, name)?;
            }
            if status.dwCurrentState != SERVICE_STOPPED {
                return Err(CmpError::Driver {
                    code: 0,
                    message: format!(
                        "service {name} did not reach STOPPED (state={})",
                        status.dwCurrentState.0
                    ),
                });
            }
            Ok(())
        }

        fn delete(&self, name: &str) -> CmpResult<()> {
            let scm = open_scm(SC_MANAGER_CONNECT)?;
            let Some(svc) = open_service(scm.0, name, DELETE_ACCESS)? else {
                return Ok(());
            };
            if let Err(err) = unsafe { DeleteService(svc.0) } {
                let code = unsafe { GetLastError().0 };
                if code != ERROR_SERVICE_MARKED_FOR_DELETE.0
                    && code != ERROR_SERVICE_DOES_NOT_EXIST.0
                {
                    return Err(CmpError::Driver {
                        code,
                        message: format!("DeleteService({name}) failed (Win32 {code}): {err}"),
                    });
                }
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
impl ServiceControl for WinServiceControl {
    fn query_state(&self, _name: &str) -> CmpResult<Option<ServiceState>> {
        Err(CmpError::Unavailable("Windows SCM only".into()))
    }
    fn create_or_update(
        &self,
        _name: &str,
        _display_name: &str,
        _binary_path: &Path,
    ) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows SCM only".into()))
    }
    fn start(&self, _name: &str) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows SCM only".into()))
    }
    fn stop(&self, _name: &str) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows SCM only".into()))
    }
    fn delete(&self, _name: &str) -> CmpResult<()> {
        Err(CmpError::Unavailable("Windows SCM only".into()))
    }
}

/// Relaunches the current executable elevated via `ShellExecuteW("runas")`.
#[cfg(windows)]
pub fn self_elevate(title: &str, args: &[&str]) -> CmpResult<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let current_args: Vec<String> = std::env::args().skip(1).collect();
    let params = build_elevate_args(&current_args, args)?;
    let exe = std::env::current_exe().map_err(|err| {
        CmpError::AccessDenied(format!("{title}: cannot resolve executable path: {err}"))
    })?;

    let wexe: Vec<u16> = exe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let wparams: Vec<u16> = std::ffi::OsStr::new(&params)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let hinst = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            PCWSTR(wexe.as_ptr()),
            PCWSTR(wparams.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = hinst.0 as isize;
    if code <= 32 {
        return Err(CmpError::AccessDenied(format!(
            "{title}: nâng quyền UAC thất bại (ShellExecuteW={code})"
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn self_elevate(title: &str, _args: &[&str]) -> CmpResult<()> {
    Err(CmpError::Unavailable(format!(
        "{title}: self_elevate is only available on Windows"
    )))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use super::*;
    use crate::platform::MockCommandRunner;

    #[test]
    fn mount_esp_never_reuses_occupied_drive_with_efi_dir() {
        let runner = MockCommandRunner::new();
        runner.set_response(
            "mountvol.exe",
            &["X:", "/S"],
            CommandOutput {
                status_code: 0,
                stdout: String::new(),
                stderr: String::new(),
            },
        );
        runner.set_response(
            "mountvol.exe",
            &["X:", "/D"],
            CommandOutput {
                status_code: 0,
                stdout: String::new(),
                stderr: String::new(),
            },
        );

        let chosen = mount_esp_with(&runner, |p| {
            let s = p.to_string_lossy().to_ascii_uppercase();
            matches!(s.as_str(), r"Y:\" | r"Y:\EFI")
        });
        assert_eq!(chosen, None);
        let calls = runner.calls();
        assert_eq!(
            calls[0],
            ("mountvol.exe".to_string(), vec!["X:".into(), "/S".into()])
        );
        assert_eq!(
            calls[1],
            ("mountvol.exe".to_string(), vec!["X:".into(), "/D".into()])
        );
    }

    #[test]
    fn mount_esp_succeeds_on_clean_letter() {
        struct FlipRunner(std::sync::Arc<Mutex<BTreeSet<String>>>);
        impl CommandRunner for FlipRunner {
            fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
                assert_eq!(program, "mountvol.exe");
                if args == ["X:", "/S"] {
                    self.0.lock().unwrap().insert(r"X:\EFI".to_string());
                }
                Ok(CommandOutput {
                    status_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }
        }
        let existing = std::sync::Arc::new(Mutex::new(BTreeSet::from([
            r"Y:\".to_string(),
            r"Y:\EFI".to_string(),
        ])));
        let runner = FlipRunner(existing.clone());
        let mp = mount_esp_with(&runner, |p| {
            existing
                .lock()
                .unwrap()
                .contains(&p.to_string_lossy().to_string())
        });
        assert_eq!(mp, Some(PathBuf::from(r"X:\")));
    }

    #[test]
    fn build_elevate_args_escapes_and_blocks_loop() {
        let args = build_elevate_args(&["--lang".into(), "vi".into()], &["a b", "c\"d"]).unwrap();
        assert_eq!(args, "--lang vi \"a b\" \"c\\\"d\" -elevated");

        let err = build_elevate_args(&["-elevated".into()], &[]).unwrap_err();
        assert!(matches!(err, CmpError::AccessDenied(_)));
    }
}
