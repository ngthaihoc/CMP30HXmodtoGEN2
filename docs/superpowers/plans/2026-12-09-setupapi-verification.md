# Xác minh PnP: SetupAPI mock và đối chiếu Windows chỉ-đọc

## Phạm vi

- Gọi `ProductionBus.PnpResetDevice` trong test bằng các hook hàm mặc định trỏ về SetupAPI/PciRd thật; test mock thay toàn bộ điểm I/O và sleep, khôi phục bằng `t.Cleanup`, không dùng `t.Parallel`.
- Chỉ thực thi property-change khi danh sách đã duyệt hết bình thường (`ERROR_NO_MORE_ITEMS`) và có đúng một devnode khớp BDF. Không fallback sang Device ID khi BDF chưa xác minh.
- Kiểm tra lỗi đặt tham số và gọi installer của từng bước `DICS_PROPCHANGE`, `DICS_DISABLE`, `DICS_ENABLE`; không gọi installer với tham số cũ khi đặt tham số thất bại, không báo reset thành công khi disable/enable thất bại.
- Trước thay đổi trạng thái, yêu cầu devnode `DN_STARTED`. Nếu disable/enable có thể đã thay đổi một phần trạng thái rồi báo lỗi, thử enable khôi phục trước khi đóng device-info list, nhưng kết quả reset vẫn là thất bại.
- Chặn tại chính `ProductionBus.PnpResetDevice`: chỉ chấp nhận PCI ID `10DE:1F0B` (CMP 40HX); từ chối 30HX, PCI ID rỗng/không hợp lệ và GPU ngoài phạm vi. Guard Stage 2 CMP 30HX/TU116 giữ nguyên.

## Tệp liên quan

- `windows-v3.0/tools/40hxcore/link.go`: hook nội bộ, chọn duy nhất node đích, kiểm tra lỗi SetupAPI.
- `windows-v3.0/tools/40hxcore/pnp_setupapi_test.go`: mock enumeration/property/install, nhiều GPU cùng mẫu, khác function, thiếu/sai kiểu property, trùng BDF, lỗi enumeration và fallback.
- `windows-v3.0/tools/40hxcore/pnp_readonly_windows_test.go`: parser chỉ dùng trong test và phép đối chiếu SetupAPI/Registry trên Windows thật (opt-in).

## Kiểm tra đã quan sát ngày 2026-12-09

- RED trước bản vá: duplicate BDF, partial enumeration và lỗi đặt tham số/disable/enable làm test thất bại đúng lý do; GREEN sau bản vá: 22 ca mock đạt.
- Test parser cho vị trí PCI dạng text VI/EN/ZH và chuỗi resource `@System32\drivers\pci.sys,#65536;...;(bus,device,function)`: 23 ca đạt. Go review phát hiện chuỗi `NOTPCI 1, 2, 3` và biến thể sai format từng được nhận nhầm; đã tái hiện RED và sửa bằng regex neo đầy đủ, GREEN. Chuỗi ngoài định dạng hoặc giá trị ngoài miền bị từ chối, không đoán.
- Live read-only: **36 PCI node hiện diện, 36 đối chiếu, 0 thiếu/sai kiểu property, 0 thiếu Registry, 0 location không rõ**; BDF khớp ở cả 36 node.
- Toàn bộ `40hxcore`: **194 PASS, 0 FAIL, 3 SKIP** (bao gồm subtest); `inst40hx`: 45, `check40x`: 11, `aio`: 88 test đạt; `go vet ./...` cả bốn module đạt.
- Hai SKIP có sẵn chờ bằng chứng phần cứng: `TestLinkNegotiator_TU116_MMIOSequence_RMWAndDeferredKick` và `TestMMIORegWrite_ComputeValue_ZeroAndAllOnesUseFallback`. SKIP thứ ba là test live opt-in trong bộ mặc định; test đó đã chạy riêng và đạt 36/36 node.
- Năm module còn lại: `fix30hxcsm` 8, `riotcore` 32, `uninstall40x` 1, `unlockriot` 75, `vgabench` 14 test đạt; `go vet ./...` đều đạt. Tổng cộng đã kiểm tra đủ 9 module Go.
- Bộ test đích PnP/parser/Stage 2/guard TU116 chạy 3 lần với `-shuffle=on`: 189 lượt test đạt; hook được khôi phục giữa các test, không có `t.Parallel`.
- Guard trực tiếp 30HX/PCI ID không hợp lệ đã được tái hiện RED trước khi vá, GREEN sau khi giới hạn PCI ID 40HX.

## Chạy lại

Chạy trong PowerShell ở root repository:

```powershell
Push-Location windows-v3.0/tools/40hxcore
```

Mock/offline (test live mặc định SKIP):

```powershell
rtk nexus run go test -count=1 -timeout 120s ./...
```

```powershell
rtk nexus run go vet ./...
```

Chỉ phép đối chiếu Windows thật, không gọi PnP reset hoặc mở driver:

```powershell
$old = $env:CMP_SETUPAPI_READONLY; try { $env:CMP_SETUPAPI_READONLY = '1'; rtk bypass go test -count=1 -v -run '^TestWindowsSetupAPI_ReadOnlyMatchesRegistryBDF$' . } finally { $env:CMP_SETUPAPI_READONLY = $old }
```

```powershell
Pop-Location
```

## An toàn và giới hạn bằng chứng

- Phép kiểm tra live chỉ gọi `windows.SetupDiGet*`, `SetupDiEnumDeviceInfo`, giải phóng device-info list và đọc đúng khóa Registry theo **Instance ID hiện diện**. Không đọc/ghi PCI config hoặc MMIO, không mở WinRing0/ThrottleStop, không gọi `SetupDiSetClassInstallParams` hay `SetupDiCallClassInstaller`.
- Không in Instance ID/serial vào kết quả. Chỉ in số node, BDF và bộ đếm đối chiếu/bỏ qua.
- `PASS` có ít nhất một node đối chiếu; nếu không có node đủ dữ liệu thì `SKIP` nghĩa là **chưa xác minh**, không phải thành công giả.
- SetupAPI và Registry do cùng Windows PCI stack cung cấp: phép đối chiếu xác minh kiểu dữ liệu/cách giải mã BDF, không phải nguồn đo PCI độc lập.
- Chưa xác minh phản ứng của driver NVIDIA, PnP reset thật, khôi phục sau lỗi enable, PCIe Gen1→Gen2, EFI, cold boot hoặc sleep/wake trên phần cứng CMP hỗ trợ. Không rebuild executable hoặc phát hành trong lượt này.
- Không có `staticcheck`, `golangci-lint`, `govulncheck` trong PATH; chưa chạy các công cụ đó. `CGO_ENABLED=0`, chưa chạy race detector.
