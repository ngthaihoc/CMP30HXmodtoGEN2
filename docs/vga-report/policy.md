# Chính sách dữ liệu và quyền riêng tư — Thu thập báo cáo VGA

Tài liệu này mô tả phạm vi dữ liệu do `Collect_VGA_Report.bat` thu thập và cách Cloudflare Worker (`worker/vga-reports`) xử lý trước khi tạo GitHub Issue trên repository `ngthaihoc/CMP30HXmodtoGEN2`.

## 1. Dữ liệu ĐƯỢC thu thập (Allowlist cố định)

Collector chỉ đọc dữ liệu kỹ thuật theo hợp đồng [schema.json](schema.json) (hỗ trợ Schema v1 và v2):

- **Siêu dữ liệu báo cáo & chuỗi thử nghiệm:** `schema_version`, `collector_version`, `report_id` (UUID ngẫu nhiên mỗi báo cáo), `created_utc`, `experiment_id` (mặc định là UUID ngẫu nhiên dùng một lần trong RAM và **không** ghi tệp `experiment_id.txt` / `last_report_id.txt` xuống đĩa; chỉ lưu liên kết chuỗi khi người dùng chủ động bật `-KeepHistory`), `previous_report_id`, `target_bdf`, `collection_started_utc`, `collection_finished_utc`, `source_timestamps` (`pnp_utc`, `cim_utc`, `nvidia_smi_utc`, `security_utc`), `evidence_level` (`reported|observed|compared|owner_verified`), `completeness` (7 nhóm bằng chứng), `consent`.
- **Danh sách GPU (`gpus[]`, CIM `Win32_VideoController` và PnP):** địa chỉ PCIe (`bdf`), `vendor_id`, `device_id`, `subsystem_id`, `revision`, tên thiết bị (`name`), trạng thái PnP (`pnp_status`), phiên bản driver (`driver_version`), tốc độ/băng thông PCIe (`max_gen`, `current_gen`, `max_width`, `current_width`), hồ sơ nhận diện (`profile`), và thông tin driver chi tiết (`driver`: `provider`, `date`, `inf_name` chỉ giữ tên tệp không kèm đường dẫn, `service`, `problem_code`, `location_path`).
- **Thông số `nvidia-smi` cơ bản (18 trường cố định):** `name`, `driver_version`, `vbios_version`, `pci.bus_id`, `pci.device_id`, `pci.sub_device_id`, `memory.total`, `compute_cap`, `pcie.link.gen.max`, `pcie.link.gen.gpucurrent`, `pcie.link.width.max`, `pcie.link.width.current`, `temperature.gpu`, `power.draw`, `clocks.sm`, `clocks.mem`, `clocks.max.sm`, `pstate`, kèm `complete` và `missing[]`. Giá trị không hỗ trợ được ghi `unsupported` (giá trị `null`), không thay bằng `0`.
- **Thông số `nvidia-smi` mở rộng (`nvidia.extended`, 18 trường):** `power.limit`, `enforced.power.limit`, `power.default_limit`, `power.min_limit`, `power.max_limit`, `temperature.gpu.tlimit`, `temperature.memory`, `fan.speed`, `utilization.gpu`, `utilization.memory`, `memory.used`, `memory.free`, `ecc.mode.current`, `clocks_throttle_reasons.active`, `clocks_throttle_reasons.sw_power_cap`, `clocks_throttle_reasons.hw_slowdown`, `clocks_throttle_reasons.hw_thermal_slowdown`, `clocks_throttle_reasons.hw_power_brake_slowdown`, kèm `extended_missing[]`.
- **Nền tảng & Bảo mật hệ thống (chỉ đọc):** `platform` (tên CPU, hãng/mẫu bo mạch chủ, phiên bản BIOS, bản build Windows) và `security` (`boot_mode`, `secure_boot`, `hvci_running`, `test_signing` — chỉ đọc trạng thái, tuyệt đối không sửa).
- **Trạng thái công cụ mở khóa cục bộ (`legacy_status`):** chỉ đọc các trường allowlist (`present`, `source`, `status_code`, `error_code`, `speed_current`, `width_current`, `tls_target`, `device_id`, `mrrs_bytes`, `observed_utc`) từ `gen2_status.txt` / `cmp30hx_batch_status.txt` nếu có trên đĩa.
- **Cấu trúc PCIe, ASPM & ReBAR (`topology`, Phase 2/3):** chuỗi cha PnP (`upstream_chain`, `root_port`), chính sách ASPM Windows (`powercfg` cho AC/DC), `pcie_caps` (`MPS`/`MRRS`/AER/Replay từ PnP và XML `nvidia-smi`), và `rebar` (dung lượng BAR1 từ `nvidia-smi` + dải địa chỉ bộ nhớ WMI `Win32_DeviceMemoryAddress`).
- **Giám sát độ ổn định (`stability`, Phase 2/3):** các sự kiện trong cửa sổ đo từ Windows System Event Log (`Microsoft-Windows-WHEA-Logger`, `nvlddmkm`, `Display`), chỉ lưu thông tin kỹ thuật (`source`, `event_id`, `level`, `utc`, `scope`, `bdf`), không gửi nội dung mô tả thô.
- **Kiểm thử tải P2 (`load_test`, tùy chọn khi bật `-RunLoadTest`):** thực thi `vgabench` (`nvcuda.dll` từ `System32`) theo chu kỳ `idle -> load -> recovery` với ngưỡng cắt an toàn nhiệt/công suất; ghi băng thông H2D/D2H, kết quả FP32 SAXPY và tối đa 120 mẫu time-series (bản đầy đủ lưu cục bộ trong ZIP).
- **Đối chứng chuỗi thử nghiệm (`comparison`, tùy chọn khi bật `-KeepHistory`):** so sánh cặp trước/sau cục bộ cùng `experiment_id` (`intentional_changes`, `confounders`, `deltas`).
- **Chi tiết lỗi đính kèm (`error_report`, tùy chọn khi người dùng chọn gửi báo cáo lỗi từ màn hình thông báo lỗi):** tên/phiên bản công cụ (`tool_name`, `tool_version`), chế độ chạy (`mode`), ngôn ngữ hiển thị (`lang`: `vi|en|zh`), mã phiên (`session_id`), thời điểm lỗi (`occurred_utc`), bước lỗi (`failed_step`), mã trạng thái/lỗi (`status_code`, `error_code`), mã thoát (`exit_code`), thông báo lỗi gốc đã lọc PII (`raw_error`), danh sách trích đoạn log liên quan đã lọc PII (`excerpts[]`: tên nguồn, trạng thái khớp phiên `verified|historical`, cờ rút gọn `truncated`, nội dung tối đa 4.000 ký tự) và danh sách nguồn thiếu/không áp dụng (`missing_sources[]`). Gói `.zip` đầy đủ chỉ lưu cục bộ trên máy người dùng.
- **Ngữ cảnh do người dùng nhập (`context`):** trạng thái mod (`stock|modded|unknown`), loại can thiệp (`mod_type`: `none|driver|efi|vbios|strap|software_aio|multi|unknown`), dùng riser hay cắm trực tiếp, loại khe PCIe, giai đoạn (`before_unlock|after_unlock|troubleshooting|baseline|unknown`), ghi chú tùy chọn (tối đa 500 ký tự).

## 2. Dữ liệu KHÔNG thu thập

Công cụ tuyệt đối không thu thập và có bộ lọc PII đệ quy ở cả hai phía (client `Remove-Pii` + `Redact-ReportObject` trước mọi thao tác lưu/gửi, và Worker `findPii`):

- Tên người dùng Windows, tên máy (`hostname`), biến môi trường cá nhân.
- Đường dẫn thư mục cá nhân (`C:\Users\...`, `/home/...`, đường dẫn mạng UNC).
- Địa chỉ IP (IPv4 và IPv6), địa chỉ MAC, danh sách tiến trình đang chạy.
- Số serial bo mạch chủ/GPU hoặc UUID phần cứng GPU (`GPU-...`).
- Không băm hay gửi bất kỳ định danh cá nhân/phần cứng nêu trên trong JSON báo cáo.

## 3. Tính công khai của GitHub Issue

- Mặc định khi mở `Collect_VGA_Report.bat`, công cụ chỉ hỏi 1 lựa chọn cuối: chọn `[1]` (hoặc chạy với `-SaveOnly`) để lưu cục bộ **offline 100%** không kết nối Internet; chỉ khi bạn chủ động chọn `[2]` mới gửi báo cáo lên máy chủ Worker (mã nguồn mở công khai tại `worker/vga-reports/src/index.js`).
- Khi các công cụ Windows (`UnlockAIO`, `40HXInstaller`, `40HXCheck`, `Setup_CMP30HX_WindowsAIO.bat`) gặp lỗi ở chế độ tương tác, hộp thoại hiển thị rõ nơi nhận và nội dung sẽ công khai với 3 lựa chọn: **Gửi báo cáo lỗi** (hiệu lực đúng 1 báo cáo kèm `error_report`), **Chỉ lưu trên máy** (`-SaveOnly`, 0 kết nối mạng), hoặc **Bỏ qua** (đóng hộp thoại tương đương Bỏ qua, 0 kết nối mạng). Các tác vụ chạy nền `SYSTEM` hoặc chế độ im lặng **tuyệt đối không tự gửi**, chỉ ghi nhận lỗi cục bộ để hỏi ở lần mở giao diện tiếp theo.
- Mọi báo cáo gửi lên đều tạo thành **GitHub Issue công khai** kèm nhãn `vga-report`, `hardware-sample`, `unverified`.
- Trước khi lưu hoặc gửi, `Collect_VGA_Report.bat` chạy lọc PII đệ quy (`Redact-ReportObject`), hiển thị bản tóm tắt, tên máy chủ đích và chỉ gửi khi bạn chọn `[2]`.
- Báo cáo chỉ phản ánh thông số đọc được tại thời điểm chạy, **không phải bằng chứng mở khóa phần cứng thành công** và không thay thế kiểm chứng trên tải thực tế.

## 4. Địa chỉ IP, hạ tầng Cloudflare và nhật ký (Logs)

- Khi gửi qua HTTPS tới `*.workers.dev`, hạ tầng mạng của Cloudflare nhìn thấy địa chỉ IP kết nối theo cơ chế mạng chuẩn.
- **Trong mã nguồn Worker:** Worker **không ghi log** nội dung báo cáo và **không ghi log** địa chỉ IP gốc. Địa chỉ IP kết nối chỉ được băm theo ngày bằng khóa muối bí mật (`HMAC-SHA256(IP_SALT, "<ngày-UTC>:<ip>")`) để kiểm soát hạn mức trong Cloudflare KV với TTL tự hết hạn sau **2 ngày (172.800 giây)**. Thiếu/trống muối hoặc thiếu binding KV thì từ chối `503` trước khi truy cập KV, không dùng muối mặc định công khai.
- **Thời hạn giữ log của Cloudflare:** Theo tài liệu chính thức của Cloudflare Workers Logs / Observability (kiểm chứng ngày 2026-11-21), gói miễn phí lưu nhật ký sự kiện Worker tối đa **3 ngày** (tối đa 200.000 log events/ngày) theo cấu hình cũ và **7 ngày** (hạn mức nạp 0,5 GB/ngày) theo cơ chế Observability mới áp dụng từ 01/12/2026, **khi bật Workers Logs**. Dự án khuyến nghị giữ Workers Observability/Logs ở trạng thái tắt trong vận hành bình thường, chỉ bật tạm thời khi chẩn đoán lỗi.

## 5. Giới hạn hệ thống và bảo vệ chống lạm dụng

- Kích thước payload JSON tối đa: **2 MiB**.
- Số GPU tối đa mỗi báo cáo: **16**; chuỗi tối đa **500** ký tự; nội dung Issue tối đa **60.000** ký tự (kèm marker).
- Hạn mức mặc định: **10 yêu cầu mới hợp lệ/IP/ngày** (`IP_LIMIT`), **200 yêu cầu mới hợp lệ/ngày** (`DAILY_CAP`); tính trước khi gọi GitHub nên lỗi GitHub vẫn tiêu thụ quota. Chữ ký sai, JSON/schema sai và PII không tiêu thụ quota. Báo cáo trùng đã lưu được trả cùng URL mà không tăng quota.
- Các hạn mức và chống trùng trên KV là **gần đúng** giữa nhiều isolate, không phải bảo đảm nguyên tử toàn hệ thống. Hai yêu cầu đồng thời cùng ID hoặc gửi lại sau lỗi lưu chống trùng có thể tạo Issue trùng. Giới hạn ghi cùng khóa của KV có thể khiến Worker trả `503`; BAT giữ ZIP và `.pending.json`. Xem [runbook](runbook.md) để biết giới hạn và cách xử lý.
- Khi phát hiện spam hoặc lạm dụng khóa ký công khai trong BAT, chủ dự án thu hồi `key_id` cũ (xem [runbook](runbook.md)); bản BAT cũ nhận `401` tới khi cập nhật. Khóa này không xác thực danh tính người gửi và không ngăn được người chủ động tạo yêu cầu hợp lệ. Khi bị chặn nhầm, người dùng có thể gửi qua Issue Form thủ công.

## 6. Quy trình yêu cầu xóa báo cáo

- Worker không lưu bản sao nội dung báo cáo; khóa chống trùng `r:<report_id>` chứa mã băm SHA-256 của body, URL/số Issue và thời gian tạo. Khóa này không có TTL; dữ liệu quota hết hạn sau 2 ngày.
- Nếu bạn muốn xóa báo cáo đã đăng, hãy mở yêu cầu (hoặc bình luận trực tiếp trên issue) nêu rõ **số Issue** hoặc **`report_id`** để chủ repository đóng/xóa Issue tương ứng.
- **Lưu ý trung thực:** GitHub Issue là công khai; sau khi xuất bản, chủ dự án không thể bảo đảm xóa được mọi bản sao do bộ máy tìm kiếm, fork hoặc bên thứ ba đã lưu trữ trước thời điểm xóa.
