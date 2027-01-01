<p align="right">
  <b>Ngôn ngữ:</b>
  <b>Tiếng Việt</b> |
  <a href="README.en.md">English</a> |
  <a href="README.zh.md">简体中文</a>
</p>

# CMP Unlock 4.0 (Rust Unified EXE)

**Nghiệm thu phần cứng (`Hardware Acceptance`):** `Pending`. Bản alpha chưa ký, chỉ dành cho thử nghiệm, chưa nghiệm thu trên CMP 30HX / CMP 40HX thật. Nếu Windows chặn driver, dừng và xem Protection History hoặc Code Integrity. Không tắt bảo vệ.

**4.0.0-alpha.1:** Luồng khởi động Rust giữ mã lỗi driver, từ chối service dùng chung chưa xác minh và số đo PCIe sai, không coi riêng Root Port Gen2 là GPU đã đạt Gen2. `XVE_PLM_LOCKED` không chứng minh có thể mở khóa phần cứng.

`CMPUnlock.exe` gộp giao diện đồ họa (Control Center) và CLI vào một tệp thực thi cho **Windows 10/11 x64**.

## Tải xuống và yêu cầu hệ thống

- **Tệp phát hành đơn lẻ:** `CMPUnlock.exe` (đi kèm `CMP-Unlock-Linux-<version>.tar.gz` riêng biệt và `SHA256SUMS.txt` để đối chiếu SHA-256).
- **Hệ điều hành:** Windows 10/11 x64.
- **Chạy offline:** Không cần WebView2, Go, Rust, CUDA Toolkit hay OpenCL SDK. Các tài nguyên driver/EFI (`WinRing0x64.sys`, `ThrottleStop.sys`, `40HXUNLK.EFI`, `40HXUNLK_GEN3.EFI`) được nhúng và kiểm tra SHA-256 nội bộ.
- **Không dùng 8 EXE cũ:** Bản Rust không đóng gói và không gọi `UnlockAIO.exe`, `40HXInstaller.exe`, `40HXUninstaller.exe`, `40HXCheck.exe`, `FixCMP30HX_CSM.exe`, `UnlockRiotGame.exe`, `vgabench.exe`, `OpenCL.exe`.
- **Kiểm tra chữ ký băm (PowerShell):**

```powershell
Get-FileHash .\CMPUnlock.exe -Algorithm SHA256
```

## 8 màn hình giao diện Control Center

Chạy `CMPUnlock.exe` không tham số để mở giao diện (`1120×780`, hỗ trợ giao diện Tối/Sáng và 3 ngôn ngữ `Tiếng Việt`, `English`, `简体中文`):

1. **Tổng quan:** Danh sách GPU (hỗ trợ đa GPU), VRAM/nhiệt độ/xung nhịp/driver, dải 16 làn PCIe, đối chiếu tốc độ TLS yêu cầu với tốc độ đo thực tế, cảnh báo quyền Administrator và thông báo cập nhật (không tự tải).
2. **Mở khóa Gen2:** Thao tác tương thích theo SKU (`30HX`: Gen2 + CSM; `40HX`: EFI/GSP + Gen2 + Tensor Core `SS0`/`SS1`), chiến lược driver và chính sách thử lại.
3. **PCIe & ReBAR:** Trạng thái `LNKCAP`/`LNKCTL2`/`MRRS`, cấu hình Resizable BAR có khóa an toàn laptop. PCIe Gen3: yêu cầu qua RM trên 30HX, cấu hình EFI trên 40HX.
4. **Riot & 3D:** Ma trận sẵn sàng LoL/Valorant theo Win10/11 và Secure Boot, tối ưu/hoàn tác DirectX routing & `game.cfg`, hướng dẫn ký EFI riêng cho CMP 40HX.
5. **Benchmark:** Đo CUDA (H2D/D2H, FP32) và OpenCL (FP32, FP16 nếu có `cl_khr_fp16`), lưu baseline và bảng chênh lệch trước/sau theo `%`.
6. **Chẩn đoán:** Kiểm tra môi trường, 8 thanh ghi shadow MMIO, mã lỗi, log phiên và xuất báo cáo offline đã ẩn thông tin cá nhân (`.txt`/`.json`).
7. **Khôi phục:** Sửa lỗi CSM Code 43, thử XP3G thủ công 1 lần (nếu đủ điều kiện), chuyển đổi từ bản cài 3.x, gỡ cài đặt toàn bộ và rà soát tàn dư.
8. **Cài đặt:** Chọn ngôn ngữ, chủ đề Tối/Sáng, bật/tắt tự khởi động (`%ProgramFiles%\CMP Unlock\CMPUnlock.exe`, có hộp thoại xác nhận) và kiểm tra cập nhật thủ công.

Khi cửa sổ hẹp hơn 900 điểm, chọn màn hình từ menu dưới tên ứng dụng thay cho thanh bên. `Live` là số đo PCIe gần nhất, `TLS` là tốc độ mục tiêu. Dữ liệu chưa đọc được hiện `N/A`; thanh lane chỉ xuất hiện khi biết độ rộng liên kết. Nhấn `Esc` để hủy hộp xác nhận mà không thực hiện thao tác.

## CLI và tương thích cờ cũ

- Các lệnh **chỉ đọc** (`--help`, `status`, `diagnose`, `benchmark`) chạy được không cần quyền Administrator.
- Các lệnh **ghi hệ thống** yêu cầu quyền Administrator và cờ xác nhận riêng (`--yes` hoặc `--confirm-gen3-40hx`). `gen3 apply-30hx` là yêu cầu trực tiếp, không cần thêm cờ cho cấu hình boot.
- CLI không tự gọi HTTP kiểm tra cập nhật và không gọi 8 EXE cũ.

| Lệnh CLI | Chức năng chính |
| --- | --- |
| *(không tham số)* | Mở giao diện Control Center |
| `status` | Xem trạng thái GPU/PCIe/chính sách (hỗ trợ `--json`, `--offline`) |
| `diagnose --offline [--out <path>]` | Thu thập và xuất báo cáo chẩn đoán đã redact |
| `benchmark [--cuda] [--opencl] [--bdf <bdf>] [--save-baseline] [--compare <path>]` | Chạy benchmark và so sánh trước/sau |
| `install [--autostart] --yes` | Cài đặt thành phần được phép theo profile GPU |
| `uninstall --yes` | Gỡ tác vụ, khóa Registry và khôi phục EFI do công cụ quản lý |
| `restore [--riot] [--gen3] [--all] --yes` | Hoàn tác các nhóm cấu hình cụ thể |
| `gen3 apply-30hx` | Yêu cầu Gen3 cho phiên 30HX hiện tại qua NVIDIA RM, cần quyền Admin. Kiểm tra tốc độ và số lane đọc lại. |
| `gen3 <status\|enable --confirm-gen3-40hx\|apply --silent\|disable --yes>` | Quản lý PCIe Gen3 thử nghiệm (chỉ CMP 40HX) |
| `csm <scan\|fix --yes\|watchdog-install --yes\|watchdog-remove --yes>` | Quét/sửa lỗi CSM Code 43 và tác vụ watchdog CMP 30HX |
| `riot <status\|optimize --yes\|restore --yes\|sign-efi --yes>` | Tối ưu/hoàn tác Riot Games và ký EFI (chỉ CMP 40HX) |
| `rebar <status\|setup --size-gb <N> --yes\|remove --yes>` | Kiểm tra/thiết lập/hoàn tác ReBAR (chặn laptop) |
| `run-startup --silent` | Điểm vào nội bộ cho tác vụ tự khởi động |

**Cờ toàn cục:** `--lang <vi|en|zh>`, `--json`, `--silent`, `--offline`, `--yes`.

**Cờ cũ được chuẩn hóa tự động (legacy compatibility):** `-gen2`, `-gen2-30hx`, `-silent`, `-batch`, `-force-root-gen2`, `-optimize`, `-y`, `-confirm-riot`, `-json-status`, `-uninstall`, `-status`, `-gen3-status-40hx`, `-gen3-enable-40hx`, `-gen3-40hx`, `-gen3-disable-40hx`, `-confirm-gen3-40hx`, `-exp-xp3g-30hx`, `-scan`, `-fix`, `-lang`/`/lang`/`--lang` (kể cả dạng `=`).

```powershell
.\CMPUnlock.exe --help
.\CMPUnlock.exe status --json --offline
.\CMPUnlock.exe diagnose --offline
.\CMPUnlock.exe --lang en status --json --offline
```

## Ma trận hỗ trợ CMP 30HX và CMP 40HX

| Hạng mục | CMP 30HX (`10DE:2189`, TU116) | CMP 40HX (`10DE:1F0B`, TU106) |
| --- | --- | --- |
| Mục tiêu PCIe mặc định | **Gen2 x16** (`MRRS 512B`) | **Gen2 x16** (`MRRS 512B`) |
| Cơ chế mở khóa | BAR0 MMIO runtime (Windows) | `40HXUNLK.EFI` + GSP (`EnableGpuFirmware=1`) + OS Gen2 |
| UEFI / EFI / GSP / Ký EFI | **Không áp dụng (bị khóa trong code & UI)** | Hỗ trợ (yêu cầu UEFI + GPT, tắt CSM) |
| PCIe Gen3 thử nghiệm | Qua driver, chỉ phiên hiện tại | Opt-in, **mặc định TẮT** |
| Link-disable / hard fallback / PnP reset | **TẮT** (cấm trong luồng chuẩn) | **TẮT** trong luồng chuẩn |
| Tensor Core (`SS0`/`SS1`) | Không có trên TU116 | Kiểm tra read-only `SS0=0x88888888` |
| Nghiệm thu phần cứng | `Pending` | `Pending` |

Mức độ tương thích game/anti-cheat và driver phụ thuộc vào chữ ký driver NVIDIA và chính sách bảo mật Windows trên từng máy; công cụ không bảo đảm tương thích tuyệt đối với mọi driver.

## Cảnh báo rủi ro PCIe Gen3 thử nghiệm & hoàn tác

> [!WARNING]
> **CMP 30HX**: `gen3 apply-30hx` không ghi EFI, registry hay task. Yêu cầu vẫn được gửi nếu RM báo giới hạn Gen2; driver có thể từ chối hoặc link vẫn chỉ đạt Gen2. Chỉ số đo sau thao tác mới xác nhận Gen3. Không dùng firmware TU106 trên TU116.
>
> **Cấu hình khởi động bằng EFI** chỉ dành cho **CMP 40HX (`10DE:1F0B`)**, **mặc định TẮT**, và **chưa nghiệm thu trên phần cứng thật**. Bật Gen3 có thể gây mất ổn định, lỗi WHEA, treo máy hoặc mất hình. Không tự động bật trong bản phát hành ổn định. Tuyệt đối **không** dùng firmware, EFI, GSP hoặc payload Gen3 của CMP 40HX trên **CMP 30HX (`10DE:2189`)**.

- **40HX · Kích hoạt thủ công:** Trong UI cần tích ô xác nhận rủi ro bên trong hộp thoại `Gen3`; trên CLI cần truyền `--confirm-gen3-40hx`.
- **40HX · Hoàn tác:** Chạy `.\CMPUnlock.exe gen3 disable --yes` (hoặc nút tắt Gen3 trong tab **PCIe & ReBAR** / **Khôi phục**) để ghi `GEN3.CFG=0`, khôi phục `40HXUNLK.EFI` từ `.c_bak`, xóa `RMPcieLinkSpeed` nếu giá trị hiện tại là `0x5` và gỡ tác vụ `40HX PCIe Gen3 Bring-up`; sau đó tắt nguồn hoàn toàn (**cold boot**) để về Gen2 mặc định.

Xem chi tiết nghiên cứu và checklist nghiệm thu tại [GEN3-COMPATIBILITY.md](GEN3-COMPATIBILITY.md).

## Nghiệm thu phần cứng

`Hardware Acceptance: Pending` — Các bài kiểm tra CI, unit test và mock offline không thay thế kiểm thử trên CMP 30HX / CMP 40HX vật lý (Cold Boot, Reboot, Sleep/Wake, GPU-Z dưới tải, Secure Boot, Rollback).
