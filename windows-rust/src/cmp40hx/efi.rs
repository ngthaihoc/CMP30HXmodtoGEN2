use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::probe::has_symlink_component;
use crate::hardware::{firmware_allowed, GpuProfile};
use crate::platform::{CommandRunner, EspMounter};
use crate::resources::{sha256_hex, EmbeddedAsset};

pub const EFI_DIR_SEGMENTS: [&str; 2] = ["EFI", "40HX"];
pub const EFI_FILE_NAME: &str = "40HXUNLK.EFI";
pub const EFI_STD_DIR_SEGMENTS: [&str; 2] = ["EFI", "Boot"];
pub const EFI_STD_FILE_NAME: &str = "bootx64.efi";
pub const EFI_BAK_EXT: &str = ".40hx.bak";
pub const BOOT_ENTRY_DESC: &str = "40HX Unlock";
pub const EFI_BCD_PATH: &str = r"\EFI\40HX\40HXUNLK.EFI";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EfiInstallReport {
    pub backed_up_bootx64: bool,
    pub boot_entry_created: bool,
    pub boot_entry_verified: bool,
    pub boot_entry_first: bool,
    pub display_order: String,
    pub warnings: Vec<String>,
    pub sha256: String,
}

pub(crate) struct EspMountGuard<'a> {
    mounter: &'a dyn EspMounter,
    root: PathBuf,
}

impl<'a> EspMountGuard<'a> {
    pub(crate) fn mount(mounter: &'a dyn EspMounter) -> Option<Self> {
        mounter.mount().map(|root| Self { mounter, root })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for EspMountGuard<'_> {
    fn drop(&mut self) {
        self.mounter.unmount(&self.root);
    }
}

pub(crate) fn write_verified(path: &Path, data: &[u8]) -> CmpResult<()> {
    if has_symlink_component(path) {
        return Err(CmpError::SafetyRejected(format!(
            "Từ chối ghi qua đường dẫn symlink/reparse: {}",
            path.display()
        )));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Do not truncate an existing boot loader on a failed write or readback.
    let mut staged_os = path.as_os_str().to_os_string();
    staged_os.push(format!(
        ".cmp-new.{}.{}",
        std::process::id(),
        crate::platform::unix_now_nanos()
    ));
    let staged = PathBuf::from(staged_os);
    let mut file = fs::File::create_new(&staged)?;
    let result = (|| -> CmpResult<()> {
        use std::io::Write;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        if fs::read(&staged)? != data {
            return Err(CmpError::Efi(format!(
                "Dữ liệu EFI không khớp: {}",
                path.display()
            )));
        }
        fs::rename(&staged, path)?;
        Ok(())
    })();
    if let Err(err) = result {
        let _ = fs::remove_file(staged);
        return Err(err);
    }
    Ok(())
}

pub(crate) fn backup_file_if_needed(src: &Path, dst: &Path) -> CmpResult<bool> {
    if dst.exists() {
        return Ok(false);
    }
    let raw = match fs::read(src) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    write_verified(dst, &raw)?;
    Ok(true)
}

fn partition_spec(mount_root: &Path) -> String {
    let raw = mount_root.to_string_lossy();
    let trimmed = raw.trim_end_matches(['\\', '/']);
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        format!("partition={}:", trimmed.chars().next().unwrap())
    } else {
        format!("partition={trimmed}")
    }
}

/// Extracts the first `{8-4-4-4-12}` UUID (without braces) from `bcdedit` output.
pub(crate) fn extract_guid(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
    const TOTAL_INNER: usize = 36;
    if bytes.len() < TOTAL_INNER + 2 {
        return None;
    }
    for i in 0..=bytes.len() - (TOTAL_INNER + 2) {
        if bytes[i] != b'{' || bytes[i + TOTAL_INNER + 1] != b'}' {
            continue;
        }
        let inner = &bytes[i + 1..i + 1 + TOTAL_INNER];
        let mut pos = 0;
        let mut valid = true;
        for (g_idx, &len) in GROUPS.iter().enumerate() {
            if !inner[pos..pos + len].iter().all(|b| b.is_ascii_hexdigit()) {
                valid = false;
                break;
            }
            pos += len;
            if g_idx + 1 < GROUPS.len() {
                if inner[pos] != b'-' {
                    valid = false;
                    break;
                }
                pos += 1;
            }
        }
        if valid {
            return Some(String::from_utf8_lossy(inner).into_owned());
        }
    }
    None
}

/// Parses `bcdedit /enum firmware` output to verify `"40HX Unlock"` exists and its displayorder rank.
pub fn verify_boot_entry(enum_output: &str) -> (bool, bool, String) {
    let lines: Vec<&str> = enum_output.lines().collect();
    let mut order = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with("displayorder") {
            if let Some(tok) = t
                .split_whitespace()
                .nth(1)
                .filter(|s| s.starts_with('{') && s.ends_with('}'))
            {
                order.push(tok[1..tok.len() - 1].to_string());
            }
            for next in &lines[i + 1..] {
                let s = next.trim();
                if s.starts_with('{') && s.ends_with('}') {
                    order.push(s[1..s.len() - 1].to_string());
                } else if !s.is_empty() {
                    break;
                }
            }
            break;
        }
    }

    let mut identifier = None;
    let mut target = None;
    for line in &lines {
        let t = line.trim();
        if t.is_empty() {
            identifier = None;
        } else if let Some((key, value)) = t.split_once(char::is_whitespace) {
            match key {
                "identifier" => identifier = extract_guid(value),
                "description" if value.trim() == BOOT_ENTRY_DESC && identifier.is_some() => {
                    target = identifier;
                    break;
                }
                _ => {}
            }
        }
    }

    let joined = if order.is_empty() {
        "(trống)".to_string()
    } else {
        order.join(" > ")
    };
    let Some(target) = target else {
        return (false, false, joined);
    };
    let is_first = order
        .first()
        .is_some_and(|first| first.eq_ignore_ascii_case(&target));
    (true, is_first, joined)
}

/// Deploys the verified default `40HXUNLK.EFI` to both `\EFI\40HX\40HXUNLK.EFI`
/// and `\EFI\Boot\bootx64.efi` (backing up original `bootx64.efi` to `.40hx.bak`
/// with byte-by-byte readback) and ensures the `"40HX Unlock"` firmware BCD entry.
pub fn install_default_40hx_efi(
    profile: Option<&GpuProfile>,
    esp: &dyn EspMounter,
    cmd: &dyn CommandRunner,
    legacy_firmware: bool,
    secure_boot_on: bool,
) -> CmpResult<EfiInstallReport> {
    if !firmware_allowed(profile) {
        return Err(CmpError::SafetyRejected(
            "Từ chối triển khai 40HXUNLK.EFI: chỉ cho phép trên CMP 40HX (10DE:1F0B), tuyệt đối không dùng cho CMP 30HX hoặc GPU chưa xác định."
                .into(),
        ));
    }
    if legacy_firmware {
        return Err(CmpError::Efi(
            "Hệ thống đang chạy Legacy/CSM, không có ESP để triển khai 40HXUNLK.EFI.".into(),
        ));
    }

    let efi_bytes = EmbeddedAsset::Efi40hxDefault.verify()?;
    let sha256 = sha256_hex(efi_bytes);
    let mut warnings = Vec::new();
    if secure_boot_on {
        warnings.push(
            "CẢNH BÁO: Secure Boot đang BẬT — firmware sẽ từ chối nạp 40HXUNLK.EFI chưa ký số trừ khi tắt Secure Boot hoặc tự ký."
                .to_string(),
        );
    }

    let guard = EspMountGuard::mount(esp).ok_or_else(|| {
        CmpError::Efi("Không thể gắn kết phân vùng EFI (ESP) để triển khai 40HXUNLK.EFI.".into())
    })?;
    let root = guard.root();
    let primary = root
        .join(EFI_DIR_SEGMENTS[0])
        .join(EFI_DIR_SEGMENTS[1])
        .join(EFI_FILE_NAME);
    let fallback = root
        .join(EFI_STD_DIR_SEGMENTS[0])
        .join(EFI_STD_DIR_SEGMENTS[1])
        .join(EFI_STD_FILE_NAME);
    let backup = root
        .join(EFI_STD_DIR_SEGMENTS[0])
        .join(EFI_STD_DIR_SEGMENTS[1])
        .join(format!("{EFI_STD_FILE_NAME}{EFI_BAK_EXT}"));

    if primary.try_exists()? && fs::read(&primary)? != efi_bytes {
        return Err(CmpError::SafetyRejected(
            "Từ chối ghi đè EFI khác phiên bản hoặc Gen3 đang hoạt động.".into(),
        ));
    }
    if backup.try_exists()? && fallback.try_exists()? && fs::read(&fallback)? != efi_bytes {
        return Err(CmpError::SafetyRejected(
            "Đã có bản sao lưu và bootx64.efi đã thay đổi. Giữ nguyên cả hai tệp.".into(),
        ));
    }
    let backed_up_bootx64 = if !backup.try_exists()? {
        match fs::read(&fallback) {
            Ok(existing) if existing != efi_bytes => backup_file_if_needed(&fallback, &backup)?,
            Ok(_) => false,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(err) => return Err(err.into()),
        }
    } else {
        false
    };

    write_verified(&primary, efi_bytes)?;
    write_verified(&fallback, efi_bytes)?;

    let partition = partition_spec(root);
    drop(guard);

    let (boot_entry_created, boot_entry_verified, boot_entry_first, display_order) =
        ensure_bcd_entry(cmd, &partition)?;
    if !boot_entry_verified {
        warnings.push("Không xác minh được mục khởi động '40HX Unlock' trong BCD.".into());
    } else if !boot_entry_first {
        warnings.push(
            "Mục khởi động '40HX Unlock' chưa nằm đầu displayorder; hãy kiểm tra thứ tự boot trong BIOS."
                .to_string(),
        );
    }

    Ok(EfiInstallReport {
        backed_up_bootx64,
        boot_entry_created,
        boot_entry_verified,
        boot_entry_first,
        display_order,
        warnings,
        sha256,
    })
}

fn ensure_bcd_entry(
    cmd: &dyn CommandRunner,
    partition: &str,
) -> CmpResult<(bool, bool, bool, String)> {
    let before = cmd.run("bcdedit.exe", &["/enum", "firmware"]).ok();
    let mut created = false;

    let already_exists = before
        .as_ref()
        .is_some_and(|out| out.stdout.contains(BOOT_ENTRY_DESC));

    if !already_exists {
        let copy_out = cmd.run(
            "bcdedit.exe",
            &["/copy", "{bootmgr}", "/d", BOOT_ENTRY_DESC],
        )?;
        if !copy_out.success() {
            return Err(CmpError::Command {
                program: "bcdedit.exe".into(),
                message: format!("copy bootmgr thất bại: {}", copy_out.combined()),
            });
        }
        let guid = extract_guid(&copy_out.stdout).ok_or_else(|| {
            CmpError::Efi(format!(
                "không phân tích được GUID từ bcdedit: {}",
                copy_out.stdout
            ))
        })?;
        let guid_arg = format!("{{{guid}}}");

        let set_steps: [Vec<&str>; 3] = [
            vec!["/set", &guid_arg, "device", partition],
            vec!["/set", &guid_arg, "path", EFI_BCD_PATH],
            vec![
                "/set",
                "{fwbootmgr}",
                "displayorder",
                &guid_arg,
                "/addfirst",
            ],
        ];
        for step in set_steps {
            let res = cmd.run("bcdedit.exe", &step);
            let failed = match &res {
                Ok(out) => !out.success(),
                Err(_) => true,
            };
            if failed {
                let mut msg = match res {
                    Ok(out) => out.combined(),
                    Err(err) => err.to_string(),
                };
                let cleanup = match cmd.run("bcdedit.exe", &["/delete", &guid_arg, "/f"]) {
                    Ok(out) if out.success() => None,
                    Ok(out) => Some(out.combined()),
                    Err(err) => Some(err.to_string()),
                };
                if let Some(detail) = cleanup {
                    msg.push_str(&format!("; không thể xóa mục BCD {guid_arg}: {detail}"));
                }
                return Err(CmpError::Command {
                    program: "bcdedit.exe".into(),
                    message: msg,
                });
            }
        }
        created = true;
    }

    let after = cmd.run("bcdedit.exe", &["/enum", "firmware"])?;
    if !after.success() {
        return Ok((
            created,
            false,
            false,
            format!("(bcdedit lỗi: {})", after.combined()),
        ));
    }
    let (exists, is_first, order) = verify_boot_entry(&after.stdout);
    Ok((created, exists, is_first, order))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardware::{
        lookup_gpu_profile, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
    };
    use crate::platform::{CommandOutput, MockCommandRunner, MockEspMounter};
    use crate::resources::{EFI_40HX_DEFAULT_BYTES, SHA256_EFI_40HX_DEFAULT};

    fn prof_40hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap()
    }

    fn prof_30hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap()
    }

    fn ok(stdout: &str) -> CommandOutput {
        CommandOutput {
            status_code: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    #[test]
    fn rejects_30hx_unknown_and_legacy_firmware() {
        let dir = tempfile::tempdir().unwrap();
        let esp = MockEspMounter::new(Some(dir.path().to_path_buf()));
        let cmd = MockCommandRunner::new();

        let err30 =
            install_default_40hx_efi(Some(&prof_30hx()), &esp, &cmd, false, false).unwrap_err();
        assert!(matches!(err30, CmpError::SafetyRejected(_)));

        let err_none = install_default_40hx_efi(None, &esp, &cmd, false, false).unwrap_err();
        assert!(matches!(err_none, CmpError::SafetyRejected(_)));

        let err_legacy =
            install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd, true, false).unwrap_err();
        assert!(matches!(err_legacy, CmpError::Efi(_)));
        assert_eq!(esp.unmount_count(), 0);
        assert!(cmd.calls().is_empty());
    }

    struct SeqCommandRunner {
        inner: std::sync::Mutex<std::collections::VecDeque<CommandOutput>>,
        calls: std::sync::Mutex<Vec<(String, Vec<String>)>>,
        fallback: MockCommandRunner,
    }

    impl CommandRunner for SeqCommandRunner {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            if program.eq_ignore_ascii_case("bcdedit.exe") && args == ["/enum", "firmware"] {
                self.calls.lock().unwrap().push((
                    program.to_string(),
                    args.iter().map(|s| s.to_string()).collect(),
                ));
                if let Some(next) = self.inner.lock().unwrap().pop_front() {
                    return Ok(next);
                }
            }
            self.fallback.run(program, args)
        }
    }

    #[test]
    fn deploys_dual_path_backs_up_bootx64_and_creates_bcd_entry() {
        let dir = tempfile::tempdir().unwrap();
        let boot_dir = dir.path().join("EFI").join("Boot");
        fs::create_dir_all(&boot_dir).unwrap();
        let orig_boot = b"MZ-original-windows-bootx64";
        fs::write(boot_dir.join("bootx64.efi"), orig_boot).unwrap();

        let esp = MockEspMounter::new(Some(dir.path().to_path_buf()));
        let guid = "11111111-2222-3333-4444-555555555555";
        let part = partition_spec(dir.path());
        let enum_after = format!(
            "Firmware Boot Manager\n\
             displayorder            {{{guid}}}\n\
                                     {{bootmgr}}\n\
             Firmware Application\n\
             identifier              {{{guid}}}\n\
             description             40HX Unlock\n"
        );
        let fallback = MockCommandRunner::new();
        fallback.set_response(
            "bcdedit.exe",
            &["/copy", "{bootmgr}", "/d", BOOT_ENTRY_DESC],
            ok(&format!("The entry was successfully copied to {{{guid}}}.")),
        );
        fallback.set_response(
            "bcdedit.exe",
            &["/set", &format!("{{{guid}}}"), "device", &part],
            ok("ok"),
        );
        fallback.set_response(
            "bcdedit.exe",
            &["/set", &format!("{{{guid}}}"), "path", EFI_BCD_PATH],
            ok("ok"),
        );
        fallback.set_response(
            "bcdedit.exe",
            &[
                "/set",
                "{fwbootmgr}",
                "displayorder",
                &format!("{{{guid}}}"),
                "/addfirst",
            ],
            ok("ok"),
        );
        let cmd = SeqCommandRunner {
            inner: std::sync::Mutex::new(std::collections::VecDeque::from([
                ok("Firmware Boot Manager\ndisplayorder {bootmgr}\n"),
                ok(&enum_after),
            ])),
            calls: std::sync::Mutex::new(Vec::new()),
            fallback,
        };

        let report = install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd, false, true).unwrap();
        assert!(report.backed_up_bootx64);
        assert!(report.boot_entry_created);
        assert!(report.boot_entry_verified);
        assert!(report.boot_entry_first);
        assert_eq!(report.sha256, SHA256_EFI_40HX_DEFAULT);
        assert_eq!(report.warnings.len(), 1); // Secure Boot warning
        assert_eq!(esp.unmount_count(), 1);

        assert_eq!(
            fs::read(dir.path().join("EFI").join("40HX").join("40HXUNLK.EFI")).unwrap(),
            EFI_40HX_DEFAULT_BYTES
        );
        assert_eq!(
            fs::read(boot_dir.join("bootx64.efi")).unwrap(),
            EFI_40HX_DEFAULT_BYTES
        );
        assert_eq!(
            fs::read(boot_dir.join("bootx64.efi.40hx.bak")).unwrap(),
            orig_boot
        );
    }

    #[test]
    fn bcd_failure_cleans_up_copied_guid() {
        let dir = tempfile::tempdir().unwrap();
        let esp = MockEspMounter::new(Some(dir.path().to_path_buf()));
        let cmd = MockCommandRunner::new();
        let guid = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        let part = partition_spec(dir.path());
        cmd.set_response("bcdedit.exe", &["/enum", "firmware"], ok("empty"));
        cmd.set_response(
            "bcdedit.exe",
            &["/copy", "{bootmgr}", "/d", BOOT_ENTRY_DESC],
            ok(&format!("copied {{{guid}}}")),
        );
        cmd.set_response(
            "bcdedit.exe",
            &["/set", &format!("{{{guid}}}"), "device", &part],
            CommandOutput {
                status_code: 1,
                stdout: String::new(),
                stderr: "denied".into(),
            },
        );
        cmd.set_response(
            "bcdedit.exe",
            &["/delete", &format!("{{{guid}}}"), "/f"],
            ok("deleted"),
        );

        let err =
            install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd, false, false).unwrap_err();
        assert!(matches!(err, CmpError::Command { .. }));
        assert_eq!(esp.unmount_count(), 1);
        assert!(cmd
            .calls()
            .iter()
            .any(|(_, a)| a.first().map(String::as_str) == Some("/delete")));

        cmd.set_response(
            "bcdedit.exe",
            &["/delete", &format!("{{{guid}}}"), "/f"],
            CommandOutput {
                status_code: 1,
                stderr: "cleanup failed".into(),
                ..ok("")
            },
        );
        let error = ensure_bcd_entry(&cmd, &part).unwrap_err().to_string();
        assert!(error.contains("denied") && error.contains("cleanup failed"));
    }

    #[test]
    fn verify_boot_entry_requires_own_identifier_and_exact_description() {
        let id = "{12345678-9abc-def0-1234-567890abcdef}";
        for entry in [
            "description 40HX Unlock".to_string(),
            format!("identifier {id}\n\ndescription 40HX Unlock"),
            format!("identifier {id}\ndescription 40HX Unlock Backup"),
        ] {
            assert!(!verify_boot_entry(&format!("displayorder {id}\n{entry}")).0);
        }
    }

    #[test]
    fn extract_guid_and_verify_boot_entry_helpers() {
        assert_eq!(
            extract_guid("copied to {12345678-9abc-def0-1234-567890abcdef}."),
            Some("12345678-9abc-def0-1234-567890abcdef".to_string())
        );
        assert_eq!(extract_guid("{not-a-guid}"), None);

        let text = "displayorder {aaa}\n {12345678-9abc-def0-1234-567890abcdef}\n\
                    identifier {12345678-9abc-def0-1234-567890abcdef}\n\
                    description 40HX Unlock\n";
        let (exists, first, _order) = verify_boot_entry(text);
        assert!(exists);
        assert!(!first);

        // Empty output yields "(trống)".
        assert_eq!(
            verify_boot_entry("no entries"),
            (false, false, "(trống)".to_string())
        );

        // Too-short string and bad separator / non-hex char rejected.
        assert_eq!(extract_guid("{short}"), None);
        assert_eq!(extract_guid("{12345678_9abc-def0-1234-567890abcdef}"), None);
        assert_eq!(extract_guid("{zzzz5678-9abc-def0-1234-567890abcdef}"), None);

        // Description without preceding GUID returns exists = false.
        let orphan = "displayorder {12345678-9abc-def0-1234-567890abcdef}\n\
                      a\nb\nc\nd\ne\nf\n\
                      description 40HX Unlock\n";
        assert!(!verify_boot_entry(orphan).0);

        // Multi-line displayorder stops at non-GUID line.
        let multi = "displayorder {12345678-9abc-def0-1234-567890abcdef}\n\
                                  {aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}\n\
                     timeout 5\n\
                     identifier {12345678-9ABC-DEF0-1234-567890ABCDEF}\n\
                     description 40HX Unlock\n";
        let (e2, f2, order2) = verify_boot_entry(multi);
        assert!(e2);
        assert!(f2);
        assert!(order2.contains(" > "));
    }

    #[test]
    fn helpers_and_error_branches() {
        // partition_spec handles Windows drive letter and POSIX/non-drive paths.
        assert_eq!(partition_spec(Path::new(r"Y:\")), "partition=Y:");
        assert_eq!(partition_spec(Path::new("esp_root")), "partition=esp_root");

        // backup_file_if_needed skips missing src and existing dst.
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.efi");
        let dst = dir.path().join("dst.efi");
        assert!(!backup_file_if_needed(&src, &dst).unwrap());
        fs::write(&src, b"orig").unwrap();
        assert!(backup_file_if_needed(&src, &dst).unwrap());
        fs::write(&src, b"changed").unwrap();
        assert!(!backup_file_if_needed(&src, &dst).unwrap());
        assert_eq!(fs::read(&dst).unwrap(), b"orig");

        // ESP mount failure returns CmpError::Efi.
        let esp_none = MockEspMounter::new(None);
        let cmd = MockCommandRunner::new();
        assert!(matches!(
            install_default_40hx_efi(Some(&prof_40hx()), &esp_none, &cmd, false, false),
            Err(CmpError::Efi(_))
        ));

        // Existing bootx64.efi.40hx.bak is preserved, and existing BCD entry skips /copy.
        let esp_dir = tempfile::tempdir().unwrap();
        let boot_dir = esp_dir.path().join("EFI").join("Boot");
        fs::create_dir_all(&boot_dir).unwrap();
        fs::write(boot_dir.join("bootx64.efi.40hx.bak"), b"saved-orig").unwrap();
        fs::write(boot_dir.join("bootx64.efi"), b"replaced").unwrap();
        let foreign = MockEspMounter::new(Some(esp_dir.path().to_path_buf()));
        assert!(
            install_default_40hx_efi(Some(&prof_40hx()), &foreign, &cmd, false, false).is_err()
        );
        assert_eq!(fs::read(boot_dir.join("bootx64.efi")).unwrap(), b"replaced");
        assert!(!esp_dir.path().join("EFI/40HX/40HXUNLK.EFI").exists());
        fs::write(boot_dir.join("bootx64.efi"), EFI_40HX_DEFAULT_BYTES).unwrap();
        let esp = MockEspMounter::new(Some(esp_dir.path().to_path_buf()));
        let guid = "11111111-2222-3333-4444-555555555555";
        let not_first = format!(
            "displayorder {{bootmgr}}\n\
                          {{{guid}}}\n\
             identifier {{{guid}}}\n\
             description 40HX Unlock\n"
        );
        cmd.set_response("bcdedit.exe", &["/enum", "firmware"], ok(&not_first));
        let report =
            install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd, false, false).unwrap();
        assert!(!report.backed_up_bootx64);
        assert!(!report.boot_entry_created);
        assert!(report.boot_entry_verified);
        assert!(!report.boot_entry_first);
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(
            fs::read(boot_dir.join("bootx64.efi.40hx.bak")).unwrap(),
            b"saved-orig"
        );

        // Existing bootx64.efi matching embedded bytes does not create a backup.
        let esp_same = tempfile::tempdir().unwrap();
        let same_boot = esp_same.path().join("EFI").join("Boot");
        fs::create_dir_all(&same_boot).unwrap();
        fs::write(same_boot.join("bootx64.efi"), EFI_40HX_DEFAULT_BYTES).unwrap();
        let rep_same = install_default_40hx_efi(
            Some(&prof_40hx()),
            &MockEspMounter::new(Some(esp_same.path().to_path_buf())),
            &cmd,
            false,
            false,
        )
        .unwrap();
        assert!(!rep_same.backed_up_bootx64);
        assert!(!same_boot.join("bootx64.efi.40hx.bak").exists());
    }

    #[test]
    fn bcd_copy_and_post_enum_error_paths() {
        let dir = tempfile::tempdir().unwrap();
        let esp = MockEspMounter::new(Some(dir.path().to_path_buf()));

        // /copy returns non-zero exit.
        let cmd_copy_fail = MockCommandRunner::new();
        cmd_copy_fail.set_response("bcdedit.exe", &["/enum", "firmware"], ok("empty"));
        cmd_copy_fail.set_response(
            "bcdedit.exe",
            &["/copy", "{bootmgr}", "/d", BOOT_ENTRY_DESC],
            CommandOutput {
                status_code: 1,
                stdout: String::new(),
                stderr: "copy denied".to_string(),
            },
        );
        assert!(matches!(
            install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd_copy_fail, false, false),
            Err(CmpError::Command { .. })
        ));

        // /copy succeeds without a parseable GUID.
        let cmd_no_guid = MockCommandRunner::new();
        cmd_no_guid.set_response("bcdedit.exe", &["/enum", "firmware"], ok("empty"));
        cmd_no_guid.set_response(
            "bcdedit.exe",
            &["/copy", "{bootmgr}", "/d", BOOT_ENTRY_DESC],
            ok("copied without id"),
        );
        assert!(matches!(
            install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd_no_guid, false, false),
            Err(CmpError::Efi(_))
        ));

        // /set returns Err -> cleans up copied GUID and returns Command error.
        let cmd_set_err = MockCommandRunner::new();
        let guid = "bbbbbbbb-cccc-dddd-eeee-ffffffffffff";
        cmd_set_err.set_response("bcdedit.exe", &["/enum", "firmware"], ok("empty"));
        cmd_set_err.set_response(
            "bcdedit.exe",
            &["/copy", "{bootmgr}", "/d", BOOT_ENTRY_DESC],
            ok(&format!("copied {{{guid}}}")),
        );
        cmd_set_err.set_response(
            "bcdedit.exe",
            &["/delete", &format!("{{{guid}}}"), "/f"],
            ok("deleted"),
        );
        assert!(matches!(
            install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd_set_err, false, false),
            Err(CmpError::Command { .. })
        ));

        // Post-create /enum firmware returns non-zero -> unverified report with error string.
        let part = partition_spec(dir.path());
        let fallback = MockCommandRunner::new();
        fallback.set_response(
            "bcdedit.exe",
            &["/copy", "{bootmgr}", "/d", BOOT_ENTRY_DESC],
            ok(&format!("copied {{{guid}}}")),
        );
        fallback.set_response(
            "bcdedit.exe",
            &["/set", &format!("{{{guid}}}"), "device", &part],
            ok("ok"),
        );
        fallback.set_response(
            "bcdedit.exe",
            &["/set", &format!("{{{guid}}}"), "path", EFI_BCD_PATH],
            ok("ok"),
        );
        fallback.set_response(
            "bcdedit.exe",
            &[
                "/set",
                "{fwbootmgr}",
                "displayorder",
                &format!("{{{guid}}}"),
                "/addfirst",
            ],
            ok("ok"),
        );
        let cmd_post_fail = SeqCommandRunner {
            inner: std::sync::Mutex::new(std::collections::VecDeque::from([
                ok("empty"),
                CommandOutput {
                    status_code: 1,
                    stdout: String::new(),
                    stderr: "enum err".to_string(),
                },
            ])),
            calls: std::sync::Mutex::new(Vec::new()),
            fallback,
        };
        let rep = install_default_40hx_efi(Some(&prof_40hx()), &esp, &cmd_post_fail, false, false)
            .unwrap();
        assert!(rep.boot_entry_created);
        assert!(!rep.boot_entry_verified);
        assert!(rep.display_order.contains("enum err"));
        assert!(rep.warnings.iter().any(|w| w.contains("xác minh")));
    }
}
