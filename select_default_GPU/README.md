# select_default_GPU (Multi-language: Tiếng Việt / English / 简体中文)

Tool gốc / Upstream: [nethe-GitHub/select_default_GPU](https://github.com/nethe-GitHub/select_default_GPU) — **GNU Affero General Public License v3.0 (AGPL-3.0)** (xem [LICENSE](LICENSE)).

> **Ghi chú sửa đổi (CMP30HXmodtoGEN2, AGPL-3.0 §5):** Đã hợp nhất `select_default_GPU.bat` (EN) và `选择默认GPU.bat` (ZH) thành một script duy nhất `select_default_GPU.bat` hỗ trợ 3 ngôn ngữ (`vi` / `en` / `zh`) qua khối `:load_lang` nội tuyến, menu chọn ngôn ngữ 3 thứ tiếng khi mở tương tác (`Enter` giữ nguyên `lang.txt`), xử lý an toàn mã hóa UTF-8 (`chcp 65001`), báo cảnh báo Registry trước khi thực thi script tạo ra, và sửa biến tên thiết bị OpenGL bị nhầm ở bản gốc. Thư mục `select_default_GPU/` được giữ tách biệt hoàn toàn dưới giấy phép AGPL-3.0.

---

## Tiếng Việt

Chạy `select_default_GPU.bat` và chọn chức năng mong muốn:
- `[1]` Mở Cài đặt Đồ họa Windows (`ms-settings:display-advancedgraphics`) để chỉ định GPU theo từng ứng dụng.
- `[2]` Tạo tệp batch `select_DX_<ký_tự>.bat` đặt GPU hiệu năng cao mặc định cho DirectX (`HKCU\...\UserGpuPreferences`).
- `[3]` Tạo tệp batch `select_GL_<ký_tự>.bat` chọn OpenGL ICD (`HKLM\...\OpenGLDrivers\MSOGL`, cần quyền **Administrator** và khởi động lại lần đầu).

**Lưu ý:** Không áp dụng được cho OpenGL ICD của GPU tích hợp Intel, và cần gỡ *OpenCL™ and OpenGL® Compatibility Pack* (`GLOn12`) nếu đã cài đặt vì gói này có độ ưu tiên cao hơn trong `opengl32.dll`.

---

## English

Run `select_default_GPU.bat` and follow the interactive menu (supports `-lang vi|en|zh` and `-silent`):
- `[1]` Open Windows Graphics Settings (`ms-settings:display-advancedgraphics`).
- `[2]` Generate `select_DX_<letter>.bat` to set the default high-performance DirectX GPU (`HKCU\...\UserGpuPreferences`).
- `[3]` Generate `select_GL_<letter>.bat` to pick the OpenGL ICD (`HKLM\...\OpenGLDrivers\MSOGL`, requires **Administrator** privileges and reboot on first use).

**Known limitations:** Cannot override OpenGL ICD for Intel integrated graphics; uninstall *OpenCL™ and OpenGL® Compatibility Pack* (`GLOn12`) if installed because `opengl32.dll` prioritizes it.

---

## 简体中文

运行 `select_default_GPU.bat` 并按菜单提示操作（支持 `-lang vi|en|zh` 与 `-silent` 参数）：
- `[1]` 打开系统图形设置页面（`ms-settings:display-advancedgraphics`）以手动指定 GPU。
- `[2]` 生成 `select_DX_<首字母>.bat` 设置 DirectX 默认高性能 GPU（写入 `HKCU\...\UserGpuPreferences`）。
- `[3]` 生成 `select_GL_<首字母>.bat` 选择 OpenGL ICD（写入 `HKLM\...\OpenGLDrivers\MSOGL`，需要**管理员权限**且首次使用需重启）。

**已知限制：** 无法通过此方式加载 Intel 核显的 OpenGL ICD；若系统安装了 *OpenCL™ 与 OpenGL® 兼容包* (`GLOn12`)，需先卸载才能生效。
