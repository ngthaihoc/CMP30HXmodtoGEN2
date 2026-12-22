pub mod bus;
pub mod driver;
pub mod pcie;
pub mod probe;
pub mod profile;
pub mod win_bus;
pub mod win_platform;

pub use bus::{HardwareBus, MockHardwareBus};
pub use profile::{
    firmware_allowed, installation_profile_from_names, lookup_gpu_profile, GpuProfile,
    CONFIG_KEY_PATH, GPU_ADAPTER_30HX, GPU_ADAPTER_40HX, GPU_ADAPTER_STR, GPU_CLASS_GUID,
    GPU_CLASS_PATH, GPU_ENABLE_FW, GPU_ENUM_BASE, GPU_VEN_DEV_30HX, GPU_VEN_DEV_40HX,
    PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA, SUPPORTED_GPU_PROFILES,
};
