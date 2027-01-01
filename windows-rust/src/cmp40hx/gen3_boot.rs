// Adapted from Cyridd/cmpunlocker v3.0.0 (MIT License).
// Opt-in, default-off volatile PCIe Gen3 x16 unlock strictly for CMP 40HX (10DE:1F0B, TU106).
// CMP 30HX (10DE:2189, TU116) is always rejected.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cmp40hx::efi::{
    backup_file_if_needed, write_verified, EspMountGuard, EFI_DIR_SEGMENTS, EFI_FILE_NAME,
    EFI_STD_DIR_SEGMENTS, EFI_STD_FILE_NAME,
};
use crate::cmp40hx::gen3_reg::{
    disable_pcie_gen3_registry, enable_pcie_gen3_registry, write_gen3_status, GEN3_TASK_NAME,
};
use crate::error::{CmpError, CmpResult};
use crate::hardware::probe::has_symlink_component;
use crate::hardware::{firmware_allowed, GpuProfile};
use crate::installer::autostart::{is_owned_task_xml, query_task_xml};
use crate::platform::{CommandRunner, EspMounter, PathConfig, RegistryStore};
use crate::resources::EmbeddedAsset;

pub const GEN3_EFI_BACKUP_EXT: &str = ".c_bak";
pub const GEN3_POLICY_FILE: &str = "GEN3.CFG";
pub const GEN3_POLICY_ENABLED: &str = "CMP40HX_GEN3_V1=1\n";
pub const GEN3_POLICY_DISABLED: &str = "CMP40HX_GEN3_V1=0\n";
pub const GEN3_SINGLE_INSTANCE_MUTEX: &str = r"Global\40HXGen3SingleInstance";

pub const GEN3_40HX_RISK_WARNING_VI: &str = "\
[CẢNH BÁO RỦI RO — CMP 40HX PCIe Gen3 (THỬ NGHIỆM / OPT-IN)]
  - Tính năng này sử dụng Rust EFI (40HXUNLK_GEN3.EFI từ Cyridd/cmpunlocker v3.0.0, MIT)
    để mở khóa tạm thời (volatile) 3 fuse shadow Gen3 (0x021250, 0x02157c, 0x021580)
    trước khi driver NVIDIA nạp, sau đó gọi RM NV2080_CTRL_CMD_BUS_SET_PCIE_SPEED (2 -> 3).
  - Thượng nguồn chỉ mới kiểm chứng trên 1 card ASUS CMP 40HX 8 GB (VBIOS 90.06.67.00.06,
    driver NVIDIA 621.01). Bo mạch/VBIOS/driver khác CHƯA được nghiệm thu phần cứng.
  - Thao tác thay đổi tệp EFI trên ESP, ghi RMPcieLinkSpeed=0x5 (riêng khóa 10DE:1F0B)
    và đăng ký tác vụ SYSTEM '40HX PCIe Gen3 Bring-up'.
  - EFI chưa được ký số (Secure Boot phải tắt hoặc tự ký). Có thể gây mất hình/treo máy
    khi khởi động hoặc xung đột khi sleep/wake. Không bao giờ dùng cho CMP 30HX.
  - Hoàn nguyên có xác nhận: CMPUnlock.exe gen3 disable --yes";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gen3BootReport {
    pub enabled: bool,
    pub backed_up_efi: bool,
    pub backed_up_bootx64: bool,
    pub esp_updated: bool,
    pub registry_updated: bool,
    pub task_updated: bool,
    pub warnings: Vec<String>,
}

pub(crate) const GEN3_ARGS: &str = "gen3 apply --silent";

fn owned_task(cmd: &dyn CommandRunner, exe: &Path) -> CmpResult<bool> {
    match query_task_xml(cmd, GEN3_TASK_NAME)? {
        None => Ok(false),
        Some(xml) if is_owned_task_xml(&xml, exe, GEN3_ARGS) => Ok(true),
        Some(_) => Err(CmpError::SafetyRejected(
            "Tác vụ Gen3 hiện có không thuộc bản cài đặt này.".into(),
        )),
    }
}

/// Enables or disables opt-in volatile PCIe Gen3 boot artifacts strictly for CMP 40HX.
#[allow(clippy::too_many_arguments)]
pub fn apply_gen3_boot_option_40hx(
    enable: bool,
    confirmed: bool,
    profile: Option<&GpuProfile>,
    reg: &dyn RegistryStore,
    esp: &dyn EspMounter,
    cmd: &dyn CommandRunner,
    paths: &PathConfig,
    legacy_firmware: bool,
    secure_boot_on: bool,
    exe_path: &Path,
) -> CmpResult<Gen3BootReport> {
    let mut report = Gen3BootReport {
        enabled: enable,
        ..Gen3BootReport::default()
    };

    let installed = paths.cmp_installed_exe();
    {
        if !firmware_allowed(profile) {
            return Err(CmpError::SafetyRejected(
                "TỪ CHỐI: Tính năng PCIe Gen3 Rust EFI chỉ dành cho CMP 40HX (10DE:1F0B), tuyệt đối không dùng cho CMP 30HX hoặc GPU chưa xác định."
                    .into(),
            ));
        }
        if !confirmed {
            let action = if enable { "bật" } else { "tắt" };
            return Err(CmpError::ConfirmationRequired(format!(
                "{GEN3_40HX_RISK_WARNING_VI}\nCần xác nhận rõ ràng trước khi {action} PCIe Gen3 opt-in."
            )));
        }
        if legacy_firmware {
            return Err(CmpError::Efi(
                "Hệ thống đang chạy Legacy/CSM, không có ESP để triển khai 40HXUNLK_GEN3.EFI."
                    .into(),
            ));
        }
        if enable
            && (exe_path != installed
                || !installed.is_absolute()
                || !installed.is_file()
                || has_symlink_component(&installed))
        {
            return Err(CmpError::SafetyRejected(
                "Gen3 yêu cầu bản sao CMPUnlock.exe đã xác minh trong Program Files.".into(),
            ));
        }
        if enable && secure_boot_on {
            report.warnings.push(
                "CẢNH BÁO: Secure Boot đang BẬT — EFI chưa ký sẽ bị firmware từ chối nạp."
                    .to_string(),
            );
        }

        let task_exists = owned_task(cmd, &installed)?;
        let standard = EmbeddedAsset::Efi40hxDefault.verify()?;
        let gen3_efi = EmbeddedAsset::Efi40hxGen3.verify()?;
        let guard = EspMountGuard::mount(esp).ok_or_else(|| {
            CmpError::Efi(
                "Không thể gắn ESP để cập nhật EFI/GEN3.CFG; không thay đổi thiết lập.".into(),
            )
        })?;
        let root = guard.root();
        let dir_a = root.join(EFI_DIR_SEGMENTS[0]).join(EFI_DIR_SEGMENTS[1]);
        let primary = dir_a.join(EFI_FILE_NAME);
        let backup = dir_a.join(format!("{EFI_FILE_NAME}{GEN3_EFI_BACKUP_EXT}"));
        let dir_b = root
            .join(EFI_STD_DIR_SEGMENTS[0])
            .join(EFI_STD_DIR_SEGMENTS[1]);
        let fallback = dir_b.join(EFI_STD_FILE_NAME);
        let policy_path = dir_a.join(GEN3_POLICY_FILE);
        let saved = backup.try_exists()?;
        let policy = if policy_path.try_exists()? {
            Some(fs::read_to_string(&policy_path)?)
        } else {
            None
        };
        if let Some(existing) = policy.as_deref() {
            if existing != GEN3_POLICY_ENABLED && existing != GEN3_POLICY_DISABLED {
                return Err(CmpError::SafetyRejected(
                    "GEN3.CFG không thuộc ứng dụng.".into(),
                ));
            }
        }

        // A no-op disable must never create EFI files or delete another tool's settings.
        if !enable && !saved && !task_exists && policy.as_deref() != Some(GEN3_POLICY_ENABLED) {
            for file in [&primary, &fallback] {
                if file.try_exists()? && fs::read(file)? == gen3_efi {
                    return Err(CmpError::Efi("Thiếu bản sao lưu EFI trước Gen3.".into()));
                }
            }
            return Ok(report);
        }
        if saved && fs::read(&backup)? != standard {
            return Err(CmpError::Efi(
                "Bản sao EFI trước Gen3 không khớp. Đã giữ nguyên.".into(),
            ));
        }

        // Only replace the standard pair deployed by this version. Never overwrite a
        // custom boot loader, signed binary, or the original Windows boot backup.
        for file in [&primary, &fallback] {
            let current = fs::read(file)?;
            if current != standard && !(saved && current == gen3_efi) {
                return Err(CmpError::SafetyRejected(format!(
                    "EFI không thuộc bản cài đặt hoặc thiếu bản sao lưu: {}",
                    file.display()
                )));
            }
        }

        if !enable {
            write_gen3_status(paths, "PENDING: đang khôi phục cấu hình Gen3")?;
            write_verified(&policy_path, GEN3_POLICY_DISABLED.as_bytes())?;
            write_verified(&primary, standard)?;
            write_verified(&fallback, standard)?;
            report.esp_updated = true;
            report.registry_updated = disable_pcie_gen3_registry(reg)?;
            if task_exists {
                let out = cmd.run("schtasks.exe", &["/delete", "/tn", GEN3_TASK_NAME, "/f"])?;
                if !out.success() || owned_task(cmd, &installed)? {
                    return Err(CmpError::Other(format!(
                        "Không thể xóa tác vụ Gen3: {}",
                        out.combined()
                    )));
                }
                report.task_updated = true;
            }
            if saved {
                fs::remove_file(&backup)?;
            }
            write_gen3_status(paths, "DISABLED: đã tắt opt-in PCIe Gen3 trên CMP 40HX")?;
            return Ok(report);
        }

        write_gen3_status(paths, "PENDING: đang xác minh cấu hình Gen3")?;
        report.backed_up_efi = backup_file_if_needed(&primary, &backup)?;
        if fs::read(&backup)? != standard {
            return Err(CmpError::Efi("Không thể xác minh bản sao lưu EFI.".into()));
        }
        write_verified(&primary, gen3_efi)?;
        write_verified(&fallback, gen3_efi)?;
        write_verified(&policy_path, GEN3_POLICY_ENABLED.as_bytes())?;
        report.esp_updated = true;
        drop(guard);
        enable_pcie_gen3_registry(reg)?;
        report.registry_updated = true;

        if !task_exists {
            let task_cmd = format!("\"{}\" {GEN3_ARGS}", installed.display());
            let out = cmd.run(
                "schtasks.exe",
                &[
                    "/create",
                    "/tn",
                    GEN3_TASK_NAME,
                    "/tr",
                    &task_cmd,
                    "/sc",
                    "onlogon",
                    "/ru",
                    "SYSTEM",
                    "/delay",
                    "0000:15",
                ],
            )?;
            if !out.success() || !owned_task(cmd, &installed)? {
                return Err(CmpError::Other(format!(
                    "Đăng ký hoặc xác minh tác vụ Gen3 thất bại: {}",
                    out.combined()
                )));
            }
            report.task_updated = true;
        }
        write_gen3_status(paths, "ENABLED: chờ cold boot để EFI mở khóa Gen3")?;
        Ok(report)
    }
}

#[cfg(windows)]
pub struct Gen3InstanceGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for Gen3InstanceGuard {}

#[cfg(windows)]
impl Drop for Gen3InstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
pub fn acquire_gen3_single_instance() -> Option<Gen3InstanceGuard> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let handle = unsafe { CreateMutexW(None, false, w!(r"Global\40HXGen3SingleInstance")) }.ok()?;
    let last_err = unsafe { GetLastError() };
    if handle.is_invalid() {
        return None;
    }
    if last_err == ERROR_ALREADY_EXISTS {
        drop(Gen3InstanceGuard(handle));
        return None;
    }
    Some(Gen3InstanceGuard(handle))
}

#[cfg(not(windows))]
pub struct Gen3InstanceGuard;

#[cfg(not(windows))]
pub fn acquire_gen3_single_instance() -> Option<Gen3InstanceGuard> {
    Some(Gen3InstanceGuard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmp40hx::gen3_reg::{
        pcie_link_speed_registry_setting, read_gen3_status, GPU_PCIE_LINK_SPEED,
        GPU_PCIE_LINK_SPEED_GEN3,
    };
    use crate::hardware::{
        lookup_gpu_profile, GPU_CLASS_GUID, GPU_CLASS_PATH, GPU_ENUM_BASE, PCI_DEV_CMP_30HX,
        PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
    };
    use crate::platform::{
        CommandOutput, MemoryRegistryStore, MockCommandRunner, MockEspMounter, RegHive,
    };
    use crate::resources::{EFI_40HX_DEFAULT_BYTES, EFI_40HX_GEN3_BYTES};

    fn prof_40hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX).unwrap()
    }

    fn prof_30hx() -> GpuProfile {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX).unwrap()
    }

    fn setup_env() -> (tempfile::TempDir, PathConfig, MemoryRegistryStore, String) {
        let dir = tempfile::tempdir().unwrap();
        let paths = PathConfig {
            program_data: dir.path().join("pd"),
            program_files: dir.path().join("pf"),
            system_root: dir.path().join("win"),
            local_app_data: dir.path().join("lad"),
        };
        let reg = MemoryRegistryStore::new();
        let inst = format!(r"{GPU_ENUM_BASE}\VEN_10DE&DEV_1F0B&SUBSYS_000110DE\4&aaa&0&0008");
        reg.set_string(
            RegHive::LocalMachine,
            &inst,
            "Driver",
            &format!(r"{GPU_CLASS_GUID}\0001"),
        )
        .unwrap();
        let class_key = format!(r"{GPU_CLASS_PATH}\0001");
        (dir, paths, reg, class_key)
    }

    fn ok() -> CommandOutput {
        CommandOutput {
            status_code: 0,
            stdout: "SUCCESS".into(),
            stderr: String::new(),
        }
    }

    #[test]
    fn enable_enforces_profile_confirmation_and_legacy_gates() {
        let (dir, paths, reg, _) = setup_env();
        let esp = MockEspMounter::new(Some(dir.path().join("esp")));
        let cmd = MockCommandRunner::new();
        let exe = Path::new("CMPUnlock.exe");

        assert!(matches!(
            apply_gen3_boot_option_40hx(
                true,
                true,
                Some(&prof_30hx()),
                &reg,
                &esp,
                &cmd,
                &paths,
                false,
                false,
                exe
            )
            .unwrap_err(),
            CmpError::SafetyRejected(_)
        ));
        assert!(matches!(
            apply_gen3_boot_option_40hx(
                true,
                false,
                Some(&prof_40hx()),
                &reg,
                &esp,
                &cmd,
                &paths,
                false,
                false,
                exe
            )
            .unwrap_err(),
            CmpError::ConfirmationRequired(_)
        ));
        assert!(matches!(
            apply_gen3_boot_option_40hx(
                true,
                true,
                Some(&prof_40hx()),
                &reg,
                &esp,
                &cmd,
                &paths,
                true,
                false,
                exe
            )
            .unwrap_err(),
            CmpError::Efi(_)
        ));
        let err = apply_gen3_boot_option_40hx(
            false,
            false,
            Some(&prof_40hx()),
            &reg,
            &esp,
            &cmd,
            &paths,
            false,
            false,
            exe,
        )
        .unwrap_err();
        assert!(
            matches!(err, CmpError::ConfirmationRequired(msg) if msg.contains("tắt PCIe Gen3"))
        );
        assert_eq!(pcie_link_speed_registry_setting(&reg), None);
        assert!(cmd.calls().is_empty());
    }

    #[test]
    fn enable_then_disable_roundtrip_restores_original_efi_and_cleans_up() {
        let (dir, paths, reg, _) = setup_env();
        let esp_root = dir.path().join("esp");
        let dir_a = esp_root.join("EFI").join("40HX");
        let dir_b = esp_root.join("EFI").join("Boot");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        fs::write(dir_a.join("40HXUNLK.EFI"), EFI_40HX_DEFAULT_BYTES).unwrap();
        let orig_boot = EFI_40HX_DEFAULT_BYTES;
        fs::write(dir_b.join("bootx64.efi"), orig_boot).unwrap();

        let esp = MockEspMounter::new(Some(esp_root.clone()));
        let cmd = TaskMock::new(&paths);
        let exe = &paths.cmp_installed_exe();
        fs::create_dir_all(paths.cmp_install_dir()).unwrap();
        fs::write(exe, b"verified test application").unwrap();

        let en = apply_gen3_boot_option_40hx(
            true,
            true,
            Some(&prof_40hx()),
            &reg,
            &esp,
            &cmd,
            &paths,
            false,
            true,
            exe,
        )
        .unwrap();
        assert!(en.backed_up_efi);
        assert!(!en.backed_up_bootx64);
        assert!(en.esp_updated);
        assert!(en.registry_updated);
        assert!(en.task_updated);
        assert_eq!(en.warnings.len(), 1); // Secure Boot warning
        assert_eq!(
            fs::read(dir_a.join("40HXUNLK.EFI")).unwrap(),
            EFI_40HX_GEN3_BYTES
        );
        assert_eq!(
            fs::read(dir_a.join("40HXUNLK.EFI.c_bak")).unwrap(),
            EFI_40HX_DEFAULT_BYTES
        );
        assert!(!dir_b.join("bootx64.efi.40hx.bak").exists());
        assert_eq!(
            fs::read_to_string(dir_a.join("GEN3.CFG")).unwrap(),
            GEN3_POLICY_ENABLED
        );
        assert_eq!(
            pcie_link_speed_registry_setting(&reg),
            Some(GPU_PCIE_LINK_SPEED_GEN3)
        );
        assert!(read_gen3_status(&paths).contains("ENABLED"));

        let again = apply_gen3_boot_option_40hx(
            true,
            true,
            Some(&prof_40hx()),
            &reg,
            &esp,
            &cmd,
            &paths,
            false,
            false,
            exe,
        )
        .unwrap();
        assert!(!again.task_updated);
        let dis = apply_gen3_boot_option_40hx(
            false,
            true,
            Some(&prof_40hx()),
            &reg,
            &esp,
            &cmd,
            &paths,
            false,
            false,
            exe,
        )
        .unwrap();
        assert!(dis.esp_updated);
        assert!(dis.registry_updated);
        assert!(dis.task_updated);
        assert_eq!(
            fs::read_to_string(dir_a.join("GEN3.CFG")).unwrap(),
            GEN3_POLICY_DISABLED
        );
        assert_eq!(
            fs::read(dir_a.join("40HXUNLK.EFI")).unwrap(),
            EFI_40HX_DEFAULT_BYTES
        );
        assert_eq!(
            fs::read(dir_b.join("bootx64.efi")).unwrap(),
            EFI_40HX_DEFAULT_BYTES
        );
        assert!(!dir_a.join("40HXUNLK.EFI.c_bak").exists());
        assert_eq!(pcie_link_speed_registry_setting(&reg), None);
        assert!(read_gen3_status(&paths).contains("DISABLED"));
        assert_eq!(esp.unmount_count(), 3);
    }

    #[test]
    fn disable_preserves_custom_rm_pcie_link_speed_value() {
        let (dir, paths, reg, class_key) = setup_env();
        reg.set_dword(RegHive::LocalMachine, &class_key, GPU_PCIE_LINK_SPEED, 0x2)
            .unwrap();
        let esp = MockEspMounter::new(Some(dir.path().join("esp")));
        let cmd = TaskMock::new(&paths);

        let dis = apply_gen3_boot_option_40hx(
            false,
            true,
            Some(&prof_40hx()),
            &reg,
            &esp,
            &cmd,
            &paths,
            false,
            false,
            Path::new("CMPUnlock.exe"),
        )
        .unwrap();
        assert!(!dis.registry_updated);
        assert_eq!(pcie_link_speed_registry_setting(&reg), Some(0x2));
        assert!(!dir.path().join("esp/EFI/40HX/GEN3.CFG").exists());
    }

    struct TaskMock {
        exe: std::path::PathBuf,
        present: std::sync::atomic::AtomicBool,
    }

    impl TaskMock {
        fn new(paths: &PathConfig) -> Self {
            Self {
                exe: paths.cmp_installed_exe(),
                present: false.into(),
            }
        }
    }

    impl CommandRunner for TaskMock {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            use std::sync::atomic::Ordering::SeqCst;
            assert_eq!(program, "schtasks.exe");
            assert_eq!(args[2], GEN3_TASK_NAME);
            match args[0] {
                "/create" => {
                    assert_eq!(
                        args[4],
                        format!("\"{}\" gen3 apply --silent", self.exe.display())
                    );
                    self.present.store(true, SeqCst);
                }
                "/delete" => self.present.store(false, SeqCst),
                "/query" if self.present.load(SeqCst) => {
                    return Ok(CommandOutput {
                        stdout: format!(
                            "<Task><Actions><Exec><Command>{}</Command><Arguments>gen3 apply --silent</Arguments></Exec></Actions></Task>",
                            self.exe.display()
                        ),
                        ..ok()
                    });
                }
                "/query" => {
                    return Ok(CommandOutput {
                        status_code: 1,
                        stdout: String::new(),
                        stderr: "not found".into(),
                    });
                }
                _ => panic!("unexpected command"),
            }
            Ok(ok())
        }
    }

    #[test]
    fn rollback_errors_preserve_backups_and_never_report_disabled() {
        let (dir, paths, reg, _) = setup_env();
        let cmd = TaskMock::new(&paths);
        let disable = |esp: &dyn EspMounter| {
            apply_gen3_boot_option_40hx(
                false,
                true,
                Some(&prof_40hx()),
                &reg,
                esp,
                &cmd,
                &paths,
                false,
                false,
                &paths.cmp_installed_exe(),
            )
        };
        assert!(disable(&MockEspMounter::new(None)).is_err());
        let esp = MockEspMounter::new(Some(dir.path().to_owned()));
        let dir_a = dir.path().join("EFI/40HX");
        let fallback = dir.path().join("EFI/Boot/bootx64.efi");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(fallback.parent().unwrap()).unwrap();
        let backup = dir_a.join("40HXUNLK.EFI.c_bak");
        fs::write(&backup, EFI_40HX_DEFAULT_BYTES).unwrap();
        fs::write(dir_a.join("40HXUNLK.EFI"), EFI_40HX_GEN3_BYTES).unwrap();
        fs::write(&fallback, b"foreign loader").unwrap();
        assert!(disable(&esp).is_err());
        assert_eq!(fs::read(&fallback).unwrap(), b"foreign loader");
        assert_eq!(fs::read(&backup).unwrap(), EFI_40HX_DEFAULT_BYTES);
        fs::write(&fallback, EFI_40HX_GEN3_BYTES).unwrap();
        fs::write(&backup, b"corrupt").unwrap();
        assert!(disable(&esp).is_err());
        assert!(backup.exists());
        assert!(!read_gen3_status(&paths).contains("DISABLED"));
    }

    #[test]
    fn refuse_portable_exe_and_unowned_task_before_writing_esp() {
        let (dir, paths, reg, _) = setup_env();
        let cmd = MockCommandRunner::new();
        let esp = MockEspMounter::new(Some(dir.path().to_owned()));
        let exe = paths.cmp_installed_exe();
        fs::create_dir_all(paths.cmp_install_dir()).unwrap();
        fs::write(&exe, b"verified test application").unwrap();
        cmd.set_response(
            "schtasks.exe",
            &["/query", "/tn", GEN3_TASK_NAME, "/xml"],
            ok(),
        );
        for path in [Path::new("CMPUnlock.exe"), exe.as_path()] {
            assert!(matches!(
                apply_gen3_boot_option_40hx(
                    true,
                    true,
                    Some(&prof_40hx()),
                    &reg,
                    &esp,
                    &cmd,
                    &paths,
                    false,
                    false,
                    path,
                ),
                Err(CmpError::SafetyRejected(_))
            ));
        }
        assert_eq!(esp.unmount_count(), 0);
        assert_eq!(pcie_link_speed_registry_setting(&reg), None);
    }
}
