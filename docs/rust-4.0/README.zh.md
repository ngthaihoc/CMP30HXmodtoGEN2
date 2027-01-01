<p align="right">
  <b>语言：</b>
  <a href="README.vi.md">Tiếng Việt</a> |
  <a href="README.en.md">English</a> |
  <b>简体中文</b>
</p>

# CMP Unlock 4.0（Rust 单一可执行文件）

**硬件验收状态（`Hardware Acceptance`）：** `Pending`。此未签名的 Alpha 版本仅供测试，尚未在实体 CMP 30HX / CMP 40HX 上完成验收。如果 Windows 阻止驱动程序，请停止操作并检查保护历史记录或代码完整性日志。不要关闭安全保护。

**4.0.0-alpha.2：** Rust 启动流程保留驱动程序错误码，拒绝未经验证的共享服务及无效的 PCIe 测量值，不再仅凭根端口为 Gen2 就判定 GPU 已达到 Gen2。`XVE_PLM_LOCKED` 不代表硬件限制可以解除。

`CMPUnlock.exe` 将图形控制中心与 CLI 合并为单个 **Windows 10/11 x64** 可执行文件。

## 下载与运行环境

- **单一发行文件：** `CMPUnlock.exe`（配套独立的 `CMP-Unlock-Linux-<version>.tar.gz` 与 `SHA256SUMS.txt` 用于核对 SHA-256）。
- **操作系统：** Windows 10/11 x64。
- **离线运行：** 无需安装 WebView2、Go、Rust、CUDA Toolkit 或 OpenCL SDK。驱动与 EFI 资源（`WinRing0x64.sys`、`ThrottleStop.sys`、`40HXUNLK.EFI`、`40HXUNLK_GEN3.EFI`）已内嵌并在运行时校验 SHA-256。
- **不含 8 个旧 EXE：** `CMPUnlock.exe` 既不打包也不调用 `UnlockAIO.exe`、`40HXInstaller.exe`、`40HXUninstaller.exe`、`40HXCheck.exe`、`FixCMP30HX_CSM.exe`、`UnlockRiotGame.exe`、`vgabench.exe` 或 `OpenCL.exe`。
- **校验哈希（PowerShell）：**

```powershell
Get-FileHash .\CMPUnlock.exe -Algorithm SHA256
```

## 控制中心 8 个界面

无参数启动 `CMPUnlock.exe` 即可打开图形界面（`1120×780`，支持深色/浅色主题与 `Tiếng Việt` / `English` / `简体中文`）：

1. **概览：** 多 GPU 卡片、显存/温度/频率/驱动信息、16 条 PCIe 通道可视化、目标 TLS 与实测链路速率对比、管理员提示横幅与更新提醒横幅（不自动下载）。
2. **解锁 Gen2：** 按 SKU 隔离的解锁操作（`30HX`：Gen2 + CSM；`40HX`：EFI/GSP + Gen2 + Tensor Core `SS0`/`SS1`）、驱动策略与重试参数。
3. **PCIe 与 ReBAR：** `LNKCAP`/`LNKCTL2`/`MRRS` 状态、带笔记本安全锁的 Resizable BAR。PCIe Gen3：30HX 通过 RM 请求当前会话的链路速度，40HX 使用 EFI 启动配置。
4. **Riot 与 3D：** LoL/Valorant 在 Win10/11 与 Secure Boot 下的就绪矩阵、DirectX 路由与 `game.cfg` 优化/还原，以及仅限 CMP 40HX 的 EFI 签名引导。
5. **基准测试：** CUDA（H2D/D2H、FP32）与 OpenCL（FP32，检测到 `cl_khr_fp16` 时运行 FP16）、保存基线快照与前后 `%` 差值表。
6. **诊断：** 环境检查、8 个 MMIO 影子寄存器转储、错误码、会话日志查看及脱敏离线报告导出（`.txt`/`.json`）。
7. **恢复：** 修复 CSM 代码 43、满足条件时的单次实验性 XP3G 触发、3.x 旧版迁移、完全卸载及残留审计清单。
8. **设置：** 语言切换、深色/浅色主题、自启动开关（`%ProgramFiles%\CMP Unlock\CMPUnlock.exe`，需确认弹窗）与手动检查更新。

窗口宽度小于 900 个逻辑像素时，使用应用名称下方的菜单切换页面。`Live` 是最近测得的 PCIe 链路状态，`TLS` 是目标速率。无法读取的数据以 `N/A` 表示，只有已知链路宽度时才显示通道条。在确认对话框中按 `Esc` 可取消操作。

## CLI 命令与旧参数兼容

- **只读命令**（`--help`、`status`、`diagnose`、`benchmark`）无需管理员权限即可运行。
- **写入系统的命令**需要管理员权限与显式确认参数（`--yes` 或 `--confirm-gen3-40hx`）。 `gen3 apply-30hx` 为当前会话的显式请求，不需要启动配置确认参数。
- CLI 不执行 HTTP 更新检查，也不调用 8 个旧 EXE。

| CLI 命令 | 用途 |
| --- | --- |
| *(无参数)* | 启动控制中心图形界面 |
| `status` | 查看 GPU/PCIe/策略状态（支持 `--json`、`--offline`） |
| `diagnose --offline [--out <path>]` | 收集并导出脱敏诊断报告 |
| `benchmark [--cuda] [--opencl] [--bdf <bdf>] [--save-baseline] [--compare <path>]` | 运行基准测试并对比快照 |
| `install [--autostart] --yes` | 按 GPU 配置档允许范围安装组件 |
| `uninstall --yes` | 清理本工具创建的任务、注册表项并恢复 EFI 备份 |
| `restore [--riot] [--gen3] [--all] --yes` | 还原指定配置组 |
| `gen3 apply-30hx` | 需要管理员权限。通过 NVIDIA RM 请求单张 30HX 在当前会话使用 Gen3，再读取实际速率和通道数。 |
| `gen3 <status\|enable --confirm-gen3-40hx\|apply --silent\|disable --yes>` | 管理实验性 PCIe Gen3（仅 CMP 40HX） |
| `csm <scan\|fix --yes\|watchdog-install --yes\|watchdog-remove --yes>` | 扫描/修复 CSM 代码 43 与 CMP 30HX 看门狗任务 |
| `riot <status\|optimize --yes\|restore --yes\|sign-efi --yes>` | 优化/还原 Riot 配置与签名 EFI（仅 CMP 40HX） |
| `rebar <status\|setup --size-gb <N> --yes\|remove --yes>` | 检查/配置/撤销 ReBAR（笔记本设备阻止） |
| `run-startup --silent` | 登录自启动任务的内部入口 |

**全局参数：** `--lang <vi|en|zh>`、`--json`、`--silent`、`--offline`、`--yes`。

**自动转换的旧版参数：** `-gen2`、`-gen2-30hx`、`-silent`、`-batch`、`-force-root-gen2`、`-optimize`、`-y`、`-confirm-riot`、`-json-status`、`-uninstall`、`-status`、`-gen3-status-40hx`、`-gen3-enable-40hx`、`-gen3-40hx`、`-gen3-disable-40hx`、`-confirm-gen3-40hx`、`-exp-xp3g-30hx`、`-scan`、`-fix`、`-lang`/`/lang`/`--lang`（含 `=` 形式）。

```powershell
.\CMPUnlock.exe --help
.\CMPUnlock.exe status --json --offline
.\CMPUnlock.exe diagnose --offline
.\CMPUnlock.exe --lang zh status --json --offline
```

## CMP 30HX 与 CMP 40HX 支持矩阵

| 项目 | CMP 30HX（`10DE:2189`，TU116） | CMP 40HX（`10DE:1F0B`，TU106） |
| --- | --- | --- |
| 默认 PCIe 目标 | **Gen2 x16**（`MRRS 512B`） | **Gen2 x16**（`MRRS 512B`） |
| 解锁机制 | BAR0 MMIO 运行时（Windows） | `40HXUNLK.EFI` + GSP（`EnableGpuFirmware=1`）+ OS Gen2 |
| UEFI / EFI / GSP / EFI 签名 | **不适用（代码与界面已锁定）** | 支持（需 UEFI + GPT，关闭 CSM） |
| 实验性 PCIe Gen3 | 驱动请求，仅限当前会话 | Opt-in，**默认关闭** |
| Link-disable / hard fallback / PnP reset | **关闭**（标准流程禁用） | 标准流程中**关闭** |
| Tensor Core（`SS0`/`SS1`） | TU116 无此单元 | 只读检查 `SS0=0x88888888` |
| 硬件验收状态 | `Pending` | `Pending` |

游戏、反作弊与驱动兼容性取决于具体 NVIDIA 驱动签名与 Windows 安全策略，本项目不作「兼容所有驱动/100% 兼容」承诺。

## 实验性 PCIe Gen3 风险警告与回滚

> [!WARNING]
> **CMP 30HX**：`gen3 apply-30hx` 不修改 EFI、注册表或计划任务。即使 RM 报告上限为 Gen2，仍会发出请求；驱动可能拒绝，链路也可能保持在 Gen2。以实际读数为准。请勿将 TU106 固件用于 TU116。
>
> **EFI 启动模式** 仅限 **CMP 40HX（`10DE:1F0B`）**，**默认关闭**，且**尚未在本仓库中经实体硬件独立验证**。启用后可能导致系统不稳定、WHEA 错误、死机或黑屏。稳定版不得自动启用。严禁在 **CMP 30HX（`10DE:2189`）** 上使用 CMP 40HX 的固件、EFI、GSP 或 Gen3 payload。

- **40HX · 手动启用：** 需在界面 `Gen3` 弹窗内勾选风险确认框，或在 CLI 中传入 `--confirm-gen3-40hx`。
- **40HX · 回滚方式：** 执行 `.\CMPUnlock.exe gen3 disable --yes`（或在「PCIe 与 ReBAR」/「恢复」页点击关闭 Gen3），以写入 `GEN3.CFG=0`、从 `.c_bak` 恢复 `40HXUNLK.EFI`、仅在值为 `0x5` 时删除 `RMPcieLinkSpeed` 并删除 `40HX PCIe Gen3 Bring-up` 计划任务；随后执行彻底断电重启（cold boot）恢复默认 Gen2。

上游研究综合与验收清单见 [GEN3-COMPATIBILITY.md](GEN3-COMPATIBILITY.md)。

## 硬件验收

`Hardware Acceptance: Pending` —— 自动化 CI、单元测试与离线 mock 不能替代实体 CMP 30HX / CMP 40HX 验证（冷启动、重启、睡眠/唤醒、GPU-Z 负载、Secure Boot 与回滚）。
