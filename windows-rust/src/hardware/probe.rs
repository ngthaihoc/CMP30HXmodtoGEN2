use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::hardware::pcie::bdf_make;
use crate::hardware::profile::{
    installation_profile_from_names, lookup_gpu_profile, GpuProfile, GPU_CLASS_GUID, GPU_ENUM_BASE,
    SUPPORTED_GPU_PROFILES,
};
use crate::platform::{RegHive, RegistryStore};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EnumGpuEntry {
    pub device_key: String,
    pub instance: String,
    pub location: Option<String>,
    pub bdf: Option<u32>,
    pub vendor_id: Option<u16>,
    pub device_id: Option<u16>,
    pub profile: Option<GpuProfile>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct GpuTelemetry {
    pub name: Option<String>,
    pub driver_version: Option<String>,
    pub temp_c: Option<u32>,
    pub power_w: Option<f32>,
    pub power_limit_w: Option<f32>,
    pub clock_gpu_mhz: Option<u32>,
    pub clock_mem_mhz: Option<u32>,
    pub vram_used_mb: Option<u32>,
    pub vram_total_mb: Option<u32>,
    pub pcie_gen_current: Option<u32>,
    pub pcie_width_current: Option<u32>,
    pub pcie_gen_max: Option<u32>,
    pub pcie_width_max: Option<u32>,
    pub source: String,
}

/// Locale-independent extraction of `(bus, device, function)` from PCI `LocationInformation`.
/// Works across EN ("PCI bus 1, device 0, function 0"), ZH ("PCI 总线 1, 设备 0, 功能 0"), VI, etc.
pub fn parse_location_bdf(loc: &str) -> Option<u32> {
    let mut nums = [0u32; 3];
    let mut count = 0usize;
    let mut current: Option<u32> = None;

    for b in loc.bytes() {
        if b.is_ascii_digit() {
            let d = (b - b'0') as u32;
            current = Some(current.unwrap_or(0).saturating_mul(10).saturating_add(d));
        } else if let Some(val) = current.take() {
            nums[count] = val;
            count += 1;
            if count == 3 {
                break;
            }
        }
    }
    if count < 3 {
        if let Some(val) = current {
            nums[count] = val;
            count += 1;
        }
    }
    if count < 3 || nums[0] > 0xFF || nums[1] > 31 || nums[2] > 7 {
        return None;
    }
    Some(bdf_make(nums[0], nums[1], nums[2]))
}

pub fn parse_ven_dev(device_key: &str) -> Option<(u16, u16)> {
    let upper = device_key.to_ascii_uppercase();
    let ven = parse_hex_tag(&upper, "VEN_")?;
    let dev = parse_hex_tag(&upper, "DEV_")?;
    Some((ven, dev))
}

fn parse_hex_tag(upper: &str, prefix: &str) -> Option<u16> {
    let pos = upper.find(prefix)?;
    let rest = &upper[pos + prefix.len()..];
    if rest.len() < 4 {
        return None;
    }
    u16::from_str_radix(&rest[..4], 16).ok()
}

pub fn find_gpu_bdf_from_registry(reg: &dyn RegistryStore) -> Option<u32> {
    let devs = reg
        .enum_subkeys(RegHive::LocalMachine, GPU_ENUM_BASE)
        .ok()?;
    for prof in &SUPPORTED_GPU_PROFILES {
        let target = prof.hardware_id.to_ascii_uppercase();
        for dev_key in &devs {
            if !dev_key.to_ascii_uppercase().contains(&target) {
                continue;
            }
            let dev_path = format!(r"{GPU_ENUM_BASE}\{dev_key}");
            let Ok(insts) = reg.enum_subkeys(RegHive::LocalMachine, &dev_path) else {
                continue;
            };
            for inst in insts {
                let inst_path = format!(r"{dev_path}\{inst}");
                if let Ok(Some(loc)) =
                    reg.get_string(RegHive::LocalMachine, &inst_path, "LocationInformation")
                {
                    if let Some(bdf) = parse_location_bdf(&loc) {
                        return Some(bdf);
                    }
                }
            }
        }
    }
    None
}

/// Identifies the installed supported GPU profile from `Enum\PCI`, prioritizing CMP 30HX safety.
pub fn find_gpu_with_profile(reg: &dyn RegistryStore) -> Option<GpuProfile> {
    let devs = reg
        .enum_subkeys(RegHive::LocalMachine, GPU_ENUM_BASE)
        .ok()?;
    installation_profile_from_names(&devs)
}

pub fn find_all_enum_gpus(reg: &dyn RegistryStore) -> Vec<EnumGpuEntry> {
    let Ok(devs) = reg.enum_subkeys(RegHive::LocalMachine, GPU_ENUM_BASE) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for dev_key in devs {
        let ids = parse_ven_dev(&dev_key);
        let profile = ids.and_then(|(v, d)| lookup_gpu_profile(v, d));
        let dev_path = format!(r"{GPU_ENUM_BASE}\{dev_key}");
        let Ok(insts) = reg.enum_subkeys(RegHive::LocalMachine, &dev_path) else {
            continue;
        };
        for inst in insts {
            let inst_path = format!(r"{dev_path}\{inst}");
            let class_guid = reg
                .get_string(RegHive::LocalMachine, &inst_path, "ClassGUID")
                .ok()
                .flatten();
            let is_display = class_guid
                .as_deref()
                .is_some_and(|g| g.eq_ignore_ascii_case(GPU_CLASS_GUID));
            if profile.is_none() && !is_display {
                continue;
            }
            let location = reg
                .get_string(RegHive::LocalMachine, &inst_path, "LocationInformation")
                .ok()
                .flatten();
            let bdf = location.as_deref().and_then(parse_location_bdf);
            entries.push(EnumGpuEntry {
                device_key: dev_key.clone(),
                instance: inst,
                location,
                bdf,
                vendor_id: ids.map(|x| x.0),
                device_id: ids.map(|x| x.1),
                profile: profile.clone(),
            });
        }
    }
    entries
}

/// Strictly parses `bcdedit /enum {current}` output for `^\s*testsigning\s+(yes|no)` (case-insensitive).
/// Avoids false positives from `debug Yes`, `flightsigning Yes`, etc.
pub fn parse_test_signing(bcdedit_output: &str) -> bool {
    for line in bcdedit_output.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.split_whitespace();
        let (Some(key), Some(val)) = (parts.next(), parts.next()) else {
            continue;
        };
        if key.eq_ignore_ascii_case("testsigning")
            && (val.eq_ignore_ascii_case("yes") || val.eq_ignore_ascii_case("no"))
        {
            return val.eq_ignore_ascii_case("yes");
        }
    }
    false
}

/// Locale-independent Win32 error classification.
pub fn classify_win32_error(code: u32) -> &'static str {
    match code {
        0 => "SUCCESS",
        2 => "FILE_NOT_FOUND",
        3 => "PATH_NOT_FOUND",
        5 => "ACCESS_DENIED",
        6 => "INVALID_HANDLE",
        31 => "GEN_FAILURE",
        50 => "NOT_SUPPORTED",
        87 => "INVALID_PARAMETER",
        183 => "ALREADY_EXISTS",
        577 => "INVALID_IMAGE_HASH",
        1053 => "SERVICE_REQUEST_TIMEOUT",
        1056 => "SERVICE_ALREADY_RUNNING",
        1058 => "SERVICE_DISABLED",
        1060 => "SERVICE_DOES_NOT_EXIST",
        1062 => "SERVICE_NOT_ACTIVE",
        1072 => "SERVICE_MARKED_FOR_DELETE",
        1073 => "SERVICE_EXISTS",
        1275 => "DRIVER_BLOCKED",
        1314 => "PRIVILEGE_NOT_HELD",
        _ => "UNKNOWN_WIN32_ERROR",
    }
}

/// Returns `true` if any existing prefix component of `path` is a symlink (or reparse point on Windows).
pub fn has_symlink_component(path: &Path) -> bool {
    let mut current = PathBuf::new();
    for comp in path.components() {
        current.push(comp);
        if matches!(comp, Component::Prefix(_) | Component::RootDir) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&current) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            return true;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                return true;
            }
        }
    }
    false
}

pub fn parse_is_windows_11(build_number: &str) -> bool {
    build_number
        .trim()
        .parse::<u32>()
        .is_ok_and(|build| build >= 22000)
}

pub fn parse_nvidia_smi_csv(output: &str) -> Option<GpuTelemetry> {
    let line = output.lines().map(str::trim).find(|l| !l.is_empty())?;
    let cols: Vec<&str> = line.split(',').map(str::trim).collect();
    if cols.len() < 13 {
        return None;
    }
    let opt_str = |s: &str| {
        if s.is_empty() || s.eq_ignore_ascii_case("N/A") || s.contains("Not Supported") {
            None
        } else {
            Some(s.to_string())
        }
    };
    let opt_u32 = |s: &str| opt_str(s)?.parse::<u32>().ok();
    let opt_f32 = |s: &str| opt_str(s)?.parse::<f32>().ok();

    Some(GpuTelemetry {
        name: opt_str(cols[0]),
        driver_version: opt_str(cols[1]),
        temp_c: opt_u32(cols[2]),
        power_w: opt_f32(cols[3]),
        power_limit_w: opt_f32(cols[4]),
        clock_gpu_mhz: opt_u32(cols[5]),
        clock_mem_mhz: opt_u32(cols[6]),
        vram_used_mb: opt_u32(cols[7]),
        vram_total_mb: opt_u32(cols[8]),
        pcie_gen_current: opt_u32(cols[9]),
        pcie_width_current: opt_u32(cols[10]),
        pcie_gen_max: opt_u32(cols[11]),
        pcie_width_max: opt_u32(cols[12]),
        source: "nvidia-smi".to_string(),
    })
}

#[cfg(windows)]
pub fn is_admin() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, SC_MANAGER_ALL_ACCESS,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_ok() {
            let mut elevation = TOKEN_ELEVATION::default();
            let mut ret_len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            )
            .is_ok();
            let _ = CloseHandle(token);
            if ok && elevation.TokenIsElevated != 0 {
                return true;
            }
        }
        if let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ALL_ACCESS) {
            let _ = CloseServiceHandle(scm);
            return true;
        }
    }
    false
}

#[cfg(not(windows))]
pub fn is_admin() -> bool {
    false
}

#[cfg(windows)]
pub fn firmware_is_legacy() -> bool {
    use windows::Win32::System::SystemInformation::{GetFirmwareType, FIRMWARE_TYPE};
    let mut ft = FIRMWARE_TYPE(0);
    unsafe {
        if GetFirmwareType(&mut ft).is_ok() {
            return ft.0 == 1; // FirmwareTypeBios
        }
    }
    false
}

#[cfg(not(windows))]
pub fn firmware_is_legacy() -> bool {
    false
}

#[cfg(windows)]
pub fn secure_boot_on() -> bool {
    use core::ffi::c_void;
    use windows::core::w;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetFirmwareEnvironmentVariableW(
            lp_name: *const u16,
            lp_guid: *const u16,
            p_buffer: *mut c_void,
            n_size: u32,
        ) -> u32;
    }

    let mut buf = [0u8; 4];
    let n = unsafe {
        GetFirmwareEnvironmentVariableW(
            w!("SecureBoot").as_ptr(),
            w!("{8be4df61-93ca-11d2-aa0d-00e098032b8c}").as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
        )
    };
    n > 0 && buf[0] == 1
}

#[cfg(not(windows))]
pub fn secure_boot_on() -> bool {
    false
}

#[cfg(windows)]
pub fn is_windows_11() -> bool {
    use crate::hardware::win_platform::WinRegistryStore;
    let reg = WinRegistryStore;
    reg.get_string(
        RegHive::LocalMachine,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )
    .ok()
    .flatten()
    .as_deref()
    .is_some_and(parse_is_windows_11)
}

#[cfg(not(windows))]
pub fn is_windows_11() -> bool {
    false
}

/// Read-only GPU telemetry query using display class registry plus optional `nvidia-smi` fallback.
/// Returns `None` cleanly if unavailable; never errors.
#[cfg(windows)]
pub fn query_gpu_telemetry() -> Option<GpuTelemetry> {
    use crate::hardware::profile::GPU_CLASS_PATH;
    use crate::hardware::win_platform::{WinCommandRunner, WinRegistryStore};
    use crate::platform::CommandRunner;

    let mut reg_info: Option<GpuTelemetry> = None;
    let reg = WinRegistryStore;
    if let Ok(subkeys) = reg.enum_subkeys(RegHive::LocalMachine, GPU_CLASS_PATH) {
        for sub in subkeys {
            if sub.len() != 4 || !sub.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let path = format!(r"{GPU_CLASS_PATH}\{sub}");
            let name = reg
                .get_string(RegHive::LocalMachine, &path, "DriverDesc")
                .ok()
                .flatten();
            let driver_version = reg
                .get_string(RegHive::LocalMachine, &path, "DriverVersion")
                .ok()
                .flatten();
            let is_cmp = name
                .as_deref()
                .is_some_and(|n| n.to_ascii_uppercase().contains("CMP"));
            if is_cmp || (reg_info.is_none() && (name.is_some() || driver_version.is_some())) {
                reg_info = Some(GpuTelemetry {
                    name,
                    driver_version,
                    source: "registry".to_string(),
                    ..GpuTelemetry::default()
                });
                if is_cmp {
                    break;
                }
            }
        }
    }

    let runner = WinCommandRunner;
    if let Ok(out) = runner.run(
        "nvidia-smi",
        &[
            "--query-gpu=name,driver_version,temperature.gpu,power.draw,power.limit,clocks.gr,clocks.mem,memory.used,memory.total,pcie.link.gen.current,pcie.link.width.current,pcie.link.gen.max,pcie.link.width.max",
            "--format=csv,noheader,nounits",
        ],
    ) {
        if out.success() {
            if let Some(mut smi) = parse_nvidia_smi_csv(&out.stdout) {
                if smi.name.is_none() {
                    smi.name = reg_info.as_ref().and_then(|r| r.name.clone());
                }
                if smi.driver_version.is_none() {
                    smi.driver_version = reg_info.as_ref().and_then(|r| r.driver_version.clone());
                }
                return Some(smi);
            }
        }
    }

    reg_info
}

#[cfg(not(windows))]
pub fn query_gpu_telemetry() -> Option<GpuTelemetry> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MemoryRegistryStore;

    #[test]
    fn telemetry_follows_pci_address_not_list_position() {
        let entries = parse_addressed_telemetry(
            "00000000:05:00.0, CMP, 621, 51, 1, 2, 3, 4, 5, 6, 3, 16, 3, 16\n00000000:01:00.0, Other, 621, 48, 1, 2, 3, 4, 5, 6, 1, 8, 2, 8\ninvalid"
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries["0000:05:00.0"].pcie_gen_current, Some(3));
        assert_eq!(entries["0000:01:00.0"].pcie_width_current, Some(8));
    }
    #[test]
    fn parse_location_bdf_multilingual() {
        assert_eq!(
            parse_location_bdf("PCI bus 1, device 0, function 0"),
            Some(bdf_make(1, 0, 0))
        );
        assert_eq!(
            parse_location_bdf("PCI 总线 5, 设备 2, 功能 3"),
            Some(bdf_make(5, 2, 3))
        );
        assert_eq!(
            parse_location_bdf("Xe buýt PCI 129, thiết bị 0, hàm 0"),
            Some(bdf_make(129, 0, 0))
        );
        assert_eq!(parse_location_bdf("bus 1, device 0"), None);
        assert_eq!(parse_location_bdf("bus 256, device 0, function 0"), None);
        assert_eq!(parse_location_bdf("bus 1, device 32, function 0"), None);
        assert_eq!(parse_location_bdf("bus 1, device 0, function 8"), None);
    }

    #[test]
    fn registry_gpu_discovery_protects_30hx_and_lists_all() {
        let reg = MemoryRegistryStore::new();
        let d40 = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_000110DE\4&aaa&0&0008");
        let d30 = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_2189&SUBSYS_408A1458\4&bbb&0&0010");
        let drtx = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_2206&SUBSYS_000010DE\4&ccc&0&0018");
        let daud = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1AEF&SUBSYS_000010DE\4&ddd&0&0019");

        reg.set_string(
            RegHive::LocalMachine,
            &d40,
            "LocationInformation",
            "PCI bus 1, device 0, function 0",
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &d30,
            "LocationInformation",
            "PCI 总线 3, 设备 0, 功能 0",
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &drtx, "ClassGUID", GPU_CLASS_GUID)
            .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &drtx,
            "LocationInformation",
            "PCI bus 6, device 0, function 0",
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &daud,
            "ClassGUID",
            "{4d36e96c-e325-11ce-bfc1-08002be10318}",
        )
        .unwrap();

        let prof = find_gpu_with_profile(&reg).unwrap();
        assert!(prof.is_30hx());

        assert_eq!(find_gpu_bdf_from_registry(&reg), Some(bdf_make(1, 0, 0)));

        let all = find_all_enum_gpus(&reg);
        assert_eq!(all.len(), 3);
        assert!(all
            .iter()
            .any(|e| e.device_id == Some(0x2206) && e.profile.is_none()));
        assert!(!all.iter().any(|e| e.device_id == Some(0x1AEF)));
    }

    #[test]
    fn parse_test_signing_strict() {
        let neg = "Windows Boot Loader\n\
                   debug                   Yes\n\
                   flightsigning           Yes\n\
                   testsigning             No\n";
        assert!(!parse_test_signing(neg));

        let pos = "Windows Boot Loader\n\
                   \tTESTSIGNING   Yes\r\n";
        assert!(parse_test_signing(pos));

        let decoy = "debug Yes\nmy_testsigning Yes\n";
        assert!(!parse_test_signing(decoy));

        assert!(!parse_test_signing(""));
    }

    #[test]
    fn classify_win32_error_codes() {
        assert_eq!(classify_win32_error(2), "FILE_NOT_FOUND");
        assert_eq!(classify_win32_error(5), "ACCESS_DENIED");
        assert_eq!(classify_win32_error(31), "GEN_FAILURE");
        assert_eq!(classify_win32_error(87), "INVALID_PARAMETER");
        assert_eq!(classify_win32_error(577), "INVALID_IMAGE_HASH");
        assert_eq!(classify_win32_error(1058), "SERVICE_DISABLED");
        assert_eq!(classify_win32_error(1060), "SERVICE_DOES_NOT_EXIST");
        assert_eq!(classify_win32_error(1072), "SERVICE_MARKED_FOR_DELETE");
        assert_eq!(classify_win32_error(1275), "DRIVER_BLOCKED");
        assert_eq!(classify_win32_error(99999), "UNKNOWN_WIN32_ERROR");
    }

    #[test]
    fn has_symlink_component_detects_plain_file_and_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plain.sys");
        std::fs::write(&file, b"ok").unwrap();
        assert!(!has_symlink_component(&file));

        let link = dir.path().join("linked.sys");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(has_symlink_component(&link));
        }
        #[cfg(windows)]
        {
            if std::os::windows::fs::symlink_file(&file, &link).is_ok() {
                assert!(has_symlink_component(&link));
            }
        }
    }

    #[test]
    fn parse_windows_11_and_nvidia_smi_csv() {
        assert!(!parse_is_windows_11("19045"));
        assert!(parse_is_windows_11("22000"));
        assert!(parse_is_windows_11("26100\r\n"));
        assert!(!parse_is_windows_11("invalid"));

        let csv = "NVIDIA CMP 40HX, 551.86, 48, 42.5, 185.0, 1545, 7000, 512, 8192, 2, 16, 3, 16\n";
        let tel = parse_nvidia_smi_csv(csv).unwrap();
        assert_eq!(tel.name.as_deref(), Some("NVIDIA CMP 40HX"));
        assert_eq!(tel.driver_version.as_deref(), Some("551.86"));
        assert_eq!(tel.temp_c, Some(48));
        assert_eq!(tel.power_w, Some(42.5));
        assert_eq!(tel.vram_total_mb, Some(8192));
        assert_eq!(tel.pcie_gen_current, Some(2));
        assert_eq!(tel.pcie_width_current, Some(16));
        assert!(parse_nvidia_smi_csv("bad,csv").is_none());
    }

    #[test]
    fn pure_helper_edge_cases() {
        // Trailing integer with no delimiter after it.
        assert_eq!(parse_location_bdf("1 2 3"), Some(bdf_make(1, 2, 3)));
        assert_eq!(parse_location_bdf(""), None);
        assert_eq!(parse_location_bdf("no numbers here"), None);

        // parse_ven_dev edge cases.
        assert_eq!(parse_ven_dev("VEN_10DE&DEV_1F0B"), Some((0x10DE, 0x1F0B)));
        assert_eq!(parse_ven_dev("ven_10de&dev_2189"), Some((0x10DE, 0x2189)));
        assert_eq!(parse_ven_dev("VEN_10DE"), None);
        assert_eq!(parse_ven_dev("VEN_10&DEV_1F0B"), None);
        assert_eq!(parse_ven_dev("VEN_10DE&DEV_1"), None);
        assert_eq!(parse_ven_dev("VEN_ZZZZ&DEV_1F0B"), None);
        assert_eq!(parse_ven_dev("DEV_1F0B"), None);

        // Registry returning Err on enum_subkeys is handled safely.
        struct ErrEnumReg {
            fail_root: bool,
        }
        impl RegistryStore for ErrEnumReg {
            fn get_dword(
                &self,
                _: RegHive,
                _: &str,
                _: &str,
            ) -> crate::error::CmpResult<Option<u32>> {
                Ok(None)
            }
            fn set_dword(
                &self,
                _: RegHive,
                _: &str,
                _: &str,
                _: u32,
            ) -> crate::error::CmpResult<()> {
                Ok(())
            }
            fn get_string(
                &self,
                _: RegHive,
                _: &str,
                _: &str,
            ) -> crate::error::CmpResult<Option<String>> {
                Ok(None)
            }
            fn set_string(
                &self,
                _: RegHive,
                _: &str,
                _: &str,
                _: &str,
            ) -> crate::error::CmpResult<()> {
                Ok(())
            }
            fn delete_value(&self, _: RegHive, _: &str, _: &str) -> crate::error::CmpResult<bool> {
                Ok(false)
            }
            fn delete_key(&self, _: RegHive, _: &str) -> crate::error::CmpResult<bool> {
                Ok(false)
            }
            fn key_exists(&self, _: RegHive, _: &str) -> crate::error::CmpResult<bool> {
                Ok(false)
            }
            fn enum_subkeys(&self, _: RegHive, path: &str) -> crate::error::CmpResult<Vec<String>> {
                if !self.fail_root && path == GPU_ENUM_BASE {
                    return Ok(vec!["VEN_10DE&DEV_2189&SUBSYS_0".to_string()]);
                }
                Err(crate::error::CmpError::Registry("denied".to_string()))
            }
        }
        assert!(find_all_enum_gpus(&ErrEnumReg { fail_root: true }).is_empty());
        assert_eq!(
            find_gpu_bdf_from_registry(&ErrEnumReg { fail_root: false }),
            None
        );
        assert!(find_all_enum_gpus(&ErrEnumReg { fail_root: false }).is_empty());

        // Empty registry cases.
        let empty = MemoryRegistryStore::new();
        assert_eq!(find_gpu_bdf_from_registry(&empty), None);
        assert_eq!(find_gpu_with_profile(&empty), None);
        assert!(find_all_enum_gpus(&empty).is_empty());

        // Matching device key without LocationInformation falls through to next instance.
        let reg = MemoryRegistryStore::new();
        let inst_bad = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_2189&SUBSYS_0\inst_bad");
        let inst_ok = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_2189&SUBSYS_0\inst_ok");
        reg.set_string(
            RegHive::LocalMachine,
            &inst_bad,
            "LocationInformation",
            "unparseable",
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &inst_ok,
            "LocationInformation",
            "PCI bus 4, device 0, function 0",
        )
        .unwrap();
        assert_eq!(find_gpu_bdf_from_registry(&reg), Some(bdf_make(4, 0, 0)));

        // Non-display device without supported profile skipped, display with no location kept.
        let disp_no_loc = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_2208&SUBSYS_0\inst0");
        reg.set_string(
            RegHive::LocalMachine,
            &disp_no_loc,
            "ClassGUID",
            GPU_CLASS_GUID,
        )
        .unwrap();
        let all = find_all_enum_gpus(&reg);
        assert!(all
            .iter()
            .any(|e| e.device_id == Some(0x2208) && e.bdf.is_none()));

        // Device key with no instances is ignored.
        reg.insert_key(
            RegHive::LocalMachine,
            &format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B"),
        );
        assert_eq!(find_gpu_bdf_from_registry(&reg), Some(bdf_make(4, 0, 0)));

        // parse_test_signing single-token and invalid-value lines.
        assert!(!parse_test_signing("header\n   \ntestsigning maybe\n"));

        // Exhaustive classify_win32_error coverage.
        assert_eq!(classify_win32_error(0), "SUCCESS");
        assert_eq!(classify_win32_error(3), "PATH_NOT_FOUND");
        assert_eq!(classify_win32_error(6), "INVALID_HANDLE");
        assert_eq!(classify_win32_error(50), "NOT_SUPPORTED");
        assert_eq!(classify_win32_error(183), "ALREADY_EXISTS");
        assert_eq!(classify_win32_error(1053), "SERVICE_REQUEST_TIMEOUT");
        assert_eq!(classify_win32_error(1056), "SERVICE_ALREADY_RUNNING");
        assert_eq!(classify_win32_error(1062), "SERVICE_NOT_ACTIVE");
        assert_eq!(classify_win32_error(1073), "SERVICE_EXISTS");
        assert_eq!(classify_win32_error(1314), "PRIVILEGE_NOT_HELD");

        // has_symlink_component on non-existent path returns false safely.
        assert!(!has_symlink_component(Path::new(
            "nonexistent_dir/missing.sys"
        )));

        // parse_nvidia_smi_csv with leading blank line and N/A / Not Supported / bad numbers.
        let sparse =
            "\n  \nNVIDIA CMP 30HX, N/A, Not Supported, , bad, 1500, 7000, 0, 6144, 1, 16, 2, 16\n";
        let tel = parse_nvidia_smi_csv(sparse).unwrap();
        assert_eq!(tel.name.as_deref(), Some("NVIDIA CMP 30HX"));
        assert_eq!(tel.driver_version, None);
        assert_eq!(tel.temp_c, None);
        assert_eq!(tel.power_w, None);
        assert_eq!(tel.power_limit_w, None);
        assert_eq!(tel.clock_gpu_mhz, Some(1500));
        assert_eq!(tel.source, "nvidia-smi");
        assert!(parse_nvidia_smi_csv("   \n\t\n").is_none());
    }
}
