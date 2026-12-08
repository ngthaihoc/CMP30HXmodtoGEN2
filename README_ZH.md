<p align="right">
  <b>语言：</b>
  <a href="README.md">Tiếng Việt</a> |
  <a href="README_EN.md">English</a> |
  <b>简体中文</b>
</p>

# <img src="https://api.iconify.design/carbon/chip.svg?color=%2310b981" width="32" height="32" align="center" /> 解锁 NVIDIA CMP 30HX 与 40HX（PCIe Gen2 x16 & Riot Vanguard 支持）

[![GitHub Repo](https://img.shields.io/badge/GitHub-ngthaihoc%2FCMP30HXmodtoGEN2-181717?logo=github&logoColor=white)](https://github.com/ngthaihoc/CMP30HXmodtoGEN2)
[![Release](https://img.shields.io/badge/Release-v3.3.0-10b981?logo=github&logoColor=white)](https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases/tag/v3.3.0)
[![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-0078D6?logo=linux&logoColor=white)](https://kernel.org)
[![GPU](https://img.shields.io/badge/NVIDIA-TU116%20%26%20TU106-76B900?logo=nvidia&logoColor=white)](https://nvidia.com)
[![PCIe](https://img.shields.io/badge/PCIe-Gen2%20x16%20(~6.4%20GB%2Fs)-orange)](https://pcisig.com)
[![Test Signing](https://img.shields.io/badge/Test%20Signing-%E5%85%B3%E9%97%AD%20(%E5%AE%89%E5%85%A8)-success)](#)
[![Control Center](https://img.shields.io/badge/Control%20Center-Desktop%20%26%20Web-blue?logo=windows&logoColor=white)](#windows-setup)

<p align="center">
  <a href="#hardware-support">硬件对比</a> ·
  <a href="#preparation">1. 准备工作</a> ·
  <a href="#windows-setup">2. Windows 安装</a> ·
  <a href="#riot-optimization">3. Riot 与 3D 优化</a> ·
  <a href="#linux-setup">4. Linux 安装</a> ·
  <a href="#verification">5. 验证结果</a> ·
  <a href="#utilities">6. 辅助工具</a> ·
  <a href="#troubleshooting">7. 故障排查</a> ·
  <a href="#uninstall">8. 卸载清理</a> ·
  <a href="#vga-report">9. VGA 诊断报告</a>
</p>

专为 **NVIDIA CMP 30HX（TU116 核心）** 与 **CMP 40HX（TU106 核心）** 显卡打造的 **PCIe Gen2 x16（~6.4 GB/s）** 带宽解锁与 3D 图形渲染优化方案，支持 Windows 10/11 x64 和 Linux。

- **一键安装**：支持 CMP 控制中心（Wails v2 桌面应用或本地网页回退界面）与全自动批处理脚本。
- **广泛驱动兼容**：兼容 NVIDIA 官方驱动、桌面魔改驱动以及 5xx/6xx 分支驱动。
- **Riot 游戏与反作弊优化**：CMP 30HX 通过临时加载并清理驱动使 `Test Signing` 保持关闭（CMP 40HX 可通过 `UnlockRiotGame.exe` 为 EFI 签名并导入 Secure Boot `db`），通过 `DirectXUserGlobalSettings` 全局路由 DirectX 3D 渲染并修复《英雄联盟》图形初始化异常；反作弊兼容性取决于所装 NVIDIA 驱动签名与 Windows 安全策略。
- **无需修改 BIOS（CMP 30HX）**：在 Windows/Linux 系统内部通过 BAR0 MMIO 安全解锁，无需刷写显卡 VBIOS 或主板 BIOS。
- **MRRS 512B 吞吐解锁**：将最大读取请求大小提升至 512 Bytes，以达到约 6.4 GB/s 的 DMA 内存吞吐带宽。

> [!TIP]
> **赞助作者（Donate）**
>
> 本项目由作者在大学期间独立研究开发，并向开源社区完全免费分享。如果本工具对实际使用有所帮助，欢迎赞助支持作者的持续维护！非常感谢大家！❤️
>
> <p align="center">
>   <img src="assets/donate_momo.jpg" alt="Donate MoMo VietQR - NGUYEN THAI HOC" width="220" style="border-radius: 12px;" />
> </p>
>
> - **收款人**：NGUYEN THAI HOC（MoMo / VietQR）
> - **GitHub 仓库**：[https://github.com/ngthaihoc/CMP30HXmodtoGEN2](https://github.com/ngthaihoc/CMP30HXmodtoGEN2)

---

<a id="hardware-support"></a>
## <img src="https://api.iconify.design/lucide/cpu.svg?color=%2310b981" width="22" height="22" align="center" /> 硬件支持对比

| 功能特性 | CMP 30HX（`10DE:2189`，TU116） | CMP 40HX（`10DE:1F0B`，TU106） |
|---|---|---|
| **本工具的 PCIe 目标** | Gen2 x16（~6.4 GB/s，MRRS 512B） | Gen2 x16（~6.4 GB/s，MRRS 512B） |
| **PCIe 解锁机制** | 操作系统运行时 BAR0 MMIO（Windows / Linux） | UEFI 引导加载器（`40HXUNLK.EFI`）+ GSP（`EnableGpuFirmware=1`）+ OS Gen2 启动配置 |
| **BIOS / 分区要求** | 标准 UEFI 或 CSM 均可（无需刷写 BIOS 或加载 EFI） | 必须为 `UEFI + GPT`，`Above 4G Decoding = Enabled`，`CSM = Disabled` |
| **Tensor Core 计算单元** | TU116 架构无物理 Tensor Core | TU106 硬件支持（`SS0=0x88888888`，通过 EFI 解锁约 50 TFLOPS FP16） |
| **Riot Vanguard / 安全启动** | 系统内直接解锁，保持 Secure Boot 开启 | 使用 `UnlockRiotGame.exe` 为 `40HXUNLK.EFI` 签名并将 `CMP40HX_Key.cer` 导入 BIOS Secure Boot `db`（Custom Mode） |
| **DirectX Global Router** | 自动路由 3D 应用至 CMP 独显（`HighPerfAdapter`） | 自动路由 3D 应用至 CMP 独显（`HighPerfAdapter`） |

在受测的 TU116 样卡上，请求 Gen3 后读回的目标速率仍为 Gen2。造成这一现象的硬件原因尚未确定。

> [!WARNING]
> **硬件安全边界与验证状态：**
> - **严禁**对 **CMP 30HX（`10DE:2189`）** 部署 `40HXUNLK.EFI`、开启 GSP（`EnableGpuFirmware=1`），或执行链路禁用、硬回退与 PnP 重置。
> - 自动化 CI / 模拟测试套件及 RTX 2070 基线检查均已通过；在真实 CMP 30HX / CMP 40HX 显卡、魔改驱动、EFI 引导及重启/休眠周期上的完整验收仍需在目标硬件上带负载验证。

---

<a id="preparation"></a>
## <img src="https://api.iconify.design/lucide/download.svg?color=%230284c7" width="22" height="22" align="center" /> 1. 准备工作

**硬件与系统需求：**

- 已完成 PCIe x16 通道补阻改线（如需运行完整 x16 宽度）的 **CMP 30HX / 40HX** 显卡，且插入与 CPU 直连的 PCIe x16 插槽。
- 显示器信号线插在核心显卡（iGPU）或副显卡输出接口上。
- 已预先安装正常工作的 NVIDIA 显卡驱动（设备管理器中无代码 43 或黄色感叹号）。

**下载工具包：**

在 [GitHub Releases](https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases) 页面下载 **`CMP-Unlock-v3.3.0.zip`**（或在仓库主页点击 **Code -> Download ZIP**），解压到本地固定目录（例如：`D:\CMP-Unlock`）。

---

<a id="windows-setup"></a>
## <img src="https://api.iconify.design/lucide/terminal.svg?color=%2310b981" width="22" height="22" align="center" /> 2. 在 Windows 上安装

### 2.1 CMP 控制中心（桌面端 & 网页界面）

> **快速启动**：双击运行 `Launch_WebUI.bat`（自动通过 UAC 请求管理员权限）。

启动器优先打开 Wails v2 桌面应用 `windows-v3.0\release\UnlockAIO.exe`。该文件缺失时，启动器会通过 `windows-v3.0\release\40HXInstaller.exe -web` 启动本地网页界面，并在默认浏览器中打开工具显示的地址。

### 2.2 适用于 CMP 30HX（`10DE:2189`）的一键全自动脚本（All-In-One）

> 右键点击 `Setup_CMP30HX_WindowsAIO.bat` -> **以管理员身份运行**（支持交互式菜单及 `-install`、`-preflight`、`-cleantasks`、`-uninstall` 参数）。

1. 检查显卡、安装文件及 NVIDIA 驱动状态。
2. 将运行文件复制到 `%ProgramFiles%\40HXUnlock`，配置 PCIe Gen2 与 MRRS 512B，校验 `STATUS_CODE=GEN2_SUCCESS` 并在负载下验证 Gen2 x16。
3. 在任务计划程序中注册 `CMP30HX_Batch_Gen2_Unlock` 任务以实现开机及登录自动激活。若驱动被拦截或任务注册失败，安装程序会报告错误。

### 2.3 适用于 CMP 40HX（`10DE:1F0B`）的专用安装程序

1. 安装前先配置 BIOS：磁盘分区为 `UEFI + GPT`（若为 Legacy MBR 请先使用 `mbr2gpt` 无损转换），开启 `Above 4G Decoding = Enabled`，关闭 `CSM = Disabled`、`Fast Boot = Disabled`，以及关闭 `Secure Boot = Disabled`（或按第 3 节为 Windows 11 Vanguard 导入自定义密钥）。
2. 以管理员身份运行 `windows-v3.0\release\40HXInstaller.exe`，启用 GSP（`EnableGpuFirmware=1`）、向 ESP 分区部署 `40HXUNLK.EFI`（`\EFI\40HX\40HXUNLK.EFI` 及回退路径）、注册登录时 Gen2 启动任务并关闭快速启动与 PCIe ASPM，随后重启电脑。
3. 详细分步说明请参阅 [Windows 发布指南](windows-v3.0/release/README.md) 与 [Windows 技术文档](windows-v3.0/README.md)（越南语）。

---

<a id="riot-optimization"></a>
## <img src="https://api.iconify.design/lucide/gamepad-2.svg?color=%23ec4899" width="22" height="22" align="center" /> 3. Riot 游戏与 3D 渲染优化（`UnlockRiotGame.exe`）

如果需要游玩 **《英雄联盟》（LoL）、《云顶之弈》（TFT）、《无畏契约》（Valorant）** 或其他 3D 游戏：

以管理员身份运行 `windows-v3.0\release\UnlockRiotGame.exe` 并点击 **`⚡ Tối ưu cấu hình đồ họa Riot Games`**（优化 Riot Games 图形配置）。由于该操作会修改 Windows 安全/引导与注册表设置，界面会弹出确认提示（CLI 模式下 `-silent -optimize` 需传入 `-confirm-riot` 或 `-y`；`-json-status` 用于只读查看状态）。

优化功能包括：
- **动态显示与渲染 GPU 绑定（MSHybrid）**：自动扫描连接显示器的 GPU 并设为显示宿主（`EnableMsHybrid=2`），同时将 CMP 绑定为 3D 渲染独显（`EnableMsHybrid=1`、`CASO=1`、`FeatureScore=0xD1`），并保留非 CMP 应用既有的 DirectX 首选项。
- **DirectX Global Router（全局图形路由）**：将 CMP 硬件 ID 注册至 `DirectXUserGlobalSettings`（`HighPerfAdapter`），所有 3D 游戏将自动调用 CMP 渲染，无需在系统图形设置中手动逐个添加 `.exe`。
- **修复《英雄联盟》「无法初始化图形设备」报错**：扫描 LoL 安装目录并将 `game.cfg` 配置为无边框窗口与 DirectX 11 模式（`WindowMode=2`、`BorderlessWindow=1`、`PreferDX9LegacyMode=0`、`DX11Support=1`）。
- **Windows 11 下 CMP 40HX 安全启动签名**：生成本地 X.509 证书（`CMP40HX_Key.cer`），对 `40HXUNLK.EFI` 进行 Authenticode 签名，并引导将证书导入 BIOS Secure Boot `db`（Custom Mode）。

---

<a id="linux-setup"></a>
## <img src="https://api.iconify.design/lucide/monitor.svg?color=%2310b981" width="22" height="22" align="center" /> 4. 在 Linux 上安装

```bash
chmod +x Setup_CMP30HX_LinuxAIO.sh
sudo ./Setup_CMP30HX_LinuxAIO.sh
```

Linux 脚本适用于 **CMP 30HX（`10DE:2189`）**。脚本通过 `linux-mmio/mmio_injector` 配置 PCIe Gen2 x16 及至少 512 字节的 MRRS 并执行写入回读校验；若任一张显卡校验失败，则按 fail-closed 原则跳过安装 systemd 服务与休眠唤醒钩子。请在重启及唤醒后，在负载下验证链路速率。

| 命令 | 功能 |
|---|---|
| `sudo ./Setup_CMP30HX_LinuxAIO.sh --status` | 查看当前链路速率与 MRRS 状态 |
| `sudo ./Setup_CMP30HX_LinuxAIO.sh --uninstall` | 卸载 systemd 自启服务与休眠钩子 |
| `./Setup_CMP30HX_LinuxAIO.sh -test --no-root` | 模拟测试（无需物理 GPU） |

---

<a id="verification"></a>
## <img src="https://api.iconify.design/lucide/check-circle.svg?color=%2306b6d4" width="22" height="22" align="center" /> 5. 验证结果

安装完成后，可通过以下方式验证链路与性能：

| 工具 | 检查项 / 命令 | 正确结果 |
|---|---|---|
| **GPU-Z** 或 `windows-v3.0\release\40HXCheck.exe` | **Bus Interface（总线接口）** 项（3D 或计算负载下） | `PCIe x16 2.0 @ x16 2.0`（40HX 同时显示 `SS0=0x88888888`） |
| **AIDA64**（`Tools -> GPGPU Benchmark`） | **Memory Read / Memory Copy** 行 | **6.3 - 6.4 GB/s** |
| **`Collect_VGA_Report.bat -RunLoadTest`** | 通过 `nvcuda.dll` 运行 `vgabench.exe` | 实测锁页内存 H2D / D2H 带宽与 FP32 计算 |
| **`windows-v3.0\release\OpenCL.exe`** | 仅适用于 CMP 40HX | 验证算力解锁（约 50 TFLOPS FP16，未解锁约 8T） |

> [!NOTE]
> 若 GPU-Z 已显示 Gen2 x16，但 AIDA64 测速只有约 2.5 GB/s，说明 MRRS 仍处于默认的 128 字节限制。运行 `windows-v3.0\release\40HXInstaller.exe -gen2-30hx` 即可重新激活 MRRS 512B。

---

<a id="utilities"></a>
## <img src="https://api.iconify.design/lucide/wrench.svg?color=%23f59e0b" width="22" height="22" align="center" /> 6. 辅助工具

- **`Fix_CMP30HX_CSM_Error43.bat`**（`-fix`、`-scan`、`-gpuz`）：修复非纯 UEFI 主板开启 CSM 导致的代码 43、资源冲突以及 GPU-Z 识别异常。
- **`Setup_ReBar_CMP30HX.bat`**（`-install`、`-status`、`-uninstall`）：为 CMP 显卡配置 Resizable BAR 支持与 Turing 驱动配置（`NvStrapsReBar` / `nvidiaProfileInspector`）。
- **`windows-v3.0\release\make_usb_efi.bat`**（`/restore`）：为忽略 BCD 引导项的 CMP 40HX 主板制作包含 `40HXUNLK.EFI` 的 FAT32 备用启动 U 盘。

---

<a id="troubleshooting"></a>
## <img src="https://api.iconify.design/lucide/help-circle.svg?color=%23f43f5e" width="22" height="22" align="center" /> 7. 常见故障排查（Troubleshooting）

| 故障现象 | 产生原因 | 解决方案 |
|---|---|---|
| **卡在 Gen1（GPU TLS=Gen1，Root TLS=Gen2）** | 驱动重新初始化、系统拦截硬件访问驱动，或插槽与延长线连接异常 | 在设备管理器中保持显卡启用。运行 `Setup_CMP30HX_WindowsAIO.bat -preflight` 检查显卡识别情况，安装程序报告驱动错误时查看诊断结果。 |
| **重启后恢复到 Gen1** | 启动任务失败、未注册，或驱动改变了显卡状态 | 在任务计划程序中检查 `CMP30HX_Batch_Gen2_Unlock`，并对比登录后的诊断结果。 |
| **显卡空闲时降到 Gen1 x16** | 电源管理可能在显卡空闲时降低链路速率 | 比较目标链路速率（TLS）和负载下实测的速率与宽度。 |
| **GPU-Z 显示 Gen2 x16 但 AIDA64 测速只有 ~2.5 GB/s** | 显卡的最大读取请求大小（MRRS）被限制在默认的 128 字节 | 运行命令 `windows-v3.0\release\40HXInstaller.exe -gen2-30hx`，将 MRRS 提升至 512 字节并刷新 DMA 队列。 |
| **无法识别显卡 / 报错代码 43** | 改焊 x16 通道电阻虚焊或接触不良，或者显卡未正确识别驱动 | 1. 重新检查显卡上的改电阻焊接点。<br>2. 若主板开启了 CSM 模式，运行 `Fix_CMP30HX_CSM_Error43.bat`。<br>3. 重新安装 NVIDIA 驱动（建议使用 DDU 彻底清除后重装最新版）。 |
| **尝试了所有方法仍无法解决** | NVIDIA 驱动配置冲突、注册表配置文件损坏或驱动服务异常 | 在 Windows 安全模式下使用 **DDU（Display Driver Uninstaller）** 清除旧驱动后重新安装驱动。 |
| **《英雄联盟》无法初始化图形设备或黑屏** | 无显示输出显卡的独占全屏模式冲突 | 参照第 3 节的优化功能，将 `game.cfg` 配置为无边框窗口和 DirectX 11 模式。 |
| **3D 游戏不调用 CMP 显卡，仅使用核显（iGPU）** | Windows 尚未对 DirectX 应用建立全局图形重定向 | 运行 `UnlockRiotGame.exe` 并点击 **`⚡ Tối ưu cấu hình đồ họa Riot Games`**。工具会自动将 CMP 硬件 ID 写入 `DirectXUserGlobalSettings`（`HighPerfAdapter`），从而将 3D 游戏路由至 CMP 显卡。 |
| **Vanguard 或 Windows 拦截驱动或报告签名错误** | Windows 安全策略生效或驱动签名不受信任 | 确认任何更改前，先检查驱动签名和 Windows 错误详情。 |

---

<a id="uninstall"></a>
## <img src="https://api.iconify.design/lucide/trash-2.svg?color=%23ef4444" width="22" height="22" align="center" /> 8. 卸载与清理

| 操作系统 / 组件 | 卸载方式 |
|---|---|
| **Windows（CMP 30HX 批处理安装）** | 运行 `Setup_CMP30HX_WindowsAIO.bat -uninstall`（仅需清理可识别的任务与启动项时使用 `-cleantasks`） |
| **Windows（CMP 30HX Resizable BAR）** | 运行 `Setup_ReBar_CMP30HX.bat -uninstall` |
| **Windows（CMP 40HX 通过 40HXInstaller 安装）** | 以管理员身份运行 `windows-v3.0\release\40HXUninstaller.exe`（或 `40HXInstaller.exe -uninstall`） |
| **Linux（CMP 30HX）** | 运行 `sudo ./Setup_CMP30HX_LinuxAIO.sh --uninstall` |

Linux 卸载会清理 systemd 服务、唤醒钩子及已安装文件。CMP 40HX 安装程序的清理与恢复范围见[卸载指南](windows-v3.0/release/README.md#8-gỡ-cài-đặt-và-hoàn-nguyên)。

---

<a id="vga-report"></a>
## <img src="https://api.iconify.design/lucide/file-text.svg?color=%230ea5e9" width="22" height="22" align="center" /> 9. VGA 诊断报告采集工具（`Collect_VGA_Report.bat`）

为协助排查不同主板环境下的显卡识别、PCIe 链路协商与硬件状态，项目提供只读工具 `Collect_VGA_Report.bat`（`v1.1.0`，Schema v2）。该工具无需管理员权限即可运行，且不会修改注册表、MMIO 或计划任务。

- **单步交互流程**：启动后自动扫描 GPU（`CMP 30HX`、`CMP 40HX`、`P106-100/090`、`Tesla P100` 及对照显卡）、PCIe Root Port / ASPM / BAR1 拓扑、引导与驱动安全状态以及 `WHEA-Logger` / `nvlddmkm` / `Display` 稳定性事件，经递归脱敏（`Redact-ReportObject`）并显示摘要后仅询问 **1 次最终选择**：`[1]` 仅保存本地报告（**100% 离线**）、`[2]` 提交至公开 GitHub Issue，或 `[3]` 退出。
- **常用命令行参数**：
  - `Collect_VGA_Report.bat -SaveOnly`：仅在本地保存报告（**100% 离线**，不发起任何网络连接）。
  - `Collect_VGA_Report.bat -RunLoadTest`：调用纯 Go 编写的 `windows-v3.0\release\vgabench.exe`（通过 `System32\nvcuda.dll`，无需安装 CUDA Toolkit），在 `idle -> load -> recovery` 窗口内实测锁页内存 H2D/D2H 带宽与 FP32 SAXPY（`evidence_level=observed`）。
  - `Collect_VGA_Report.bat -RunLoadTest -KeepHistory -DetailedContext`：在本地关联前后两次测量并计算差值（`evidence_level=compared`）。
  - `Collect_VGA_Report.bat -SelectGpu` 或 `-TargetBdf <BDF>`：在多显卡主机上指定目标 GPU。
  - `Collect_VGA_Report.bat -FailureSession <file.json> [-ErrorActionChoice send|save|skip] [-Lang vi|en|zh]` 或 `-ResendPending <file.pending.json>`：打包安装器/诊断工具故障会话，或使用同一 `report_id` 重发待发送的 `.pending.json`。
- **三语故障询问流程（越 / 英 / 中）**：当 `UnlockAIO.exe`、`40HXInstaller.exe`、`40HXCheck.exe` 或 `Setup_CMP30HX_WindowsAIO.bat` 在交互模式下出错时，会弹出 3 个明确选项（`发送错误报告`、`仅本地保存`、`跳过`）。静默/SYSTEM 后台任务会将待询问状态写入 `pending_prompt.json`，并在下次打开交互界面时提示；断网或 503 失败后可直接重试同一 `.pending.json`。
- **隐私保护与开源接收端**：
  - 默认**不写入**会话追踪文件（`experiment_id.txt` / `last_report_id.txt`），仅在启用 `-KeepHistory` 时记录关联历史。
  - 本地生成文件位于 `Collect_VGA_Report.bat` 同级目录 `vga-reports-out\` 下，包含 `.json`、`-summary.txt`、`-manifest.json` 与 `.zip`（内含 `report.json`、`summary.txt`、`manifest.json` 及已脱敏 `logs/*`；`.zip` 仅保留在本地，不会上传）。
  - 提交故障会话时，仅附加脱敏后的 `error_report`（错误码、步骤与 `<= 4000` 字符的日志摘录）；完整日志文件仅保存在本地 `.zip` 中。
  - 接收端 Worker 源码完全开源于 [worker/vga-reports/src/index.js](worker/vga-reports/src/index.js)；BAT 脚本中的 `$script:SigningKey` 为防滥用公开客户端标识（替换为 `REPLACE_WITH_DISABLED` 可硬性禁用网络提交）。
  - 选择 `[2]` 将在目标仓库创建**公开 GitHub Issue**；采集数据仅反映采样时刻状态，**不构成解锁成功证明**。字段说明与删除申请流程见 [docs/vga-report/policy.md](docs/vga-report/policy.md)。

---

## <img src="https://api.iconify.design/lucide/heart.svg?color=%23f43f5e" width="22" height="22" align="center" /> 致谢

本项目受 **CMP40HX-Unlock** 开源社区早期研究工作的启发。如果本工具有所帮助，欢迎在 GitHub 仓库右上角点亮 **Star** 支持作者！
