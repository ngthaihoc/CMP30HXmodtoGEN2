<p align="right">
  <b>Language:</b>
  <a href="README.md">Tiếng Việt</a> |
  <b>English</b> |
  <a href="README_ZH.md">简体中文</a>
</p>

# <img src="https://api.iconify.design/carbon/chip.svg?color=%2310b981" width="32" height="32" align="center" /> Unlock NVIDIA CMP 30HX & 40HX (PCIe Gen2 x16 & Riot Vanguard)

[![GitHub Repo](https://img.shields.io/badge/GitHub-ngthaihoc%2FCMP30HXmodtoGEN2-181717?logo=github&logoColor=white)](https://github.com/ngthaihoc/CMP30HXmodtoGEN2)
[![Release](https://img.shields.io/badge/Release-v3.2.0-10b981?logo=github&logoColor=white)](https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases/tag/v3.2.0)
[![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-0078D6?logo=linux&logoColor=white)](https://kernel.org)
[![GPU](https://img.shields.io/badge/NVIDIA-TU116%20%26%20TU106-76B900?logo=nvidia&logoColor=white)](https://nvidia.com)
[![PCIe](https://img.shields.io/badge/PCIe-Gen2%20x16%20(~6.4%20GB%2Fs)-orange)](https://pcisig.com)
[![Test Signing](https://img.shields.io/badge/Test%20Signing-Disabled%20(Safe)-success)](#)
[![Control Center](https://img.shields.io/badge/Control%20Center-Desktop%20%26%20Web-blue?logo=windows&logoColor=white)](#windows-setup)

<p align="center">
  <a href="#hardware-support">Hardware Matrix</a> ·
  <a href="#preparation">1. Preparation</a> ·
  <a href="#windows-setup">2. Windows</a> ·
  <a href="#riot-optimization">3. Riot & 3D</a> ·
  <a href="#linux-setup">4. Linux</a> ·
  <a href="#verification">5. Verification</a> ·
  <a href="#utilities">6. Utilities</a> ·
  <a href="#troubleshooting">7. Troubleshooting</a> ·
  <a href="#uninstall">8. Uninstall</a> ·
  <a href="#vga-report">9. VGA Diagnostics</a>
</p>

Bandwidth unlock solution for **PCIe Gen2 x16 (~6.4 GB/s)** and dedicated 3D graphics rendering optimization for **NVIDIA CMP 30HX (TU116 die)** and **CMP 40HX (TU106 die)** GPUs on Windows 10/11 x64 and Linux.

- **1-Click Setup**: Interactive CMP Control Center (Wails v2 desktop app or local Web UI fallback) and automated All-In-One scripts.
- **Broad Driver Compatibility**: Works with official NVIDIA drivers, modded desktop drivers, and 5xx/6xx branch drivers.
- **Riot Games & Anti-Cheat Optimization**: Keeps `Test Signing` disabled via transient driver cleanup on CMP 30HX (or custom Secure Boot `db` EFI signing via `UnlockRiotGame.exe` on CMP 40HX), routes DirectX 3D workloads via `DirectXUserGlobalSettings`, and fixes League of Legends display initialization; anti-cheat acceptance depends on the installed NVIDIA driver signature and Windows security policy.
- **No BIOS Modification (CMP 30HX)**: Software-level unlock via BAR0 MMIO inside Windows/Linux, without flashing VBIOS or motherboard BIOS.
- **MRRS 512B Throughput**: Raises Max Read Request Size to 512 Bytes to reach ~6.4 GB/s DMA memory bandwidth.

> [!TIP]
> **Support the Author (Donate)**
>
> I developed this project while studying at university and shared it completely free for the community. If this tool is helpful to you, please consider making a small donation to keep development going! Thank you very much! ❤️
>
> <p align="center">
>   <img src="assets/donate_momo.jpg" alt="Donate MoMo VietQR - NGUYEN THAI HOC" width="220" style="border-radius: 12px;" />
> </p>
>
> - **Account Name**: NGUYEN THAI HOC (MoMo / VietQR)
> - **GitHub Repository**: [https://github.com/ngthaihoc/CMP30HXmodtoGEN2](https://github.com/ngthaihoc/CMP30HXmodtoGEN2)

---

<a id="hardware-support"></a>
## <img src="https://api.iconify.design/lucide/cpu.svg?color=%2310b981" width="22" height="22" align="center" /> Hardware Support Comparison

| Feature | CMP 30HX (`10DE:2189`, TU116) | CMP 40HX (`10DE:1F0B`, TU106) |
|---|---|---|
| **PCIe target in this project** | Gen2 x16 (~6.4 GB/s, MRRS 512B) | Gen2 x16 (~6.4 GB/s, MRRS 512B) |
| **PCIe Unlock Mechanism** | OS runtime BAR0 MMIO (Windows / Linux) | UEFI Loader (`40HXUNLK.EFI`) + GSP (`EnableGpuFirmware=1`) + OS Gen2 bring-up |
| **BIOS / Partition Requirements** | Standard UEFI or CSM (no BIOS flash / no EFI loader) | Mandatory `UEFI + GPT`, `Above 4G Decoding = Enabled`, `CSM = Disabled` |
| **Tensor Core Compute** | Not present on TU116 silicon | Supported on TU106 (`SS0=0x88888888`, ~50 TFLOPS FP16 via EFI) |
| **Riot Vanguard / Secure Boot** | Direct in-OS unlock with Secure Boot enabled | Sign `40HXUNLK.EFI` via `UnlockRiotGame.exe` and enroll `CMP40HX_Key.cer` into BIOS Secure Boot `db` (Custom Mode) |
| **DirectX Global Router** | Auto-routes 3D apps to CMP (`HighPerfAdapter`) | Auto-routes 3D apps to CMP (`HighPerfAdapter`) |

On the TU116 sample tested, the target speed still read Gen2 after a request for Gen3. The underlying hardware cause remains undetermined.

> [!WARNING]
> **Hardware safety boundaries & validation status:**
> - **Never** deploy `40HXUNLK.EFI`, GSP (`EnableGpuFirmware=1`), link-disable, hard fallback, or PnP resets onto **CMP 30HX (`10DE:2189`)**.
> - Automated CI/mock suites and RTX 2070 baseline checks pass; full hardware acceptance on physical CMP 30HX / CMP 40HX cards, modded drivers, EFI boot, and reboot/sleep cycles should be verified under load on your target machine.

---

<a id="preparation"></a>
## <img src="https://api.iconify.design/lucide/download.svg?color=%230284c7" width="22" height="22" align="center" /> 1. Preparation

**Hardware & System Requirements:**

- A **CMP 30HX / 40HX** card with physical PCIe x16 lane resistor mods (if targeting full x16 width), installed in a PCIe x16 slot directly wired to the CPU.
- Display monitor plugged into your integrated GPU (iGPU) or secondary output adapter.
- Working NVIDIA drivers installed (no Code 43 or yellow exclamation mark in Device Manager).

**Download Toolset:**

Download **`CMP-Unlock-v3.2.0.zip`** from [GitHub Releases](https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases) (or click **Code -> Download ZIP**), then extract to a dedicated local directory (e.g., `D:\CMP-Unlock`).

---

<a id="windows-setup"></a>
## <img src="https://api.iconify.design/lucide/terminal.svg?color=%2310b981" width="22" height="22" align="center" /> 2. Installation on Windows

### 2.1 CMP Control Center (Desktop & Web GUI)

> **Quick start**: Double-click `Launch_WebUI.bat` (auto-elevates via UAC).

The launcher opens the `windows-v3.0\release\UnlockAIO.exe` Wails v2 desktop app when present. If that file is missing, it starts the local web interface from `windows-v3.0\release\40HXInstaller.exe -web` and opens the displayed URL in your browser.

### 2.2 All-In-One Automated Script for CMP 30HX (`10DE:2189`)

> Right-click `Setup_CMP30HX_WindowsAIO.bat` -> **Run as administrator** (supports an interactive menu or `-install`, `-preflight`, `-cleantasks`, `-uninstall` flags).

1. Checks the GPU, installer files, and NVIDIA driver readiness.
2. Copies runtime files to `%ProgramFiles%\40HXUnlock`, configures PCIe Gen2 + MRRS 512B, verifies `STATUS_CODE=GEN2_SUCCESS`, and checks Gen2 x16 under load.
3. Registers the `CMP30HX_Batch_Gen2_Unlock` Task Scheduler entry for startup and logon persistence. Setup reports an error if the driver is blocked or the task cannot be registered.

### 2.3 Dedicated Installer for CMP 40HX (`10DE:1F0B`)

1. Configure BIOS first: `UEFI + GPT` disk (convert Legacy MBR with `mbr2gpt` if needed), `Above 4G Decoding = Enabled`, `CSM = Disabled`, `Fast Boot = Disabled`, and `Secure Boot = Disabled` (or enroll a custom key via Section 3 for Windows 11 Vanguard).
2. Run `windows-v3.0\release\40HXInstaller.exe` as Administrator to enable GSP (`EnableGpuFirmware=1`), deploy `40HXUNLK.EFI` to the ESP (`\EFI\40HX\40HXUNLK.EFI` + fallback), register Gen2 logon bring-up, and disable Fast Startup / PCIe ASPM, then reboot.
3. Detailed step-by-step references are available in [`windows-v3.0/release/README.md`](windows-v3.0/release/README.md) and [`windows-v3.0/README.md`](windows-v3.0/README.md) (Vietnamese).

---

<a id="riot-optimization"></a>
## <img src="https://api.iconify.design/lucide/gamepad-2.svg?color=%23ec4899" width="22" height="22" align="center" /> 3. Riot Games & 3D Render Optimization (`UnlockRiotGame.exe`)

If you play **League of Legends (LoL), Teamfight Tactics (TFT), Valorant**, or other 3D games:

Open `windows-v3.0\release\UnlockRiotGame.exe` as Administrator and click **`⚡ Tối ưu cấu hình đồ họa Riot Games`** (Optimize Riot Games Graphics Configuration). Because this modifies Windows security/boot and Registry settings, the tool displays a confirmation prompt (on the CLI, `-silent -optimize` requires `-confirm-riot` or `-y`; `-json-status` inspects status read-only).

Optimization actions include:
- **Dynamic Display & Render Binding (MSHybrid)**: Scans active display outputs to assign Display Host (`EnableMsHybrid=2`) while binding CMP as the 3D Render dGPU (`EnableMsHybrid=1`, `CASO=1`, `FeatureScore=0xD1`), preserving existing DirectX preferences for non-CMP applications.
- **DirectX Global Router**: Registers the CMP Hardware ID in `DirectXUserGlobalSettings` (`HighPerfAdapter`) so 3D titles render on the CMP card automatically without adding each `.exe` in Windows Graphics Settings.
- **League of Legends (`game.cfg`) Fix**: Scans LoL installation paths and sets borderless window mode and DirectX 11 (`WindowMode=2`, `BorderlessWindow=1`, `PreferDX9LegacyMode=0`, `DX11Support=1`) to resolve graphics initialization crashes.
- **CMP 40HX Secure Boot Signing (Windows 11)**: Generates a local X.509 certificate (`CMP40HX_Key.cer`), Authenticode-signs `40HXUNLK.EFI`, and guides enrolling the key into BIOS Secure Boot `db` (Custom Mode).

---

<a id="linux-setup"></a>
## <img src="https://api.iconify.design/lucide/monitor.svg?color=%2310b981" width="22" height="22" align="center" /> 4. Installation on Linux

```bash
chmod +x Setup_CMP30HX_LinuxAIO.sh
sudo ./Setup_CMP30HX_LinuxAIO.sh
```

The Linux script targets **CMP 30HX (`10DE:2189`)**. It configures PCIe Gen2 x16 and MRRS >= 512 bytes via `linux-mmio/mmio_injector` with write/readback verification, and skips installing systemd persistence or sleep hooks if any card fails verification (fail-closed). Verify link speed under load after reboot and wake.

| Command | Purpose |
|---|---|
| `sudo ./Setup_CMP30HX_LinuxAIO.sh --status` | Check current PCIe link status and MRRS |
| `sudo ./Setup_CMP30HX_LinuxAIO.sh --uninstall` | Remove systemd persistence and sleep hooks |
| `./Setup_CMP30HX_LinuxAIO.sh -test --no-root` | Run mock simulation without requiring physical GPUs |

---

<a id="verification"></a>
## <img src="https://api.iconify.design/lucide/check-circle.svg?color=%2306b6d4" width="22" height="22" align="center" /> 5. Verifying Results

After running the unlock, verify performance using the tools below:

| Utility | Check Location / Command | Expected Result |
|---|---|---|
| **GPU-Z** or `windows-v3.0\release\40HXCheck.exe` | **Bus Interface** row (under 3D/compute load) | `PCIe x16 2.0 @ x16 2.0` (40HX also reports `SS0=0x88888888`) |
| **AIDA64** (`Tools -> GPGPU Benchmark`) | **Memory Read / Memory Copy** rows | **6.3 - 6.4 GB/s** |
| **`Collect_VGA_Report.bat -RunLoadTest`** | Runs `vgabench.exe` via `nvcuda.dll` | Measures pinned H2D / D2H bandwidth and FP32 compute |
| **`windows-v3.0\release\OpenCL.exe`** | CMP 40HX only | Confirms compute unlock (~50 TFLOPS FP16 vs ~8T locked) |

> [!NOTE]
> If GPU-Z shows Gen2 x16 but AIDA64 only achieves ~2.5 GB/s, MRRS is still stuck at the default 128 Bytes limit. Run `windows-v3.0\release\40HXInstaller.exe -gen2-30hx` to reactivate MRRS 512B.

---

<a id="utilities"></a>
## <img src="https://api.iconify.design/lucide/wrench.svg?color=%23f59e0b" width="22" height="22" align="center" /> 6. Companion Utilities

- **`Fix_CMP30HX_CSM_Error43.bat`** (`-fix`, `-scan`, `-gpuz`): Resolves Code 43, CSM resource conflicts on non-pure-UEFI motherboards, and GPU-Z reporting issues.
- **`Setup_ReBar_CMP30HX.bat`** (`-install`, `-status`, `-uninstall`): Configures Resizable BAR support and Turing driver profiles (`NvStrapsReBar` / `nvidiaProfileInspector`) for CMP cards.
- **`windows-v3.0\release\make_usb_efi.bat`** (`/restore`): Prepares a FAT32 fallback boot USB containing `40HXUNLK.EFI` for CMP 40HX motherboards that ignore BCD boot entries.

---

<a id="troubleshooting"></a>
## <img src="https://api.iconify.design/lucide/help-circle.svg?color=%23f43f5e" width="22" height="22" align="center" /> 7. Troubleshooting

| Symptom | Cause | Solution |
|---|---|---|
| **Stuck at Gen1 (GPU TLS=Gen1, Root TLS=Gen2)** | Driver reinitialization, a blocked hardware access driver, or a slot or riser issue | Keep the card enabled in Device Manager. Run `Setup_CMP30HX_WindowsAIO.bat -preflight` to check GPU detection and review the diagnostic output if setup reports a driver error. |
| **Gen2 activation lost after reboot** | Startup task failed or is missing, or the driver changed the GPU state | Check `CMP30HX_Batch_Gen2_Unlock` in Task Scheduler and compare the diagnostics after logging in. |
| **Link drops to Gen1 x16 when idle** | Power management can reduce the link speed while the GPU is idle | Compare the target link speed (TLS) with the current speed and width under load. |
| **GPU-Z reports Gen2 x16 but AIDA64 only achieves ~2.5 GB/s** | Card Max Read Request Size (MRRS) is clamped at default 128 Bytes | Run `windows-v3.0\release\40HXInstaller.exe -gen2-30hx` to increase MRRS to 512 Bytes and flush DMA queues. |
| **GPU not detected / Code 43 error** | Resistor mod solder joint for x16 lanes has poor contact, or driver not installed properly | 1. Inspect the resistor mod solder joints on the card.<br>2. If your motherboard uses CSM mode, run `Fix_CMP30HX_CSM_Error43.bat`.<br>3. Reinstall the NVIDIA driver (use DDU to clean install the latest driver). |
| **All fixes attempted but still failing** | NVIDIA driver registry conflicts, overwritten profiles, or faulty driver services | Cleanly remove old drivers using **DDU (Display Driver Uninstaller)** in Safe Mode, then perform a fresh driver installation. |
| **Crash initializing graphics / black screen in LoL** | Exclusive fullscreen conflict on a card without display output | Use the optimization in Section 3 to set borderless mode and DirectX 11 in `game.cfg`. |
| **3D games do not utilize CMP card, only running on iGPU** | Windows has not configured global graphics routing for DirectX applications | Run `UnlockRiotGame.exe` and click **`⚡ Tối ưu cấu hình đồ họa Riot Games`**. The tool binds CMP Hardware ID to `DirectXUserGlobalSettings` (`HighPerfAdapter`), routing 3D games to the CMP card. |
| **Vanguard or Windows blocks a driver / driver signature error** | Windows security policy or an untrusted driver signature | Check the driver signature and the Windows error details before confirming any changes. |

---

<a id="uninstall"></a>
## <img src="https://api.iconify.design/lucide/trash-2.svg?color=%23ef4444" width="22" height="22" align="center" /> 8. Uninstallation

| Operating System / Component | Method |
|---|---|
| **Windows (CMP 30HX batch setup)** | Run `Setup_CMP30HX_WindowsAIO.bat -uninstall` (use `-cleantasks` to clean only recognized tasks and startup entries) |
| **Windows (CMP 30HX Resizable BAR)** | Run `Setup_ReBar_CMP30HX.bat -uninstall` |
| **Windows (CMP 40HX via 40HXInstaller)** | Run `windows-v3.0\release\40HXUninstaller.exe` (or `40HXInstaller.exe -uninstall`) as Administrator |
| **Linux (CMP 30HX)** | Run `sudo ./Setup_CMP30HX_LinuxAIO.sh --uninstall` |

Linux removal cleans up the systemd service, wake hook, and installed files. For the 40HX installer, see [what its uninstaller removes and restores](windows-v3.0/release/README.md#8-gỡ-cài-đặt-và-hoàn-nguyên).

---

<a id="vga-report"></a>
## <img src="https://api.iconify.design/lucide/file-text.svg?color=%230ea5e9" width="22" height="22" align="center" /> 9. VGA Diagnostic Collector (`Collect_VGA_Report.bat`)

To help diagnose GPU detection, PCIe link negotiation, and hardware telemetry across different motherboards, the repository includes the read-only `Collect_VGA_Report.bat` (`v1.1.0`, Schema v2). It runs without Administrator privileges and never modifies the Registry, MMIO, or scheduled tasks.

- **1-Step Interactive Flow**: Scans GPUs (`CMP 30HX`, `CMP 40HX`, `P106-100/090`, `Tesla P100`, and baseline GPUs), PCIe Root Port / ASPM / BAR1 topology, boot/driver security state, and `WHEA-Logger` / `nvlddmkm` / `Display` events; recursively redacts PII (`Redact-ReportObject`), prints a summary, and asks **one final choice**: `[1]` Save local report (`100% offline`), `[2]` Submit public GitHub Issue, or `[3]` Exit.
- **Useful CLI Flags**:
  - `Collect_VGA_Report.bat -SaveOnly`: Saves the report locally (**100% offline**, zero network calls).
  - `Collect_VGA_Report.bat -RunLoadTest`: Runs pure-Go `windows-v3.0\release\vgabench.exe` (`System32\nvcuda.dll`, no CUDA Toolkit required) across an `idle -> load -> recovery` window to measure pinned H2D/D2H bandwidth and FP32 SAXPY (`evidence_level=observed`).
  - `Collect_VGA_Report.bat -RunLoadTest -KeepHistory -DetailedContext`: Links paired before/after runs locally to compute verified deltas (`evidence_level=compared`).
  - `Collect_VGA_Report.bat -SelectGpu` or `-TargetBdf <BDF>`: Selects the target GPU on multi-GPU rigs.
  - `Collect_VGA_Report.bat -FailureSession <file.json> [-ErrorActionChoice send|save|skip] [-Lang vi|en|zh]` or `-ResendPending <file.pending.json>`: Bundles a failure session from installer/diagnostics or retries a saved `.pending.json` with the same `report_id`.
- **Trilingual Error Prompt (`vi` / `en` / `zh`)**: On interactive errors in `UnlockAIO.exe`, `40HXInstaller.exe`, `40HXCheck.exe`, or `Setup_CMP30HX_WindowsAIO.bat`, users get 3 explicit choices (`Send error report`, `Save locally`, `Skip`). Silent/SYSTEM tasks save `pending_prompt.json` and prompt on the next interactive launch; offline/503 failures allow retrying the exact saved `.pending.json`.
- **Privacy & Open-Source Intake**:
  - Writes no session-tracking files (`experiment_id.txt` / `last_report_id.txt`) unless `-KeepHistory` is enabled.
  - Local outputs in `vga-reports-out\` include `.json`, `-summary.txt`, `-manifest.json`, and `.zip` (containing `report.json`, `summary.txt`, `manifest.json`, and PII-redacted `logs/*`; the `.zip` remains local and is never uploaded).
  - Submitting a failure session attaches only the sanitized `error_report` section (error/status codes and redacted log excerpts `<= 4000` chars); full logs stay inside the local `.zip`.
  - The intake Worker source is public at [worker/vga-reports/src/index.js](worker/vga-reports/src/index.js); `$script:SigningKey` in the BAT is a public anti-spam client tag (replace with `REPLACE_WITH_DISABLED` to hard-disable network submission).
  - Choosing `[2]` creates a **public GitHub Issue** on the target repository; collected metrics reflect point-in-time observations and are **not proof of unlock**. See [docs/vga-report/policy.md](docs/vga-report/policy.md) for collected fields and deletion requests.

---

## <img src="https://api.iconify.design/lucide/heart.svg?color=%23f43f5e" width="22" height="22" align="center" /> Acknowledgments

This project is inspired by the early research of the **CMP40HX-Unlock** community. If this tool helped you, please consider giving a **Star** on the GitHub repository to support the author!
