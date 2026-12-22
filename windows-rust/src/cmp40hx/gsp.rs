use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::{
    firmware_allowed, GpuProfile, GPU_ADAPTER_40HX, GPU_ADAPTER_STR, GPU_CLASS_GUID,
    GPU_CLASS_PATH, GPU_ENABLE_FW, GPU_ENUM_BASE, GPU_VEN_DEV_40HX,
};
use crate::platform::{RegHive, RegistryStore};

const ADAPTER_NAME_ALIASES: [&str; 4] = [GPU_ADAPTER_40HX, "2070", "2060", "2060 SUPER"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GspDiagInfo {
    pub subkey: String,
    pub adapter: String,
    pub enable_gpu_firmware: i64,
    pub enum_bound: bool,
}

/// Strictly resolves the CMP 40HX display Class subkey via `Enum\PCI` (`VEN_10DE&DEV_1F0B`).
/// Never falls back to adapter name matching; safe for write operations.
pub fn find_40hx_class_key_by_enum(reg: &dyn RegistryStore) -> Option<String> {
    let guid_lower = GPU_CLASS_GUID.to_ascii_lowercase();
    let devs = reg
        .enum_subkeys(RegHive::LocalMachine, GPU_ENUM_BASE)
        .ok()?;
    for dev in devs {
        if !dev.to_ascii_uppercase().contains(GPU_VEN_DEV_40HX) {
            continue;
        }
        let dev_path = format!(r"{GPU_ENUM_BASE}\{dev}");
        let Ok(insts) = reg.enum_subkeys(RegHive::LocalMachine, &dev_path) else {
            continue;
        };
        for inst in insts {
            let inst_path = format!(r"{dev_path}\{inst}");
            let Ok(Some(drv)) = reg.get_string(RegHive::LocalMachine, &inst_path, "Driver") else {
                continue;
            };
            if !drv.to_ascii_lowercase().contains(&guid_lower) {
                continue;
            }
            let Some((_, sub)) = drv.rsplit_once('\\') else {
                continue;
            };
            if sub.is_empty() || sub.contains('/') || sub == ".." || sub == "." {
                continue;
            }
            return Some(format!(r"{GPU_CLASS_PATH}\{sub}"));
        }
    }
    None
}

/// Resolves the 40HX display Class subkey for read-only diagnostics:
/// Enum-bound lookup first, then adapter-name fallback for spoofed drivers.
pub fn find_40hx_class_key(reg: &dyn RegistryStore) -> Option<String> {
    find_40hx_class_key_by_enum(reg).or_else(|| find_40hx_class_key_by_name(reg))
}

fn find_40hx_class_key_by_name(reg: &dyn RegistryStore) -> Option<String> {
    let names = reg
        .enum_subkeys(RegHive::LocalMachine, GPU_CLASS_PATH)
        .ok()?;
    for name in names {
        let key = format!(r"{GPU_CLASS_PATH}\{name}");
        let adapter = reg
            .get_string(RegHive::LocalMachine, &key, GPU_ADAPTER_STR)
            .ok()
            .flatten()
            .unwrap_or_default();
        let desc = reg
            .get_string(RegHive::LocalMachine, &key, "DriverDesc")
            .ok()
            .flatten()
            .unwrap_or_default();
        let hay = format!("{adapter} {desc}").to_ascii_lowercase();
        if ADAPTER_NAME_ALIASES
            .iter()
            .any(|alias| hay.contains(&alias.to_ascii_lowercase()))
        {
            return Some(key);
        }
    }
    None
}

/// Reads `EnableGpuFirmware` (`1` = enabled, `0`/missing = disabled).
pub fn gsp_enabled(reg: &dyn RegistryStore) -> bool {
    let Some(key) = find_40hx_class_key(reg) else {
        return false;
    };
    matches!(
        reg.get_dword(RegHive::LocalMachine, &key, GPU_ENABLE_FW),
        Ok(Some(1))
    )
}

/// Writes `EnableGpuFirmware` strictly to the Enum-bound `VEN_10DE&DEV_1F0B` key
/// and verifies readback. Rejects CMP 30HX and unknown GPU profiles.
pub fn set_gsp_enabled(
    reg: &dyn RegistryStore,
    profile: Option<&GpuProfile>,
    enabled: bool,
) -> CmpResult<String> {
    if !firmware_allowed(profile) {
        return Err(CmpError::SafetyRejected(
            "Từ chối ghi EnableGpuFirmware: chỉ cho phép trên CMP 40HX (10DE:1F0B), không dùng cho CMP 30HX hoặc GPU chưa xác định."
                .into(),
        ));
    }
    let key = find_40hx_class_key_by_enum(reg).ok_or_else(|| {
        CmpError::UnsupportedGpu(
            "Không tìm thấy khóa Class gắn với Enum\\PCI VEN_10DE&DEV_1F0B (không dùng khớp tên khi ghi)."
                .into(),
        )
    })?;
    let want = u32::from(enabled);
    reg.set_dword(RegHive::LocalMachine, &key, GPU_ENABLE_FW, want)?;
    let got = reg.get_dword(RegHive::LocalMachine, &key, GPU_ENABLE_FW)?;
    if got != Some(want) {
        return Err(CmpError::Registry(format!(
            "EnableGpuFirmware readback mismatch tại {key}: got {got:?}, want {want}"
        )));
    }
    Ok(key)
}

/// Collects read-only GSP diagnostic information for display/report export.
pub fn gsp_diag(reg: &dyn RegistryStore) -> GspDiagInfo {
    let (key, enum_bound) = match find_40hx_class_key_by_enum(reg) {
        Some(k) => (Some(k), true),
        None => (find_40hx_class_key_by_name(reg), false),
    };
    let Some(key) = key else {
        let mut actual = Vec::new();
        if let Ok(names) = reg.enum_subkeys(RegHive::LocalMachine, GPU_CLASS_PATH) {
            for name in names {
                let path = format!(r"{GPU_CLASS_PATH}\{name}");
                let adapter = reg
                    .get_string(RegHive::LocalMachine, &path, GPU_ADAPTER_STR)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let desc = reg
                    .get_string(RegHive::LocalMachine, &path, "DriverDesc")
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                if !adapter.is_empty() || !desc.is_empty() {
                    actual.push(format!("{name}={adapter}/{desc}"));
                }
            }
        }
        return GspDiagInfo {
            subkey: String::new(),
            adapter: format!("(không khớp 40HX! Subkey thực tế: {})", actual.join(" | ")),
            enable_gpu_firmware: -1,
            enum_bound: false,
        };
    };

    let subkey = key.rsplit('\\').next().unwrap_or(&key).to_string();
    let adapter = reg
        .get_string(RegHive::LocalMachine, &key, GPU_ADAPTER_STR)
        .ok()
        .flatten()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            reg.get_string(RegHive::LocalMachine, &key, "DriverDesc")
                .ok()
                .flatten()
        })
        .unwrap_or_default();
    let enable_gpu_firmware = reg
        .get_dword(RegHive::LocalMachine, &key, GPU_ENABLE_FW)
        .ok()
        .flatten()
        .map(i64::from)
        .unwrap_or(-1);

    GspDiagInfo {
        subkey,
        adapter,
        enable_gpu_firmware,
        enum_bound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{
        lookup_gpu_profile, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
    };
    use crate::platform::MemoryRegistryStore;

    fn prof_40hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap()
    }

    fn prof_30hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap()
    }

    #[test]
    fn enum_lookup_ignores_spoofed_name_and_set_gsp_writes_enum_key() {
        let reg = MemoryRegistryStore::new();
        let enum_inst = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_000110DE\4&abc&0&0008");
        reg.set_string(
            RegHive::LocalMachine,
            &enum_inst,
            "Driver",
            &format!(r"{GPU_CLASS_GUID}\0002"),
        )
        .unwrap();
        let class_0002 = format!(r"{GPU_CLASS_PATH}\0002");
        reg.set_string(
            RegHive::LocalMachine,
            &class_0002,
            GPU_ADAPTER_STR,
            "NVIDIA GeForce RTX 2070",
        )
        .unwrap();

        let key = find_40hx_class_key_by_enum(&reg).unwrap();
        assert_eq!(key.to_ascii_lowercase(), class_0002.to_ascii_lowercase());
        assert!(!gsp_enabled(&reg));

        let written = set_gsp_enabled(&reg, Some(&prof_40hx()), true).unwrap();
        assert_eq!(
            written.to_ascii_lowercase(),
            class_0002.to_ascii_lowercase()
        );
        assert!(gsp_enabled(&reg));

        let diag = gsp_diag(&reg);
        assert!(diag.enum_bound);
        assert_eq!(diag.subkey, "0002");
        assert_eq!(diag.enable_gpu_firmware, 1);

        set_gsp_enabled(&reg, Some(&prof_40hx()), false).unwrap();
        assert!(!gsp_enabled(&reg));
    }

    #[test]
    fn set_gsp_rejects_name_only_fallback_and_30hx() {
        let reg = MemoryRegistryStore::new();
        let class_0001 = format!(r"{GPU_CLASS_PATH}\0001");
        reg.set_string(
            RegHive::LocalMachine,
            &class_0001,
            GPU_ADAPTER_STR,
            "CMP 40HX",
        )
        .unwrap();

        // Read-only lookup and diag may use name fallback.
        assert!(find_40hx_class_key_by_enum(&reg).is_none());
        assert!(find_40hx_class_key(&reg).is_some());
        let diag = gsp_diag(&reg);
        assert!(!diag.enum_bound);
        assert_eq!(diag.subkey, "0001");

        // Writes MUST NOT fall back to name matching.
        let err = set_gsp_enabled(&reg, Some(&prof_40hx()), true).unwrap_err();
        assert!(matches!(err, CmpError::UnsupportedGpu(_)));
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &class_0001, GPU_ENABLE_FW)
                .unwrap(),
            None
        );

        // Hard safety gate rejects 30HX and unknown profiles.
        let err30 = set_gsp_enabled(&reg, Some(&prof_30hx()), true).unwrap_err();
        assert!(matches!(err30, CmpError::SafetyRejected(_)));
        let err_none = set_gsp_enabled(&reg, None, true).unwrap_err();
        assert!(matches!(err_none, CmpError::SafetyRejected(_)));
    }
}
