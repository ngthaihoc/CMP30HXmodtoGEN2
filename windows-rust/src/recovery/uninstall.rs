use std::fs;
use std::path::Path;

use crate::cmp30hx::csm::{
    KEEP_ALIVE_BOOT_ARGS, KEEP_ALIVE_LOGON_ARGS, KEEP_ALIVE_TASK_BOOT, KEEP_ALIVE_TASK_LOGON,
};
use crate::cmp40hx::efi::write_verified;
use crate::cmp40hx::gen3_boot::{GEN3_ARGS, GEN3_POLICY_DISABLED, GEN3_POLICY_ENABLED};
use crate::cmp40hx::gen3_reg::GEN3_TASK_NAME;
use crate::error::{CmpError, CmpResult};
use crate::hardware::probe::has_symlink_component;
use crate::hardware::{
    CONFIG_KEY_PATH, GPU_CLASS_GUID, GPU_CLASS_PATH, GPU_ENABLE_FW, GPU_ENUM_BASE, GPU_VEN_DEV_40HX,
};
use crate::installer::autostart::{is_owned_task_xml, parse_task_exec_actions, query_task_xml};
use crate::installer::legacy_migrate::is_owned_legacy_command;
use crate::installer::{AUTOSTART_ARGS, AUTOSTART_TASK_NAME, LEGACY_RUN_VALUE_NAME, RUN_KEY_PATH};
use crate::platform::{
    CommandRunner, EspMounter, PathConfig, RegHive, RegistryStore, ServiceControl,
};
use crate::resources::{is_valid_pe_efi, EFI_40HX_DEFAULT_BYTES, EFI_40HX_GEN3_BYTES};

pub const BOOT_DESC_40HX: &str = "40HX Unlock";
pub const GPU_PCIE_LINK_SPEED: &str = "RMPcieLinkSpeed";
pub const GPU_PCIE_LINK_SPEED_GEN3: u32 = 0x5;

pub const PROJECT_DRIVER_SERVICES: &[&str] = &["40hx_bridge", "40hx_early", "40hx_early-d"];
pub const PROJECT_DRIVER_FILES: &[&str] =
    &["40hx_bridge.sys", "40hx_early-d.sys", "40hx_early.sys"];

/// All historical, Gen3, unified autostart, and CSM keep-alive scheduled task names.
pub const UNINSTALL_TASK_NAMES: &[&str] = &[
    "CMP30HX_Gen2_Unlock",
    "CMP30HX_Gen2_Unlock_User",
    "40HXGen2",
    "40HX PCIe Gen2 Bring-up",
    "40HX PCIe Gen3 Bring-up",
    "40HXGen2Retry",
    "40HXGspEnsure",
    "CMPUnlock_AutoStart",
    "CMP30HX_CSM_KeepAlive_Boot",
    "CMP30HX_CSM_KeepAlive_Logon",
];

pub struct UninstallDeps<'a> {
    pub reg: &'a dyn RegistryStore,
    pub cmd: &'a dyn CommandRunner,
    pub esp: &'a dyn EspMounter,
    pub svc: &'a dyn ServiceControl,
    pub paths: &'a PathConfig,
    pub legacy_firmware: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UninstallReport {
    pub removed_tasks: Vec<String>,
    pub removed_run_keys: Vec<RegHive>,
    pub removed_boot_entry: bool,
    pub esp_restored: bool,
    pub esp_removed_files: Vec<String>,
    pub removed_driver_services: Vec<String>,
    pub removed_driver_files: Vec<String>,
    pub removed_gsp_key: bool,
    pub removed_gen3_reg_key: bool,
    pub cleared_program_data: bool,
    pub cleared_policy_key: bool,
    pub cleared_install_dir: bool,
    pub errors: Vec<String>,
}

/// Strictly resolves the display Class subkey bound to `VEN_10DE&DEV_1F0B` via `Enum\PCI`.
/// Never falls back to adapter display name matching for destructive registry writes/deletes.
pub(crate) fn find_40hx_class_key_by_enum(reg: &dyn RegistryStore) -> Option<String> {
    let devs = reg
        .enum_subkeys(RegHive::LocalMachine, GPU_ENUM_BASE)
        .ok()?;
    let guid_low = GPU_CLASS_GUID.to_ascii_lowercase();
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
            if drv.to_ascii_lowercase().contains(&guid_low) {
                if let Some(sub) = drv.rsplit('\\').next().filter(|s| !s.is_empty()) {
                    return Some(format!(r"{GPU_CLASS_PATH}\{sub}"));
                }
            }
        }
    }
    None
}

pub(crate) fn parse_boot_entry_guids(output: &str, desc: &str) -> Vec<String> {
    let mut guids = Vec::new();
    let mut cur_guid = String::new();
    for line in output.lines() {
        let low = line.to_ascii_lowercase();
        if !low.contains("displayorder") && !low.contains("bootsequence") {
            if let Some(g) = extract_guid(line) {
                cur_guid = g;
            }
        }
        if line.contains(desc) && !cur_guid.is_empty() {
            guids.push(cur_guid.clone());
            cur_guid.clear();
        }
    }
    guids
}

fn extract_guid(line: &str) -> Option<String> {
    let start = line.find('{')?;
    let end = line[start..].find('}')?;
    let inner = &line[start + 1..start + end];
    if inner.len() == 36 && inner.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        Some(inner.to_string())
    } else {
        None
    }
}

fn is_known_40hx_efi(bytes: &[u8]) -> bool {
    bytes == EFI_40HX_DEFAULT_BYTES || bytes == EFI_40HX_GEN3_BYTES
}

fn is_owned_uninstall_task(task: &str, xml: &str, paths: &PathConfig) -> bool {
    let exe = paths.cmp_installed_exe();
    match task {
        AUTOSTART_TASK_NAME => is_owned_task_xml(xml, &exe, AUTOSTART_ARGS),
        GEN3_TASK_NAME => is_owned_task_xml(xml, &exe, GEN3_ARGS),
        KEEP_ALIVE_TASK_BOOT => is_owned_task_xml(xml, &exe, KEEP_ALIVE_BOOT_ARGS),
        KEEP_ALIVE_TASK_LOGON => is_owned_task_xml(xml, &exe, KEEP_ALIVE_LOGON_ARGS),
        _ => {
            let actions = parse_task_exec_actions(xml);
            !actions.is_empty()
                && actions
                    .iter()
                    .all(|(cmd, _)| is_owned_legacy_command(cmd, paths))
        }
    }
}

fn restore_efi_backup(target: &Path, backup: &Path) -> CmpResult<()> {
    let original = fs::read(backup)?;
    if !is_valid_pe_efi(&original) {
        return Err(CmpError::Efi(
            "bootx64.efi.40hx.bak is not a valid PE/EFI image (MZ + >= 0x2000 bytes)".to_string(),
        ));
    }
    if target.try_exists()? {
        let current = fs::read(target)?;
        if !is_known_40hx_efi(&current) {
            return Err(CmpError::SafetyRejected(
                "bootx64.efi does not match a known CMP 40HX EFI image; preserving both files"
                    .to_string(),
            ));
        }
    }
    write_verified(target, &original)?;
    fs::remove_file(backup)?;
    Ok(())
}

fn remove_dir_safe(path: &Path) -> CmpResult<bool> {
    if !path.exists() {
        return Ok(false);
    }
    if has_symlink_component(path) {
        return Err(CmpError::SafetyRejected(format!(
            "refusing to remove directory through symlink/reparse path: {}",
            path.display()
        )));
    }
    fs::remove_dir_all(path)?;
    Ok(true)
}

/// Removes all CMP Unlock tasks, boot entries, ESP images (restoring `bootx64.efi` from backup),
/// project-specific drivers only, 40HX-bound registry values, data caches, policy key, and install dir.
pub fn uninstall_all(deps: UninstallDeps<'_>) -> UninstallReport {
    let mut report = UninstallReport::default();

    // 1. Scheduled tasks (verify XML ownership before deleting).
    for task in UNINSTALL_TASK_NAMES {
        let xml = match query_task_xml(deps.cmd, task) {
            Ok(Some(xml)) => xml,
            Ok(None) => continue,
            Err(e) => {
                report.errors.push(format!("query task {task}: {e}"));
                continue;
            }
        };
        if !is_owned_uninstall_task(task, &xml, deps.paths) {
            report
                .errors
                .push(format!("refusing to delete foreign task {task}"));
            continue;
        }
        match deps
            .cmd
            .run("schtasks.exe", &["/delete", "/tn", task, "/f"])
        {
            Ok(out) if out.success() => report.removed_tasks.push((*task).to_string()),
            Ok(out) => report.errors.push(format!(
                "delete task {task} failed: {}",
                out.combined().trim()
            )),
            Err(e) => report.errors.push(format!("delete task {task}: {e}")),
        }
    }

    // 2. Run keys (HKCU + HKLM).
    for hive in [RegHive::CurrentUser, RegHive::LocalMachine] {
        if let Ok(true) = deps
            .reg
            .delete_value(hive, RUN_KEY_PATH, LEGACY_RUN_VALUE_NAME)
        {
            report.removed_run_keys.push(hive);
        }
    }

    // 3. UEFI firmware boot entry "40HX Unlock".
    if let Ok(out) = deps.cmd.run("bcdedit.exe", &["/enum", "firmware"]) {
        if out.success() {
            for guid in parse_boot_entry_guids(&out.stdout, BOOT_DESC_40HX) {
                let id = format!("{{{guid}}}");
                match deps.cmd.run("bcdedit.exe", &["/delete", &id, "/f"]) {
                    Ok(del_out) if del_out.success() => report.removed_boot_entry = true,
                    Ok(del_out) => report.errors.push(format!(
                        "bcdedit delete {id} failed: {}",
                        del_out.combined().trim()
                    )),
                    Err(e) => report.errors.push(format!("bcdedit delete {id}: {e}")),
                }
            }
        }
    }

    // 4. ESP files & bootx64.efi restoration.
    if let Some(esp_root) = deps.esp.mount() {
        let boot_std = esp_root.join("EFI").join("Boot").join("bootx64.efi");
        let boot_bak = esp_root
            .join("EFI")
            .join("Boot")
            .join("bootx64.efi.40hx.bak");
        let mut boot_restore_failed = false;
        if boot_bak.exists() {
            match restore_efi_backup(&boot_std, &boot_bak) {
                Ok(()) => report.esp_restored = true,
                Err(e) => {
                    boot_restore_failed = true;
                    report.errors.push(format!("restore bootx64.efi: {e}"));
                }
            }
        }

        let efi_dir = esp_root.join("EFI").join("40HX");
        for rel in ["40HXUNLK.EFI", "40HXUNLK.EFI.c_bak", "GEN3.CFG"] {
            if rel == "40HXUNLK.EFI.c_bak" && boot_restore_failed {
                continue;
            }
            let p = efi_dir.join(rel);
            if !p.exists() {
                continue;
            }
            let owned = match rel {
                "40HXUNLK.EFI" | "40HXUNLK.EFI.c_bak" => {
                    fs::read(&p).is_ok_and(|bytes| is_known_40hx_efi(&bytes))
                }
                "GEN3.CFG" => fs::read_to_string(&p)
                    .is_ok_and(|text| text == GEN3_POLICY_ENABLED || text == GEN3_POLICY_DISABLED),
                _ => false,
            };
            if !owned {
                continue;
            }
            match fs::remove_file(&p) {
                Ok(()) => report.esp_removed_files.push(rel.to_string()),
                Err(e) => report.errors.push(format!("remove {rel}: {e}")),
            }
        }
        if let Ok(mut entries) = fs::read_dir(&efi_dir) {
            if entries.next().is_none() {
                let _ = fs::remove_dir(&efi_dir);
            }
        }

        let efi_log = esp_root.join("40hx_log.txt");
        if efi_log.exists() {
            match fs::remove_file(&efi_log) {
                Ok(()) => report.esp_removed_files.push("40hx_log.txt".to_string()),
                Err(e) => report.errors.push(format!("remove 40hx_log.txt: {e}")),
            }
        }
        deps.esp.unmount(&esp_root);
    } else if !deps.legacy_firmware {
        report
            .errors
            .push("unable to mount EFI System Partition to inspect/restore files".to_string());
    }

    // 5. Project-specific driver services only (never WinRing0 / ThrottleStop).
    for svc_name in PROJECT_DRIVER_SERVICES {
        if let Ok(Some(_)) = deps.svc.query_state(svc_name) {
            let _ = deps.svc.stop(svc_name);
            match deps.svc.delete(svc_name) {
                Ok(()) => report.removed_driver_services.push((*svc_name).to_string()),
                Err(e) => report
                    .errors
                    .push(format!("delete service {svc_name}: {e}")),
            }
        }
    }

    // 6. Project-specific driver files only.
    let drv_dir = deps.paths.drivers_dir();
    for file_name in PROJECT_DRIVER_FILES {
        let p = drv_dir.join(file_name);
        if p.exists() {
            match fs::remove_file(&p) {
                Ok(()) => report.removed_driver_files.push((*file_name).to_string()),
                Err(e) => report.errors.push(format!("remove {file_name}: {e}")),
            }
        }
    }

    // 7 & 8. Strictly 40HX Enum-bound registry values.
    if let Some(class_key) = find_40hx_class_key_by_enum(deps.reg) {
        if let Ok(true) = deps
            .reg
            .delete_value(RegHive::LocalMachine, &class_key, GPU_ENABLE_FW)
        {
            report.removed_gsp_key = true;
        }
        if let Ok(Some(GPU_PCIE_LINK_SPEED_GEN3)) =
            deps.reg
                .get_dword(RegHive::LocalMachine, &class_key, GPU_PCIE_LINK_SPEED)
        {
            if let Ok(true) =
                deps.reg
                    .delete_value(RegHive::LocalMachine, &class_key, GPU_PCIE_LINK_SPEED)
            {
                report.removed_gen3_reg_key = true;
            }
        }
    }

    // 9. ProgramData\40HXUnlock.
    match remove_dir_safe(&deps.paths.cmp_data_dir()) {
        Ok(removed) => report.cleared_program_data = removed,
        Err(e) => report.errors.push(format!("clear ProgramData dir: {e}")),
    }

    // 10. Policy key HKLM\SOFTWARE\40HXUnlock.
    match deps.reg.delete_key(RegHive::LocalMachine, CONFIG_KEY_PATH) {
        Ok(removed) => report.cleared_policy_key = removed,
        Err(e) => report.errors.push(format!("delete policy key: {e}")),
    }

    // 11. ProgramFiles\CMP Unlock.
    match remove_dir_safe(&deps.paths.cmp_install_dir()) {
        Ok(removed) => report.cleared_install_dir = removed,
        Err(e) => report.errors.push(format!("clear install dir: {e}")),
    }

    report
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use super::*;
    use crate::platform::{CommandOutput, MemoryRegistryStore, MockEspMounter, ServiceState};

    #[derive(Default)]
    struct MockServices {
        present: Mutex<BTreeSet<String>>,
        deleted: Mutex<Vec<String>>,
    }

    impl ServiceControl for MockServices {
        fn query_state(&self, name: &str) -> CmpResult<Option<ServiceState>> {
            Ok(self
                .present
                .lock()
                .unwrap()
                .contains(name)
                .then_some(ServiceState::Running))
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
        fn delete(&self, name: &str) -> CmpResult<()> {
            self.present.lock().unwrap().remove(name);
            self.deleted.lock().unwrap().push(name.to_string());
            Ok(())
        }
    }

    #[derive(Default)]
    struct MockUninstallCmd {
        tasks: Mutex<std::collections::BTreeMap<String, String>>,
        bcdedit_out: Mutex<String>,
        deleted_guids: Mutex<Vec<String>>,
    }

    impl MockUninstallCmd {
        fn insert_owned(&self, name: &str, exe: &Path, args: &str) {
            self.tasks.lock().unwrap().insert(
                name.to_string(),
                format!(
                    "<Task><Actions><Exec><Command>{}</Command><Arguments>{args}</Arguments></Exec></Actions></Task>",
                    exe.display()
                ),
            );
        }
    }

    impl CommandRunner for MockUninstallCmd {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            match (program, args.first().copied()) {
                ("schtasks.exe", Some("/query")) => {
                    let name = args[2];
                    match self.tasks.lock().unwrap().get(name).cloned() {
                        Some(xml) => Ok(CommandOutput {
                            status_code: 0,
                            stdout: xml,
                            stderr: String::new(),
                        }),
                        None => Ok(CommandOutput {
                            status_code: 1,
                            stdout: String::new(),
                            stderr: "ERROR: The system cannot find the file specified.".to_string(),
                        }),
                    }
                }
                ("schtasks.exe", Some("/delete")) => {
                    let name = args[2];
                    let ok = self.tasks.lock().unwrap().remove(name).is_some();
                    Ok(CommandOutput {
                        status_code: if ok { 0 } else { 1 },
                        stdout: String::new(),
                        stderr: String::new(),
                    })
                }
                ("bcdedit.exe", Some("/enum")) => Ok(CommandOutput {
                    status_code: 0,
                    stdout: self.bcdedit_out.lock().unwrap().clone(),
                    stderr: String::new(),
                }),
                ("bcdedit.exe", Some("/delete")) => {
                    let guid = args[1].to_string();
                    self.deleted_guids.lock().unwrap().push(guid);
                    *self.bcdedit_out.lock().unwrap() = String::new();
                    Ok(CommandOutput {
                        status_code: 0,
                        stdout: "OK".to_string(),
                        stderr: String::new(),
                    })
                }
                _ => Ok(CommandOutput {
                    status_code: 1,
                    stdout: String::new(),
                    stderr: "not found".to_string(),
                }),
            }
        }
    }

    fn valid_efi_bytes(tag: u8) -> Vec<u8> {
        let mut buf = vec![tag; 0x2400];
        buf[0] = b'M';
        buf[1] = b'Z';
        buf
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
    fn uninstall_all_restores_esp_protects_generic_drivers_and_custom_rm_speed() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let esp_root = tmp.path().join("ESP");
        let efi_boot = esp_root.join("EFI").join("Boot");
        let efi_40 = esp_root.join("EFI").join("40HX");
        fs::create_dir_all(&efi_boot).unwrap();
        fs::create_dir_all(&efi_40).unwrap();

        let original_boot = valid_efi_bytes(0xAA);
        fs::write(
            efi_boot.join("bootx64.efi"),
            crate::resources::EFI_40HX_GEN3_BYTES,
        )
        .unwrap();
        fs::write(efi_boot.join("bootx64.efi.40hx.bak"), &original_boot).unwrap();
        fs::write(
            efi_40.join("40HXUNLK.EFI"),
            crate::resources::EFI_40HX_GEN3_BYTES,
        )
        .unwrap();
        fs::write(
            efi_40.join("40HXUNLK.EFI.c_bak"),
            crate::resources::EFI_40HX_DEFAULT_BYTES,
        )
        .unwrap();
        fs::write(efi_40.join("GEN3.CFG"), b"CMP40HX_GEN3_V1=1\n").unwrap();
        fs::write(esp_root.join("40hx_log.txt"), b"efi log").unwrap();

        fs::create_dir_all(paths.drivers_dir()).unwrap();
        fs::write(paths.drivers_dir().join("40hx_bridge.sys"), b"p1").unwrap();
        fs::write(paths.drivers_dir().join("WinRing0x64.sys"), b"shared").unwrap();
        fs::write(paths.drivers_dir().join("ThrottleStop.sys"), b"shared").unwrap();
        fs::create_dir_all(paths.cmp_data_dir()).unwrap();
        fs::write(paths.cmp_data_dir().join("gen2_status.txt"), b"old").unwrap();
        fs::create_dir_all(paths.cmp_install_dir()).unwrap();
        fs::write(paths.cmp_installed_exe(), b"MZ-app").unwrap();

        let reg = MemoryRegistryStore::new();
        reg.set_string(
            RegHive::LocalMachine,
            &format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_0\inst0"),
            "Driver",
            &format!(r"{GPU_CLASS_GUID}\0001"),
        )
        .unwrap();
        let class_40 = format!(r"{GPU_CLASS_PATH}\0001");
        reg.set_dword(RegHive::LocalMachine, &class_40, GPU_ENABLE_FW, 1)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, &class_40, GPU_PCIE_LINK_SPEED, 0x5)
            .unwrap();
        // Custom 30HX key must never be touched.
        let class_30 = format!(r"{GPU_CLASS_PATH}\0002");
        reg.set_dword(RegHive::LocalMachine, &class_30, GPU_ENABLE_FW, 0)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, CONFIG_KEY_PATH, "DriverStrategy", 1)
            .unwrap();
        reg.set_string(
            RegHive::CurrentUser,
            RUN_KEY_PATH,
            LEGACY_RUN_VALUE_NAME,
            "x",
        )
        .unwrap();

        let cmd = MockUninstallCmd::default();
        cmd.insert_owned(
            AUTOSTART_TASK_NAME,
            &paths.cmp_installed_exe(),
            AUTOSTART_ARGS,
        );
        cmd.insert_owned(GEN3_TASK_NAME, &paths.cmp_installed_exe(), GEN3_ARGS);
        cmd.insert_owned(
            KEEP_ALIVE_TASK_BOOT,
            &paths.cmp_installed_exe(),
            KEEP_ALIVE_BOOT_ARGS,
        );
        *cmd.bcdedit_out.lock().unwrap() = "\
            identifier              {11111111-2222-3333-4444-555555555555}\n\
            description             40HX Unlock\n"
            .to_string();

        let svc = MockServices::default();
        svc.present
            .lock()
            .unwrap()
            .insert("40hx_bridge".to_string());
        svc.present
            .lock()
            .unwrap()
            .insert("WinRing0_1_2_0".to_string());
        svc.present
            .lock()
            .unwrap()
            .insert("ThrottleStop".to_string());

        let esp = MockEspMounter::new(Some(esp_root.clone()));
        let report = uninstall_all(UninstallDeps {
            reg: &reg,
            cmd: &cmd,
            esp: &esp,
            svc: &svc,
            paths: &paths,
            legacy_firmware: false,
        });

        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(report.esp_restored);
        assert_eq!(
            fs::read(efi_boot.join("bootx64.efi")).unwrap(),
            original_boot
        );
        assert!(!efi_boot.join("bootx64.efi.40hx.bak").exists());
        assert!(!efi_40.exists());
        assert!(!esp_root.join("40hx_log.txt").exists());
        assert_eq!(esp.unmount_count(), 1);
        assert!(report.removed_boot_entry);
        assert_eq!(report.removed_driver_services, vec!["40hx_bridge"]);
        assert!(svc.present.lock().unwrap().contains("WinRing0_1_2_0"));
        assert!(svc.present.lock().unwrap().contains("ThrottleStop"));
        assert_eq!(report.removed_driver_files, vec!["40hx_bridge.sys"]);
        assert!(paths.drivers_dir().join("WinRing0x64.sys").exists());
        assert!(paths.drivers_dir().join("ThrottleStop.sys").exists());
        assert!(report.removed_gsp_key);
        assert!(report.removed_gen3_reg_key);
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &class_30, GPU_ENABLE_FW)
                .unwrap(),
            Some(0)
        );
        assert!(report.cleared_program_data);
        assert!(report.cleared_policy_key);
        assert!(report.cleared_install_dir);
    }

    #[test]
    fn uninstall_preserves_custom_rm_pcie_link_speed_and_rejects_corrupt_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let esp_root = tmp.path().join("ESP");
        let efi_boot = esp_root.join("EFI").join("Boot");
        fs::create_dir_all(&efi_boot).unwrap();
        fs::write(efi_boot.join("bootx64.efi"), valid_efi_bytes(0xBB)).unwrap();
        fs::write(efi_boot.join("bootx64.efi.40hx.bak"), b"corrupt").unwrap();

        let reg = MemoryRegistryStore::new();
        reg.set_string(
            RegHive::LocalMachine,
            &format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_0\inst0"),
            "Driver",
            &format!(r"{GPU_CLASS_GUID}\0001"),
        )
        .unwrap();
        let class_40 = format!(r"{GPU_CLASS_PATH}\0001");
        reg.set_dword(RegHive::LocalMachine, &class_40, GPU_PCIE_LINK_SPEED, 0x2)
            .unwrap();

        let cmd = MockUninstallCmd::default();
        let svc = MockServices::default();
        let esp = MockEspMounter::new(Some(esp_root));
        let report = uninstall_all(UninstallDeps {
            reg: &reg,
            cmd: &cmd,
            esp: &esp,
            svc: &svc,
            paths: &paths,
            legacy_firmware: false,
        });

        assert!(!report.esp_restored);
        assert!(!report.errors.is_empty());
        assert_eq!(
            fs::read(efi_boot.join("bootx64.efi")).unwrap(),
            valid_efi_bytes(0xBB)
        );
        assert!(efi_boot.join("bootx64.efi.40hx.bak").exists());
        assert!(!report.removed_gen3_reg_key);
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &class_40, GPU_PCIE_LINK_SPEED)
                .unwrap(),
            Some(0x2)
        );
    }

    #[test]
    fn helpers_and_error_paths_in_uninstall() {
        // parse_boot_entry_guids skips displayorder/bootsequence and invalid GUIDs.
        let bcd = "\
            displayorder {11111111-2222-3333-4444-555555555555}\n\
            bootsequence {aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}\n\
            identifier {bad}\n\
            description 40HX Unlock\n\
            identifier {12345678-1234-1234-1234-123456789abc}\n\
            description Other OS\n\
            identifier {87654321-4321-4321-4321-cba987654321}\n\
            description 40HX Unlock\n";
        assert_eq!(
            parse_boot_entry_guids(bcd, BOOT_DESC_40HX),
            vec!["87654321-4321-4321-4321-cba987654321"]
        );

        // find_40hx_class_key_by_enum edge cases.
        let reg = MemoryRegistryStore::new();
        assert_eq!(find_40hx_class_key_by_enum(&reg), None);
        reg.insert_key(
            RegHive::LocalMachine,
            &format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_2189&SUBSYS_0\inst0"),
        );
        reg.insert_key(
            RegHive::LocalMachine,
            &format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_0\no_drv"),
        );
        reg.set_string(
            RegHive::LocalMachine,
            &format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_0\wrong_guid"),
            "Driver",
            r"{00000000-0000-0000-0000-000000000000}\0001",
        )
        .unwrap();
        assert_eq!(find_40hx_class_key_by_enum(&reg), None);

        // Legacy firmware with ESP=None produces no ESP error.
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let cmd = MockUninstallCmd::default();
        let svc = MockServices::default();
        let esp_none = MockEspMounter::new(None);
        let legacy_rep = uninstall_all(UninstallDeps {
            reg: &reg,
            cmd: &cmd,
            esp: &esp_none,
            svc: &svc,
            paths: &paths,
            legacy_firmware: true,
        });
        assert!(legacy_rep.errors.is_empty());

        // UEFI firmware with ESP=None records an error.
        let uefi_rep = uninstall_all(UninstallDeps {
            reg: &reg,
            cmd: &cmd,
            esp: &esp_none,
            svc: &svc,
            paths: &paths,
            legacy_firmware: false,
        });
        assert!(uefi_rep
            .errors
            .iter()
            .any(|e| e.contains("EFI System Partition")));

        // Failing bcdedit /delete, failing svc.delete, failing reg.delete_key, and non-empty EFI\40HX.
        struct FailCmd;
        impl CommandRunner for FailCmd {
            fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
                match (program, args.first().copied()) {
                    ("bcdedit.exe", Some("/enum")) => Ok(CommandOutput {
                        status_code: 0,
                        stdout: "\
                            identifier {11111111-2222-3333-4444-555555555555}\n\
                            description 40HX Unlock\n\
                            identifier {22222222-3333-4444-5555-666666666666}\n\
                            description 40HX Unlock\n"
                            .to_string(),
                        stderr: String::new(),
                    }),
                    ("bcdedit.exe", Some("/delete")) => {
                        if args[1].contains("11111111") {
                            Ok(CommandOutput {
                                status_code: 1,
                                stdout: String::new(),
                                stderr: "bcd denied".to_string(),
                            })
                        } else {
                            Err(CmpError::Command {
                                program: "bcdedit.exe".to_string(),
                                message: "exec error".to_string(),
                            })
                        }
                    }
                    _ => Err(CmpError::Command {
                        program: program.to_string(),
                        message: "ignored".to_string(),
                    }),
                }
            }
        }
        struct FailDeleteSvc;
        impl ServiceControl for FailDeleteSvc {
            fn query_state(&self, name: &str) -> CmpResult<Option<ServiceState>> {
                Ok((name == "40hx_bridge").then_some(ServiceState::Stopped))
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
            fn delete(&self, name: &str) -> CmpResult<()> {
                Err(CmpError::Other(format!("cannot delete {name}")))
            }
        }
        struct FailDeleteKeyReg;
        impl RegistryStore for FailDeleteKeyReg {
            fn get_dword(&self, _: RegHive, _: &str, _: &str) -> CmpResult<Option<u32>> {
                Ok(None)
            }
            fn set_dword(&self, _: RegHive, _: &str, _: &str, _: u32) -> CmpResult<()> {
                Ok(())
            }
            fn get_string(&self, _: RegHive, _: &str, _: &str) -> CmpResult<Option<String>> {
                Ok(None)
            }
            fn set_string(&self, _: RegHive, _: &str, _: &str, _: &str) -> CmpResult<()> {
                Ok(())
            }
            fn delete_value(&self, _: RegHive, _: &str, _: &str) -> CmpResult<bool> {
                Ok(false)
            }
            fn delete_key(&self, _: RegHive, _: &str) -> CmpResult<bool> {
                Err(CmpError::AccessDenied("policy locked".to_string()))
            }
            fn key_exists(&self, _: RegHive, _: &str) -> CmpResult<bool> {
                Ok(false)
            }
            fn enum_subkeys(&self, _: RegHive, _: &str) -> CmpResult<Vec<String>> {
                Ok(Vec::new())
            }
        }

        let esp_root = tmp.path().join("ESP_keep");
        let efi_40 = esp_root.join("EFI").join("40HX");
        fs::create_dir_all(&efi_40).unwrap();
        fs::write(efi_40.join("40HXUNLK.EFI"), b"efi").unwrap();
        fs::write(efi_40.join("user_keep.txt"), b"keep").unwrap();
        let esp_keep = MockEspMounter::new(Some(esp_root));

        let err_rep = uninstall_all(UninstallDeps {
            reg: &FailDeleteKeyReg,
            cmd: &FailCmd,
            esp: &esp_keep,
            svc: &FailDeleteSvc,
            paths: &paths,
            legacy_firmware: false,
        });
        assert!(efi_40.exists()); // non-empty directory preserved
        assert_eq!(fs::read(efi_40.join("40HXUNLK.EFI")).unwrap(), b"efi");
        assert!(err_rep.errors.iter().any(|e| e.contains("bcd denied")));
        assert!(err_rep.errors.iter().any(|e| e.contains("exec error")));
        assert!(err_rep.errors.iter().any(|e| e.contains("cannot delete")));
        assert!(err_rep.errors.iter().any(|e| e.contains("policy locked")));

        // remove_dir_safe rejects symlink directory when OS permits creating one.
        let sym_target = tmp.path().join("sym_target");
        let sym_link = tmp.path().join("sym_link");
        fs::create_dir_all(&sym_target).unwrap();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&sym_target, &sym_link).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&sym_target, &sym_link).is_ok();
        if linked {
            assert!(matches!(
                remove_dir_safe(&sym_link),
                Err(CmpError::SafetyRejected(_))
            ));
        }
    }

    #[test]
    fn uninstall_refuses_foreign_task_and_foreign_bootx64_target() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let esp_root = tmp.path().join("ESP_foreign");
        let efi_boot = esp_root.join("EFI").join("Boot");
        let efi_40 = esp_root.join("EFI").join("40HX");
        fs::create_dir_all(&efi_boot).unwrap();
        fs::create_dir_all(&efi_40).unwrap();

        let foreign_boot = valid_efi_bytes(0xCC);
        let backup_boot = valid_efi_bytes(0xDD);
        fs::write(efi_boot.join("bootx64.efi"), &foreign_boot).unwrap();
        fs::write(efi_boot.join("bootx64.efi.40hx.bak"), &backup_boot).unwrap();
        fs::write(efi_40.join("40HXUNLK.EFI.c_bak"), EFI_40HX_DEFAULT_BYTES).unwrap();
        fs::write(efi_40.join("GEN3.CFG"), b"FOREIGN_CFG=1\n").unwrap();

        let cmd = MockUninstallCmd::default();
        cmd.tasks.lock().unwrap().insert(
            AUTOSTART_TASK_NAME.to_string(),
            "<Task><Actions><Exec><Command>C:\\Other\\agent.exe</Command><Arguments>--run</Arguments></Exec></Actions></Task>".to_string(),
        );
        let reg = MemoryRegistryStore::new();
        let svc = MockServices::default();
        let esp = MockEspMounter::new(Some(esp_root));
        let rep = uninstall_all(UninstallDeps {
            reg: &reg,
            cmd: &cmd,
            esp: &esp,
            svc: &svc,
            paths: &paths,
            legacy_firmware: false,
        });

        assert!(rep.removed_tasks.is_empty());
        assert!(cmd.tasks.lock().unwrap().contains_key(AUTOSTART_TASK_NAME));
        assert!(rep
            .errors
            .iter()
            .any(|e| e.contains("foreign task CMPUnlock_AutoStart")));
        assert!(!rep.esp_restored);
        assert_eq!(
            fs::read(efi_boot.join("bootx64.efi")).unwrap(),
            foreign_boot
        );
        assert_eq!(
            fs::read(efi_boot.join("bootx64.efi.40hx.bak")).unwrap(),
            backup_boot
        );
        assert!(efi_40.join("40HXUNLK.EFI.c_bak").exists());
        assert_eq!(
            fs::read(efi_40.join("GEN3.CFG")).unwrap(),
            b"FOREIGN_CFG=1\n"
        );
    }
}
