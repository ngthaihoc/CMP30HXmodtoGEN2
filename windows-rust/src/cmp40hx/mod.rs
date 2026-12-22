pub mod compute;
pub mod efi;
pub mod gen3_boot;
pub mod gen3_reg;
pub mod gsp;
pub mod rm_windows;
pub mod rm_wire;

pub use compute::{ComputeInspector, ComputeReport, ComputeStatus};
pub use efi::{
    install_default_40hx_efi, verify_boot_entry, EfiInstallReport, BOOT_ENTRY_DESC, EFI_BAK_EXT,
    EFI_BCD_PATH, EFI_FILE_NAME, EFI_STD_FILE_NAME,
};
pub use gen3_boot::{
    acquire_gen3_single_instance, apply_gen3_boot_option_40hx, Gen3BootReport, Gen3InstanceGuard,
    GEN3_40HX_RISK_WARNING_VI, GEN3_EFI_BACKUP_EXT, GEN3_POLICY_DISABLED, GEN3_POLICY_ENABLED,
    GEN3_POLICY_FILE, GEN3_SINGLE_INSTANCE_MUTEX,
};
pub use gen3_reg::{
    disable_pcie_gen3_registry, enable_pcie_gen3_registry, gen3_status_path,
    pcie_link_speed_registry_setting, read_gen3_status, write_gen3_status, GEN3_STATUS_FILE,
    GEN3_TASK_NAME, GPU_PCIE_LINK_SPEED, GPU_PCIE_LINK_SPEED_GEN3,
};
pub use gsp::{
    find_40hx_class_key, find_40hx_class_key_by_enum, gsp_diag, gsp_enabled, set_gsp_enabled,
    GspDiagInfo,
};
pub use rm_windows::{
    query_rm_gpus, query_rm_gpus_with_transports, train_pcie_gen3, train_pcie_gen3_with_transport,
    MockRmGpu, MockRmTransport, RmGpuInfo, RmTrainConfig, RmTrainReport, RmTransport,
};
pub use rm_wire::{
    gen2_reached, gen3_reached, is_transient_rm_status, parse_bus_get_pci_bar_info_bar1_mib,
    pcie_link_status_string, RmLinkInfo, CMP40_PCI_DEV_ID,
};
