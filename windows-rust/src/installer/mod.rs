pub mod autostart;
pub mod legacy_migrate;

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::{firmware_allowed, GpuProfile};

pub use autostart::{
    install_fixed_exe_and_autostart, is_autostart_installed, is_owned_task_xml,
    uninstall_autostart, AUTOSTART_ARGS, AUTOSTART_TASK_NAME,
};
pub use legacy_migrate::{
    detect_legacy_install, migrate_legacy_to_unified, LegacyInstallState, LegacyMigrationReport,
    LEGACY_RUN_VALUE_NAME, LEGACY_TASK_NAMES, RUN_KEY_PATH,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InstallSelection {
    pub gen2: bool,
    pub gsp: bool,
    pub efi: bool,
    pub csm_fix: bool,
    pub autostart: bool,
    pub gen3_opt_in: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub profile_name: String,
    pub firmware_allowed: bool,
    pub selection: InstallSelection,
    pub stripped_components: Vec<&'static str>,
}

/// Hard safety gate: strips 40HX-only firmware options (`gsp`, `efi`, `gen3_opt_in`)
/// whenever the target GPU is not a positively identified CMP 40HX.
pub fn filter_selection_for_profile(
    sel: InstallSelection,
    profile: Option<&GpuProfile>,
) -> InstallSelection {
    if firmware_allowed(profile) {
        return sel;
    }
    InstallSelection {
        gen2: sel.gen2,
        gsp: false,
        efi: false,
        csm_fix: sel.csm_fix,
        autostart: sel.autostart,
        gen3_opt_in: false,
    }
}

pub fn validate_install_preconditions(
    is_admin: bool,
    profile: Option<&GpuProfile>,
    sel: InstallSelection,
    legacy_firmware: bool,
    confirmed: bool,
) -> CmpResult<InstallPlan> {
    if !is_admin {
        return Err(CmpError::AccessDenied(
            "administrator privileges are required to install".to_string(),
        ));
    }
    let Some(prof) = profile else {
        return Err(CmpError::UnsupportedGpu(
            "no supported CMP 30HX/40HX GPU detected".to_string(),
        ));
    };

    let fw_ok = firmware_allowed(Some(prof));
    let mut stripped = Vec::new();
    if !fw_ok {
        if sel.gsp {
            stripped.push("gsp");
        }
        if sel.efi {
            stripped.push("efi");
        }
        if sel.gen3_opt_in {
            stripped.push("gen3_opt_in");
        }
        if !stripped.is_empty() {
            return Err(CmpError::SafetyRejected(format!(
                "refusing firmware/GSP/Gen3 options [{}] on {}",
                stripped.join(", "),
                prof.name
            )));
        }
    }

    if legacy_firmware && (sel.efi || sel.gen3_opt_in) {
        return Err(CmpError::Efi(
            "UEFI/EFI unlock cannot be installed on Legacy/CSM firmware".to_string(),
        ));
    }

    if !confirmed {
        return Err(CmpError::ConfirmationRequired(
            "explicit user confirmation is required before modifying system state".to_string(),
        ));
    }

    Ok(InstallPlan {
        profile_name: prof.name.to_string(),
        firmware_allowed: fw_ok,
        selection: filter_selection_for_profile(sel, Some(prof)),
        stripped_components: stripped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{
        lookup_gpu_profile, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
    };

    fn full_selection() -> InstallSelection {
        InstallSelection {
            gen2: true,
            gsp: true,
            efi: true,
            csm_fix: true,
            autostart: true,
            gen3_opt_in: true,
        }
    }

    #[test]
    fn filter_strips_firmware_flags_for_30hx_and_unknown() {
        let p30 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap();
        let p40 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap();
        let raw = full_selection();

        let filtered_30 = filter_selection_for_profile(raw, Some(&p30));
        assert!(filtered_30.gen2 && filtered_30.csm_fix && filtered_30.autostart);
        assert!(!filtered_30.gsp && !filtered_30.efi && !filtered_30.gen3_opt_in);

        let filtered_none = filter_selection_for_profile(raw, None);
        assert!(!filtered_none.gsp && !filtered_none.efi && !filtered_none.gen3_opt_in);

        let filtered_40 = filter_selection_for_profile(raw, Some(&p40));
        assert_eq!(filtered_40, raw);
    }

    #[test]
    fn validate_preconditions_enforces_admin_profile_firmware_legacy_and_confirm() {
        let p30 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap();
        let p40 = lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap();
        let safe_30 = InstallSelection {
            gen2: true,
            csm_fix: true,
            autostart: true,
            ..InstallSelection::default()
        };

        assert!(matches!(
            validate_install_preconditions(false, Some(&p40), safe_30, false, true),
            Err(CmpError::AccessDenied(_))
        ));
        assert!(matches!(
            validate_install_preconditions(true, None, safe_30, false, true),
            Err(CmpError::UnsupportedGpu(_))
        ));
        assert!(matches!(
            validate_install_preconditions(true, Some(&p30), full_selection(), false, true),
            Err(CmpError::SafetyRejected(_))
        ));
        assert!(matches!(
            validate_install_preconditions(true, Some(&p40), full_selection(), true, true),
            Err(CmpError::Efi(_))
        ));
        assert!(matches!(
            validate_install_preconditions(true, Some(&p30), safe_30, true, false),
            Err(CmpError::ConfirmationRequired(_))
        ));

        let plan = validate_install_preconditions(true, Some(&p30), safe_30, true, true).unwrap();
        assert!(!plan.firmware_allowed);
        assert_eq!(plan.selection, safe_30);
    }
}
