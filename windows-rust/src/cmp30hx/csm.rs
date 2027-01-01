use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CmpError, CmpResult};
use crate::hardware::probe::has_symlink_component;
use crate::hardware::{GPU_CLASS_PATH, GPU_ENUM_BASE, GPU_VEN_DEV_30HX};
use crate::installer::autostart::{is_owned_task_xml, query_task_xml};
use crate::platform::{CommandRunner, RegHive, RegistryStore};

pub const KEEP_ALIVE_TASK_BOOT: &str = "CMP30HX_CSM_KeepAlive_Boot";
pub const KEEP_ALIVE_TASK_LOGON: &str = "CMP30HX_CSM_KeepAlive_Logon";
pub(crate) const KEEP_ALIVE_BOOT_ARGS: &str = "csm fix --yes";
pub(crate) const KEEP_ALIVE_LOGON_ARGS: &str = "-scan";

const SYSTEM_INFO_PATH: &str = r"SYSTEM\CurrentControlSet\Control\SystemInformation";
const POWER_SESSION_PATH: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Power";
const GRAPHICS_DRIVERS_PATH: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
const ENUM_PREFIX: &str = r"SYSTEM\CurrentControlSet\Enum";

const OPENCL_VENDORS_PATHS: [&str; 2] = [
    r"SOFTWARE\Khronos\OpenCL\Vendors",
    r"SOFTWARE\WOW6432Node\Khronos\OpenCL\Vendors",
];
const VULKAN_DRIVERS_PATHS: [&str; 2] = [
    r"SOFTWARE\Khronos\Vulkan\Drivers",
    r"SOFTWARE\WOW6432Node\Khronos\Vulkan\Drivers",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareInfo {
    pub is_csm: bool,
    pub mode_name: String,
    pub raw_value: u32,
    pub secure_boot: bool,
    pub is_mbr: bool,
    pub disk_details: String,
}

impl Default for FirmwareInfo {
    fn default() -> Self {
        Self {
            is_csm: false,
            mode_name: "UEFI".to_string(),
            raw_value: 2,
            secure_boot: false,
            is_mbr: false,
            disk_details: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cmp30hxStatus {
    pub detected: bool,
    pub is_present: bool,
    pub is_hidden_or_ghost: bool,
    pub device_instance_id: String,
    pub driver_class_index: String,
    pub driver_desc: String,
    pub driver_provider: String,
    pub status_string: String,
    pub problem_code: u32,
    pub problem_desc: String,
    pub driver_version: String,
    pub has_d3_cold_blocked: bool,
    pub has_caso_enabled: bool,
    pub has_tdr_optimized: bool,
    pub is_basic_display: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemDiagnostic {
    pub firmware: FirmwareInfo,
    pub gpu: Cmp30hxStatus,
    pub watchdog: bool,
}

#[derive(Deserialize)]
struct PnpDevicePayload {
    #[serde(rename = "InstanceId", default)]
    instance_id: String,
    #[serde(rename = "Present", default)]
    present: bool,
    #[serde(rename = "Status", default)]
    status: String,
    #[serde(rename = "Problem", default)]
    problem: u32,
    #[serde(rename = "ProblemDescription", default)]
    problem_description: String,
}

fn run_ps(cmd: &dyn CommandRunner, script: &str) -> CmpResult<String> {
    let out = cmd.run(
        "powershell.exe",
        &[
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ],
    )?;
    if !out.success() {
        return Err(CmpError::Command {
            program: "powershell.exe".to_string(),
            message: out.combined(),
        });
    }
    Ok(out.stdout)
}

/// Detects Legacy BIOS (CSM) vs pure UEFI mode from registry `FirmwareType` and boot disk style.
pub fn detect_firmware_mode(
    reg: &dyn RegistryStore,
    cmd: &dyn CommandRunner,
    secure_boot: bool,
) -> FirmwareInfo {
    let mut info = FirmwareInfo {
        secure_boot,
        ..Default::default()
    };

    if let Ok(Some(val)) = reg.get_dword(RegHive::LocalMachine, SYSTEM_INFO_PATH, "FirmwareType") {
        info.raw_value = val;
        if val == 1 {
            info.is_csm = true;
            info.mode_name = "Legacy BIOS (CSM)".to_string();
        } else if val == 2 {
            info.is_csm = false;
            info.mode_name = "UEFI Thuần".to_string();
        }
    }

    let ps_cmd = "Get-Disk | Where-Object { $_.IsBoot -or $_.IsSystem } | Select-Object -ExpandProperty PartitionStyle";
    if let Ok(out) = run_ps(cmd, ps_cmd) {
        let styles: Vec<&str> = out
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if styles.iter().any(|s| s.eq_ignore_ascii_case("MBR")) {
            info.is_mbr = true;
            info.disk_details = "Ổ đĩa Boot: MBR (Chế độ tương thích CSM)".to_string();
            if !info.is_csm {
                info.is_csm = true;
                info.mode_name = "Legacy BIOS (CSM / MBR)".to_string();
            }
        } else if styles.iter().any(|s| s.eq_ignore_ascii_case("GPT")) {
            info.is_mbr = false;
            info.disk_details = "Ổ đĩa Boot: GPT".to_string();
        }
    }

    info
}

/// Extracts the display class index (e.g. `"0001"`) from a `Driver` enum value.
pub fn parse_driver_class_index(raw_driver: &str) -> Option<String> {
    let raw = raw_driver.trim();
    if raw.is_empty() {
        return None;
    }
    let mut parts = raw.split('\\');
    let _guid = parts.next()?;
    let index = parts.next()?;
    if parts.next().is_none() && index.starts_with('0') {
        Some(index.to_string())
    } else {
        None
    }
}

/// Returns true when the adapter is bound to a generic Microsoft/VGA basic display driver.
pub fn is_generic_basic_display_driver(desc: &str, provider: &str) -> bool {
    let d = desc.trim().to_ascii_lowercase();
    let p = provider.trim().to_ascii_lowercase();
    if d.contains("basic display") || d.contains("vga standard") || d.contains("basic render") {
        return true;
    }
    p.contains("microsoft") && !d.contains("nvidia")
}

/// Scans PnP and registry state for CMP 30HX presence, driver binding, and CSM tuning flags.
pub fn scan_cmp30hx_device(reg: &dyn RegistryStore, cmd: &dyn CommandRunner) -> Cmp30hxStatus {
    let mut st = Cmp30hxStatus::default();

    let ps_script = format!(
        r#"
$dev = Get-PnpDevice -PresentOnly:$false | Where-Object {{ $_.InstanceId -like "*{GPU_VEN_DEV_30HX}*" }} | Select-Object -First 1
if ($dev) {{
    [PSCustomObject]@{{
        InstanceId = $dev.InstanceId
        Present = $dev.Present
        Status = $dev.Status
        Problem = $dev.Problem
        ProblemDescription = $dev.ProblemDescription
    }} | ConvertTo-Json -Compress
}}
"#
    );
    if let Ok(out) = run_ps(cmd, &ps_script) {
        let trimmed = out.trim();
        if !trimmed.is_empty() {
            if let Ok(pnp) = serde_json::from_str::<PnpDevicePayload>(trimmed) {
                if !pnp.instance_id.is_empty() {
                    st.detected = true;
                    st.device_instance_id = pnp.instance_id;
                    st.is_present = pnp.present;
                    st.status_string = pnp.status;
                    st.problem_code = pnp.problem;
                    st.problem_desc = pnp.problem_description;
                    if !st.is_present {
                        st.is_hidden_or_ghost = true;
                    }
                }
            }
        }
    }

    // Fallback to Enum\PCI when PnP has not surfaced the card (ghost / dropped bus).
    if !st.detected {
        if let Ok(devs) = reg.enum_subkeys(RegHive::LocalMachine, GPU_ENUM_BASE) {
            for dev in devs {
                if dev.to_ascii_uppercase().contains(GPU_VEN_DEV_30HX) {
                    st.detected = true;
                    st.is_hidden_or_ghost = true;
                    let dev_path = format!(r"{GPU_ENUM_BASE}\{dev}");
                    if let Ok(insts) = reg.enum_subkeys(RegHive::LocalMachine, &dev_path) {
                        if let Some(first) = insts.first() {
                            st.device_instance_id = format!(r"PCI\{dev}\{first}");
                        }
                    }
                    break;
                }
            }
        }
    }

    if st.detected {
        if !st.device_instance_id.is_empty() {
            let inst_path = format!(r"{ENUM_PREFIX}\{}", st.device_instance_id);
            if let Ok(Some(driver_val)) =
                reg.get_string(RegHive::LocalMachine, &inst_path, "Driver")
            {
                if let Some(idx) = parse_driver_class_index(&driver_val) {
                    st.driver_class_index = idx;
                }
            }
        }

        if st.driver_class_index.is_empty() {
            if let Ok(subkeys) = reg.enum_subkeys(RegHive::LocalMachine, GPU_CLASS_PATH) {
                for sub in subkeys {
                    if !sub.starts_with('0') {
                        continue;
                    }
                    let path = format!(r"{GPU_CLASS_PATH}\{sub}");
                    let match_id = reg
                        .get_string(RegHive::LocalMachine, &path, "MatchingDeviceId")
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    let desc = reg
                        .get_string(RegHive::LocalMachine, &path, "DriverDesc")
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    if match_id.to_ascii_uppercase().contains(GPU_VEN_DEV_30HX)
                        || desc.contains("CMP 30HX")
                        || desc.contains("TU116")
                    {
                        st.driver_class_index = sub;
                        break;
                    }
                }
            }
        }

        if !st.driver_class_index.is_empty() {
            let path = format!(r"{GPU_CLASS_PATH}\{}", st.driver_class_index);
            st.driver_desc = reg
                .get_string(RegHive::LocalMachine, &path, "DriverDesc")
                .ok()
                .flatten()
                .unwrap_or_default();
            st.driver_provider = reg
                .get_string(RegHive::LocalMachine, &path, "ProviderName")
                .ok()
                .flatten()
                .unwrap_or_default();
            st.driver_version = reg
                .get_string(RegHive::LocalMachine, &path, "DriverVersion")
                .ok()
                .flatten()
                .unwrap_or_default();
            st.is_basic_display =
                is_generic_basic_display_driver(&st.driver_desc, &st.driver_provider);

            let d3 = reg
                .get_dword(RegHive::LocalMachine, &path, "D3ColdSupported")
                .ok()
                .flatten();
            let rm = reg
                .get_dword(RegHive::LocalMachine, &path, "RmDisableGpuPowerMgmt")
                .ok()
                .flatten();
            let caso = reg
                .get_dword(RegHive::LocalMachine, &path, "EnableCrossAdapterScanOut")
                .ok()
                .flatten();
            st.has_d3_cold_blocked = d3 == Some(0) && rm == Some(1);
            st.has_caso_enabled = caso == Some(1);
        }
    }

    if let Ok(Some(tdr)) = reg.get_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_PATH, "TdrDelay") {
        st.has_tdr_optimized = tdr >= 8;
    }

    st
}

/// Checks whether the CSM boot watchdog scheduled task is registered.
pub fn is_watchdog_installed(cmd: &dyn CommandRunner) -> bool {
    cmd.run("schtasks.exe", &["/query", "/tn", KEEP_ALIVE_TASK_BOOT])
        .is_ok_and(|out| out.success() && out.combined().contains(KEEP_ALIVE_TASK_BOOT))
}

/// Triggers PCIe bus re-enumeration and re-enables disabled NVIDIA/Display nodes.
pub fn rescan_pci_bus(cmd: &dyn CommandRunner, logs: &mut Vec<String>) -> CmpResult<()> {
    logs.push("[*] Đang phát lệnh quét lại toàn bộ Bus PCIe (PCI Bus Rescan)...".to_string());
    let ps_rescan = r#"
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public class DeviceManager {
    [DllImport("setupapi.dll", SetLastError = true)]
    public static extern int CM_Locate_DevNode_Ex(out IntPtr pdnDevInst, string pDeviceID, int ulFlags, IntPtr hMachine);
    [DllImport("setupapi.dll", SetLastError = true)]
    public static extern int CM_Reenumerate_DevNode_Ex(IntPtr dnDevInst, int ulFlags, IntPtr hMachine);
}
"@
$devInst = [IntPtr]::Zero
[DeviceManager]::CM_Locate_DevNode_Ex([ref]$devInst, $null, 0, [IntPtr]::Zero)
[DeviceManager]::CM_Reenumerate_DevNode_Ex($devInst, 1, [IntPtr]::Zero)

Get-PnpDevice -PresentOnly:$false | Where-Object {
    ($_.InstanceId -like "*10DE*" -or $_.Class -eq "Display" -or $_.FriendlyName -like "*3D*") -and $_.Status -eq "Disabled"
} | ForEach-Object {
    try { Enable-PnpDevice -InstanceId $_.InstanceId -Confirm:$false -ErrorAction SilentlyContinue } catch {}
}
"#;
    let _ = run_ps(cmd, ps_rescan);

    match cmd.run("pnputil.exe", &["/scan-devices"]) {
        Ok(out) if out.success() => logs.push(format!(
            "    [OK] pnputil đã kích hoạt quét bus: {}",
            out.stdout.trim()
        )),
        Ok(out) => logs.push(format!(
            "    [!] pnputil trả mã {}: {}",
            out.status_code,
            out.combined().trim()
        )),
        Err(err) => logs.push(format!("    [!] Không gọi được pnputil: {err}")),
    }
    Ok(())
}

/// Disables Fast Startup, PCIe ASPM, and D3cold sleep policies for CMP 30HX on CSM.
pub fn fix_csm_power_settings(
    reg: &dyn RegistryStore,
    cmd: &dyn CommandRunner,
    status: &Cmp30hxStatus,
    logs: &mut Vec<String>,
) -> CmpResult<()> {
    logs.push("[*] [1/5] Vô hiệu hóa Fast Startup và PCIe ASPM toàn hệ thống...".to_string());
    let _ = cmd.run("powercfg.exe", &["-h", "off"]);

    reg.set_dword(
        RegHive::LocalMachine,
        POWER_SESSION_PATH,
        "HiberbootEnabled",
        0,
    )?;
    logs.push("    [OK] Đã tắt Fast Startup (HiberbootEnabled = 0).".to_string());

    let ps_pwr = r#"
$schemes = powercfg -list | Select-String -Pattern "([a-f0-9-]{36})" | ForEach-Object { $_.Matches.Groups[1].Value }
$subPci = "501a4d13-42af-4429-9fd5-e8174f7900c2"
$settingPci = "ee12f906-d27e-44ba-b376-73e76cb376f7"
foreach ($s in $schemes) {
    powercfg -setacvalueindex $s $subPci $settingPci 0
    powercfg -setdcvalueindex $s $subPci $settingPci 0
    powercfg -setactive $s
}
"#;
    match run_ps(cmd, ps_pwr) {
        Ok(_) => logs.push("    [OK] Đã chạy lệnh tắt PCIe ASPM cho các Power Scheme.".to_string()),
        Err(err) => logs.push(format!(
            "    [!] Không thể xác nhận đã tắt PCIe ASPM: {err}"
        )),
    }

    if !status.driver_class_index.is_empty() {
        let class_path = format!(r"{GPU_CLASS_PATH}\{}", status.driver_class_index);
        logs.push(format!(
            "[*] [2/5] Cấu hình chống ngủ sâu D3cold tại Driver Class {}...",
            status.driver_class_index
        ));
        for (name, val) in [
            ("D3ColdSupported", 0u32),
            ("DeviceSelectiveSuspended", 0),
            ("RmDisableGpuPowerMgmt", 1),
            ("RmEnableAggressivePciePowerManagement", 0),
            ("DisableASPM", 1),
            ("DisablePCIePowerManagement", 1),
        ] {
            reg.set_dword(RegHive::LocalMachine, &class_path, name, val)?;
        }
        logs.push(
            "    [OK] Đã khóa D3cold và GPU Power Management (giữ link PCIe luôn thức)."
                .to_string(),
        );
    }

    if !status.device_instance_id.is_empty() {
        let param_path = format!(
            r"{ENUM_PREFIX}\{}\Device Parameters",
            status.device_instance_id
        );
        for (name, val) in [
            ("EnhancedPowerManagementEnabled", 0u32),
            ("AllowIdleIrpInD3", 0),
            ("D3ColdSupported", 0),
            ("DeviceSelectiveSuspended", 0),
        ] {
            reg.set_dword(RegHive::LocalMachine, &param_path, name, val)?;
        }
        logs.push("    [OK] Đã áp dụng cấm D3 cho Device Instance Parameters.".to_string());
    }

    Ok(())
}

/// Applies Error 43, TDR, CASO, CPU-RM (`EnableGpuFirmware=0`), and ICD registry fixes
/// for CMP 30HX, and cleans stray keys exclusively on non-NVIDIA display adapters.
pub fn fix_error43_and_caso(
    reg: &dyn RegistryStore,
    cmd: &dyn CommandRunner,
    status: &Cmp30hxStatus,
    logs: &mut Vec<String>,
) -> CmpResult<()> {
    logs.push(
        "[*] [3/5] Áp dụng cấu hình sửa lỗi 43 và xuất hình không cổng (CASO)...".to_string(),
    );

    for (name, val) in [("TdrDelay", 10u32), ("TdrDdiDelay", 10), ("TdrLevel", 3)] {
        reg.set_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_PATH, name, val)?;
    }
    logs.push("    [OK] Đã tăng thời gian chờ TDR lên 10 giây.".to_string());

    if !status.driver_class_index.is_empty() {
        let class_path = format!(r"{GPU_CLASS_PATH}\{}", status.driver_class_index);
        for (name, val) in [
            ("EnableCrossAdapterScanOut", 1u32),
            ("EnableMsHybrid", 1),
            ("EnableCoproc", 1),
            // CPU-RM mode (EnableGpuFirmware = 0) required for Turing TU116 on CSM.
            ("EnableGpuFirmware", 0),
            ("PowerMizerEnable", 0),
            ("PowerMizerLevel", 1),
            ("PowerMizerLevelAC", 1),
        ] {
            reg.set_dword(RegHive::LocalMachine, &class_path, name, val)?;
        }
        reg.delete_value(RegHive::LocalMachine, &class_path, "AdapterType")?;
        reg.delete_value(RegHive::LocalMachine, &class_path, "LargePageMinimum")?;

        for ocl_path in OPENCL_VENDORS_PATHS {
            reg.set_dword(RegHive::LocalMachine, ocl_path, "nvopencl.dll", 0)?;
            reg.set_dword(RegHive::LocalMachine, ocl_path, "nvopencl64.dll", 0)?;
        }
        for vk_path in VULKAN_DRIVERS_PATHS {
            reg.set_dword(RegHive::LocalMachine, vk_path, "nv-vk64.json", 0)?;
            reg.set_dword(RegHive::LocalMachine, vk_path, "nv-vk32.json", 0)?;
        }
        logs.push(
            "    [OK] Đã cấu hình CASO, EnableMsHybrid, CPU-RM, xóa AdapterType, đăng ký OpenCL/Vulkan ICD."
                .to_string(),
        );
    }

    // Clean stray keys strictly on non-NVIDIA display adapters (iGPU).
    if let Ok(subkeys) = reg.enum_subkeys(RegHive::LocalMachine, GPU_CLASS_PATH) {
        for sub in subkeys {
            if !sub.starts_with('0') || sub.eq_ignore_ascii_case(&status.driver_class_index) {
                continue;
            }
            let path = format!(r"{GPU_CLASS_PATH}\{sub}");
            let desc = reg
                .get_string(RegHive::LocalMachine, &path, "DriverDesc")
                .ok()
                .flatten()
                .unwrap_or_default();
            let match_id = reg
                .get_string(RegHive::LocalMachine, &path, "MatchingDeviceId")
                .ok()
                .flatten()
                .unwrap_or_default();
            if !desc.to_ascii_uppercase().contains("NVIDIA")
                && !match_id.to_ascii_uppercase().contains("10DE")
            {
                let _ = reg.delete_value(RegHive::LocalMachine, &path, "AdapterType");
                let _ = reg.delete_value(RegHive::LocalMachine, &path, "LargePageMinimum");
                let _ = reg.delete_value(RegHive::LocalMachine, &path, "EnableGpuFirmware");
            }
        }
    }

    // Single restart attempt without destructive disable/enable fallback.
    if !status.device_instance_id.is_empty() {
        logs.push("[*] [4/5] Thử khởi động lại thiết bị PnP để xóa cờ Error 43...".to_string());
        match cmd.run(
            "pnputil.exe",
            &["/restart-device", status.device_instance_id.as_str()],
        ) {
            Ok(out) if out.success() => logs.push(format!(
                "    [OK] pnputil đã khởi động lại thiết bị: {}",
                out.stdout.trim()
            )),
            Ok(out) => logs.push(format!(
                "    [!] pnputil /restart-device trả mã {}: {} (bỏ qua disable/enable cứng)",
                out.status_code,
                out.combined().trim()
            )),
            Err(err) => logs.push(format!("    [!] Không gọi được pnputil: {err}")),
        }
    }

    Ok(())
}

/// Runs `mbr2gpt /validate /allowfullos` and returns `(can_convert, raw_output)`.
pub fn check_mbr2gpt_raw(cmd: &dyn CommandRunner) -> (bool, String) {
    match cmd.run("mbr2gpt.exe", &["/validate", "/allowfullos"]) {
        Ok(out) => {
            let text = out.combined();
            let ok = out.success() && text.contains("Validation completed successfully");
            (ok, text)
        }
        Err(err) => (false, err.to_string()),
    }
}

/// Runs `mbr2gpt` validation and formats a Vietnamese diagnostic summary.
pub fn check_mbr2gpt(cmd: &dyn CommandRunner) -> (bool, String) {
    let (ok, out) = check_mbr2gpt_raw(cmd);
    if ok {
        (
            true,
            "Đủ điều kiện chuyển đổi sang UEFI thuần qua mbr2gpt (không mất dữ liệu)!".to_string(),
        )
    } else {
        (
            false,
            format!("Không thể tự động chuyển đổi qua mbr2gpt:\n{out}"),
        )
    }
}

fn ensure_watchdog_task(
    cmd: &dyn CommandRunner,
    task_name: &str,
    exe_path: &Path,
    task_args: &str,
    schedule: &str,
    delay: &str,
    logs: &mut Vec<String>,
) -> CmpResult<()> {
    let existing = query_task_xml(cmd, task_name)?;
    if let Some(ref xml) = existing {
        if !is_owned_task_xml(xml, exe_path, task_args) {
            return Err(CmpError::SafetyRejected(format!(
                "Tác vụ {task_name} không thuộc bản cài đặt CMP Unlock này; từ chối ghi đè."
            )));
        }
    }
    let tr = format!("\"{}\" {task_args}", exe_path.display());
    let mut args = vec![
        "/create", "/tn", task_name, "/tr", &tr, "/sc", schedule, "/ru", "SYSTEM", "/delay", delay,
    ];
    if existing.is_some() {
        args.push("/f");
    }
    let out = cmd.run("schtasks.exe", &args)?;
    if !out.success() {
        let msg = out.combined();
        logs.push(format!("    [X] Lỗi tạo tác vụ {task_name}: {msg}"));
        return Err(CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: msg,
        });
    }
    let verified = query_task_xml(cmd, task_name)?.ok_or_else(|| CmpError::Command {
        program: "schtasks.exe".to_string(),
        message: format!("Tác vụ {task_name} không tồn tại sau khi tạo."),
    })?;
    if !is_owned_task_xml(&verified, exe_path, task_args) {
        return Err(CmpError::Command {
            program: "schtasks.exe".to_string(),
            message: format!("XML tác vụ {task_name} không khớp sau khi xác minh."),
        });
    }
    Ok(())
}

/// Registers the boot and logon CSM watchdog scheduled tasks pointing at `exe_path`.
pub fn install_watchdog_tasks(
    cmd: &dyn CommandRunner,
    exe_path: &Path,
    logs: &mut Vec<String>,
) -> CmpResult<()> {
    let exe = exe_path.to_string_lossy();
    if exe.trim().is_empty() {
        return Err(CmpError::Other(
            "Đường dẫn thực thi cho tác vụ canh gác trống".to_string(),
        ));
    }
    if !exe_path.is_absolute() {
        return Err(CmpError::SafetyRejected(format!(
            "Đường dẫn thực thi cho tác vụ canh gác phải là đường dẫn tuyệt đối: {}",
            exe_path.display()
        )));
    }
    if has_symlink_component(exe_path) {
        return Err(CmpError::SafetyRejected(format!(
            "Từ chối đăng ký tác vụ canh gác qua đường dẫn symlink/reparse: {}",
            exe_path.display()
        )));
    }

    logs.push("[*] Đang đăng ký tác vụ canh gác CSM Keep-Alive (SYSTEM)...".to_string());
    ensure_watchdog_task(
        cmd,
        KEEP_ALIVE_TASK_BOOT,
        exe_path,
        KEEP_ALIVE_BOOT_ARGS,
        "onstart",
        "0000:20",
        logs,
    )?;
    ensure_watchdog_task(
        cmd,
        KEEP_ALIVE_TASK_LOGON,
        exe_path,
        KEEP_ALIVE_LOGON_ARGS,
        "onlogon",
        "0000:10",
        logs,
    )?;
    logs.push("    [OK] Đã đăng ký thành công bộ đôi tác vụ canh gác tự động.".to_string());
    Ok(())
}

/// Removes both CSM watchdog scheduled tasks only after verifying XML ownership.
pub fn remove_watchdog_tasks(
    cmd: &dyn CommandRunner,
    exe_path: &Path,
    logs: &mut Vec<String>,
) -> CmpResult<()> {
    logs.push("[*] Đang gỡ bỏ các tác vụ canh gác CSM...".to_string());
    for (task, expected_args) in [
        (KEEP_ALIVE_TASK_BOOT, KEEP_ALIVE_BOOT_ARGS),
        (KEEP_ALIVE_TASK_LOGON, KEEP_ALIVE_LOGON_ARGS),
    ] {
        let Some(xml) = query_task_xml(cmd, task)? else {
            continue;
        };
        if !is_owned_task_xml(&xml, exe_path, expected_args) {
            return Err(CmpError::SafetyRejected(format!(
                "Tác vụ {task} không thuộc bản cài đặt CMP Unlock này; từ chối xóa."
            )));
        }
        let out = cmd.run("schtasks.exe", &["/delete", "/tn", task, "/f"])?;
        if !out.success() {
            let msg = out.combined();
            logs.push(format!("    [X] Lỗi gỡ tác vụ {task}: {msg}"));
            return Err(CmpError::Command {
                program: "schtasks.exe".to_string(),
                message: msg,
            });
        }
        if query_task_xml(cmd, task)?.is_some() {
            return Err(CmpError::Command {
                program: "schtasks.exe".to_string(),
                message: format!("Tác vụ {task} vẫn tồn tại sau khi xóa."),
            });
        }
    }
    logs.push("    [OK] Đã gỡ bỏ toàn bộ tác vụ canh gác.".to_string());
    Ok(())
}

/// Aggregates firmware mode, CMP 30HX status, and watchdog registration into one snapshot.
pub fn collect_system_diagnostic(
    reg: &dyn RegistryStore,
    cmd: &dyn CommandRunner,
    secure_boot: bool,
) -> SystemDiagnostic {
    SystemDiagnostic {
        firmware: detect_firmware_mode(reg, cmd, secure_boot),
        gpu: scan_cmp30hx_device(reg, cmd),
        watchdog: is_watchdog_installed(cmd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{CommandOutput, MemoryRegistryStore, MockCommandRunner};

    fn ok_out(stdout: &str) -> CommandOutput {
        CommandOutput {
            status_code: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        }
    }

    fn err_out(code: i32, stderr: &str) -> CommandOutput {
        CommandOutput {
            status_code: code,
            stdout: String::new(),
            stderr: stderr.to_string(),
        }
    }

    #[test]
    fn parse_driver_class_index_cases() {
        assert_eq!(
            parse_driver_class_index(r"{4d36e968-e325-11ce-bfc1-08002be10318}\0001").as_deref(),
            Some("0001")
        );
        assert_eq!(
            parse_driver_class_index(r"{4D36E968-E325-11CE-BFC1-08002BE10318}\0000").as_deref(),
            Some("0000")
        );
        assert_eq!(
            parse_driver_class_index(r"{4d36e968-e325-11ce-bfc1-08002be10318}\0012").as_deref(),
            Some("0012")
        );
        assert_eq!(parse_driver_class_index("invalid_string"), None);
        assert_eq!(parse_driver_class_index(""), None);
        assert_eq!(parse_driver_class_index(r"guid\1000"), None);
        assert_eq!(parse_driver_class_index(r"guid\0001\extra"), None);
    }

    #[test]
    fn generic_basic_display_driver_detection() {
        assert!(is_generic_basic_display_driver(
            "Microsoft Basic Display Adapter",
            "Microsoft"
        ));
        assert!(is_generic_basic_display_driver(
            "Microsoft Basic Display Driver",
            "Microsoft Corporation"
        ));
        assert!(is_generic_basic_display_driver(
            "Standard VGA Graphics Adapter",
            "Microsoft"
        ));
        assert!(is_generic_basic_display_driver(
            "Basic Render Driver",
            "Unknown"
        ));
        assert!(!is_generic_basic_display_driver(
            "NVIDIA CMP 30HX",
            "NVIDIA"
        ));
        assert!(!is_generic_basic_display_driver(
            "NVIDIA GeForce GTX 1660 SUPER",
            "NVIDIA"
        ));
        assert!(!is_generic_basic_display_driver(
            "Intel(R) UHD Graphics 630",
            "Intel Corporation"
        ));
    }

    #[test]
    fn detect_firmware_mode_csm_and_mbr_fallback() {
        let reg = MemoryRegistryStore::new();
        reg.set_dword(RegHive::LocalMachine, SYSTEM_INFO_PATH, "FirmwareType", 2)
            .unwrap();
        let cmd = MockCommandRunner::new();
        let ps_cmd = "Get-Disk | Where-Object { $_.IsBoot -or $_.IsSystem } | Select-Object -ExpandProperty PartitionStyle";
        cmd.set_response(
            "powershell.exe",
            &[
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                ps_cmd,
            ],
            ok_out("MBR\r\n"),
        );

        let info = detect_firmware_mode(&reg, &cmd, false);
        assert!(info.is_csm);
        assert!(info.is_mbr);
        assert_eq!(info.raw_value, 2);
        assert!(info.mode_name.contains("MBR"));
    }

    #[test]
    fn scan_cmp30hx_registry_fallback_and_status_flags() {
        let reg = MemoryRegistryStore::new();
        let dev = r"VEN_10DE&DEV_2189&SUBSYS_408A1458";
        let inst = "4&1234&0&0008";
        let enum_inst = format!(r"{GPU_ENUM_BASE}\{dev}\{inst}");
        reg.set_string(
            RegHive::LocalMachine,
            &enum_inst,
            "Driver",
            r"{4d36e968-e325-11ce-bfc1-08002be10318}\0001",
        )
        .unwrap();

        let class_key = format!(r"{GPU_CLASS_PATH}\0001");
        reg.set_string(
            RegHive::LocalMachine,
            &class_key,
            "DriverDesc",
            "NVIDIA CMP 30HX",
        )
        .unwrap();
        reg.set_string(RegHive::LocalMachine, &class_key, "ProviderName", "NVIDIA")
            .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &class_key,
            "DriverVersion",
            "32.0.15.6094",
        )
        .unwrap();
        reg.set_dword(RegHive::LocalMachine, &class_key, "D3ColdSupported", 0)
            .unwrap();
        reg.set_dword(
            RegHive::LocalMachine,
            &class_key,
            "RmDisableGpuPowerMgmt",
            1,
        )
        .unwrap();
        reg.set_dword(
            RegHive::LocalMachine,
            &class_key,
            "EnableCrossAdapterScanOut",
            1,
        )
        .unwrap();
        reg.set_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_PATH, "TdrDelay", 10)
            .unwrap();

        let cmd = MockCommandRunner::new();
        let st = scan_cmp30hx_device(&reg, &cmd);
        assert!(st.detected);
        assert!(st.is_hidden_or_ghost);
        assert_eq!(st.driver_class_index, "0001");
        assert!(st.has_d3_cold_blocked);
        assert!(st.has_caso_enabled);
        assert!(st.has_tdr_optimized);
        assert!(!st.is_basic_display);
    }

    #[test]
    fn fix_csm_power_and_error43_and_clean_igpu_only() {
        let reg = MemoryRegistryStore::new();
        let igpu = format!(r"{GPU_CLASS_PATH}\0000");
        reg.set_string(
            RegHive::LocalMachine,
            &igpu,
            "DriverDesc",
            "Intel(R) UHD Graphics 630",
        )
        .unwrap();
        reg.set_string(
            RegHive::LocalMachine,
            &igpu,
            "MatchingDeviceId",
            r"PCI\VEN_8086&DEV_3E92",
        )
        .unwrap();
        reg.set_dword(RegHive::LocalMachine, &igpu, "AdapterType", 0)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, &igpu, "LargePageMinimum", 1)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, &igpu, "EnableGpuFirmware", 0)
            .unwrap();

        // Another NVIDIA GPU must NOT be cleaned.
        let other_nv = format!(r"{GPU_CLASS_PATH}\0002");
        reg.set_string(
            RegHive::LocalMachine,
            &other_nv,
            "DriverDesc",
            "NVIDIA GeForce RTX 3060",
        )
        .unwrap();
        reg.set_dword(RegHive::LocalMachine, &other_nv, "AdapterType", 1)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, &other_nv, "EnableGpuFirmware", 1)
            .unwrap();

        // Target 30HX key with stale keys to be deleted.
        let target = format!(r"{GPU_CLASS_PATH}\0001");
        reg.set_dword(RegHive::LocalMachine, &target, "AdapterType", 0)
            .unwrap();
        reg.set_dword(RegHive::LocalMachine, &target, "LargePageMinimum", 1)
            .unwrap();

        let status = Cmp30hxStatus {
            detected: true,
            is_present: true,
            device_instance_id: r"PCI\VEN_10DE&DEV_2189&SUBSYS_408A1458\4&1234&0&0008".to_string(),
            driver_class_index: "0001".to_string(),
            ..Default::default()
        };
        let cmd = MockCommandRunner::new();
        cmd.set_response(
            "pnputil.exe",
            &["/restart-device", status.device_instance_id.as_str()],
            ok_out("Restarted"),
        );

        let mut logs = Vec::new();
        fix_csm_power_settings(&reg, &cmd, &status, &mut logs).unwrap();
        assert!(logs.iter().any(|l| l.contains("[!]") && l.contains("ASPM")));
        fix_error43_and_caso(&reg, &cmd, &status, &mut logs).unwrap();

        assert_eq!(
            reg.get_dword(
                RegHive::LocalMachine,
                POWER_SESSION_PATH,
                "HiberbootEnabled"
            )
            .unwrap(),
            Some(0)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &target, "D3ColdSupported")
                .unwrap(),
            Some(0)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, GRAPHICS_DRIVERS_PATH, "TdrDelay")
                .unwrap(),
            Some(10)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &target, "EnableCrossAdapterScanOut")
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &target, "EnableMsHybrid")
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &target, "EnableCoproc")
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &target, "EnableGpuFirmware")
                .unwrap(),
            Some(0)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &target, "AdapterType")
                .unwrap(),
            None
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &target, "LargePageMinimum")
                .unwrap(),
            None
        );
        for ocl_path in OPENCL_VENDORS_PATHS {
            assert_eq!(
                reg.get_dword(RegHive::LocalMachine, ocl_path, "nvopencl64.dll")
                    .unwrap(),
                Some(0)
            );
        }
        for vk_path in VULKAN_DRIVERS_PATHS {
            assert_eq!(
                reg.get_dword(RegHive::LocalMachine, vk_path, "nv-vk64.json")
                    .unwrap(),
                Some(0)
            );
        }
        // Stray keys removed from Intel iGPU only.
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &igpu, "AdapterType")
                .unwrap(),
            None
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &igpu, "LargePageMinimum")
                .unwrap(),
            None
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &igpu, "EnableGpuFirmware")
                .unwrap(),
            None
        );
        // Other NVIDIA GPU untouched.
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &other_nv, "AdapterType")
                .unwrap(),
            Some(1)
        );
        assert_eq!(
            reg.get_dword(RegHive::LocalMachine, &other_nv, "EnableGpuFirmware")
                .unwrap(),
            Some(1)
        );
        // No destructive disable/enable PnP fallback invoked.
        assert!(cmd
            .calls()
            .iter()
            .all(|(_, args)| !args.iter().any(|a| a == "/disable-device")));
    }

    struct StatefulTaskRunner {
        tasks: std::sync::Mutex<std::collections::BTreeMap<String, String>>,
        fail_create_task: Option<&'static str>,
        fail_delete_task: Option<&'static str>,
        skip_persist_on_create: bool,
    }

    impl StatefulTaskRunner {
        fn new() -> Self {
            Self {
                tasks: std::sync::Mutex::new(std::collections::BTreeMap::new()),
                fail_create_task: None,
                fail_delete_task: None,
                skip_persist_on_create: false,
            }
        }

        fn xml(exe: &str, args: &str) -> String {
            format!("<Task><Actions><Exec><Command>{exe}</Command><Arguments>{args}</Arguments></Exec></Actions></Task>")
        }
    }

    impl CommandRunner for StatefulTaskRunner {
        fn run(&self, program: &str, args: &[&str]) -> CmpResult<CommandOutput> {
            if program != "schtasks.exe" {
                return Err(CmpError::Command {
                    program: program.to_string(),
                    message: "unexpected".to_string(),
                });
            }
            let tn_idx = args.iter().position(|a| *a == "/tn").unwrap() + 1;
            let name = args[tn_idx];
            match args[0] {
                "/query" => {
                    if args.contains(&"/xml") {
                        match self.tasks.lock().unwrap().get(name).cloned() {
                            Some(xml) => Ok(ok_out(&xml)),
                            None => Ok(err_out(
                                1,
                                "ERROR: The system cannot find the file specified.",
                            )),
                        }
                    } else if self.tasks.lock().unwrap().contains_key(name) {
                        Ok(ok_out(name))
                    } else {
                        Ok(err_out(1, "not found"))
                    }
                }
                "/create" => {
                    if self.fail_create_task == Some(name) {
                        return Ok(err_out(1, "create failed"));
                    }
                    if !self.skip_persist_on_create {
                        let tr_idx = args.iter().position(|a| *a == "/tr").unwrap() + 1;
                        let tr = args[tr_idx].strip_prefix('"').unwrap();
                        let (exe, rest) = tr.split_once("\" ").unwrap();
                        self.tasks
                            .lock()
                            .unwrap()
                            .insert(name.to_string(), Self::xml(exe, rest));
                    }
                    Ok(ok_out("SUCCESS"))
                }
                "/delete" => {
                    if self.fail_delete_task == Some(name) {
                        return Ok(err_out(5, "Access is denied"));
                    }
                    self.tasks.lock().unwrap().remove(name);
                    Ok(ok_out("SUCCESS"))
                }
                _ => Ok(err_out(1, "bad op")),
            }
        }
    }

    #[test]
    fn mbr2gpt_and_watchdog_tasks_roundtrip() {
        let cmd = MockCommandRunner::new();
        cmd.set_response(
            "mbr2gpt.exe",
            &["/validate", "/allowfullos"],
            ok_out("MBR2GPT: Validation completed successfully"),
        );
        let (can, msg) = check_mbr2gpt(&cmd);
        assert!(can);
        assert!(msg.contains("mbr2gpt"));

        let cmd_fail = MockCommandRunner::new();
        cmd_fail.set_response(
            "mbr2gpt.exe",
            &["/validate", "/allowfullos"],
            err_out(1, "Disk layout validation failed"),
        );
        let (can_f, msg_f) = check_mbr2gpt(&cmd_fail);
        assert!(!can_f);
        assert!(msg_f.contains("Disk layout validation failed"));

        let dir = tempfile::tempdir().unwrap();
        let exe = &dir.path().join("CMP Unlock").join("CMPUnlock.exe");
        let task_cmd = StatefulTaskRunner::new();
        let mut logs = Vec::new();
        install_watchdog_tasks(&task_cmd, exe, &mut logs).unwrap();
        assert!(is_watchdog_installed(&task_cmd));
        remove_watchdog_tasks(&task_cmd, exe, &mut logs).unwrap();
        assert!(!is_watchdog_installed(&task_cmd));
        // Idempotent when absent.
        remove_watchdog_tasks(&task_cmd, exe, &mut logs).unwrap();
    }

    #[test]
    fn firmware_detection_and_pnp_scan_variants() {
        let def = FirmwareInfo::default();
        assert!(!def.is_csm);
        assert_eq!(def.raw_value, 2);

        // Legacy BIOS (FirmwareType = 1) + GPT disk.
        let reg = MemoryRegistryStore::new();
        reg.set_dword(RegHive::LocalMachine, SYSTEM_INFO_PATH, "FirmwareType", 1)
            .unwrap();
        let cmd = MockCommandRunner::new();
        let ps_disk = "Get-Disk | Where-Object { $_.IsBoot -or $_.IsSystem } | Select-Object -ExpandProperty PartitionStyle";
        cmd.set_response(
            "powershell.exe",
            &[
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                ps_disk,
            ],
            ok_out("GPT\r\n"),
        );
        let fw = detect_firmware_mode(&reg, &cmd, true);
        assert!(fw.is_csm);
        assert!(!fw.is_mbr);
        assert!(fw.secure_boot);
        assert!(fw.disk_details.contains("GPT"));

        // FirmwareType = 2 with failing PowerShell keeps UEFI default.
        let reg2 = MemoryRegistryStore::new();
        reg2.set_dword(RegHive::LocalMachine, SYSTEM_INFO_PATH, "FirmwareType", 2)
            .unwrap();
        let cmd_fail = MockCommandRunner::new();
        cmd_fail.set_response(
            "powershell.exe",
            &[
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                ps_disk,
            ],
            err_out(1, "no CIM"),
        );
        let fw2 = detect_firmware_mode(&reg2, &cmd_fail, false);
        assert!(!fw2.is_csm);
        assert!(fw2.mode_name.contains("UEFI"));

        // PnP JSON returning ghost device, fallback scan via GPU_CLASS_PATH MatchingDeviceId/TU116.
        let ps_pnp = format!(
            r#"
$dev = Get-PnpDevice -PresentOnly:$false | Where-Object {{ $_.InstanceId -like "*{GPU_VEN_DEV_30HX}*" }} | Select-Object -First 1
if ($dev) {{
    [PSCustomObject]@{{
        InstanceId = $dev.InstanceId
        Present = $dev.Present
        Status = $dev.Status
        Problem = $dev.Problem
        ProblemDescription = $dev.ProblemDescription
    }} | ConvertTo-Json -Compress
}}
"#
        );
        let reg_cls = MemoryRegistryStore::new();
        reg_cls.insert_key(RegHive::LocalMachine, &format!(r"{GPU_CLASS_PATH}\notes"));
        let cls0002 = format!(r"{GPU_CLASS_PATH}\0002");
        reg_cls
            .set_string(
                RegHive::LocalMachine,
                &cls0002,
                "DriverDesc",
                "Microsoft Basic Display Adapter",
            )
            .unwrap();
        reg_cls
            .set_string(RegHive::LocalMachine, &cls0002, "ProviderName", "Microsoft")
            .unwrap();
        reg_cls
            .set_string(
                RegHive::LocalMachine,
                &cls0002,
                "MatchingDeviceId",
                &format!(r"PCI\{GPU_VEN_DEV_30HX}"),
            )
            .unwrap();
        let cmd_pnp = MockCommandRunner::new();
        cmd_pnp.set_response(
            "powershell.exe",
            &[
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &ps_pnp,
            ],
            ok_out(r#"{"InstanceId":"PCI\\VEN_10DE&DEV_2189\\inst0","Present":false,"Status":"Error","Problem":43,"ProblemDescription":"stopped"}"#),
        );
        let st = scan_cmp30hx_device(&reg_cls, &cmd_pnp);
        assert!(st.detected);
        assert!(!st.is_present);
        assert!(st.is_hidden_or_ghost);
        assert_eq!(st.problem_code, 43);
        assert_eq!(st.driver_class_index, "0002");
        assert!(st.is_basic_display);

        // No device found at all + collect_system_diagnostic aggregates cleanly.
        let snap = collect_system_diagnostic(
            &MemoryRegistryStore::new(),
            &MockCommandRunner::new(),
            false,
        );
        assert!(!snap.gpu.detected);
        assert!(!snap.watchdog);

        // Class fallback matches DriverDesc containing "CMP 30HX" when MatchingDeviceId is absent.
        let reg_desc = MemoryRegistryStore::new();
        reg_desc.insert_key(
            RegHive::LocalMachine,
            &format!(r"{GPU_ENUM_BASE}\{GPU_VEN_DEV_30HX}"),
        );
        reg_desc.insert_key(RegHive::LocalMachine, &format!(r"{GPU_CLASS_PATH}\notes"));
        reg_desc
            .set_string(
                RegHive::LocalMachine,
                &format!(r"{GPU_CLASS_PATH}\0003"),
                "DriverDesc",
                "NVIDIA CMP 30HX",
            )
            .unwrap();
        let st_desc = scan_cmp30hx_device(&reg_desc, &MockCommandRunner::new());
        assert!(st_desc.detected);
        assert_eq!(st_desc.driver_class_index, "0003");
    }

    #[test]
    fn rescan_fixes_mbr2gpt_and_watchdog_error_branches() {
        let mut logs = Vec::new();

        // rescan_pci_bus: success, non-zero exit, and Err.
        let cmd_ok = MockCommandRunner::new();
        cmd_ok.set_response("pnputil.exe", &["/scan-devices"], ok_out("Scanned"));
        rescan_pci_bus(&cmd_ok, &mut logs).unwrap();
        assert!(logs.iter().any(|l| l.contains("Scanned")));

        let cmd_nz = MockCommandRunner::new();
        cmd_nz.set_response("pnputil.exe", &["/scan-devices"], err_out(2, "busy"));
        rescan_pci_bus(&cmd_nz, &mut logs).unwrap();
        assert!(logs.iter().any(|l| l.contains("busy")));

        let cmd_err = MockCommandRunner::new();
        rescan_pci_bus(&cmd_err, &mut logs).unwrap();
        assert!(logs.iter().any(|l| l.contains("Không gọi được pnputil")));

        // fix_csm_power_settings and fix_error43_and_caso with empty status & pnputil error/non-zero.
        let reg = MemoryRegistryStore::new();
        let empty = Cmp30hxStatus::default();
        fix_csm_power_settings(&reg, &cmd_err, &empty, &mut logs).unwrap();
        fix_error43_and_caso(&reg, &cmd_err, &empty, &mut logs).unwrap();

        let with_inst = Cmp30hxStatus {
            device_instance_id: r"PCI\VEN_10DE&DEV_2189\0".to_string(),
            driver_class_index: "0001".to_string(),
            ..Default::default()
        };
        reg.insert_key(RegHive::LocalMachine, &format!(r"{GPU_CLASS_PATH}\meta"));
        let cmd_restart_nz = MockCommandRunner::new();
        cmd_restart_nz.set_response(
            "pnputil.exe",
            &["/restart-device", with_inst.device_instance_id.as_str()],
            err_out(5, "denied"),
        );
        fix_error43_and_caso(&reg, &cmd_restart_nz, &with_inst, &mut logs).unwrap();
        assert!(logs.iter().any(|l| l.contains("denied")));
        fix_error43_and_caso(&reg, &cmd_err, &with_inst, &mut logs).unwrap();

        // mbr2gpt Err and exit-0-without-marker.
        assert!(!check_mbr2gpt_raw(&cmd_err).0);
        let cmd_ambig = MockCommandRunner::new();
        cmd_ambig.set_response(
            "mbr2gpt.exe",
            &["/validate", "/allowfullos"],
            ok_out("incomplete output"),
        );
        assert!(!check_mbr2gpt(&cmd_ambig).0);

        // is_watchdog_installed returns false on non-zero or missing task name.
        assert!(!is_watchdog_installed(&cmd_err));
        let cmd_other = MockCommandRunner::new();
        cmd_other.set_response(
            "schtasks.exe",
            &["/query", "/tn", KEEP_ALIVE_TASK_BOOT],
            ok_out("unrelated output"),
        );
        assert!(!is_watchdog_installed(&cmd_other));

        // install_watchdog_tasks: empty path, relative path, foreign task, create failure, missing post-verify, delete failure.
        assert!(install_watchdog_tasks(&cmd_ok, Path::new("   "), &mut logs).is_err());
        assert!(matches!(
            install_watchdog_tasks(&cmd_ok, Path::new("CMPUnlock.exe"), &mut logs),
            Err(CmpError::SafetyRejected(_))
        ));

        let dir = tempfile::tempdir().unwrap();
        let abs_exe = &dir.path().join("CMP Unlock").join("CMPUnlock.exe");
        let cmd_t1 = StatefulTaskRunner {
            fail_create_task: Some(KEEP_ALIVE_TASK_BOOT),
            ..StatefulTaskRunner::new()
        };
        assert!(matches!(
            install_watchdog_tasks(&cmd_t1, abs_exe, &mut logs),
            Err(CmpError::Command { .. })
        ));

        let cmd_t2 = StatefulTaskRunner {
            fail_create_task: Some(KEEP_ALIVE_TASK_LOGON),
            ..StatefulTaskRunner::new()
        };
        assert!(matches!(
            install_watchdog_tasks(&cmd_t2, abs_exe, &mut logs),
            Err(CmpError::Command { .. })
        ));

        let cmd_missing = StatefulTaskRunner {
            skip_persist_on_create: true,
            ..StatefulTaskRunner::new()
        };
        assert!(matches!(
            install_watchdog_tasks(&cmd_missing, abs_exe, &mut logs),
            Err(CmpError::Command { .. })
        ));

        let cmd_foreign = StatefulTaskRunner::new();
        cmd_foreign.tasks.lock().unwrap().insert(
            KEEP_ALIVE_TASK_BOOT.to_string(),
            StatefulTaskRunner::xml(r"C:\Other\evil.exe", "--loop"),
        );
        assert!(matches!(
            install_watchdog_tasks(&cmd_foreign, abs_exe, &mut logs),
            Err(CmpError::SafetyRejected(_))
        ));
        assert!(matches!(
            remove_watchdog_tasks(&cmd_foreign, abs_exe, &mut logs),
            Err(CmpError::SafetyRejected(_))
        ));

        let cmd_del_fail = StatefulTaskRunner {
            fail_delete_task: Some(KEEP_ALIVE_TASK_BOOT),
            ..StatefulTaskRunner::new()
        };
        install_watchdog_tasks(&cmd_del_fail, abs_exe, &mut logs).unwrap();
        assert!(matches!(
            remove_watchdog_tasks(&cmd_del_fail, abs_exe, &mut logs),
            Err(CmpError::Command { .. })
        ));
    }
}
