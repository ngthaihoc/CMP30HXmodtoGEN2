use serde::{Deserialize, Serialize};

use crate::hardware::CONFIG_KEY_PATH;
use crate::installer::autostart::query_task_xml_with_policy;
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

fn record_check(
    items: &mut Vec<LeftoverItem>,
    kind: LeftoverKind,
    target: impl ToString,
    present: Result<bool, impl std::fmt::Display>,
    detail: &str,
) {
    let detail = match present {
        Ok(false) => return,
        Ok(true) => detail.to_string(),
        Err(e) => format!("Unable to verify: {e}"),
    };
    items.push(LeftoverItem {
        kind,
        target: target.to_string(),
        detail,
    });
}

/// Reports both remnants and checks that could not be completed. On UEFI the
/// supplied mounter may temporarily assign a drive letter to inspect the ESP.
pub fn check_leftovers(deps: UninstallDeps<'_>) -> Vec<LeftoverItem> {
    let mut items = Vec::new();

    // 1. Firmware boot entry.
    if !deps.legacy_firmware {
        match deps.cmd.run("bcdedit.exe", &["/enum", "firmware"]) {
            Ok(out) if out.success() && !out.stdout.trim().is_empty() => {
                for guid in parse_boot_entry_guids(&out.stdout, BOOT_DESC_40HX) {
                    items.push(LeftoverItem {
                        kind: LeftoverKind::BootEntry,
                        target: format!("{{{guid}}}"),
                        detail: format!("Firmware boot entry '{BOOT_DESC_40HX}' still exists"),
                    });
                }
            }
            result => items.push(LeftoverItem {
                kind: LeftoverKind::BootEntry,
                target: BOOT_DESC_40HX.to_string(),
                detail: match result {
                    Ok(out) if out.success() => {
                        "Unable to verify: bcdedit returned no output".into()
                    }
                    Ok(out) => format!("Unable to verify: bcdedit exited with {}", out.status_code),
                    Err(e) => format!("Unable to verify: {e}"),
                },
            }),
        }
    }

    // 2. Run keys (HKCU + HKLM).
    for hive in [RegHive::CurrentUser, RegHive::LocalMachine] {
        let detail = match deps
            .reg
            .get_string(hive, RUN_KEY_PATH, LEGACY_RUN_VALUE_NAME)
        {
            Ok(None) => continue,
            Ok(Some(val)) => val,
            Err(e) => format!("Unable to verify: {e}"),
        };
        let label = match hive {
            RegHive::CurrentUser => "HKCU",
            RegHive::LocalMachine => "HKLM",
        };
        items.push(LeftoverItem {
            kind: LeftoverKind::RunKey,
            target: format!(r"{label}\{RUN_KEY_PATH}\{LEGACY_RUN_VALUE_NAME}"),
            detail,
        });
    }

    // 3. Scheduled tasks.
    for task in UNINSTALL_TASK_NAMES {
        record_check(
            &mut items,
            LeftoverKind::ScheduledTask,
            task,
            query_task_xml_with_policy(deps.cmd, task, false).map(|xml| xml.is_some()),
            "Scheduled task still registered",
        );
    }

    // 4. Project-specific driver services.
    for svc_name in PROJECT_DRIVER_SERVICES {
        record_check(
            &mut items,
            LeftoverKind::DriverService,
            svc_name,
            deps.svc.query_state(svc_name).map(|state| state.is_some()),
            "Driver service still registered",
        );
    }

    // 5. Project-specific driver files.
    let drv_dir = deps.paths.drivers_dir();
    for file_name in PROJECT_DRIVER_FILES {
        let p = drv_dir.join(file_name);
        record_check(
            &mut items,
            LeftoverKind::DriverFile,
            p.display(),
            p.try_exists(),
            "Driver binary still present on disk",
        );
    }

    // 6. ESP files.
    if !deps.legacy_firmware {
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
                record_check(
                    &mut items,
                    LeftoverKind::EspFile,
                    path.display(),
                    path.try_exists(),
                    "ESP artifact still present",
                );
            }
            deps.esp.unmount(&esp_root);
        } else {
            items.push(LeftoverItem {
                kind: LeftoverKind::EspFile,
                target: "EFI System Partition".to_string(),
                detail: "Unable to verify: ESP unavailable".to_string(),
            });
        }
    }

    // 7. ProgramData caches.
    let data_dir = deps.paths.cmp_data_dir();
    for rel in ["gen2_status.txt", "gen3_status.txt", "drivers"] {
        let p = data_dir.join(rel);
        record_check(
            &mut items,
            LeftoverKind::ProgramData,
            p.display(),
            p.try_exists(),
            "ProgramData cache/backup still present",
        );
    }

    // 8. Policy key.
    record_check(
        &mut items,
        LeftoverKind::PolicyKey,
        format_args!(r"HKLM\{CONFIG_KEY_PATH}"),
        deps.reg.key_exists(RegHive::LocalMachine, CONFIG_KEY_PATH),
        "Policy registry key still present",
    );

    // 9. Install directory.
    let install_dir = deps.paths.cmp_install_dir();
    record_check(
        &mut items,
        LeftoverKind::InstallDir,
        install_dir.display(),
        install_dir.try_exists(),
        "Install directory still present",
    );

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
                ("bcdedit.exe", Some("/enum")) => Ok(CommandOutput {
                    status_code: 0,
                    stdout: "identifier {fwbootmgr}\n".into(),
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
    fn unavailable_esp_is_not_a_clean_uefi_scan() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let cmd = StaticCmd {
            has_boot: false,
            has_task: false,
        };
        let scan = |esp: &MockEspMounter, legacy_firmware| {
            check_leftovers(UninstallDeps {
                reg: &MemoryRegistryStore::new(),
                cmd: &cmd,
                esp,
                svc: &StaticSvc(false),
                paths: &paths,
                legacy_firmware,
            })
        };
        let unavailable = MockEspMounter::new(None);
        let items = scan(&unavailable, false);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, LeftoverKind::EspFile);
        assert!(items[0].detail.contains("Unable to verify"));
        let mounted = MockEspMounter::new(Some(tmp.path().to_owned()));
        assert!(scan(&mounted, true).is_empty());
        assert_eq!(mounted.unmount_count(), 0);
        assert!(scan(&mounted, false).is_empty());
        assert_eq!(mounted.unmount_count(), 1);
    }

    #[test]
    fn silent_commands_do_not_prove_absence() {
        let tmp = tempfile::tempdir().unwrap();
        let cmd = crate::platform::MockCommandRunner::new();
        let silent = |status_code| CommandOutput {
            status_code,
            stdout: String::new(),
            stderr: String::new(),
        };
        cmd.set_response("bcdedit.exe", &["/enum", "firmware"], silent(0));
        cmd.set_response(
            "schtasks.exe",
            &["/query", "/tn", "CMPUnlock_AutoStart", "/xml"],
            silent(1),
        );
        let items = check_leftovers(UninstallDeps {
            reg: &MemoryRegistryStore::new(),
            cmd: &cmd,
            esp: &MockEspMounter::new(Some(tmp.path().to_owned())),
            svc: &StaticSvc(false),
            paths: &test_paths(tmp.path()),
            legacy_firmware: false,
        });
        for target in ["CMPUnlock_AutoStart", "40HX Unlock"] {
            assert!(
                items
                    .iter()
                    .any(|item| item.target == target && item.detail.contains("Unable to verify")),
                "missing {target}"
            );
        }
    }

    #[test]
    fn failed_queries_are_reported_alongside_confirmed_leftovers() {
        let tmp = tempfile::tempdir().unwrap();
        let cmd = crate::platform::MockCommandRunner::new();
        cmd.set_response(
            "bcdedit.exe",
            &["/enum", "firmware"],
            CommandOutput {
                status_code: 1,
                stdout: String::new(),
                stderr: "Access denied".into(),
            },
        );
        let items = check_leftovers(UninstallDeps {
            reg: &MemoryRegistryStore::new(),
            cmd: &cmd,
            esp: &MockEspMounter::new(Some(tmp.path().to_owned())),
            svc: &StaticSvc(true),
            paths: &test_paths(tmp.path()),
            legacy_firmware: false,
        });
        for kind in [LeftoverKind::BootEntry, LeftoverKind::ScheduledTask] {
            assert!(
                items
                    .iter()
                    .any(|item| item.kind == kind && item.detail.contains("Unable to verify")),
                "{items:?}"
            );
        }
        assert!(items.iter().any(|item| item.target == "40hx_early"));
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
