use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{CmpError, CmpResult};
use crate::hardware::probe::has_symlink_component;
use crate::platform::{CommandRunner, PathConfig};
use crate::resources::sha256_hex;

pub const AUTOSTART_TASK_NAME: &str = "CMPUnlock_AutoStart";
pub const AUTOSTART_ARGS: &str = "run-startup --silent";

pub(crate) fn query_task_xml(
    cmd: &dyn CommandRunner,
    task_name: &str,
) -> CmpResult<Option<String>> {
    query_task_xml_with_policy(cmd, task_name, true)
}

pub(crate) fn query_task_xml_with_policy(
    cmd: &dyn CommandRunner,
    task_name: &str,
    accept_silent_missing: bool,
) -> CmpResult<Option<String>> {
    let out = cmd.run("schtasks.exe", &["/query", "/tn", task_name, "/xml"])?;
    if !accept_silent_missing && out.stdout.trim().is_empty() && out.stderr.trim().is_empty() {
        return Err(CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: format!(
                "query {task_name} returned no output (exit {})",
                out.status_code
            ),
        });
    }
    if out.success() {
        return Ok(Some(out.stdout));
    }
    let msg = out.combined().to_ascii_lowercase();
    if msg.contains("access is denied") || msg.contains("error 5") {
        return Err(CmpError::AccessDenied(format!(
            "cannot query task {task_name}: {}",
            out.combined().trim()
        )));
    }
    if msg.is_empty()
        || msg.contains("cannot find")
        || msg.contains("does not exist")
        || msg.contains("not found")
        || msg.contains("khong tim thay")
        || msg.contains("không tìm thấy")
        || msg.contains("系统找不到指定的文件")
    {
        return Ok(None);
    }
    Err(CmpError::Command {
        program: "schtasks.exe".to_string(),
        message: format!("query {task_name} failed: {}", out.combined().trim()),
    })
}

pub(crate) fn parse_task_exec_actions(xml: &str) -> Vec<(String, String)> {
    let mut actions = Vec::new();
    let mut rest = xml;
    while let Some(start) = find_tag_start(rest, "Exec") {
        let after_start = &rest[start..];
        let Some(end) = after_start.find("</Exec>") else {
            break;
        };
        let block = &after_start[..end];
        let cmd = extract_xml_tag(block, "Command").unwrap_or_default();
        let args = extract_xml_tag(block, "Arguments").unwrap_or_default();
        actions.push((cmd, args));
        rest = &after_start[end + "</Exec>".len()..];
    }
    actions
}

fn find_tag_start(xml: &str, tag: &str) -> Option<usize> {
    let open = format!("<{tag}>");
    if let Some(pos) = xml.find(&open) {
        return Some(pos + open.len());
    }
    let open_sp = format!("<{tag} ");
    let pos = xml.find(&open_sp)?;
    let close = xml[pos..].find('>')?;
    Some(pos + close + 1)
}

fn extract_xml_tag(block: &str, tag: &str) -> Option<String> {
    let start = find_tag_start(block, tag)?;
    let close_tag = format!("</{tag}>");
    let end = block[start..].find(&close_tag)?;
    Some(unescape_xml(block[start..start + end].trim()))
}

fn unescape_xml(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn normalize_win_path(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_ascii_lowercase()
}

pub fn is_owned_task_xml(xml: &str, expected_exe: &Path, expected_args: &str) -> bool {
    let actions = parse_task_exec_actions(xml);
    if actions.len() != 1 {
        return false;
    }
    let (command, args) = &actions[0];
    normalize_win_path(command) == normalize_win_path(&expected_exe.display().to_string())
        && args.trim().eq_ignore_ascii_case(expected_args.trim())
}

/// Use a single verified binary for approved tasks. Do not overwrite an unknown
/// file at the destination, or follow a reparse point in its path.
pub(crate) fn ensure_fixed_exe(src_exe: &Path, paths: &PathConfig) -> CmpResult<PathBuf> {
    use std::io::Write;
    if !src_exe.is_file() {
        return Err(CmpError::AssetInvalid {
            asset: src_exe.display().to_string(),
            reason: "source executable does not exist".to_string(),
        });
    }
    if has_symlink_component(src_exe) {
        return Err(CmpError::SafetyRejected(format!(
            "refusing to copy executable through symlink/reparse path: {}",
            src_exe.display()
        )));
    }

    let install_dir = paths.cmp_install_dir();
    let dst_exe = paths.cmp_installed_exe();
    if !dst_exe.is_absolute() {
        return Err(CmpError::SafetyRejected(format!(
            "refusing non-absolute install path: {}",
            dst_exe.display()
        )));
    }
    if has_symlink_component(&install_dir) || has_symlink_component(&dst_exe) {
        return Err(CmpError::SafetyRejected(format!(
            "refusing to write through symlink/reparse path: {}",
            dst_exe.display()
        )));
    }

    let src_bytes = fs::read(src_exe)?;
    let src_hash = sha256_hex(&src_bytes);
    fs::create_dir_all(&install_dir)?;
    match fs::File::create_new(&dst_exe) {
        Ok(mut file) => {
            if let Err(err) = file.write_all(&src_bytes).and_then(|_| file.sync_all()) {
                drop(file);
                let _ = fs::remove_file(&dst_exe);
                return Err(err.into());
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err.into()),
    }

    let readback = fs::read(&dst_exe)?;
    let dst_hash = sha256_hex(&readback);
    if dst_hash != src_hash {
        return Err(CmpError::AssetInvalid {
            asset: dst_exe.display().to_string(),
            reason: format!("SHA-256 readback mismatch: got {dst_hash}, expected {src_hash}"),
        });
    }
    Ok(dst_exe)
}

/// Register the Gen2 task separately from EFI, firmware policy and Gen3.
pub fn install_fixed_exe_and_autostart(
    src_exe: &Path,
    paths: &PathConfig,
    cmd: &dyn CommandRunner,
    confirmed: bool,
) -> CmpResult<PathBuf> {
    if !confirmed {
        return Err(CmpError::ConfirmationRequired(
            "CẢNH BÁO: Tự khởi động sẽ cài EXE cố định và tạo tác vụ SYSTEM. Cần xác nhận riêng."
                .into(),
        ));
    }
    let existing_xml = query_task_xml(cmd, AUTOSTART_TASK_NAME)?;
    if let Some(ref xml) = existing_xml {
        if !is_owned_task_xml(xml, &paths.cmp_installed_exe(), AUTOSTART_ARGS) {
            return Err(CmpError::SafetyRejected(format!(
                "task {AUTOSTART_TASK_NAME} belongs to a different executable or arguments"
            )));
        }
    }
    let dst_exe = ensure_fixed_exe(src_exe, paths)?;
    let tr = format!("\"{}\" {AUTOSTART_ARGS}", dst_exe.display());
    let mut args = vec![
        "/create",
        "/tn",
        AUTOSTART_TASK_NAME,
        "/tr",
        tr.as_str(),
        "/sc",
        "onlogon",
        "/ru",
        "SYSTEM",
        "/delay",
        "0000:10",
        "/rl",
        "highest",
    ];
    if existing_xml.is_some() {
        args.push("/f");
    }
    let out = cmd.run("schtasks.exe", &args)?;
    if !out.success() {
        return Err(CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: format!(
                "failed to register {AUTOSTART_TASK_NAME}: {}",
                out.combined().trim()
            ),
        });
    }

    let verified_xml =
        query_task_xml(cmd, AUTOSTART_TASK_NAME)?.ok_or_else(|| CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: format!("task {AUTOSTART_TASK_NAME} missing after registration"),
        })?;
    if !is_owned_task_xml(&verified_xml, &dst_exe, AUTOSTART_ARGS) {
        return Err(CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: format!("task {AUTOSTART_TASK_NAME} XML failed ownership verification"),
        });
    }

    Ok(dst_exe)
}

/// Returns true only when `CMPUnlock_AutoStart` exists and its XML matches our fixed executable.
pub fn is_autostart_installed(paths: &PathConfig, cmd: &dyn CommandRunner) -> bool {
    matches!(
        query_task_xml(cmd, AUTOSTART_TASK_NAME),
        Ok(Some(xml)) if is_owned_task_xml(&xml, &paths.cmp_installed_exe(), AUTOSTART_ARGS)
    )
}

/// Removes `CMPUnlock_AutoStart` only after confirming its XML points to the fixed exe.
pub fn uninstall_autostart(paths: &PathConfig, cmd: &dyn CommandRunner) -> CmpResult<bool> {
    let dst_exe = paths.cmp_installed_exe();
    let Some(xml) = query_task_xml(cmd, AUTOSTART_TASK_NAME)? else {
        return Ok(false);
    };
    if !is_owned_task_xml(&xml, &dst_exe, AUTOSTART_ARGS) {
        return Err(CmpError::SafetyRejected(format!(
            "task {AUTOSTART_TASK_NAME} is not owned by {}; refusing to delete",
            dst_exe.display()
        )));
    }
    let out = cmd.run(
        "schtasks.exe",
        &["/delete", "/tn", AUTOSTART_TASK_NAME, "/f"],
    )?;
    if !out.success() {
        return Err(CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: format!(
                "failed to delete {AUTOSTART_TASK_NAME}: {}",
                out.combined().trim()
            ),
        });
    }
    if query_task_xml(cmd, AUTOSTART_TASK_NAME)?.is_some() {
        return Err(CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: format!("task {AUTOSTART_TASK_NAME} still present after deletion"),
        });
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::platform::CommandOutput;

    #[derive(Default)]
    struct FakeSchtasks {
        xml: Mutex<Option<String>>,
    }

    impl FakeSchtasks {
        fn task_xml(command: &str, args: &str) -> String {
            format!(
                "<?xml version=\"1.0\"?>\
                 <Task><Actions><Exec>\
                 <Command>{command}</Command>\
                 <Arguments>{args}</Arguments>\
                 </Exec></Actions></Task>"
            )
        }
    }

    impl CommandRunner for FakeSchtasks {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            assert_eq!(program, "schtasks.exe");
            match args.first().copied() {
                Some("/query") => match self.xml.lock().unwrap().clone() {
                    Some(x) => Ok(CommandOutput {
                        status_code: 0,
                        stdout: x,
                        stderr: String::new(),
                    }),
                    None => Ok(CommandOutput {
                        status_code: 1,
                        stdout: String::new(),
                        stderr: "ERROR: The system cannot find the file specified.".to_string(),
                    }),
                },
                Some("/create") => {
                    let tr_idx = args.iter().position(|a| *a == "/tr").unwrap() + 1;
                    let tr = args[tr_idx];
                    let stripped = tr.strip_prefix('"').unwrap();
                    let (exe, rest) = stripped.split_once("\" ").unwrap();
                    *self.xml.lock().unwrap() = Some(Self::task_xml(exe, rest));
                    Ok(CommandOutput {
                        status_code: 0,
                        stdout: "SUCCESS".to_string(),
                        stderr: String::new(),
                    })
                }
                Some("/delete") => {
                    *self.xml.lock().unwrap() = None;
                    Ok(CommandOutput {
                        status_code: 0,
                        stdout: "DELETED".to_string(),
                        stderr: String::new(),
                    })
                }
                _ => Err(CmpError::Command {
                    program: program.to_string(),
                    message: format!("unexpected args: {args:?}"),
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
    fn install_requires_confirmation_copies_with_sha256_and_uninstalls_safely() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let src = tmp.path().join("CMPUnlock_src.exe");
        let payload = b"MZ-mock-binary-payload-for-sha256";
        fs::write(&src, payload).unwrap();
        let cmd = FakeSchtasks::default();

        assert!(matches!(
            install_fixed_exe_and_autostart(&src, &paths, &cmd, false),
            Err(CmpError::ConfirmationRequired(_))
        ));

        let dst = install_fixed_exe_and_autostart(&src, &paths, &cmd, true).unwrap();
        assert_eq!(dst, paths.cmp_installed_exe());
        assert_eq!(fs::read(&dst).unwrap(), payload);
        assert!(uninstall_autostart(&paths, &cmd).unwrap());
        assert!(!uninstall_autostart(&paths, &cmd).unwrap());
        fs::write(&dst, b"foreign").unwrap();
        assert!(ensure_fixed_exe(&src, &paths).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"foreign");
    }

    #[test]
    fn refuses_to_overwrite_or_delete_foreign_task() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let src = tmp.path().join("CMPUnlock_src.exe");
        fs::write(&src, b"MZ-mock").unwrap();

        let cmd = FakeSchtasks {
            xml: Mutex::new(Some(FakeSchtasks::task_xml(
                r"C:\OtherVendor\updater.exe",
                "--daemon",
            ))),
        };
        assert!(matches!(
            install_fixed_exe_and_autostart(&src, &paths, &cmd, true),
            Err(CmpError::SafetyRejected(_))
        ));
        assert!(matches!(
            uninstall_autostart(&paths, &cmd),
            Err(CmpError::SafetyRejected(_))
        ));
    }

    #[test]
    fn xml_parsing_handles_attributes_entities_and_edge_cases() {
        let xml = r#"<Task><Actions>
            <Exec id="1">
                <Command attr="x">&quot;C:/Program Files/CMP Unlock/CMPUnlock.exe&quot;</Command>
                <Arguments>run-startup --silent</Arguments>
            </Exec>
        </Actions></Task>"#;
        let exe = Path::new(r"C:\Program Files\CMP Unlock\CMPUnlock.exe");
        assert!(is_owned_task_xml(xml, exe, AUTOSTART_ARGS));
        assert!(!is_owned_task_xml(xml, exe, "--other"));

        // Multiple Exec blocks rejected.
        let multi = "<Exec><Command>a</Command></Exec><Exec><Command>b</Command></Exec>";
        assert_eq!(parse_task_exec_actions(multi).len(), 2);
        assert!(!is_owned_task_xml(multi, Path::new("a"), ""));

        // Unclosed Exec stops gracefully.
        let unclosed = "<Exec><Command>a</Command>";
        assert!(parse_task_exec_actions(unclosed).is_empty());

        // XML entities unescaped.
        assert_eq!(
            unescape_xml("&lt;a&gt;&amp;&apos;&quot;"),
            "<a".to_string() + ">&'\""
        );
    }

    struct ScriptedSchtasks {
        responses: Mutex<std::collections::VecDeque<CmpResult<CommandOutput>>>,
        seen_args: Mutex<Vec<Vec<String>>>,
    }

    impl ScriptedSchtasks {
        fn new(items: Vec<CmpResult<CommandOutput>>) -> Self {
            Self {
                responses: Mutex::new(items.into()),
                seen_args: Mutex::new(Vec::new()),
            }
        }
    }

    impl CommandRunner for ScriptedSchtasks {
        fn run(&self, _program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            self.seen_args
                .lock()
                .unwrap()
                .push(args.iter().map(|s| s.to_string()).collect());
            self.responses.lock().unwrap().pop_front().unwrap()
        }
    }

    fn cmd_out(code: i32, stdout: &str, stderr: &str) -> CmpResult<CommandOutput> {
        Ok(CommandOutput {
            status_code: code,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
        })
    }

    #[test]
    fn query_task_xml_classifies_errors_and_not_found() {
        let denied = ScriptedSchtasks::new(vec![cmd_out(1, "", "ERROR: Access is denied.")]);
        assert!(matches!(
            query_task_xml(&denied, AUTOSTART_TASK_NAME),
            Err(CmpError::AccessDenied(_))
        ));

        let err5 = ScriptedSchtasks::new(vec![cmd_out(1, "", "error 5")]);
        assert!(matches!(
            query_task_xml(&err5, AUTOSTART_TASK_NAME),
            Err(CmpError::AccessDenied(_))
        ));

        for msg in [
            "",
            "task does not exist",
            "not found",
            "khong tim thay",
            "không tìm thấy",
        ] {
            let nf = ScriptedSchtasks::new(vec![cmd_out(1, "", msg)]);
            assert_eq!(query_task_xml(&nf, AUTOSTART_TASK_NAME).unwrap(), None);
        }

        let other = ScriptedSchtasks::new(vec![cmd_out(2, "", "unexpected rpc failure")]);
        assert!(matches!(
            query_task_xml(&other, AUTOSTART_TASK_NAME),
            Err(CmpError::Command { .. })
        ));
    }

    #[test]
    fn install_and_uninstall_cover_missing_src_force_update_and_failures() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let missing = tmp.path().join("nope.exe");
        let noop = ScriptedSchtasks::new(vec![cmd_out(1, "", "not found")]);
        assert!(matches!(
            install_fixed_exe_and_autostart(&missing, &paths, &noop, true),
            Err(CmpError::AssetInvalid { .. })
        ));

        // Pre-install identical exe at destination and pass dst as src (same_file branch)
        // with existing owned task -> verifies `/f` is appended.
        let dst = paths.cmp_installed_exe();
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::write(&dst, b"MZ-same").unwrap();
        let owned_xml = FakeSchtasks::task_xml(&dst.display().to_string(), AUTOSTART_ARGS);
        let cmd_update = ScriptedSchtasks::new(vec![
            cmd_out(0, &owned_xml, ""),
            cmd_out(0, "SUCCESS", ""),
            cmd_out(0, &owned_xml, ""),
        ]);
        let installed = install_fixed_exe_and_autostart(&dst, &paths, &cmd_update, true).unwrap();
        assert_eq!(installed, dst);
        assert!(cmd_update.seen_args.lock().unwrap()[1].contains(&"/f".to_string()));

        // /create fails.
        let create_fail = ScriptedSchtasks::new(vec![
            cmd_out(1, "", "not found"),
            cmd_out(1, "", "scheduler error"),
        ]);
        assert!(matches!(
            install_fixed_exe_and_autostart(&dst, &paths, &create_fail, true),
            Err(CmpError::Command { .. })
        ));

        // Missing after /create.
        let missing_after = ScriptedSchtasks::new(vec![
            cmd_out(1, "", "not found"),
            cmd_out(0, "SUCCESS", ""),
            cmd_out(1, "", "not found"),
        ]);
        assert!(matches!(
            install_fixed_exe_and_autostart(&dst, &paths, &missing_after, true),
            Err(CmpError::Command { .. })
        ));

        // Foreign XML after /create.
        let wrong_after = ScriptedSchtasks::new(vec![
            cmd_out(1, "", "not found"),
            cmd_out(0, "SUCCESS", ""),
            cmd_out(0, &FakeSchtasks::task_xml(r"C:\Bad\x.exe", ""), ""),
        ]);
        assert!(matches!(
            install_fixed_exe_and_autostart(&dst, &paths, &wrong_after, true),
            Err(CmpError::Command { .. })
        ));

        // Uninstall: /delete fails.
        let del_fail = ScriptedSchtasks::new(vec![
            cmd_out(0, &owned_xml, ""),
            cmd_out(1, "", "delete failed"),
        ]);
        assert!(matches!(
            uninstall_autostart(&paths, &del_fail),
            Err(CmpError::Command { .. })
        ));

        // Uninstall: task still present after /delete.
        let still_there = ScriptedSchtasks::new(vec![
            cmd_out(0, &owned_xml, ""),
            cmd_out(0, "DELETED", ""),
            cmd_out(0, &owned_xml, ""),
        ]);
        assert!(matches!(
            uninstall_autostart(&paths, &still_there),
            Err(CmpError::Command { .. })
        ));
    }

    #[test]
    fn install_rejects_symlink_destination_when_supported() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = test_paths(tmp.path());
        let src = tmp.path().join("src.exe");
        fs::write(&src, b"MZ-src").unwrap();
        let real_dir = tmp.path().join("real");
        fs::create_dir_all(&real_dir).unwrap();
        fs::create_dir_all(&paths.program_files).unwrap();
        let link_dir = paths.cmp_install_dir();

        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&real_dir, &link_dir).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&real_dir, &link_dir).is_ok();

        if linked {
            let noop = ScriptedSchtasks::new(vec![cmd_out(1, "", "not found")]);
            assert!(matches!(
                install_fixed_exe_and_autostart(&src, &paths, &noop, true),
                Err(CmpError::SafetyRejected(_))
            ));
        }
    }
}
