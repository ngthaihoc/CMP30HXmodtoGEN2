# Kế hoạch triển khai thông báo phiên bản mới cho CMP Unlock AIO

**Trạng thái** — Đề xuất cho giao diện Windows AIO (Wails và web dự phòng). Chưa triển khai.

## Người dùng sẽ thấy gì?

Khi có bản phù hợp mới hơn, hiển thị một thanh thông báo dưới tiêu đề. Ví dụ khi người dùng đang chạy `v3.5.0-rc1` và bản chính thức cùng phiên bản đã phát hành:

> **Đã có CMP Unlock v3.5.0.** Bạn đang dùng v3.5.0-rc1.
>
> **Nếu phiên bản hiện tại đang hoạt động ổn định, bạn nên tiếp tục sử dụng.** Bạn không cần cập nhật.
>
> **Tiếp tục dùng bản hiện tại** · Xem thay đổi

- Luôn hiển thị lời khuyên cùng số phiên bản. Với RC, dùng tiêu đề **Đã có bản thử nghiệm CMP Unlock {version}.**
- **Tiếp tục dùng bản hiện tại** đóng thông báo và ghi nhớ phiên bản đã bỏ qua theo từng người dùng. Không nhắc lại bản đó khi mở lại ứng dụng. Một phiên bản cao hơn vẫn được thông báo.
- **Xem thay đổi** chỉ mở trang phát hành chính thức của đúng phiên bản trong trình duyệt khi người dùng bấm. Không tự tải gói, cài đặt, yêu cầu khởi động lại hoặc thay đổi driver, EFI, PCIe hay tác vụ khởi động.
- Dùng thông báo nội tuyến với `role="status"`. Không lấy focus, không dùng hộp thoại, đếm ngược hoặc màu cảnh báo lỗi. Thao tác được bằng bàn phím, không che nút điều khiển hay thông báo lỗi phần cứng.

## 1. Chọn đúng bản phát hành

Viết kiểm thử dạng bảng trước trong `windows-v3.0/tools/aio/update_test.go`. Sau đó thêm hàm chọn bản phát hành trong `update.go` cùng thư mục. Lấy bản đang chạy từ `App.GetAppVersion()` trong `app.go`, dùng chung `hxcore.AppVersion` ở `windows-v3.0/tools/40hxcore/const.go`. Không suy ra phiên bản từ chữ trên giao diện hoặc trường phiên bản số của Windows vì có thể mất hậu tố RC.

**Quy tắc đề xuất**

1. Chỉ chấp nhận tag đúng dạng `vX.Y.Z` hoặc `vX.Y.Z-rcN`. So sánh từng phần bằng số, kể cả N. Khi cùng X.Y.Z, bản chính thức cao hơn mọi RC.
2. Loại bản nháp, tag lạ và bản có cờ `prerelease` không khớp với tag. Nếu không đọc được phiên bản hiện tại, không hiện thông báo.
3. Người dùng bản chính thức chỉ thấy bản chính thức. Người dùng RC có thể thấy RC mới hơn hoặc bản chính thức. Chọn bản cao nhất hợp lệ, không dựa vào vị trí trong danh sách. Không hiển thị nếu kết quả bằng hoặc thấp hơn bản đang dùng hoặc bản đã bỏ qua.

| Bản đang dùng | Dữ liệu giả lập | Kết quả mong đợi |
|---|---|---|
| v3.5.0 | v3.5.0, v3.4.9, v3.6.0-rc1 | Không hiện |
| v3.5.0 | v3.6.0-rc1, v3.5.1 | Hiện v3.5.1 |
| v3.5.0-rc1 | v3.5.0-rc2, v3.5.0 | Hiện v3.5.0 |
| v3.5.0-rc2 | v3.5.0-rc10 | Hiện v3.5.0-rc10 kèm nhãn thử nghiệm |
| v3.9.0 | v3.10.0, v3.11.0 nháp, tag sai | Hiện v3.10.0 |
| v3.5.0 | Đã bỏ qua v3.5.1, sau đó có v3.5.2 | Chỉ nhắc khi có v3.5.2 |

## 2. Kiểm tra nền khi mở giao diện

- Trong Go, dùng [API liệt kê bản phát hành của GitHub](https://docs.github.com/en/rest/releases/releases#list-releases) tại `https://api.github.com/repos/ngthaihoc/CMP30HXmodtoGEN2/releases?per_page=100`. Đọc `tag_name`, `draft` và `prerelease`. Nếu còn trang, đọc tiếp trong cùng giới hạn thời gian. Không gửi log, mã máy, thông tin GPU hay phiên bản đang chạy. Không cần token.
- Chạy bất đồng bộ sau khi giao diện khởi tạo, tối đa một lượt mỗi tiến trình AIO. Dùng chung kết quả nếu web dự phòng được tải lại. Không kiểm tra từ CLI, tác vụ SYSTEM, vòng đo telemetry hoặc nút quét lại GPU.
- Giới hạn tổng thời gian 5 giây và kích thước phản hồi mỗi trang. Nếu ngoại tuyến, quá hạn, bị giới hạn truy cập, lỗi HTTP, JSON hỏng hoặc danh sách chưa đọc đủ, bỏ qua lượt này. Không hiện lỗi hay khẳng định đang dùng bản mới nhất. Lần mở tiếp theo có thể thử lại.
- Trả về phiên bản hiện tại và tag mới nếu có qua một phương thức Go cho Wails. Sinh lại binding bằng công cụ của dự án. Nối cùng phương thức vào `fallback_web.go` và `frontend/js/wails-bridge.js` theo cơ chế RPC sẵn có. Không nhận URL hoặc tên kho từ giao diện.
- Dùng HTTP giả lập trong kiểm thử. Xác nhận tải lại trang không tạo thêm yêu cầu và giao diện vẫn hoạt động khi máy chủ chậm hoặc không phản hồi.

## 3. Hiển thị, dịch và đóng thông báo

- Thêm vùng ẩn mặc định trong `frontend/index.html` và kiểu hiển thị trong `frontend/css/components.css`. Khởi chạy từ `frontend/js/app.js` sau `Actions.init()`, không chờ mạng để bật các nút hiện có.
- Hiển thị phiên bản bằng `textContent`. Tạo liên kết từ tiền tố cố định `https://github.com/ngthaihoc/CMP30HXmodtoGEN2/releases/tag/` và tag đã kiểm tra. Không đưa nội dung HTML, URL hay lệnh từ phản hồi vào ứng dụng.
- Thêm nội dung tương đương cho `vi.json`, `en.json`, `zh.json` trong `windows-v3.0/tools/40hxcore/i18n/locales/`. Khi đổi ngôn ngữ, vẽ lại đúng nội dung mà không gọi mạng hay làm hiện lại thông báo đã đóng.
- Lưu duy nhất tag đã bỏ qua theo mẫu `SaveLanguagePreference` trong `bind_diag_report.go`, dùng chung cho cả hai giao diện. Chỉ chấp nhận tag vừa được đề xuất. Nếu lưu thất bại, vẫn đóng trong phiên hiện tại. Không đăng ký tác vụ nền hay sửa cấu hình hệ thống.
- Viết kiểm thử hành vi trong `tests/update.test.cjs` với dữ liệu giả. Kiểm tra cả hai nút, chuyển ngôn ngữ, đóng rồi mở lại, tag tiếp theo, phản hồi đến muộn và trường hợp không lưu được tùy chọn.

## 4. Nghiệm thu trước phát hành

1. Chạy `rtk nexus run go test -cover ./...` và `rtk nexus run go vet ./...` tại từng module `windows-v3.0/tools/aio` và `windows-v3.0/tools/40hxcore`. Mục tiêu bao phủ ít nhất 80% logic mới.
2. Từ gốc kho chạy `rtk nexus run node --test windows-v3.0/tools/aio/tests/update.test.cjs windows-v3.0/tools/aio/tests/i18n.test.cjs windows-v3.0/tools/aio/tests/telemetry.test.cjs` và `rtk nexus run node scripts/i18n/check-locales.cjs`.
3. Với backend giả lập, kiểm tra Wails và web dự phòng bằng cả ba ngôn ngữ ở kích thước cửa sổ nhỏ nhất. Xác nhận thông báo và lời khuyên đọc được cùng lúc, tiếp tục dùng được ngay và không có tải xuống tự động. Kiểm tra ngoại tuyến và khi đang hiện lỗi chẩn đoán.
4. Chỉ đưa vào bản nháp sau khi các bước trên đạt. Nếu thông báo sai kênh hoặc làm chậm khởi động, gỡ lời gọi kiểm tra khỏi luồng khởi tạo và chạy lại kiểm thử hồi quy. Việc nghiệm thu phần cứng và phát hành chính thức là bước riêng.
