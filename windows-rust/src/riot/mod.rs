pub mod league_cfg;
pub mod policy;
pub mod registry;
pub mod topology;
pub mod uefi_sign;

pub use league_cfg::{
    backup_path_for_league_cfg, configure_league_config, find_league_configs, restore_league_config,
};
pub use policy::{
    detect_gpu_model, evaluate_riot_status, get_bios_reboot_guide, get_tensor_guide, GpuModel,
    RiotStatus,
};
pub use registry::{
    configure_riot_registry, restore_riot_registry, routing_settings, RiotRegistryBackup,
    RiotRegistryResult, RiotRestoreResult, DX_GRAPHICS_SETTINGS_PATH, DX_USER_GPU_PREFERENCES_PATH,
    FEATURE_SCORE_MS_HYBRID, GRAPHICS_DRIVERS_KEY, RIOT_BACKUP_VALUE_NAME,
};
pub use topology::{
    classify_adapter, extract_short_did, scan_gpu_topology, scan_gpu_topology_with_targets,
    ActiveDisplayTarget, AdapterInfo, AdapterRole, GpuTopology,
};
pub use uefi_sign::{
    build_signing_script, escape_ps_single_quoted, prepare_and_sign_efi, SigningResult,
};
