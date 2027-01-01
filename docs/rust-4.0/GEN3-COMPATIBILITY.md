# Nghiên cứu tương thích PCIe Gen3 (CMP 30HX & CMP 40HX)

**Cập nhật:** 2027-01-01 · **Trạng thái nghiệm thu phần cứng (`Hardware Acceptance`):** `Pending`

Tài liệu này tổng hợp bằng chứng kỹ thuật về PCIe Gen3 cho dòng NVIDIA CMP 30HX (`10DE:2189`, TU116) và CMP 40HX (`10DE:1F0B`, TU106), tách bạch rõ giữa thông tin đã đối chiếu trong mã/tài liệu kho này, báo cáo từ thượng nguồn và các nguồn chưa truy xuất được.

## 1. Tổng hợp nguồn nghiên cứu

| Nguồn | SKU liên quan | Giấy phép / Commit | Kết quả được ghi nhận | Mức độ kiểm chứng tại kho này |
| --- | --- | --- | --- | --- |
| `Cyridd/cmpunlocker` `v3.0.0` | CMP 40HX (`10DE:1F0B`, TU106) | MIT · commit `00051c8` (2026-12-20) | Thượng nguồn báo cáo đạt `8.0 GT/s x16` trên 1 card ASUS CMP 40HX 8 GB (VBIOS `90.06.67.00.06`, Windows NVIDIA `621.01`, Linux `620.70.06`). Cơ chế gồm `40HXUNLK_GEN3.EFI` (434.176 B, SHA-256 `ae14253106c704a6f467ed147aafd52da20021b42defdab4f10704c90362f055`), `NV2080_CTRL_CMD_BUS_SET_PCIE_SPEED` (`0x20801805`) / `BUS_GET_INFO_V2` (`0x20801823`) / `BUS_GET_PCI_BAR_INFO` (`0x20801803`) qua `\\.\NvAdminDevice` (fallback `D3DKMTEscape`), `RMPcieLinkSpeed=0x5` Enum-only và `GEN3.CFG`. | **Chưa kiểm chứng độc lập trên phần cứng tại kho này.** Mã Rust đã port phần protocol/gate/rollback và kiểm tra bằng unit test mock/offline (`src/cmp40hx/`). |
| `pzwboy/CMP30HX_Unlock` | CMP 30HX (`10DE:2189`, TU116) | Chưa xác minh | Tên kho được liệt kê để đối chiếu nhánh mở khóa CMP 30HX. Không truy xuất được nội dung công khai/commit/giấy phép trong phiên tổng hợp này (có thể đã đổi tên, chuyển riêng tư hoặc không lập chỉ mục). | **Chưa xác minh / không dùng làm căn cứ bật Gen3 cho 30HX.** |
| `LucasAlvarez1860/CMP-30HX-PCI-E-GEN2` | CMP 30HX (`10DE:2189`, TU116) | Chưa xác minh | Tên kho được liệt kê để đối chiếu nhánh Gen2 CMP 30HX. Không truy xuất được nội dung công khai/commit/giấy phép trong phiên tổng hợp này. | **Chưa xác minh / không dùng làm căn cứ bật Gen3 cho 30HX.** |
| `zhanbalao/CMP30HX-on-linux` | CMP 30HX (`10DE:2189`, TU116) | Chưa xác minh | Tên kho được liệt kê để đối chiếu nhánh chạy CMP 30HX trên Linux. Không truy xuất được nội dung công khai/commit/giấy phép trong phiên tổng hợp này. | **Chưa xác minh / không dùng làm căn cứ bật Gen3 cho 30HX.** |

### Ghi nhận nội bộ bổ sung cho CMP 30HX (TU116)

- [docs/specs/cmp30hx-gen3-observations.md](../specs/cmp30hx-gen3-observations.md) (nhánh `research-gen3`, commit `83c64a7`): trên mẫu TU116 đã thử, `LNKCAP2` chỉ quảng bá Gen1/Gen2 và `LNKCTL2` đọc lại vẫn là Gen2 sau khi thử đặt Gen3. Quan sát này chưa đủ để quy kết nguyên nhân cụ thể là eFuse, strap hay khởi tạo.
- [docs/research/cmp30hx-gen3-tu116-analysis.md](../research/cmp30hx-gen3-tu116-analysis.md): phân tích khác biệt giữa Booter TU116 (`slot 0x8600`, terminal `0x7E62`/`0x7E9A`/`0x7EC6`) và TU106 (`slot 0x8700`, terminal `0x7EA4`/`0x7C43`) từ các kho tham chiếu cục bộ (`physicsdolphin/nv-uefi-unlocker`, `e1magic/cmp30hx-cmp40hx-cmp50hx-unlock`). Payload 3-gate TU116 mới chỉ sinh offline, chưa replay và chưa chạy trên phần cứng thật.
- Do khác biệt Booter và kiến trúc, tuyệt đối **không** dùng `40HXUNLK.EFI` hoặc `40HXUNLK_GEN3.EFI` (TU106) trên CMP 30HX (`10DE:2189`).

## 2. Ma trận chính sách CMP 30HX và CMP 40HX trong CMP Unlock 4.0

| Chính sách | CMP 30HX (`10DE:2189`, TU116) | CMP 40HX (`10DE:1F0B`, TU106) |
| --- | --- | --- |
| Mục tiêu PCIe | Gen2 mặc định, Gen3 theo yêu cầu | Gen2 mặc định, Gen3 theo yêu cầu |
| Cho phép `40HXUNLK.EFI` / `40HXUNLK_GEN3.EFI` | **CẤM** (`firmware_allowed = false`) | Cho phép (yêu cầu `UEFI + GPT`, `!legacy_firmware`) |
| Bật GSP (`EnableGpuFirmware=1`) | **CẤM** (giữ CPU-RM) | Cho phép, chỉ ghi khóa Enum-bound `VEN_10DE&DEV_1F0B` |
| PCIe Gen3 | `gen3 apply-30hx` hoặc nút trong PCIe & ReBAR: yêu cầu RM cho một 30HX, đối chiếu PCI ID và BDF, không lưu sau khi tắt máy | `gen3 enable --confirm-gen3-40hx` cho EFI 40HX; `gen3 apply` qua RM |
| `RMPcieLinkSpeed=0x5` | **Không ghi** | Chỉ ghi Enum-bound `VEN_10DE&DEV_1F0B`; khi tắt chỉ xóa nếu giá trị đúng bằng `0x5` |
| `link-disable` / hard fallback / PnP reset | **TẮT** trong luồng chuẩn | **TẮT** trong luồng chuẩn |
| Phân biệt TLS và tốc độ thực tế | Có thể yêu cầu Gen3 khi RM công bố Gen2; driver từ chối hoặc đọc lại dưới Gen3 thì báo lỗi | Kiểm tra tốc độ và số lane thực qua RM, không suy x16 từ Gen3 |
| Rollback | Khởi động lại hoàn toàn (**cold boot**) về mặc định phần cứng; không lưu cờ thử nghiệm XP3G | `gen3 disable`: ghi `GEN3.CFG=0`, khôi phục `.c_bak`, xóa `RMPcieLinkSpeed` nếu `== 0x5`, xóa tác vụ `40HX PCIe Gen3 Bring-up`, sau đó **cold boot** |

**30HX:** Cơ chế này yêu cầu driver thương lượng lại link hiện tại. Không thay VBIOS, không nạp EFI TU106, không ghi đè giới hạn firmware hay bảo đảm card đạt Gen3. Đo lại khi có tải, ghi tốc độ và số lane thực tế. Dừng nếu mất hình, treo hoặc xuất hiện WHEA.

> [!WARNING]
> Chế độ Gen3 trên CMP 40HX là **thử nghiệm, mặc định TẮT** và có thể gây lỗi WHEA, treo máy hoặc mất hình tùy bo mạch, riser, nguồn và VBIOS. Không tự động kích hoạt trong bản phát hành ổn định.

## 3. Checklist nghiệm thu phần cứng (Hardware Acceptance)

Mọi mục dưới đây đều ở trạng thái **`Pending`** cho đến khi có bằng chứng đo trên card vật lý đúng SKU (kèm commit/SHA-256 của `CMPUnlock.exe`, PCI ID + Subsystem ID, VBIOS, phiên bản Windows/driver, bo mạch/BIOS và log trước/sau).

| Hạng mục kiểm thử | CMP 30HX (`10DE:2189`, Gen2 và Gen3 qua RM) | CMP 40HX (`10DE:1F0B`, Gen2 mặc định) | CMP 40HX (`10DE:1F0B`, Gen3 opt-in) | Tiêu chí đạt |
| --- | --- | --- | --- | --- |
| **Cold Boot** | `Pending` | `Pending` | `Pending` | Khởi động sạch từ trạng thái tắt nguồn hoàn toàn, lên hình ổn định, không treo POST/Windows |
| **Reboot** | `Pending` | `Pending` | `Pending` | Khởi động lại 3 lần liên tiếp, tác vụ tự khởi động/EFI chạy đúng, không kẹt Gen1 bất thường |
| **Sleep/Wake** | `Pending` | `Pending` | `Pending` | Ngủ S3/Modern Standby và đánh thức, đo lại link dưới tải đạt tốc độ mục tiêu, không lỗi Code 43 |
| **GPU-Z load** | `Pending` | `Pending` | `Pending` | Bật render test GPU-Z dưới tải; ghi nhận `Bus Interface` (`5.0 GT/s x16` cho Gen2, `8.0 GT/s x16` cho Gen3 opt-in) và đối chiếu log `CMPUnlock.exe status --json` |
| **Secure Boot** | `Pending` | `Pending` | `Pending` | 30HX giữ Secure Boot bật bình thường; 40HX xác minh riêng trạng thái Secure Boot tắt và/hoặc enrollment `db` tùy chỉnh (OEM-specific) |
| **Rollback** | `Pending` | `Pending` | `Pending` | Gỡ cài đặt 2 lần / `gen3 disable` xác nhận `.40hx.bak`/`.c_bak` được khôi phục nguyên vẹn, xóa đúng tác vụ & registry sở hữu, không để tàn dư sai |

## 4. Ghi chú liên quan

- [docs/research/cmp40hx-gen3-integration.md](../research/cmp40hx-gen3-integration.md)
- [docs/research/cmp30hx-gen3-tu116-analysis.md](../research/cmp30hx-gen3-tu116-analysis.md)
- [README.vi.md](README.vi.md) · [README.en.md](README.en.md) · [README.zh.md](README.zh.md)
