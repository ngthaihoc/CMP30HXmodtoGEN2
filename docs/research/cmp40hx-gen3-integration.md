# Tích hợp CMP 40HX PCIe Gen3 x16 (Opt-in) từ `Cyridd/cmpunlocker` v3.0.0

## Nguồn gốc & Giấy phép

- Dự án thượng nguồn: [Cyridd/cmpunlocker](https://github.com/Cyridd/cmpunlocker) — release `v3.0.0` (2026-12-20, commit `00051c8`, giấy phép **MIT**).
- Báo cáo kỹ thuật gốc: `docs/research/PCIE_GEN3_CMP40HX_RESEARCH.md` (bản clone tham chiếu đặt cục bộ tại `.local/cmpunlocker`, đã gitignored).
- Bản quyền MIT cho mã được kế thừa/điều chỉnh (`rm_wire.go`, `rm_windows.go`, `rm_wire_test.go`, `gen3_reg.go`, `gen3_boot.go`, và ảnh nhị phân Rust EFI `40HXUNLK_GEN3.EFI`) thuộc về `Cyridd/cmpunlocker` và các tác giả đóng góp của dự án đó.

## Tệp tích hợp

- `windows-v3.0/tools/inst40hx/embed/40HXUNLK_GEN3.EFI` & `windows-v3.0/release/files/40HXUNLK_GEN3.EFI` (434,176 B, SHA-256: `ae14253106c704a6f467ed147aafd52da20021b42defdab4f10704c90362f055`). Giữ nguyên `40HXUNLK.EFI` C mặc định để không gây hồi quy.
- `windows-v3.0/tools/40hxcore/rm_wire.go`, `rm_windows.go`, `rm_wire_test.go`: giao tiếp escape `nvlddmkm` (`\\.\NvAdminDevice` với fallback `D3DKMTEscape`) cho `NV2080_CTRL_CMD_BUS_SET_PCIE_SPEED` (`0x20801805`), `BUS_GET_INFO_V2` (`0x20801823`), `BUS_GET_PCI_BAR_INFO` (`0x20801803`). Chỉ lọc đúng `cmp40PciDevID = 0x1F0B10DE` (CMP 40HX).
- `windows-v3.0/tools/40hxcore/gen3_reg.go`, `gen3_reg_test.go`: quản lý `RMPcieLinkSpeed = 0x5` chỉ trên khóa Class liên kết `Enum\PCI` của `VEN_10DE&DEV_1F0B` (không fallback theo tên để tránh chạm CMP 30HX / RTX 2060S / RTX 2070) và tệp `%ProgramData%\40HXUnlock\gen3_status.txt`.
- `windows-v3.0/tools/inst40hx/gen3_boot.go`, `gen3_boot_test.go`, `main.go`: các cờ CLI **opt-in, mặc định tắt**, yêu cầu xác nhận rủi ro tiếng Việt:
  - `40HXInstaller.exe -gen3-status-40hx`: chỉ đọc trạng thái link PCIe & BAR1 qua RM.
  - `40HXInstaller.exe -gen3-enable-40hx [-confirm-gen3-40hx]`: sao lưu `40HXUNLK.EFI` cũ thành `.c_bak`, triển khai `40HXUNLK_GEN3.EFI`, ghi `\EFI\40HX\GEN3.CFG = CMP40HX_GEN3_V1=1`, ghi `RMPcieLinkSpeed=0x5` và đăng ký tác vụ `40HX PCIe Gen3 Bring-up`.
  - `40HXInstaller.exe -gen3-40hx`: gọi RM chuyển Gen2 → Gen3 (single-instance, chờ `nvlddmkm`).
  - `40HXInstaller.exe -gen3-disable-40hx`: ghi `GEN3.CFG=0`, xóa `RMPcieLinkSpeed=0x5` (nếu đúng giá trị do bộ cài ghi), xóa tác vụ và khôi phục `40HXUNLK.EFI` C gốc từ `.c_bak` nếu có.
- `windows-v3.0/tools/40hxcore/uninstall_ops.go` & `windows-v3.0/tools/uninstall40x/main.go`: gỡ bỏ tác vụ `40HX PCIe Gen3 Bring-up`, `GEN3.CFG`, `.c_bak`, `gen3_status.txt` và `RMPcieLinkSpeed=0x5` khi gỡ cài đặt.

## Ranh giới an toàn & Trạng thái kiểm chứng

- **Không dùng cho CMP 30HX (`10DE:2189`):** `firmwareAllowed()` và `findGpuClassKeyByEnum()` khóa cứng chỉ `10DE:1F0B`; `WinRing0x64.sys` và `ThrottleStop.sys` được giữ nguyên cho CMP 30HX.
- **Không tự bật ở bản phát hành ổn định:** mặc định cài đặt vẫn giữ `40HXUNLK.EFI` C gốc.
- **Trạng thái kiểm chứng:** Mới kiểm tra offline/mock. Chưa nghiệm thu trên phần cứng CMP 40HX thật (VBIOS, driver, Secure Boot, reboot, sleep/wake). Thượng nguồn `Cyridd/cmpunlocker` ghi nhận thử nghiệm trên 1 card ASUS CMP 40HX 8 GB (VBIOS `90.06.67.00.06`, Windows NVIDIA `621.01`, Linux `620.70.06`).
