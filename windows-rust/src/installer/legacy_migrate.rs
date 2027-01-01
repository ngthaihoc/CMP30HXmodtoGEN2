use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{CmpError, CmpResult};
use crate::hardware::probe::has_symlink_component;
use crate::installer::autostart::{parse_task_exec_actions, query_task_xml};
use crate::platform::{CommandRunner, PathConfig, RegHive, RegistryStore};

pub const LEGACY_TASK_NAMES: &[&str] = &[
    "CMP30HX_Gen2_Unlock",
    "CMP30HX_Gen2_Unlock_User",
    "40HXGen2",
    "40HX PCIe Gen2 Bring-up",
    "40HXGen2Retry",
    "40HXGspEnsure",
];

pub const RUN_KEY_PATH: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
pub const LEGACY_RUN_VALUE_NAME: &str = "40HXGen2";

const OWNED_COMMAND_MARKERS: &[&str] = &[
    "40hxunlock",
    "40hxinstaller",
    "40hxaio",
    "40hxgen2",
    "40hxgspensure",
    "cmp30hx",
    "cmpunlock",
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyInstallState {
    pub tasks: Vec<String>,
    pub run_keys: Vec<RegHive>,
    pub legacy_dir_exists: bool,
    pub legacy_lang_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyMigrationReport {
    pub migrated_lang: Option<String>,
    pub removed_tasks: Vec<String>,
    pub skipped_foreign_tasks: Vec<String>,
    pub removed_run_keys: Vec<RegHive>,
    pub skipped_foreign_run_keys: Vec<RegHive>,
    pub removed_legacy_dir: bool,
}

pub(crate) fn is_owned_legacy_command(command: &str, paths: &PathConfig) -> bool {
    let low = command.replace('/', "\\").to_ascii_lowercase();
    let legacy_dir = paths
        .legacy_install_dir()
        .display()
        .to_string()
        .replace('/', "\\")
        .to_ascii_lowercase();
    let install_dir = paths
        .cmp_install_dir()
        .display()
        .to_string()
        .replace('/', "\\")
        .to_ascii_lowercase();
    let data_dir = paths
        .cmp_data_dir()
        .display()
        .to_string()
        .replace('/', "\\")
        .to_ascii_lowercase();
    low.contains(&legacy_dir)
        || low.contains(&install_dir)
        || low.contains(&data_dir)
        || OWNED_COMMAND_MARKERS.iter().any(|m| low.contains(m))
}

fn task_references_path(xml: &str, dir: &Path) -> bool {
    let target = dir
        .display()
        .to_string()
        .replace('/', "\\")
        .to_ascii_lowercase();
    parse_task_exec_actions(xml).iter().any(|(cmd, _)| {
        cmd.replace('/', "\\")
            .to_ascii_lowercase()
            .contains(&target)
    })
}

fn parse_valid_lang(raw: &str) -> Option<&'static str> {
    match raw
        .trim()
        .trim_start_matches('\u{feff}')
        .to_ascii_lowercase()
        .as_str()
    {
        "vi" | "vi-vn" => Some("vi"),
        "en" | "en-us" => Some("en"),
        "zh" | "zh-cn" => Some("zh"),
        _ => None,
    }
}

pub fn detect_legacy_install(
    reg: &dyn RegistryStore,
    cmd: &dyn CommandRunner,
    paths: &PathConfig,
) -> LegacyInstallState {
    let mut tasks = Vec::new();
    for name in LEGACY_TASK_NAMES {
        if matches!(query_task_xml(cmd, name), Ok(Some(_))) {
            tasks.push((*name).to_string());
        }
    }

    let mut run_keys = Vec::new();
    for hive in [RegHive::CurrentUser, RegHive::LocalMachine] {
        if let Ok(Some(_)) = reg.get_string(hive, RUN_KEY_PATH, LEGACY_RUN_VALUE_NAME) {
            run_keys.push(hive);
        }
    }

    let legacy_dir = paths.legacy_install_dir();
    let legacy_lang = legacy_dir.join("lang.txt");
    LegacyInstallState {
        tasks,
        run_keys,
        legacy_dir_exists: legacy_dir.exists(),
        legacy_lang_path: legacy_lang.is_file().then_some(legacy_lang),
    }
}

/// Safely migrates legacy 3.x language preferences and removes only owned legacy tasks/Run keys.
pub fn migrate_legacy_to_unified(
    confirmed: bool,
    reg: &dyn RegistryStore,
    cmd: &dyn CommandRunner,
    paths: &PathConfig,
) -> CmpResult<LegacyMigrationReport> {
    if !confirmed {
        return Err(CmpError::ConfirmationRequired(
            "legacy migration requires explicit confirmation".to_string(),
        ));
    }

    let mut report = LegacyMigrationReport::default();
    let legacy_dir = paths.legacy_install_dir();
    let mut legacy_dir_referenced_by_foreign = false;

    // 1. Migrate lang.txt only when valid and target unified lang.txt does not already exist.
    let src_lang = legacy_dir.join("lang.txt");
    if src_lang.is_file() && !has_symlink_component(&src_lang) {
        if let Ok(raw) = fs::read_to_string(&src_lang) {
            if let Some(lang) = parse_valid_lang(&raw) {
                let dst_lang = paths.cmp_data_dir().join("lang.txt");
                if !dst_lang.exists() && !has_symlink_component(&dst_lang) {
                    if let Some(parent) = dst_lang.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&dst_lang, format!("{lang}\n"))?;
                    report.migrated_lang = Some(lang.to_string());
                }
            }
        }
    }

    // 2. Remove only owned legacy scheduled tasks.
    for name in LEGACY_TASK_NAMES {
        let Some(xml) = query_task_xml(cmd, name)? else {
            continue;
        };
        let actions = parse_task_exec_actions(&xml);
        let owned = !actions.is_empty()
            && actions
                .iter()
                .all(|(c, _)| is_owned_legacy_command(c, paths));
        if !owned {
            if task_references_path(&xml, &legacy_dir) {
                legacy_dir_referenced_by_foreign = true;
            }
            report.skipped_foreign_tasks.push((*name).to_string());
            continue;
        }
        let out = cmd.run("schtasks.exe", &["/delete", "/tn", name, "/f"])?;
        if out.success() {
            report.removed_tasks.push((*name).to_string());
        }
    }

    // 3. Remove only owned Run key values (HKCU / HKLM).
    for hive in [RegHive::CurrentUser, RegHive::LocalMachine] {
        let Some(val) = reg.get_string(hive, RUN_KEY_PATH, LEGACY_RUN_VALUE_NAME)? else {
            continue;
        };
        if !is_owned_legacy_command(&val, paths) {
            report.skipped_foreign_run_keys.push(hive);
            continue;
        }
        if reg.delete_value(hive, RUN_KEY_PATH, LEGACY_RUN_VALUE_NAME)? {
            report.removed_run_keys.push(hive);
        }
    }

    // 4. Remove legacy install dir only when unreferenced and symlink-free.
    if legacy_dir.exists()
        && !legacy_dir_referenced_by_foreign
        && !has_symlink_component(&legacy_dir)
    {
        fs::remove_dir_all(&legacy_dir)?;
        report.removed_legacy_dir = true;
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;
    use crate::platform::{CommandOutput, MemoryRegistryStore};

    #[derive(Default)]
    struct MockTasks {
        tasks: Mutex<BTreeMap<String, String>>,
    }

    impl CommandRunner for MockTasks {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            assert_eq!(program, "schtasks.exe");
            let tn_idx = args.iter().position(|a| *a == "/tn").unwrap() + 1;
            let name = args[tn_idx];
            match args[0] {
                "/query" => match self.tasks.lock().unwrap().get(name).cloned() {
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
                },
                "/delete" => {
                    self.tasks.lock().unwrap().remove(name);
                    Ok(CommandOutput {
                        status_code: 0,
                        stdout: "DELETED".to_string(),
                        stderr: String::new(),
                    })
                }
                _ => Err(CmpError::Command {
                    program: program.to_string(),
                    message: format!("unexpected args {args:?}"),
                }),
            }
        }
    }

    fn xml_for(cmd: &str) -> String {
        format!("<Task><Actions><Exec><Command>{cmd}</Command></Exec></Actions></Task>")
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
    fn detect_and_migrate_removes_only_owned_legacy_entries_and_migrates_lang() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        fs::create_dir_all(paths.legacy_install_dir()).unwrap();
        fs::write(paths.legacy_install_dir().join("lang.txt"), "zh\r\n").unwrap();

        let reg = MemoryRegistryStore::new();
        reg.set_string(
            RegHive::CurrentUser,
            RUN_KEY_PATH,
            LEGACY_RUN_VALUE_NAME,
            r#""C:\Program Files\40HXUnlock\40HXAIO.exe" -gen2 -silent"#,
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            RUN_KEY_PATH,
            LEGACY_RUN_VALUE_NAME,
            r#""C:\Unrelated\MyTool.exe" --start"#,
        )
        .unwrap();

        let cmd = MockTasks::default();
        {
            let mut map = cmd.tasks.lock().unwrap();
            map.insert(
                "CMP30HX_Gen2_Unlock".to_string(),
                xml_for(r"C:\Program Files\40HXUnlock\CMP30HX.exe"),
            );
            map.insert(
                "40HXGspEnsure".to_string(),
                xml_for(r"C:\ForeignApp\helper.exe"),
            );
        }

        let detected = detect_legacy_install(&reg, &cmd, &paths);
        assert_eq!(detected.tasks.len(), 2);
        assert_eq!(detected.run_keys.len(), 2);
        assert!(detected.legacy_dir_exists);
        assert!(detected.legacy_lang_path.is_some());

        assert!(matches!(
            migrate_legacy_to_unified(false, &reg, &cmd, &paths),
            Err(CmpError::ConfirmationRequired(_))
        ));

        let report = migrate_legacy_to_unified(true, &reg, &cmd, &paths).unwrap();
        assert_eq!(report.migrated_lang.as_deref(), Some("zh"));
        assert_eq!(
            fs::read_to_string(paths.cmp_data_dir().join("lang.txt")).unwrap(),
            "zh\n"
        );
        assert_eq!(report.removed_tasks, vec!["CMP30HX_Gen2_Unlock"]);
        assert_eq!(report.skipped_foreign_tasks, vec!["40HXGspEnsure"]);
        assert_eq!(report.removed_run_keys, vec![RegHive::CurrentUser]);
        assert_eq!(report.skipped_foreign_run_keys, vec![RegHive::LocalMachine]);
        assert!(report.removed_legacy_dir);
        assert!(!paths.legacy_install_dir().exists());
        assert!(reg
            .get_string(RegHive::LocalMachine, RUN_KEY_PATH, LEGACY_RUN_VALUE_NAME)
            .unwrap()
            .is_some());
    }
}
