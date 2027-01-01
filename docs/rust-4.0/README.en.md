<p align="right">
  <b>Language:</b>
  <a href="README.vi.md">Tiếng Việt</a> |
  <b>English</b> |
  <a href="README.zh.md">简体中文</a>
</p>

# CMP Unlock 4.0 (Rust Unified EXE)

**Hardware Acceptance:** `Pending`. This unsigned alpha is for testing only. Physical CMP 30HX / CMP 40HX testing is incomplete. If Windows blocks a driver, stop and review Protection History or Code Integrity. Do not disable protections.

**4.0.0-alpha.2:** The Rust startup flow preserves driver errors, rejects unverified shared services and invalid PCIe measurements, and no longer interprets a Gen2 root port alone as GPU success. `XVE_PLM_LOCKED` does not prove that a hardware lock can be removed.

`CMPUnlock.exe` consolidates the Control Center GUI and CLI into a single executable for **Windows 10/11 x64**.

## Download and requirements

- **Single deliverable:** `CMPUnlock.exe` (paired with a separate `CMP-Unlock-Linux-<version>.tar.gz` and `SHA256SUMS.txt` for SHA-256 verification).
- **OS:** Windows 10/11 x64.
- **Offline-capable:** No WebView2, Go, Rust, CUDA Toolkit, or OpenCL SDK required. Drivers and EFI binaries (`WinRing0x64.sys`, `ThrottleStop.sys`, `40HXUNLK.EFI`, `40HXUNLK_GEN3.EFI`) are embedded and SHA-256 verified at runtime.
- **Replaces the 8 legacy EXEs:** `CMPUnlock.exe` does not bundle or spawn `UnlockAIO.exe`, `40HXInstaller.exe`, `40HXUninstaller.exe`, `40HXCheck.exe`, `FixCMP30HX_CSM.exe`, `UnlockRiotGame.exe`, `vgabench.exe`, or `OpenCL.exe`.
- **Checksum check (PowerShell):**

```powershell
Get-FileHash .\CMPUnlock.exe -Algorithm SHA256
```

## 8 Control Center screens

Launch `CMPUnlock.exe` with no arguments to open the GUI (`1120×780`, Dark/Light themes, `Tiếng Việt` / `English` / `简体中文`):

1. **Overview:** Multi-GPU cards, VRAM/temp/clock/driver telemetry, 16-lane PCIe strip, requested TLS vs live measured speed, Admin warning banner, and non-intrusive update banner (no auto-download).
2. **Unlock Gen2:** Profile-gated unlock actions (`30HX`: Gen2 + CSM; `40HX`: EFI/GSP + Gen2 + Tensor Core `SS0`/`SS1`), driver strategy, and retry policy.
3. **PCIe & ReBAR:** `LNKCAP`/`LNKCTL2`/`MRRS` readout, Resizable BAR with laptop safety lock. PCIe Gen3: a live RM request on 30HX or EFI boot configuration on 40HX.
4. **Riot & 3D:** LoL/Valorant readiness matrix (Win10/11 and Secure Boot), DirectX routing & `game.cfg` optimize/revert, and CMP 40HX-only EFI signing workflow.
5. **Benchmark:** CUDA (H2D/D2H, FP32) and OpenCL (FP32, FP16 when `cl_khr_fp16` is present), baseline snapshot saving, and before/after `%` diff table.
6. **Diagnostics:** Environment checks, 8 MMIO shadow registers, error codes, session log viewer, and redacted offline report export (`.txt`/`.json`).
7. **Recovery:** CSM Code 43 fix, single-shot experimental XP3G trigger (when eligible), 3.x legacy migration, full uninstall, and leftover audit checklist.
8. **Settings:** Language switcher, Dark/Light theme, autostart toggle (`%ProgramFiles%\CMP Unlock\CMPUnlock.exe`, behind confirmation modal), and manual update check.

Below 900 logical pixels, use the menu beneath the app name instead of the sidebar. `Live` is the most recent PCIe reading, not the `TLS` target. Unavailable readings show `N/A`; the lane strip appears only when the link width is known. Press `Esc` to cancel a confirmation without running the action.

## CLI commands and legacy flag compatibility

- **Read-only** commands (`--help`, `status`, `diagnose`, `benchmark`) run without Administrator privileges.
- **State-changing** commands require Administrator privileges and explicit confirmation (`--yes` or `--confirm-gen3-40hx`). `gen3 apply-30hx` is an explicit live request; it needs no boot confirmation flag.
- The CLI never performs HTTP update checks and never invokes the 8 legacy EXEs.

| CLI command | Purpose |
| --- | --- |
| *(no args)* | Launch the Control Center GUI |
| `status` | Print GPU/PCIe/policy state (supports `--json`, `--offline`) |
| `diagnose --offline [--out <path>]` | Collect and export a redacted diagnostic report |
| `benchmark [--cuda] [--opencl] [--bdf <bdf>] [--save-baseline] [--compare <path>]` | Run benchmarks and compare snapshots |
| `install [--autostart] --yes` | Install components permitted for the detected GPU profile |
| `uninstall --yes` | Remove owned tasks, registry entries, and restore EFI backups |
| `restore [--riot] [--gen3] [--all] --yes` | Revert selected configuration groups |
| `gen3 apply-30hx` | Request Gen3 through NVIDIA RM on one 30HX for this session. Requires Administrator. Read back the negotiated speed and width. |
| `gen3 <status\|enable --confirm-gen3-40hx\|apply --silent\|disable --yes>` | Manage experimental PCIe Gen3 (CMP 40HX only) |
| `csm <scan\|fix --yes\|watchdog-install --yes\|watchdog-remove --yes>` | Scan/fix CSM Code 43 and CMP 30HX watchdog tasks |
| `riot <status\|optimize --yes\|restore --yes\|sign-efi --yes>` | Optimize/revert Riot settings and sign EFI (CMP 40HX only) |
| `rebar <status\|setup --size-gb <N> --yes\|remove --yes>` | Inspect/configure/revert ReBAR (laptops blocked) |
| `run-startup --silent` | Internal entry point for the logon autostart task |

**Global flags:** `--lang <vi|en|zh>`, `--json`, `--silent`, `--offline`, `--yes`.

**Normalized legacy flags:** `-gen2`, `-gen2-30hx`, `-silent`, `-batch`, `-force-root-gen2`, `-optimize`, `-y`, `-confirm-riot`, `-json-status`, `-uninstall`, `-status`, `-gen3-status-40hx`, `-gen3-enable-40hx`, `-gen3-40hx`, `-gen3-disable-40hx`, `-confirm-gen3-40hx`, `-exp-xp3g-30hx`, `-scan`, `-fix`, `-lang`/`/lang`/`--lang` (including `=` form).

```powershell
.\CMPUnlock.exe --help
.\CMPUnlock.exe status --json --offline
.\CMPUnlock.exe diagnose --offline
.\CMPUnlock.exe --lang en status --json --offline
```

## CMP 30HX vs CMP 40HX support matrix

| Feature | CMP 30HX (`10DE:2189`, TU116) | CMP 40HX (`10DE:1F0B`, TU106) |
| --- | --- | --- |
| Default PCIe target | **Gen2 x16** (`MRRS 512B`) | **Gen2 x16** (`MRRS 512B`) |
| Unlock mechanism | BAR0 MMIO runtime (Windows) | `40HXUNLK.EFI` + GSP (`EnableGpuFirmware=1`) + OS Gen2 |
| UEFI / EFI / GSP / EFI signing | **Not applicable (blocked in code & UI)** | Supported (requires UEFI + GPT, CSM disabled) |
| Experimental PCIe Gen3 | Driver request, current session only | Opt-in, **OFF by default** |
| Link-disable / hard fallback / PnP reset | **OFF** (disabled in standard flows) | **OFF** in standard flows |
| Tensor Core (`SS0`/`SS1`) | Not present on TU116 | Read-only check `SS0=0x88888888` |
| Hardware Acceptance | `Pending` | `Pending` |

Game, anti-cheat, and driver compatibility depend on the NVIDIA driver signature and local Windows security policies; no universal compatibility guarantee is claimed.

## Experimental PCIe Gen3 risk warning & rollback

> [!WARNING]
> **CMP 30HX**: `gen3 apply-30hx` changes no EFI file, registry value or task. RM is asked even if it advertises Gen2; the driver may refuse or the link may stay at Gen2. Only live readback confirms Gen3. Do not use TU106 firmware on TU116.
>
> **EFI boot mode** is strictly **CMP 40HX (`10DE:1F0B`) only**, **OFF by default**, and **unverified on physical hardware in this repository**. Enabling it may cause instability, WHEA errors, freezes, or black screens. Never auto-enable it in stable releases. Never use CMP 40HX firmware, EFI, GSP, or Gen3 payloads on **CMP 30HX (`10DE:2189`)**.

- **40HX · Opt-in:** Requires checking the risk acknowledgment box inside the UI `Gen3` modal, or passing `--confirm-gen3-40hx` via CLI.
- **40HX · Rollback:** Run `.\CMPUnlock.exe gen3 disable --yes` (or use the disable button under **PCIe & ReBAR** / **Recovery**) to write `GEN3.CFG=0`, restore `40HXUNLK.EFI` from `.c_bak`, delete `RMPcieLinkSpeed` only when it equals `0x5`, and remove the `40HX PCIe Gen3 Bring-up` task; then perform a full power-off **cold boot** to return to default Gen2.

See [GEN3-COMPATIBILITY.md](GEN3-COMPATIBILITY.md) for the upstream research synthesis and hardware acceptance checklist.

## Hardware acceptance

`Hardware Acceptance: Pending` — Automated CI, unit tests, and offline mocks do not substitute for physical CMP 30HX / CMP 40HX testing (Cold Boot, Reboot, Sleep/Wake, GPU-Z under load, Secure Boot, Rollback).
