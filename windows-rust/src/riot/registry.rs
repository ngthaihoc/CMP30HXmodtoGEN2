use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::{CONFIG_KEY_PATH, GPU_CLASS_PATH, GPU_ENUM_BASE};
use crate::platform::{RegHive, RegistryStore};
use crate::riot::topology::{
    extract_short_did, is_cmp_short_did, scan_gpu_topology, SHORT_DID_30HX, SHORT_DID_40HX,
};

pub const GRAPHICS_DRIVERS_KEY: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
pub const DX_GRAPHICS_SETTINGS_PATH: &str = r"Software\Microsoft\DirectX\GraphicsSettings";
pub const DX_USER_GPU_PREFERENCES_PATH: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
pub const DX_GLOBAL_SETTINGS_VALUE: &str = "DirectXUserGlobalSettings";
pub const RIOT_BACKUP_VALUE_NAME: &str = "RiotRegistryBackup";

/// FeatureScore 0xD1 identifies a Mobile/MSHybrid discrete render GPU so DWM/DirectX
/// avoids treating headless CMP cards as desktop display-output adapters.
pub const FEATURE_SCORE_MS_HYBRID: u32 = 0xD1;

const OPENCL_VENDOR_KEYS: [&str; 2] = [
    r"SOFTWARE\Khronos\OpenCL\Vendors",
    r"SOFTWARE\WOW6432Node\Khronos\OpenCL\Vendors",
];
const VULKAN_DRIVER_KEYS: [&str; 2] = [
    r"SOFTWARE\Khronos\Vulkan\Drivers",
    r"SOFTWARE\WOW6432Node\Khronos\Vulkan\Drivers",
];

const RENDER_DWORDS: [(&str, u32); 6] = [
    ("FeatureScore", FEATURE_SCORE_MS_HYBRID),
    ("EnableMsHybrid", 1),
    ("EnableCrossAdapterScanOut", 1),
    ("EnableCoproc", 1),
    ("D3ColdSupported", 0),
    ("RmDisableGpuPowerMgmt", 1),
];
const RENDER_DELETE_VALUES: [&str; 2] = ["AdapterType", "LargePageMinimum"];
const TDR_DWORDS: [(&str, u32); 3] = [("TdrDelay", 10), ("TdrDdiDelay", 10), ("TdrLevel", 3)];
const DX_SETTINGS_DWORDS: [(&str, u32); 2] = [
    ("DefaultHighPerfGPUApplicable", 1),
    ("SpecificGPUOptionApplicable", 1),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDword {
    pub hive: String,
    pub path: String,
    pub name: String,
    pub previous: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedString {
    pub hive: String,
    pub path: String,
    pub name: String,
    pub previous: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiotRegistryBackup {
    pub high_perf_did: String,
    pub dwords: Vec<SavedDword>,
    pub strings: Vec<SavedString>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiotRegistryResult {
    pub nvidia_indices: Vec<String>,
    pub display_indices: Vec<String>,
    pub tdr_configured: bool,
    pub icd_registered: bool,
    pub friendly_named: bool,
    pub directx_global_configured: bool,
    pub backup_saved: bool,
    pub high_perf_did: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiotRestoreResult {
    pub used_backup: bool,
    pub restored_dwords: usize,
    pub restored_strings: usize,
    pub cleared_routing: bool,
}

/// Replaces `HighPerfAdapter` with `did` while preserving unrelated DirectX flags
/// and guaranteeing `SwapEffectUpgradeEnable=1` is present.
pub fn routing_settings(current: &str, did: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut has_swap = false;

    for raw in current.split(';') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        let key = part.split('=').next().unwrap_or("").trim();
        if key.eq_ignore_ascii_case("HighPerfAdapter") {
            continue;
        }
        if key.eq_ignore_ascii_case("SwapEffectUpgradeEnable") {
            has_swap = true;
        }
        parts.push(part);
    }

    let mut out = parts.join(";");
    if !out.is_empty() {
        out.push(';');
    }
    out.push_str("HighPerfAdapter=");
    out.push_str(did);
    out.push(';');
    if !has_swap {
        out.push_str("SwapEffectUpgradeEnable=1;");
    }
    out
}

fn strip_cmp_high_perf_adapter(current: &str) -> String {
    let mut remaining: Vec<&str> = Vec::new();
    let mut removed = false;
    for raw in current.split(';') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((key, target)) = part.split_once('=') {
            let k = key.trim();
            let t = target.trim();
            if k.eq_ignore_ascii_case("HighPerfAdapter") && is_cmp_short_did(t) {
                removed = true;
                continue;
            }
        }
        remaining.push(part);
    }
    if !removed {
        return current.to_string();
    }
    if remaining.is_empty() {
        String::new()
    } else {
        format!("{};", remaining.join(";"))
    }
}

fn hive_label(hive: RegHive) -> &'static str {
    match hive {
        RegHive::LocalMachine => "HKLM",
        RegHive::CurrentUser => "HKCU",
    }
}

fn parse_hive(label: &str) -> Option<RegHive> {
    match label {
        "HKLM" => Some(RegHive::LocalMachine),
        "HKCU" => Some(RegHive::CurrentUser),
        _ => None,
    }
}

fn capture_dword(
    reg: &dyn RegistryStore,
    backup: &mut RiotRegistryBackup,
    hive: RegHive,
    path: &str,
    name: &str,
) -> CmpResult<()> {
    let prev = reg.get_dword(hive, path, name)?;
    backup.dwords.push(SavedDword {
        hive: hive_label(hive).to_string(),
        path: path.to_string(),
        name: name.to_string(),
        previous: prev,
    });
    Ok(())
}

fn capture_string(
    reg: &dyn RegistryStore,
    backup: &mut RiotRegistryBackup,
    hive: RegHive,
    path: &str,
    name: &str,
) -> CmpResult<()> {
    let prev = reg.get_string(hive, path, name)?;
    backup.strings.push(SavedString {
        hive: hive_label(hive).to_string(),
        path: path.to_string(),
        name: name.to_string(),
        previous: prev,
    });
    Ok(())
}

/// Applies MSHybrid/CASO, TDR, ICD, DirectX global routing, and FriendlyName registry settings
/// for a detected CMP 30HX/40HX render GPU. When `save_backup` is true and no prior backup exists,
/// stores the pre-change snapshot JSON in `HKLM\SOFTWARE\40HXUnlock\RiotRegistryBackup`.
pub fn configure_riot_registry(
    reg: &dyn RegistryStore,
    save_backup: bool,
) -> CmpResult<RiotRegistryResult> {
    let topo = scan_gpu_topology(reg)?;
    if topo.high_perf_did.is_empty() {
        return Err(CmpError::UnsupportedGpu(
            "no CMP 30HX/40HX render GPU found; registry unchanged".to_string(),
        ));
    }

    let high_perf_did = topo.high_perf_did.clone();
    let mut res = RiotRegistryResult {
        high_perf_did: high_perf_did.clone(),
        ..Default::default()
    };

    let render_paths: Vec<(String, String)> = topo
        .render_gpus
        .iter()
        .filter(|g| g.did.eq_ignore_ascii_case(&high_perf_did))
        .map(|g| {
            (
                g.class_index.clone(),
                format!(r"{GPU_CLASS_PATH}\{}", g.class_index),
            )
        })
        .collect();
    let display_paths: Vec<(String, String)> = topo
        .display_hosts
        .iter()
        .map(|g| {
            (
                g.class_index.clone(),
                format!(r"{GPU_CLASS_PATH}\{}", g.class_index),
            )
        })
        .collect();
    let friendly_targets = find_friendly_name_targets(reg, &high_perf_did)?;

    if save_backup {
        let already_saved = reg
            .get_string(
                RegHive::LocalMachine,
                CONFIG_KEY_PATH,
                RIOT_BACKUP_VALUE_NAME,
            )?
            .is_some();
        if !already_saved {
            let mut backup = RiotRegistryBackup {
                high_perf_did: high_perf_did.clone(),
                ..Default::default()
            };
            for (_, path) in &render_paths {
                for (name, _) in RENDER_DWORDS {
                    capture_dword(reg, &mut backup, RegHive::LocalMachine, path, name)?;
                }
                for name in RENDER_DELETE_VALUES {
                    capture_dword(reg, &mut backup, RegHive::LocalMachine, path, name)?;
                }
            }
            for (_, path) in &display_paths {
                capture_dword(
                    reg,
                    &mut backup,
                    RegHive::LocalMachine,
                    path,
                    "EnableMsHybrid",
                )?;
            }
            for (name, _) in TDR_DWORDS {
                capture_dword(
                    reg,
                    &mut backup,
                    RegHive::LocalMachine,
                    GRAPHICS_DRIVERS_KEY,
                    name,
                )?;
            }
            for path in OPENCL_VENDOR_KEYS {
                capture_dword(
                    reg,
                    &mut backup,
                    RegHive::LocalMachine,
                    path,
                    "nvopencl.dll",
                )?;
                capture_dword(
                    reg,
                    &mut backup,
                    RegHive::LocalMachine,
                    path,
                    "nvopencl64.dll",
                )?;
            }
            for path in VULKAN_DRIVER_KEYS {
                capture_dword(
                    reg,
                    &mut backup,
                    RegHive::LocalMachine,
                    path,
                    "nv-vk64.json",
                )?;
                capture_dword(
                    reg,
                    &mut backup,
                    RegHive::LocalMachine,
                    path,
                    "nv-vk32.json",
                )?;
            }
            for (name, _) in DX_SETTINGS_DWORDS {
                capture_dword(
                    reg,
                    &mut backup,
                    RegHive::CurrentUser,
                    DX_GRAPHICS_SETTINGS_PATH,
                    name,
                )?;
            }
            capture_string(
                reg,
                &mut backup,
                RegHive::CurrentUser,
                DX_USER_GPU_PREFERENCES_PATH,
                DX_GLOBAL_SETTINGS_VALUE,
            )?;
            for (inst_path, _) in &friendly_targets {
                capture_string(
                    reg,
                    &mut backup,
                    RegHive::LocalMachine,
                    inst_path,
                    "FriendlyName",
                )?;
            }
            let json = serde_json::to_string(&backup)?;
            reg.set_string(
                RegHive::LocalMachine,
                CONFIG_KEY_PATH,
                RIOT_BACKUP_VALUE_NAME,
                &json,
            )?;
            res.backup_saved = true;
        }
    }

    for (idx, path) in render_paths {
        for (name, val) in RENDER_DWORDS {
            reg.set_dword(RegHive::LocalMachine, &path, name, val)?;
        }
        for name in RENDER_DELETE_VALUES {
            reg.delete_value(RegHive::LocalMachine, &path, name)?;
        }
        res.nvidia_indices.push(idx);
    }

    for (idx, path) in display_paths {
        reg.set_dword(RegHive::LocalMachine, &path, "EnableMsHybrid", 2)?;
        res.display_indices.push(idx);
    }

    for (name, val) in TDR_DWORDS {
        reg.set_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_KEY, name, val)?;
    }
    res.tdr_configured = true;

    for path in OPENCL_VENDOR_KEYS {
        reg.set_dword(RegHive::LocalMachine, path, "nvopencl.dll", 0)?;
        reg.set_dword(RegHive::LocalMachine, path, "nvopencl64.dll", 0)?;
    }
    for path in VULKAN_DRIVER_KEYS {
        reg.set_dword(RegHive::LocalMachine, path, "nv-vk64.json", 0)?;
        reg.set_dword(RegHive::LocalMachine, path, "nv-vk32.json", 0)?;
    }
    res.icd_registered = true;

    for (name, val) in DX_SETTINGS_DWORDS {
        reg.set_dword(RegHive::CurrentUser, DX_GRAPHICS_SETTINGS_PATH, name, val)?;
    }
    let current_global = reg
        .get_string(
            RegHive::CurrentUser,
            DX_USER_GPU_PREFERENCES_PATH,
            DX_GLOBAL_SETTINGS_VALUE,
        )?
        .unwrap_or_default();
    let updated_global = routing_settings(&current_global, &high_perf_did);
    reg.set_string(
        RegHive::CurrentUser,
        DX_USER_GPU_PREFERENCES_PATH,
        DX_GLOBAL_SETTINGS_VALUE,
        &updated_global,
    )?;
    res.directx_global_configured = true;

    let label = if high_perf_did.eq_ignore_ascii_case(SHORT_DID_40HX) {
        "NVIDIA CMP 40HX"
    } else if high_perf_did.eq_ignore_ascii_case(SHORT_DID_30HX) {
        "NVIDIA CMP 30HX"
    } else {
        ""
    };
    if !label.is_empty() {
        for (inst_path, needs_update) in friendly_targets {
            if needs_update {
                reg.set_string(RegHive::LocalMachine, &inst_path, "FriendlyName", label)?;
                res.friendly_named = true;
            }
        }
    }

    Ok(res)
}

fn find_friendly_name_targets(
    reg: &dyn RegistryStore,
    did: &str,
) -> CmpResult<Vec<(String, bool)>> {
    let mut out = Vec::new();
    if !reg.key_exists(RegHive::LocalMachine, GPU_ENUM_BASE)? {
        return Ok(out);
    }
    for device in reg.enum_subkeys(RegHive::LocalMachine, GPU_ENUM_BASE)? {
        if !extract_short_did(&device).eq_ignore_ascii_case(did) {
            continue;
        }
        let dev_path = format!(r"{GPU_ENUM_BASE}\{device}");
        for inst in reg.enum_subkeys(RegHive::LocalMachine, &dev_path)? {
            let inst_path = format!(r"{dev_path}\{inst}");
            let current = reg
                .get_string(RegHive::LocalMachine, &inst_path, "FriendlyName")?
                .unwrap_or_default();
            let needs_update =
                current.is_empty() || current.to_ascii_uppercase().contains("UNKNOWN");
            out.push((inst_path, needs_update));
        }
    }
    Ok(out)
}

/// Restores `FeatureScore`, routing, TDR, ICD, and FriendlyName changes from saved backup JSON.
/// Without a backup, removes only CMP-owned `HighPerfAdapter` routing tokens while preserving
/// unrelated DirectX flags.
pub fn restore_riot_registry(reg: &dyn RegistryStore) -> CmpResult<RiotRestoreResult> {
    if let Some(raw_json) = reg.get_string(
        RegHive::LocalMachine,
        CONFIG_KEY_PATH,
        RIOT_BACKUP_VALUE_NAME,
    )? {
        let backup: RiotRegistryBackup = serde_json::from_str(&raw_json)?;
        let mut restored_dwords = 0usize;
        let mut restored_strings = 0usize;

        for entry in backup.dwords {
            let hive = parse_hive(&entry.hive).ok_or_else(|| {
                CmpError::Registry(format!("invalid backup hive: {}", entry.hive))
            })?;
            match entry.previous {
                Some(v) => reg.set_dword(hive, &entry.path, &entry.name, v)?,
                None => {
                    reg.delete_value(hive, &entry.path, &entry.name)?;
                }
            }
            restored_dwords += 1;
        }

        for entry in backup.strings {
            let hive = parse_hive(&entry.hive).ok_or_else(|| {
                CmpError::Registry(format!("invalid backup hive: {}", entry.hive))
            })?;
            match entry.previous {
                Some(s) => reg.set_string(hive, &entry.path, &entry.name, &s)?,
                None => {
                    reg.delete_value(hive, &entry.path, &entry.name)?;
                }
            }
            restored_strings += 1;
        }

        reg.delete_value(
            RegHive::LocalMachine,
            CONFIG_KEY_PATH,
            RIOT_BACKUP_VALUE_NAME,
        )?;
        return Ok(RiotRestoreResult {
            used_backup: true,
            restored_dwords,
            restored_strings,
            cleared_routing: true,
        });
    }

    let cleared_routing = if let Some(current) = reg.get_string(
        RegHive::CurrentUser,
        DX_USER_GPU_PREFERENCES_PATH,
        DX_GLOBAL_SETTINGS_VALUE,
    )? {
        let next = strip_cmp_high_perf_adapter(&current);
        if next != current {
            if next.is_empty() {
                reg.delete_value(
                    RegHive::CurrentUser,
                    DX_USER_GPU_PREFERENCES_PATH,
                    DX_GLOBAL_SETTINGS_VALUE,
                )?;
            } else {
                reg.set_string(
                    RegHive::CurrentUser,
                    DX_USER_GPU_PREFERENCES_PATH,
                    DX_GLOBAL_SETTINGS_VALUE,
                    &next,
                )?;
            }
            true
        } else {
            false
        }
    } else {
        false
    };

    Ok(RiotRestoreResult {
        used_backup: false,
        restored_dwords: 0,
        restored_strings: 0,
        cleared_routing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::MemoryRegistryStore;

    fn seed_cmp_rig(reg: &MemoryRegistryStore, dev_id: &str, desc: &str) {
        let host = format!(r"{GPU_CLASS_PATH}\0000");
        reg.set_string(
            RegHive::LocalMachine,
            &host,
            "MatchingDeviceId",
            r"pci\ven_8086&dev_3e92",
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &host, "DriverDesc", "Intel UHD 630")
            .unwrap();
        reg.set_string(RegHive::LocalMachine, &host, "ProviderName", "Intel")
            .unwrap();

        let render = format!(r"{GPU_CLASS_PATH}\0001");
        reg.set_string(
            RegHive::LocalMachine,
            &render,
            "MatchingDeviceId",
            &format!(r"pci\ven_10de&dev_{dev_id}"),
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &render, "DriverDesc", desc)
            .unwrap();
        reg.set_string(RegHive::LocalMachine, &render, "ProviderName", "NVIDIA")
            .unwrap();
    }

    #[test]
    fn routing_settings_preserves_unrelated_directx_flags() {
        assert_eq!(
            routing_settings("", "10DE&1F0B"),
            "HighPerfAdapter=10DE&1F0B;SwapEffectUpgradeEnable=1;"
        );
        assert_eq!(
            routing_settings(
                "VRROptimizeEnable=1;HighPerfAdapter=10DE&9999;AutoHDREnable=0;",
                "10DE&2189"
            ),
            "VRROptimizeEnable=1;AutoHDREnable=0;HighPerfAdapter=10DE&2189;SwapEffectUpgradeEnable=1;"
        );
        assert_eq!(
            routing_settings(
                "SwapEffectUpgradeEnable=0;VRROptimizeEnable=1;",
                "10DE&1F0B"
            ),
            "SwapEffectUpgradeEnable=0;VRROptimizeEnable=1;HighPerfAdapter=10DE&1F0B;"
        );
    }

    #[test]
    fn configure_and_restore_registry_roundtrip_with_backup() {
        let reg = MemoryRegistryStore::new();
        seed_cmp_rig(&reg, "1f0b", "NVIDIA CMP 40HX");

        let render_key = format!(r"{GPU_CLASS_PATH}\0001");
        let host_key = format!(r"{GPU_CLASS_PATH}\0000");
        reg.set_dword(RegHive::LocalMachine, &render_key, "FeatureScore", 0xCF)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, &render_key, "AdapterType", 2)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_KEY, "TdrDelay", 2)
            .unwrap();
        reg.set_string(
            RegHive::CurrentUser,
            DX_USER_GPU_PREFERENCES_PATH,
            DX_GLOBAL_SETTINGS_VALUE,
            "VRROptimizeEnable=1;SwapEffectUpgradeEnable=1;",
        )
        .unwrap();

        let enum_inst = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_000010DE\4&abc&0");
        reg.set_string(RegHive::LocalMachine, &enum_inst, "FriendlyName", "")
            .unwrap();

        let res = configure_riot_registry(&reg, true).unwrap();
        assert!(res.backup_saved);
        assert!(res.tdr_configured);
        assert!(res.icd_registered);
        assert!(res.directx_global_configured);
        assert!(res.friendly_named);
        assert_eq!(res.high_perf_did, "10DE&1F0B");
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &render_key, "FeatureScore")
                .unwrap(),
            Some(FEATURE_SCORE_MS_HYBRID)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &render_key, "AdapterType")
                .unwrap(),
            None
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &host_key, "EnableMsHybrid")
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            reg.get_string(
                RegHive::CurrentUser,
                DX_USER_GPU_PREFERENCES_PATH,
                DX_GLOBAL_SETTINGS_VALUE
            )
            .unwrap()
            .as_deref(),
            Some("VRROptimizeEnable=1;SwapEffectUpgradeEnable=1;HighPerfAdapter=10DE&1F0B;")
        );
        assert_eq!(
            reg.get_string(RegHive::LocalMachine, &enum_inst, "FriendlyName")
                .unwrap()
                .as_deref(),
            Some("NVIDIA CMP 40HX")
        );

        // Re-running must preserve the original backup snapshot.
        let res2 = configure_riot_registry(&reg, true).unwrap();
        assert!(!res2.backup_saved);

        let restored = restore_riot_registry(&reg).unwrap();
        assert!(restored.used_backup);
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &render_key, "FeatureScore")
                .unwrap(),
            Some(0xCF)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &render_key, "AdapterType")
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_KEY, "TdrDelay")
                .unwrap(),
            Some(2)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &host_key, "EnableMsHybrid")
                .unwrap(),
            None
        );
        assert_eq!(
            reg.get_string(
                RegHive::CurrentUser,
                DX_USER_GPU_PREFERENCES_PATH,
                DX_GLOBAL_SETTINGS_VALUE
            )
            .unwrap()
            .as_deref(),
            Some("VRROptimizeEnable=1;SwapEffectUpgradeEnable=1;")
        );
        assert_eq!(
            reg.get_string(
                RegHive::LocalMachine,
                CONFIG_KEY_PATH,
                RIOT_BACKUP_VALUE_NAME
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn restore_without_backup_clears_only_cmp_owned_routing() {
        let reg = MemoryRegistryStore::new();
        reg.set_string(
            RegHive::CurrentUser,
            DX_USER_GPU_PREFERENCES_PATH,
            DX_GLOBAL_SETTINGS_VALUE,
            "VRROptimizeEnable=1;HighPerfAdapter=10DE&2189;SwapEffectUpgradeEnable=1;",
        )
        .unwrap();
        let res = restore_riot_registry(&reg).unwrap();
        assert!(!res.used_backup);
        assert!(res.cleared_routing);
        assert_eq!(
            reg.get_string(
                RegHive::CurrentUser,
                DX_USER_GPU_PREFERENCES_PATH,
                DX_GLOBAL_SETTINGS_VALUE
            )
            .unwrap()
            .as_deref(),
            Some("VRROptimizeEnable=1;SwapEffectUpgradeEnable=1;")
        );

        // Unowned adapter must stay untouched.
        reg.set_string(
            RegHive::CurrentUser,
            DX_USER_GPU_PREFERENCES_PATH,
            DX_GLOBAL_SETTINGS_VALUE,
            "HighPerfAdapter=10DE&2206;SwapEffectUpgradeEnable=1;",
        )
        .unwrap();
        let res2 = restore_riot_registry(&reg).unwrap();
        assert!(!res2.cleared_routing);
        assert_eq!(
            reg.get_string(
                RegHive::CurrentUser,
                DX_USER_GPU_PREFERENCES_PATH,
                DX_GLOBAL_SETTINGS_VALUE
            )
            .unwrap()
            .as_deref(),
            Some("HighPerfAdapter=10DE&2206;SwapEffectUpgradeEnable=1;")
        );
    }

    #[test]
    fn configure_fails_closed_when_no_cmp_gpu_present() {
        let reg = MemoryRegistryStore::new();
        let host = format!(r"{GPU_CLASS_PATH}\0000");
        reg.set_string(
            RegHive::LocalMachine,
            &host,
            "MatchingDeviceId",
            r"pci\ven_8086&dev_3e92",
        )
        .unwrap();
        let err = configure_riot_registry(&reg, true).unwrap_err();
        assert!(matches!(err, CmpError::UnsupportedGpu(_)));
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_KEY, "TdrDelay")
                .unwrap(),
            None
        );
    }
}
