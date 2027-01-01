use serde::{Deserialize, Serialize};

pub const GPU_VEN_DEV_40HX: &str = "VEN_10DE&DEV_1F0B";
pub const GPU_VEN_DEV_30HX: &str = "VEN_10DE&DEV_2189";
pub const GPU_CLASS_GUID: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
pub const GPU_CLASS_PATH: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
pub const GPU_ENUM_BASE: &str = r"SYSTEM\CurrentControlSet\Enum\PCI";
pub const GPU_ENABLE_FW: &str = "EnableGpuFirmware";
pub const GPU_ADAPTER_STR: &str = "HardwareInformation.AdapterString";
pub const GPU_ADAPTER_40HX: &str = "CMP 40HX";
pub const GPU_ADAPTER_30HX: &str = "CMP 30HX";
pub const CONFIG_KEY_PATH: &str = r"SOFTWARE\40HXUnlock";

pub const PCI_VENDOR_NVIDIA: u16 = 0x10DE;
pub const PCI_DEV_CMP_40HX: u16 = 0x1F0B;
pub const PCI_DEV_CMP_30HX: u16 = 0x2189;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuProfile {
    pub vendor_id: u16,
    pub device_id: u16,
    pub hardware_id: &'static str,
    pub name: &'static str,
    pub family: &'static str,
    pub max_supported_gen: u32,
    pub firmware_unlock: bool,
    pub has_safe_pl0: bool,
    pub requires_mmio: bool,
}

impl GpuProfile {
    pub fn is_40hx(&self) -> bool {
        self.vendor_id == PCI_VENDOR_NVIDIA && self.device_id == PCI_DEV_CMP_40HX
    }

    pub fn is_30hx(&self) -> bool {
        self.vendor_id == PCI_VENDOR_NVIDIA && self.device_id == PCI_DEV_CMP_30HX
    }

    pub fn gen3_experimental_eligible(&self) -> bool {
        self.is_30hx() || (self.is_40hx() && self.firmware_unlock)
    }
}

pub const SUPPORTED_GPU_PROFILES: [GpuProfile; 2] = [
    GpuProfile {
        vendor_id: PCI_VENDOR_NVIDIA,
        device_id: PCI_DEV_CMP_40HX,
        hardware_id: GPU_VEN_DEV_40HX,
        name: GPU_ADAPTER_40HX,
        family: "TU106",
        max_supported_gen: 3,
        firmware_unlock: true,
        has_safe_pl0: true,
        requires_mmio: true,
    },
    GpuProfile {
        vendor_id: PCI_VENDOR_NVIDIA,
        device_id: PCI_DEV_CMP_30HX,
        hardware_id: GPU_VEN_DEV_30HX,
        name: GPU_ADAPTER_30HX,
        family: "TU116",
        max_supported_gen: 3,
        firmware_unlock: false,
        has_safe_pl0: false,
        requires_mmio: true,
    },
];

pub fn lookup_gpu_profile(vendor_id: u16, device_id: u16) -> Option<GpuProfile> {
    SUPPORTED_GPU_PROFILES
        .iter()
        .find(|p| p.vendor_id == vendor_id && p.device_id == device_id)
        .cloned()
}

/// Hard safety gate: 40HX EFI, GSP (`EnableGpuFirmware=1`), and Gen3 Rust EFI
/// are permitted ONLY for a positively identified CMP 40HX (`10DE:1F0B`).
pub fn firmware_allowed(profile: Option<&GpuProfile>) -> bool {
    match profile {
        Some(p) => p.is_40hx() && p.firmware_unlock,
        None => false,
    }
}

/// Protects CMP 30HX when Enum\PCI contains multiple GPUs or leftover 30HX entries.
pub fn installation_profile_from_names(names: &[String]) -> Option<GpuProfile> {
    if names
        .iter()
        .any(|n| n.to_ascii_uppercase().contains(GPU_VEN_DEV_30HX))
    {
        return lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX);
    }
    if names
        .iter()
        .any(|n| n.to_ascii_uppercase().contains(GPU_VEN_DEV_40HX))
    {
        return lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_profiles_and_safety_gates() {
        let p40 = lookup_gpu_profile(0x10DE, 0x1F0B).unwrap();
        let p30 = lookup_gpu_profile(0x10DE, 0x2189).unwrap();
        assert!(firmware_allowed(Some(&p40)));
        assert!(p40.gen3_experimental_eligible());
        assert!(!firmware_allowed(Some(&p30)));
        assert!(p30.gen3_experimental_eligible());
        assert!(!firmware_allowed(None));
        assert_eq!(p30.max_supported_gen, 3);
        assert!(lookup_gpu_profile(0x10DE, 0x1E87).is_none());
    }

    #[test]
    fn installation_profile_prioritizes_30hx_protection() {
        let names = vec![
            "VEN_10DE&DEV_1F0B&SUBSYS_12345678".to_string(),
            "ven_10de&dev_2189&subsys_408a1458".to_string(),
        ];
        let prof = installation_profile_from_names(&names).unwrap();
        assert!(prof.is_30hx());
        assert!(!firmware_allowed(Some(&prof)));
    }
}
