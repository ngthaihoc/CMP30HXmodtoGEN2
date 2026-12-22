use serde::{Deserialize, Serialize};

use crate::hardware::CONFIG_KEY_PATH;
use crate::installer::autostart::query_task_xml;
use crate::installer::{LEGACY_RUN_VALUE_NAME, RUN_KEY_PATH};
use crate::platform::RegHive;
use crate::recovery::uninstall::{
    parse_boot_entry_guids, UninstallDeps, BOOT_DESC_40HX, PROJECT_DRIVER_FILES,
    PROJECT_DRIVER_SERVICES, UNINSTALL_TASK_NAMES,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftoverKind {
    BootEntry,
    RunKey,
    ScheduledTask,
    DriverService,
    DriverFile,
    EspFile,
    ProgramData,
    PolicyKey,
    InstallDir,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftoverItem {
    pub kind: LeftoverKind,
    pub target: String,
    pub detail: String,
}

/// Checks for any remaining CMP Unlock artifacts after uninstall.
pub fn check_leftovers(deps: UninstallDeps<'_>) -> Vec<LeftoverItem> {
    let mut items = Vec::new();

    // 1. Firmware boot entry.
    if let Ok(out) = deps.cmd.run("bcdedit.exe", &["/enum", "firmware"]) {
        if out.success() {
            for guid in parse_boot_entry_guids(&out.stdout, BOOT_DESC_40HX) {
                items.push(LeftoverItem {
                    kind: LeftoverKind::BootEntry,
                    target: format!("{{{guid}}}"),
                    detail: format!("Firmware boot entry '{BOOT_DESC_40HX}' still exists"),
                });
            }
        }
    }

    // 2. Run keys (HKCU + HKLM).
    for hive in [RegHive::CurrentUser, RegHive::LocalMachine] {
        if let Ok(Some(val)) = deps
            .reg
            .get_string(hive, RUN_KEY_PATH, LEGACY_RUN_VALUE_NAME)
        {
            let label = match hive {
                RegHive::CurrentUser => "HKCU",
                RegHive::LocalMachine => "HKLM",
            };
            items.push(LeftoverItem {
                kind: LeftoverKind::RunKey,
                target: format!(r"{label}\{RUN_KEY_PATH}\{LEGACY_RUN_VALUE_NAME}"),
                detail: val,
            });
        }
    }

    // 3. Scheduled tasks.
    for task in UNINSTALL_TASK_NAMES {
        if matches!(query_task_xml(deps.cmd, task), Ok(Some(_))) {
            items.push(LeftoverItem {
                kind: LeftoverKind::ScheduledTask,
                target: (*task).to_string(),
                detail: "Scheduled task still registered".to_string(),
            });
        }
    }

    // 4. Project-specific driver services.
    for svc_name in PROJECT_DRIVER_SERVICES {
        if matches!(deps.svc.query_state(svc_name), Ok(Some(_))) {
            items.push(LeftoverItem {
                kind: LeftoverKind::DriverService,
                target: (*svc_name).to_string(),
                detail: "Driver service still registered".to_string(),
            });
        }
    }

    // 5. Project-specific driver files.
    let drv_dir = deps.paths.drivers_dir();
    for file_name in PROJECT_DRIVER_FILES {
        let p = drv_dir.join(file_name);
        if p.exists() {
            items.push(LeftoverItem {
                kind: LeftoverKind::DriverFile,
                target: p.display().to_string(),
                detail: "Driver binary still present on disk".to_string(),
            });
        }
    }

    // 6. ESP files.
    if let Some(esp_root) = deps.esp.mount() {
        let checks = [
            esp_root.join("EFI").join("40HX").join("40HXUNLK.EFI"),
            esp_root.join("EFI").join("40HX").join("40HXUNLK.EFI.c_bak"),
            esp_root.join("EFI").join("40HX").join("GEN3.CFG"),
            esp_root
                .join("EFI")
                .join("Boot")
                .join("bootx64.efi.40hx.bak"),
            esp_root.join("40hx_log.txt"),
        ];
        for path in checks {
            if path.exists() {
                items.push(LeftoverItem {
                    kind: LeftoverKind::EspFile,
                    target: path.display().to_string(),
                    detail: "ESP artifact still present".to_string(),
                });
            }
        }
        deps.esp.unmount(&esp_root);
    }

    // 7. ProgramData caches.
    let data_dir = deps.paths.cmp_data_dir();
    for rel in ["gen2_status.txt", "gen3_status.txt", "drivers"] {
        let p = data_dir.join(rel);
        if p.exists() {
            items.push(LeftoverItem {
                kind: LeftoverKind::ProgramData,
                target: p.display().to_string(),
                detail: "ProgramData cache/backup still present".to_string(),
            });
        }
    }

    // 8. Policy key.
    if matches!(
        deps.reg.key_exists(RegHive::LocalMachine, CONFIG_KEY_PATH),
        Ok(true)
    ) {
        items.push(LeftoverItem {
            kind: LeftoverKind::PolicyKey,
            target: format!(r"HKLM\{CONFIG_KEY_PATH}"),
            detail: "Policy registry key still present".to_string(),
        });
    }

    // 9. Install directory.
    let install_dir = deps.paths.cmp_install_dir();
    if install_dir.exists() {
        items.push(LeftoverItem {
            kind: LeftoverKind::InstallDir,
            target: install_dir.display().to_string(),
            detail: "Install directory still present".to_string(),
        });
    }

    items
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::error::CmpResult;
    use crate::platform::{
        CommandOutput, CommandRunner, MemoryRegistryStore, MockEspMounter, PathConfig,
        RegistryStore, ServiceControl, ServiceState,
    };

    struct StaticSvc(bool);
    impl ServiceControl for StaticSvc {
        fn query_state(&self, name: &str) -> CmpResult<Option<ServiceState>> {
            Ok((self.0 && name == "40hx_early").then_some(ServiceState::Stopped))
        }
        fn create_or_update(&self, _: &str, _: &str, _: &Path) -> CmpResult<()> {
            Ok(())
        }
        fn start(&self, _: &str) -> CmpResult<()> {
            Ok(())
        }
        fn stop(&self, _: &str) -> CmpResult<()> {
            Ok(())
        }
        fn delete(&self, _: &str) -> CmpResult<()> {
            Ok(())
        }
    }

    struct StaticCmd {
        has_boot: bool,
        has_task: bool,
    }
    impl CommandRunner for StaticCmd {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            match (program, args.first().copied()) {
                ("bcdedit.exe", Some("/enum")) if self.has_boot => Ok(CommandOutput {
                    status_code: 0,
                    stdout: "identifier {aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}\ndescription 40HX Unlock\n".to_string(),
                    stderr: String::new(),
                }),
                ("schtasks.exe", Some("/query")) if self.has_task && args[2] == "CMPUnlock_AutoStart" => {
                    Ok(CommandOutput {
                        status_code: 0,
                        stdout: "<Task/>".to_string(),
                        stderr: String::new(),
                    })
                }
                _ => Ok(CommandOutput {
                    status_code: 1,
                    stdout: String::new(),
                    stderr: "The system cannot find the file specified.".to_string(),
                }),
            }
        }
    }

    fn test_paths(base: &Path) -> PathConfig {
        PathConfig {
            program_data: base.join("ProgramData"),
            program_files: base.join("ProgramFiles"),
            system_root: base.join("Windows"),
            local_app_data: base.join("LocalAppData"),
        }
    }

    #[test]
    fn check_leftovers_clean_and_dirty_states() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let reg = MemoryRegistryStore::new();
        let esp_clean = MockEspMounter::new(None);
        let cmd_clean = StaticCmd {
            has_boot: false,
            has_task: false,
        };
        let svc_clean = StaticSvc(false);
        assert!(check_leftovers(UninstallDeps {
            reg: &reg,
            cmd: &cmd_clean,
            esp: &esp_clean,
            svc: &svc_clean,
            paths: &paths,
            legacy_firmware: true,
        })
        .is_empty());

        // Populate every leftover category.
        let esp_root = tmp.path().join("ESP");
        fs::create_dir_all(esp_root.join("EFI").join("40HX")).unwrap();
        fs::write(esp_root.join("EFI").join("40HX").join("40HXUNLK.EFI"), b"x").unwrap();
        fs::create_dir_all(paths.drivers_dir()).unwrap();
        fs::write(paths.drivers_dir().join("40hx_early.sys"), b"x").unwrap();
        fs::create_dir_all(paths.cmp_data_dir()).unwrap();
        fs::write(paths.cmp_data_dir().join("gen2_status.txt"), b"x").unwrap();
        fs::create_dir_all(paths.cmp_install_dir()).unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            RUN_KEY_PATH,
            LEGACY_RUN_VALUE_NAME,
            "x",
        )
        .unwrap();
        reg.set_dword(RegHive::LocalMachine, CONFIG_KEY_PATH, "DriverStrategy", 0)
            .unwrap();

        let esp_dirty = MockEspMounter::new(Some(esp_root));
        let cmd_dirty = StaticCmd {
            has_boot: true,
            has_task: true,
        };
        let svc_dirty = StaticSvc(true);
        let items = check_leftovers(UninstallDeps {
            reg: &reg,
            cmd: &cmd_dirty,
            esp: &esp_dirty,
            svc: &svc_dirty,
            paths: &paths,
            legacy_firmware: false,
        });
        assert_eq!(esp_dirty.unmount_count(), 1);
        for expected in [
            LeftoverKind::BootEntry,
            LeftoverKind::RunKey,
            LeftoverKind::ScheduledTask,
            LeftoverKind::DriverService,
            LeftoverKind::DriverFile,
            LeftoverKind::EspFile,
            LeftoverKind::ProgramData,
            LeftoverKind::PolicyKey,
            LeftoverKind::InstallDir,
        ] {
            assert!(
                items.iter().any(|i| i.kind == expected),
                "missing leftover kind {expected:?}: {items:?}"
            );
        }
    }
}
