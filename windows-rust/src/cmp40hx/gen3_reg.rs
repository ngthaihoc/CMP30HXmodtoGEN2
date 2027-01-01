// Adapted from Cyridd/cmpunlocker v3.0.0 (MIT License).
// Hardened to bind exclusively to CMP 40HX (VEN_10DE&DEV_1F0B) via Enum\PCI
// so RMPcieLinkSpeed is never written to CMP 30HX or unrelated GPUs.

use std::fs;
use std::path::PathBuf;

use crate::cmp40hx::gsp::find_40hx_class_key_by_enum;
use crate::error::{CmpError, CmpResult};
use crate::platform::{PathConfig, RegHive, RegistryStore};

/// NVIDIA RM registry DWORD controlling allowed PCIe link speeds on 40HX.
pub const GPU_PCIE_LINK_SPEED: &str = "RMPcieLinkSpeed";
/// Enables Gen2 (bits 1:0 = 1) and Gen3 (bits 3:2 = 1).
pub const GPU_PCIE_LINK_SPEED_GEN3: u32 = 0x5;
/// SYSTEM scheduled task registered for opt-in post-boot Gen3 activation.
pub const GEN3_TASK_NAME: &str = "40HX PCIe Gen3 Bring-up";
pub const GEN3_STATUS_FILE: &str = "gen3_status.txt";

pub fn gen3_status_path(paths: &PathConfig) -> PathBuf {
    paths.cmp_data_dir().join(GEN3_STATUS_FILE)
}

pub fn write_gen3_status(paths: &PathConfig, text: &str) -> CmpResult<PathBuf> {
    let path = gen3_status_path(paths);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, format!("{text}\n"))?;
    Ok(path)
}

pub fn read_gen3_status(paths: &PathConfig) -> String {
    fs::read_to_string(gen3_status_path(paths)).unwrap_or_default()
}

/// Reads `RMPcieLinkSpeed` strictly from the Enum-bound CMP 40HX (`10DE:1F0B`) Class key.
pub fn pcie_link_speed_registry_setting(reg: &dyn RegistryStore) -> Option<u32> {
    let key = find_40hx_class_key_by_enum(reg)?;
    reg.get_dword(RegHive::LocalMachine, &key, GPU_PCIE_LINK_SPEED)
        .ok()
        .flatten()
}

/// Writes `RMPcieLinkSpeed=0x5` strictly on the Enum-bound CMP 40HX Class key
/// and verifies readback. Never falls back to adapter name matching.
pub fn enable_pcie_gen3_registry(reg: &dyn RegistryStore) -> CmpResult<String> {
    let key = find_40hx_class_key_by_enum(reg).ok_or_else(|| {
        CmpError::UnsupportedGpu(
            "không tìm thấy khóa registry theo PCI ID của CMP 40HX (VEN_10DE&DEV_1F0B)".into(),
        )
    })?;
    reg.set_dword(
        RegHive::LocalMachine,
        &key,
        GPU_PCIE_LINK_SPEED,
        GPU_PCIE_LINK_SPEED_GEN3,
    )?;
    let got = reg.get_dword(RegHive::LocalMachine, &key, GPU_PCIE_LINK_SPEED)?;
    if got != Some(GPU_PCIE_LINK_SPEED_GEN3) {
        return Err(CmpError::Registry(format!(
            "RMPcieLinkSpeed readback mismatch: got {got:?}, want 0x{GPU_PCIE_LINK_SPEED_GEN3:x}"
        )));
    }
    Ok(key)
}

/// Removes `RMPcieLinkSpeed` from the Enum-bound CMP 40HX Class key ONLY when it holds
/// the installer-managed value `0x5`. Custom user values are preserved.
pub fn disable_pcie_gen3_registry(reg: &dyn RegistryStore) -> CmpResult<bool> {
    let Some(key) = find_40hx_class_key_by_enum(reg) else {
        return Ok(false);
    };
    let cur = reg.get_dword(RegHive::LocalMachine, &key, GPU_PCIE_LINK_SPEED)?;
    if cur != Some(GPU_PCIE_LINK_SPEED_GEN3) {
        return Ok(false);
    }
    if !reg.delete_value(RegHive::LocalMachine, &key, GPU_PCIE_LINK_SPEED)?
        || reg
            .get_dword(RegHive::LocalMachine, &key, GPU_PCIE_LINK_SPEED)?
            .is_some()
    {
        return Err(CmpError::Registry(
            "Không xác minh được việc khôi phục RMPcieLinkSpeed.".into(),
        ));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{GPU_CLASS_GUID, GPU_CLASS_PATH, GPU_ENUM_BASE};
    use crate::platform::MemoryRegistryStore;

    fn seed_40hx_enum(reg: &MemoryRegistryStore, sub: &str) -> String {
        let inst = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_000110DE\4&aaa&0&0008");
        reg.set_string(
            RegHive::LocalMachine,
            &inst,
            "Driver",
            &format!(r"{GPU_CLASS_GUID}\{sub}"),
        )
        .unwrap();
        format!(r"{GPU_CLASS_PATH}\{sub}")
    }

    #[test]
    fn enable_and_disable_only_touch_enum_bound_key_and_managed_value() {
        let reg = MemoryRegistryStore::new();
        assert!(enable_pcie_gen3_registry(&reg).is_err());
        assert!(!disable_pcie_gen3_registry(&reg).unwrap());

        let key = seed_40hx_enum(&reg, "0003");
        enable_pcie_gen3_registry(&reg).unwrap();
        assert_eq!(
            pcie_link_speed_registry_setting(&reg),
            Some(GPU_PCIE_LINK_SPEED_GEN3)
        );
        assert!(disable_pcie_gen3_registry(&reg).unwrap());
        assert_eq!(pcie_link_speed_registry_setting(&reg), None);

        // Custom user value (e.g. 0x1) must be preserved.
        reg.set_dword(RegHive::LocalMachine, &key, GPU_PCIE_LINK_SPEED, 0x1)
            .unwrap();
        assert!(!disable_pcie_gen3_registry(&reg).unwrap());
        assert_eq!(pcie_link_speed_registry_setting(&reg), Some(0x1));
    }

    #[test]
    fn status_file_roundtrip_under_cmp_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let paths = PathConfig {
            program_data: dir.path().to_path_buf(),
            program_files: dir.path().join("pf"),
            system_root: dir.path().join("win"),
            local_app_data: dir.path().join("lad"),
        };
        assert_eq!(
            gen3_status_path(&paths),
            dir.path().join("40HXUnlock").join("gen3_status.txt")
        );
        assert_eq!(read_gen3_status(&paths), "");

        let msg = "SUCCESS: 1/1 CMP 40HX GPU(s) trained to PCIe Gen3 (8.0 GT/s)";
        write_gen3_status(&paths, msg).unwrap();
        assert_eq!(read_gen3_status(&paths).trim(), msg);
    }
}
