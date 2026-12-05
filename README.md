<p align="right">
  <b>Ngôn ngữ:</b>
  <b>Tiếng Việt</b> |
  <a href="README_EN.md">English</a> |
  <a href="README_ZH.md">简体中文</a>
</p>

# <img src="https://api.iconify.design/carbon/chip.svg?color=%2310b981" width="32" height="32" align="center" /> Mở Khóa NVIDIA CMP 30HX & 40HX (PCIe Gen2 x16 & Riot Vanguard)

[![GitHub Repo](https://img.shields.io/badge/GitHub-ngthaihoc%2FCMP30HXmodtoGEN2-181717?logo=github&logoColor=white)](https://github.com/ngthaihoc/CMP30HXmodtoGEN2)
[![Release](https://img.shields.io/badge/Release-v3.2.0-10b981?logo=github&logoColor=white)](https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases/tag/v3.2.0)
[![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Linux-0078D6?logo=linux&logoColor=white)](https://kernel.org)
[![GPU](https://img.shields.io/badge/NVIDIA-TU116%20%26%20TU106-76B900?logo=nvidia&logoColor=white)](https://nvidia.com)
[![PCIe](https://img.shields.io/badge/PCIe-Gen2%20x16%20(~6.4%20GB%2Fs)-orange)](https://pcisig.com)
[![Test Signing](https://img.shields.io/badge/Test%20Signing-T%E1%BA%AFt%20(An%20to%C3%A0n)-success)](#)
[![Control Center](https://img.shields.io/badge/Control%20Center-Desktop%20%26%20Web-blue?logo=windows&logoColor=white)](#windows-setup)

<p align="center">
  <a href="#hardware-support">So sánh phần cứng</a> ·
  <a href="#preparation">1. Chuẩn bị</a> ·
  <a href="#windows-setup">2. Windows</a> ·
  <a href="#riot-optimization">3. Riot & 3D</a> ·
  <a href="#linux-setup">4. Linux</a> ·
  <a href="#verification">5. Kiểm tra</a> ·
  <a href="#utilities">6. Tiện ích</a> ·
  <a href="#troubleshooting">7. Xử lý sự cố</a> ·
  <a href="#uninstall">8. Gỡ cài đặt</a> ·
  <a href="#vga-report">9. Báo cáo VGA</a>
</p>

Giải pháp mở khóa băng thông **PCIe Gen2 x16 (~6.4 GB/s)** và tối ưu hóa hiển thị đồ họa chuyên dụng cho dòng card **NVIDIA CMP 30HX (nhân TU116)** và **CMP 40HX (nhân TU106)** trên Windows 10/11 x64 và Linux.

- **Cài đặt 1-chạm**: Hỗ trợ CMP Control Center (ứng dụng desktop Wails v2 hoặc giao diện web cục bộ) và script tự động hoàn toàn.
- **Tương thích mọi driver**: Hoạt động với driver NVIDIA chính thức, driver desktop mod hoặc các nhánh driver 5xx/6xx.
- **Tối ưu chơi game Riot & Anti-Cheat**: Giữ `Test Signing` ở trạng thái tắt thông qua cơ chế dọn driver tạm thời trên CMP 30HX (hoặc ký số EFI nạp vào Secure Boot `db` qua `UnlockRiotGame.exe` trên CMP 40HX), định tuyến đồ họa DirectX qua `DirectXUserGlobalSettings`, và sửa lỗi khởi tạo hiển thị trong Liên Minh Huyền Thoại; mức độ tương thích anti-cheat phụ thuộc vào chữ ký driver NVIDIA và chính sách bảo mật Windows đang cài đặt.
- **Không can thiệp BIOS (CMP 30HX)**: Mở khóa an toàn qua BAR0 MMIO trong Windows/Linux, không cần flash VBIOS hay BIOS bo mạch chủ.
- **Mở khóa MRRS 512B**: Nâng Max Read Request Size lên 512 Bytes để đạt thông lượng DMA tối đa ~6.4 GB/s.

> [!TIP]
> **Ủng hộ tác giả (Donate)**
>
> Dự án do tác giả phát triển từ thời sinh viên và chia sẻ hoàn toàn miễn phí cho cộng đồng. Nếu công cụ giúp ích cho bạn, hãy gửi một chút ủng hộ để tiếp thêm động lực phát triển nhé! Cảm ơn mọi người rất nhiều! ❤️
>
> <p align="center">
>   <img src="assets/donate_momo.jpg" alt="Donate MoMo VietQR - NGUYEN THAI HOC" width="220" style="border-radius: 12px;" />
> </p>
>
> - **Chủ tài khoản**: NGUYEN THAI HOC (MoMo / VietQR)
> - **GitHub Repository**: [https://github.com/ngthaihoc/CMP30HXmodtoGEN2](https://github.com/ngthaihoc/CMP30HXmodtoGEN2)

---

<a id="hardware-support"></a>
## <img src="https://api.iconify.design/lucide/cpu.svg?color=%2310b981" width="22" height="22" align="center" /> So sánh khả năng hỗ trợ phần cứng

| Tính năng | CMP 30HX (`10DE:2189`, TU116) | CMP 40HX (`10DE:1F0B`, TU106) |
|---|---|---|
| **Mục tiêu PCIe của công cụ** | Gen2 x16 (~6.4 GB/s, MRRS 512B) | Gen2 x16 (~6.4 GB/s, MRRS 512B) |
| **Cơ chế mở khóa PCIe** | BAR0 MMIO runtime (Windows / Linux) | UEFI Loader (`40HXUNLK.EFI`) + GSP (`EnableGpuFirmware=1`) + OS Gen2 bring-up |
| **Yêu cầu BIOS / Phân vùng** | UEFI hoặc CSM đều chạy được (không flash BIOS / không nạp EFI) | Bắt buộc `UEFI + GPT`, `Above 4G Decoding = Enabled`, `CSM = Disabled` |
| **Tensor Core Compute** | Không có trên kiến trúc TU116 | Có hỗ trợ (`SS0=0x88888888`, ~50 TFLOPS FP16 khi mở qua EFI) |
| **Riot Vanguard / Secure Boot** | Mở khóa trực tiếp trong OS, giữ nguyên Secure Boot bật | Ký `40HXUNLK.EFI` qua `UnlockRiotGame.exe` và nạp `CMP40HX_Key.cer` vào Secure Boot `db` (Custom Mode) |
| **DirectX Global Router** | Tự động điều hướng ứng dụng 3D sang card CMP (`HighPerfAdapter`) | Tự động điều hướng ứng dụng 3D sang card CMP (`HighPerfAdapter`) |

Trên mẫu TU116 đã thử, tốc độ đích đọc lại vẫn là Gen2 sau yêu cầu Gen3. Nguyên nhân phần cứng của quan sát này chưa được xác định.

> [!WARNING]
> **Ranh giới an toàn phần cứng & kiểm chứng:**
> - **Không** nạp `40HXUNLK.EFI`, không bật GSP (`EnableGpuFirmware=1`), và không dùng link-disable, hard fallback hay PnP reset trên **CMP 30HX (`10DE:2189`)**.
> - Các bộ kiểm thử CI/mock tự động và kiểm tra đối chứng trên RTX 2070 đều đạt; nghiệm thu đầy đủ trên card CMP 30HX / CMP 40HX vật lý, driver mod, boot EFI và chu kỳ reboot/sleep cần được xác minh dưới tải trên máy đích.

---

<a id="preparation"></a>
## <img src="https://api.iconify.design/lucide/download.svg?color=%230284c7" width="22" height="22" align="center" /> 1. Chuẩn bị

**Yêu cầu phần cứng & hệ thống:**

- Card **CMP 30HX / 40HX** đã mod hàn trở nhận đủ lane PCIe x16 (nếu muốn chạy đủ băng thông x16), cắm vào khe PCIe x16 nối trực tiếp CPU.
- Cổng xuất hình cắm vào iGPU (CPU có card onboard) hoặc card đồ họa xuất hình phụ.
- Đã cài đặt driver NVIDIA ổn định (card hiển thị không bị lỗi Code 43 hay dấu chấm than vàng trong Device Manager).

**Tải bộ công cụ:**

Tải gói **`CMP-Unlock-v3.2.0.zip`** tại [GitHub Releases](https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases) (hoặc bấm **Code -> Download ZIP**), sau đó giải nén ra thư mục cố định (ví dụ: `D:\CMP-Unlock`).

---

<a id="windows-setup"></a>
## <img src="https://api.iconify.design/lucide/terminal.svg?color=%2310b981" width="22" height="22" align="center" /> 2. Cài đặt trên Windows

### 2.1 Giao diện CMP Control Center (Desktop & Web GUI)

> **Thao tác nhanh**: Nhấp đúp vào `Launch_WebUI.bat` (tự động xin quyền Administrator qua UAC).

Launcher ưu tiên mở ứng dụng desktop Wails v2 `windows-v3.0\release\UnlockAIO.exe`. Nếu thiếu tệp này, launcher khởi chạy giao diện web cục bộ từ `windows-v3.0\release\40HXInstaller.exe -web` và tự mở trình duyệt tại địa chỉ hiển thị.

### 2.2 Script tự động trọn gói cho CMP 30HX (`10DE:2189`)

> Nhấp chuột phải vào `Setup_CMP30HX_WindowsAIO.bat` -> **Run as administrator** (hỗ trợ menu tương tác hoặc các cờ `-install`, `-preflight`, `-cleantasks`, `-uninstall`).

1. Kiểm tra card, các tệp cài đặt và trạng thái driver NVIDIA.
2. Sao chép tệp runtime vào `%ProgramFiles%\40HXUnlock`, cấu hình PCIe Gen2 + MRRS 512B, kiểm tra `STATUS_CODE=GEN2_SUCCESS` và xác minh Gen2 x16 dưới tải.
3. Đăng ký tác vụ `CMP30HX_Batch_Gen2_Unlock` trong Task Scheduler để tự kích hoạt khi khởi động và đăng nhập Windows. Bộ cài báo lỗi nếu driver bị chặn hoặc không đăng ký được tác vụ.

### 2.3 Bộ cài chuyên dụng cho CMP 40HX (`10DE:1F0B`)

1. Cấu hình BIOS trước khi cài: ổ đĩa chuẩn `UEFI + GPT` (dùng `mbr2gpt` nếu đang ở Legacy MBR), bật `Above 4G Decoding = Enabled`, tắt `CSM = Disabled`, `Fast Boot = Disabled`, và tắt `Secure Boot = Disabled` (hoặc nạp chứng chỉ tùy chỉnh ở Mục 3 cho Windows 11 Vanguard).
2. Chạy `windows-v3.0\release\40HXInstaller.exe` với quyền Administrator để bật GSP (`EnableGpuFirmware=1`), triển khai `40HXUNLK.EFI` vào phân vùng ESP (`\EFI\40HX\40HXUNLK.EFI` + đường dẫn dự phòng), đăng ký tác vụ Gen2 khi đăng nhập, tắt Fast Startup / PCIe ASPM, rồi khởi động lại máy.
3. Tham khảo hướng dẫn chi tiết theo từng bước tại [hướng dẫn phát hành Windows](windows-v3.0/release/README.md) và [tài liệu kỹ thuật Windows](windows-v3.0/README.md).

---

<a id="riot-optimization"></a>
## <img src="https://api.iconify.design/lucide/gamepad-2.svg?color=%23ec4899" width="22" height="22" align="center" /> 3. Tối ưu chơi game Riot & Game 3D (`UnlockRiotGame.exe`)

Nếu bạn chơi **Liên Minh Huyền Thoại (LoL), Đấu Trường Chân Lý (TFT), Valorant** hoặc các tựa game 3D khác:

Mở `windows-v3.0\release\UnlockRiotGame.exe` (quyền Administrator) và bấm nút **`⚡ Tối ưu cấu hình đồ họa Riot Games`**. Chương trình sẽ hiển thị hộp thoại xác nhận vì thao tác này thay đổi cấu hình bảo mật/khởi động và Registry Windows (trên dòng lệnh CLI, `-silent -optimize` yêu cầu `-confirm-riot` hoặc `-y`; dùng `-json-status` để kiểm tra trạng thái ở chế độ chỉ đọc).

Các chức năng chính:
- **Tự nhận diện GPU xuất hình & GPU render (MSHybrid)**: Quét màn hình đang cắm để gán Display Host (`EnableMsHybrid=2`), đồng thời gán CMP làm Render 3D dGPU (`EnableMsHybrid=1`, `CASO=1`, `FeatureScore=0xD1`), giữ nguyên cấu hình DirectX của các ứng dụng không dùng CMP.
- **DirectX Global Router**: Đăng ký Hardware ID của CMP vào `DirectXUserGlobalSettings` (`HighPerfAdapter`) để game 3D tự động chạy trên card CMP mà không cần thêm thủ công từng file `.exe` trong Windows Graphics Settings.
- **Sửa lỗi khởi tạo đồ họa LMHT (`game.cfg`)**: Quét thư mục cài đặt LoL (Riot / VNG) và cấu hình `WindowMode=2`, `BorderlessWindow=1`, `PreferDX9LegacyMode=0`, `DX11Support=1`.
- **Ký số EFI cho CMP 40HX trên Windows 11**: Tạo chứng chỉ X.509 cục bộ (`CMP40HX_Key.cer`), ký Authenticode cho `40HXUNLK.EFI`, và hướng dẫn nạp chứng chỉ vào BIOS Secure Boot `db` (Custom Mode).

---

<a id="linux-setup"></a>
## <img src="https://api.iconify.design/lucide/monitor.svg?color=%2310b981" width="22" height="22" align="center" /> 4. Cài đặt trên Linux

```bash
chmod +x Setup_CMP30HX_LinuxAIO.sh
sudo ./Setup_CMP30HX_LinuxAIO.sh
```

Script Linux dành cho **CMP 30HX (`10DE:2189`)**, cấu hình PCIe Gen2 x16 và MRRS tối thiểu 512 byte qua `linux-mmio/mmio_injector` kèm kiểm tra ghi/đọc lại (readback). Nếu có card không đạt kiểm tra, script áp dụng cơ chế fail-closed và bỏ qua bước cài dịch vụ systemd / sleep hook. Xác minh tốc độ dưới tải sau khi khởi động lại và sau khi đánh thức máy.

| Lệnh | Chức năng |
|---|---|
| `sudo ./Setup_CMP30HX_LinuxAIO.sh --status` | Xem trạng thái link hiện tại và thông số MRRS |
| `sudo ./Setup_CMP30HX_LinuxAIO.sh --uninstall` | Gỡ bỏ dịch vụ systemd và sleep hook |
| `./Setup_CMP30HX_LinuxAIO.sh -test --no-root` | Chạy thử nghiệm mô phỏng không cần card vật lý |

---

<a id="verification"></a>
## <img src="https://api.iconify.design/lucide/check-circle.svg?color=%2306b6d4" width="22" height="22" align="center" /> 5. Kiểm tra kết quả

Sau khi cài đặt xong, kiểm tra hiệu năng bằng các công cụ sau:

| Công cụ | Vị trí / Lệnh kiểm tra | Kết quả chuẩn |
|---|---|---|
| **GPU-Z** hoặc `windows-v3.0\release\40HXCheck.exe` | Mục **Bus Interface** (dưới tải 3D/compute) | `PCIe x16 2.0 @ x16 2.0` (40HX thêm `SS0=0x88888888`) |
| **AIDA64** (`Tools -> GPGPU Benchmark`) | Dòng **Memory Read / Memory Copy** | **6.3 - 6.4 GB/s** |
| **`Collect_VGA_Report.bat -RunLoadTest`** | Chạy `vgabench.exe` qua `nvcuda.dll` | Đo băng thông pinned H2D / D2H và kiểm tra FP32 |
| **`windows-v3.0\release\OpenCL.exe`** | Chỉ dành cho CMP 40HX | Xác minh năng lực compute (~50 TFLOPS FP16 so với ~8T khi khóa) |

> [!NOTE]
> Nếu AIDA64 chỉ đạt ~2.5 GB/s dù GPU-Z báo Gen2 x16, thông số MRRS đang bị kẹp ở mức mặc định 128 Bytes. Chạy `windows-v3.0\release\40HXInstaller.exe -gen2-30hx` để kích hoạt lại MRRS 512B.

---

<a id="utilities"></a>
## <img src="https://api.iconify.design/lucide/wrench.svg?color=%23f59e0b" width="22" height="22" align="center" /> 6. Tiện ích bổ sung

- **`Fix_CMP30HX_CSM_Error43.bat`** (`-fix`, `-scan`, `-gpuz`): Sửa lỗi Code 43, xung đột tài nguyên CSM khi bo mạch chủ không chạy UEFI thuần, và lỗi hiển thị trên GPU-Z.
- **`Setup_ReBar_CMP30HX.bat`** (`-install`, `-status`, `-uninstall`): Cấu hình Resizable BAR và profile driver Turing (`NvStrapsReBar` / `nvidiaProfileInspector`) cho card CMP.
- **`windows-v3.0\release\make_usb_efi.bat`** (`/restore`): Tạo USB boot dự phòng định dạng FAT32 chứa `40HXUNLK.EFI` cho các bo mạch chủ CMP 40HX bỏ qua mục boot BCD.

---

<a id="troubleshooting"></a>
## <img src="https://api.iconify.design/lucide/help-circle.svg?color=%23f43f5e" width="22" height="22" align="center" /> 7. Xử lý sự cố thường gặp (Troubleshooting)

| Hiện tượng | Nguyên nhân | Hướng giải quyết |
|---|---|---|
| **Kẹt ở Gen1 (GPU TLS=Gen1, Root TLS=Gen2)** | Driver khởi tạo lại GPU, hệ điều hành chặn driver truy cập phần cứng hoặc khe cắm/riser có vấn đề | Giữ card ở trạng thái bật trong Device Manager. Dùng `Setup_CMP30HX_WindowsAIO.bat -preflight` để kiểm tra nhận diện card và xem thông tin chẩn đoán khi bộ cài báo lỗi driver. |
| **Mất kích hoạt Gen2 sau khi khởi động lại máy** | Tác vụ khởi động chạy lỗi, chưa đăng ký hoặc driver thay đổi trạng thái card | Kiểm tra `CMP30HX_Batch_Gen2_Unlock` trong Task Scheduler và đối chiếu kết quả chẩn đoán sau khi đăng nhập. |
| **Bị tụt về Gen1 x16 khi card ở chế độ rảnh (Idle)** | Cơ chế tiết kiệm điện có thể giảm tốc độ liên kết khi GPU nhàn rỗi | Đối chiếu tốc độ đích (TLS) và kiểm tra tốc độ, chiều rộng liên kết dưới tải. |
| **GPU-Z báo Gen2 x16 nhưng AIDA64 chỉ đạt ~2.5 GB/s** | Giá trị Max Read Request Size (MRRS) của card bị kẹp ở 128 Bytes mặc định | Chạy lệnh `windows-v3.0\release\40HXInstaller.exe -gen2-30hx` để nâng MRRS lên 512 Bytes và nạp lại hàng đợi DMA. |
| **Không nhận diện được GPU / Mã lỗi 43** | Mối hàn trở mod lane x16 chưa tiếp xúc tốt hoặc card chưa nhận driver | 1. Kiểm tra lại mối hàn trở trên card.<br>2. Chạy `Fix_CMP30HX_CSM_Error43.bat` nếu bo mạch chủ đang bật chế độ CSM.<br>3. Cài lại driver NVIDIA (dùng DDU gỡ sạch driver cũ rồi cài bản mới nhất). |
| **Đã thử mọi cách fix vẫn không được** | Driver NVIDIA bị xung đột cấu hình, profile registry lưu đè hoặc service driver lỗi | Gỡ sạch driver cũ bằng **DDU (Display Driver Uninstaller)** trong Safe Mode rồi tiến hành cài đặt lại driver. |
| **Lỗi "Không thể khởi động thiết bị đồ họa" / màn hình đen khi vào LMHT (LoL)** | Xung đột chế độ toàn màn hình độc quyền trên card không có cổng xuất hình | Dùng tính năng tối ưu ở Mục 3 để cấu hình chế độ cửa sổ không viền và DirectX 11 trong `game.cfg`. |
| **Game 3D không nhận card CMP, chỉ chạy bằng card onboard (iGPU)** | Windows chưa cấu hình định tuyến đồ họa toàn cục cho ứng dụng DirectX | Chạy `UnlockRiotGame.exe` và bấm **`⚡ Tối ưu cấu hình đồ họa Riot Games`**. Công cụ sẽ tự gán Hardware ID của CMP vào `DirectXUserGlobalSettings` (`HighPerfAdapter`) để định tuyến game 3D sang card CMP. |
| **Vanguard hoặc Windows chặn driver / báo lỗi chữ ký** | Chính sách bảo mật hoặc chữ ký driver chưa được Windows tin cậy | Kiểm tra trạng thái chữ ký driver và thông báo lỗi của Windows trước khi xác nhận thay đổi. |

---

<a id="uninstall"></a>
## <img src="https://api.iconify.design/lucide/trash-2.svg?color=%23ef4444" width="22" height="22" align="center" /> 8. Gỡ cài đặt

| Hệ điều hành / Thành phần | Phương thức gỡ |
|---|---|
| **Windows (CMP 30HX cài bằng batch)** | Chạy `Setup_CMP30HX_WindowsAIO.bat -uninstall` (dùng `-cleantasks` nếu chỉ cần dọn tác vụ và mục tự khởi động) |
| **Windows (CMP 30HX Resizable BAR)** | Chạy `Setup_ReBar_CMP30HX.bat -uninstall` |
| **Windows (CMP 40HX cài bằng 40HXInstaller)** | Mở `windows-v3.0\release\40HXUninstaller.exe` (hoặc `40HXInstaller.exe -uninstall`) với quyền Administrator |
| **Linux (CMP 30HX)** | Chạy `sudo ./Setup_CMP30HX_LinuxAIO.sh --uninstall` |

Luồng Linux gỡ dịch vụ systemd, sleep hook và các tệp đã cài. Với bộ cài CMP 40HX, xem [phạm vi gỡ và hoàn nguyên](windows-v3.0/release/README.md#8-gỡ-cài-đặt-và-hoàn-nguyên).

---

<a id="vga-report"></a>
## <img src="https://api.iconify.design/lucide/file-text.svg?color=%230ea5e9" width="22" height="22" align="center" /> 9. Gửi báo cáo chẩn đoán VGA (`Collect_VGA_Report.bat`)

Để hỗ trợ kiểm tra lỗi nhận card, tốc độ liên kết PCIe và dữ liệu phần cứng trên nhiều cấu hình máy khác nhau, dự án cung cấp công cụ chỉ đọc `Collect_VGA_Report.bat` (`v1.1.0`, Schema v2 — chạy không cần quyền Administrator, không sửa Registry, MMIO hay tác vụ hệ thống).

- **Thao tác tối giản (1 bước):** khi mở `Collect_VGA_Report.bat`, công cụ tự quét GPU (`CMP 30HX`, `CMP 40HX`, `P106-100/090`, `Tesla P100` và card đối chứng), cấu trúc PCIe Root Port / ASPM / BAR1, trạng thái bảo mật boot/driver và sự kiện `WHEA-Logger` / `nvlddmkm` / `Display`, lọc thông tin cá nhân đệ quy (`Redact-ReportObject`), hiển thị bản tóm tắt tiếng Việt và hỏi **1 lựa chọn cuối**: `[1] Chỉ lưu báo cáo cục bộ (Offline 100%)`, `[2] Gửi lên GitHub Issue`, hoặc `[3] Thoát`.
- **Các cờ dòng lệnh hữu ích:**
  - `Collect_VGA_Report.bat -SaveOnly`: Lưu báo cáo cục bộ (**100% offline**, không kết nối Internet).
  - `Collect_VGA_Report.bat -RunLoadTest`: Chạy `windows-v3.0\release\vgabench.exe` (`System32\nvcuda.dll`, không cần CUDA Toolkit) qua chu kỳ `idle -> load -> recovery` để đo băng thông pinned H2D/D2H và FP32 SAXPY (`evidence_level=observed`).
  - `Collect_VGA_Report.bat -RunLoadTest -KeepHistory -DetailedContext`: Liên kết cặp đo trước/sau cục bộ để tính độ chênh lệch (`evidence_level=compared`).
  - `Collect_VGA_Report.bat -SelectGpu` hoặc `-TargetBdf <BDF>`: Chọn card mục tiêu trên hệ thống nhiều GPU.
  - `Collect_VGA_Report.bat -FailureSession <file.json> [-ErrorActionChoice send|save|skip] [-Lang vi|en|zh]` hoặc `-ResendPending <file.pending.json>`: Đóng gói phiên lỗi từ bộ cài/kiểm tra hoặc gửi lại tệp đang chờ với cùng `report_id`.
- **Luồng hỏi khi gặp lỗi (Việt / Anh / Trung):** Khi `UnlockAIO.exe`, `40HXInstaller.exe`, `40HXCheck.exe` hoặc `Setup_CMP30HX_WindowsAIO.bat` gặp lỗi tương tác, hộp thoại hỏi theo 3 lựa chọn (`Gửi báo cáo lỗi`, `Chỉ lưu trên máy`, `Bỏ qua`). Tác vụ nền/SYSTEM (`-silent`) ghi `pending_prompt.json` để hỏi ở lần mở giao diện tiếp theo. Nếu chọn gửi mà mất mạng/503, người dùng có thể bấm thử gửi lại đúng bản chờ `.pending.json`.
- **Bảo vệ quyền riêng tư & mã nguồn mở:**
  - Mặc định công cụ **không lưu** tệp theo dõi phiên (`experiment_id.txt` / `last_report_id.txt`); mỗi lần chạy dùng UUID ngẫu nhiên một lần (chỉ lưu lịch sử khi bật `-KeepHistory`).
  - Tệp xuất cục bộ nằm trong thư mục `vga-reports-out\` cạnh `Collect_VGA_Report.bat`, gồm `.json`, `-summary.txt`, `-manifest.json` và `.zip` (chứa `report.json`, `summary.txt`, `manifest.json` và `logs/*` đã lọc PII; tệp `.zip` chỉ giữ cục bộ, không tải lên máy chủ).
  - Khi gửi kèm phiên lỗi, báo cáo chỉ đính kèm phần `error_report` (mã lỗi, bước lỗi và đoạn trích log đã lọc PII `<= 4000` ký tự); toàn bộ tệp log đầy đủ chỉ nằm trong `.zip` cục bộ.
  - Mã nguồn máy chủ tiếp nhận được công khai tại [worker/vga-reports/src/index.js](worker/vga-reports/src/index.js); chuỗi `$script:SigningKey` trong BAT là khóa định danh client công khai chống spam (có thể đổi thành `REPLACE_WITH_DISABLED` để khóa gửi mạng cứng).
  - Chọn `[2]` sẽ tạo **GitHub Issue công khai** trên repository đích; thông số thu thập phản ánh trạng thái tại thời điểm đo và **không phải bằng chứng mở khóa thành công**. Xem chi tiết trường dữ liệu và cách yêu cầu xóa issue tại [docs/vga-report/policy.md](docs/vga-report/policy.md).

---

## <img src="https://api.iconify.design/lucide/heart.svg?color=%23f43f5e" width="22" height="22" align="center" /> Lời cảm ơn

Dự án lấy cảm hứng từ các công trình nghiên cứu ban đầu của cộng đồng **CMP40HX-Unlock**. Nếu công cụ này hữu ích cho bạn, hãy nhấn **Star** trên kho lưu trữ GitHub để ủng hộ tác giả nhé!
