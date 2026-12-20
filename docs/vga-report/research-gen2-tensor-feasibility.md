# Đánh giá khả thi: PCIe Gen2 và Tensor Core theo GPU

**Trạng thái:** Ghi chú nghiên cứu; chưa phải phê duyệt thử nghiệm phần cứng hay thay đổi code.

**Phạm vi:** NVIDIA P106-100/P106-090 và CMP 30HX/40HX/50HX/70HX/90HX.

**Kết luận ngắn:** Có thể xây quy trình **nhận diện → kiểm tra capability → chỉ đề nghị Gen2 khi phần cứng hai đầu hỗ trợ → xác minh readback**. Không thể coi đó là một cách mở khóa chung cho mọi card. Tensor Core chỉ có thể được bật nếu đúng silicon/SKU có phần cứng đó và còn một trạng thái firmware/driver có thể thay đổi; hiện chỉ CMP 40HX là ứng viên trong codebase, nhưng bằng chứng kiểm tra thanh ghi và mock chưa chứng minh workload Tensor Core hoạt động trên card thật.

## Câu trả lời thực tế

- **PCIe Gen2:** Có thể thử thương lượng/đặt mục tiêu Gen2 trên một SKU cụ thể nếu GPU endpoint và Root Port đều quảng bá Gen2, card/bo mạch/BIOS và đường truyền cho phép, và link readback xác nhận Gen2. Nếu endpoint chỉ quảng bá Gen1, phần mềm không thể biến nó thành endpoint Gen2. “Card hỗ trợ Gen2” cũng không có nghĩa link đang chạy Gen2.
- **Tensor Core:** Không thể tạo khối Tensor Core bằng phần mềm nếu nó không tồn tại trong silicon. Khi phần cứng có khối đó, cần bằng chứng riêng rằng firmware/driver cho phép sử dụng và một workload phù hợp thực sự chạy. Tên kiến trúc, compute capability, bit thanh ghi hay profile của model khác không đủ làm bằng chứng.
- **Khuyến nghị:** triển khai trước một bước dò **chỉ đọc** và bảng khả thi theo từng mã PCI ID + subsystem ID + board revision. Chỉ sau khi có bằng chứng SKU-specific mới xét một thay đổi có ghi, riêng cho SKU đó và có phê duyệt/rủi ro/rollback.

## Ma trận hiện trạng và khả thi

| Model | Gen2 | Tensor Core | Kết luận và điều kiện trước khi làm tiếp |
|---|---|---|---|
| **P106-100** | Chưa có profile Gen2 trong `40hxcore`; collector đặt `target_pcie_gen: null`. Một tài liệu GIGABYTE được ghi trong kế hoạch dự án nêu PCIe 1.1 cho đúng GV-NP106D5-6G rev. 1.0, nhưng trang không truy cập được khi nghiên cứu này kiểm tra; không suy rộng sang mọi P106-100. | Collector gán GP106 và `tensor_applicable: no`, nhưng đây là phân loại nội bộ, không phải phép thử Tensor trên mẫu card. Nếu xác nhận đúng GP106/Pascal, tài liệu NVIDIA về Tensor Core theo kiến trúc khiến việc bật Tensor Core không có cơ sở; xác minh SKU/die trước khi kết luận cho từng board. | Chưa đưa vào luồng ghi PCIe. Cần xác thực PCI ID thực tế: NVIDIA driver 470.256.02 liệt kê P106-100 là `1B87`, trong khi driver 525.147.05 liệt kê `1C07`; code collector hiện chỉ gán P106-100 cho `10DE:1C07`. Không tự chọn ID nếu chưa xác định card/driver cụ thể. |
| **P106-090** | Chưa có profile Gen2 trong `40hxcore`; collector đặt `target_pcie_gen: null`. ID `1C09` được liệt kê như P106-090 trong hai tài liệu NVIDIA đã xem, nhưng danh sách driver không xác nhận PCIe capability. | Collector gán GP106 và `tensor_applicable: no`; vẫn cần xác thực board/die trước khi coi đó là kết luận phần cứng đã thử. | Giữ ở chế độ nhận diện/đọc thông tin. Không suy PCIe Gen2 từ mã P106 hoặc từ P106-100. |
| **CMP 30HX** | Được hỗ trợ theo mục tiêu dự án Gen2 x16, profile `10DE:2189`, `MaxSupportedGen: 2`; code kẹp target tối đa Gen2 và chặn nhánh fallback nguy hiểm cho TU116. Ghi nhận một mẫu cho thấy `LNKCAP2` quảng bá Gen1/Gen2 và target vẫn Gen2 sau yêu cầu Gen3. | Profile đặt `FirmwareUnlock: false`; collector đánh dấu Tensor không áp dụng. Không có căn cứ trong nghiên cứu này để mở rộng trạng thái sang SKU khác. | Có thể tiếp tục quy trình Gen2 hiện hữu **chỉ trong profile 30HX**, trước hết bằng capability/current-link đọc-only và kiểm chứng dưới tải. Quan sát mẫu không chứng minh nguyên nhân là eFuse/strap/khởi tạo. |
| **CMP 40HX** | Profile `10DE:1F0B`, TU106 đặt trần Gen2; đây là cấu hình code, không chứng minh link thực tế đã lên Gen2 trên mọi card/host. | Là model duy nhất trong profile core có `FirmwareUnlock: true`. `ComputeInspector` xác thực BOOT_0 họ `0x16`, đọc SS0/SS1 và coi SS0 `0x88888888` là unlocked. Đây là cách code diễn giải thanh ghi, chưa phải bằng chứng độc lập rằng một workload Tensor Core đã chạy. | Chỉ là ứng viên để xác minh tiếp: đối chiếu SKU/die thật, thanh ghi đọc được và workload Tensor trên card thật. Unit test mock chỉ kiểm tra logic phần mềm. |
| **CMP 50HX** | Chưa có profile trong core. Thông số die/PCIe từ nguồn thứ cấp không được xác minh độc lập trong nghiên cứu này. | Chưa có bằng chứng được kiểm chứng cho đúng SKU hoặc khả năng unlock. | Không dùng profile 40HX hoặc card khác làm thay thế. Cần xác minh đúng board/SKU trước. |
| **CMP 70HX** | Chưa có profile; sự tồn tại/thông số SKU chưa được xác minh từ nguồn chính hãng đọc được. | Chưa xác minh. | Không suy diễn từ CMP 70/90HX hoặc model có tên gần giống. |
| **CMP 90HX** | Chưa có profile; nghiên cứu trước không thu được bằng chứng độc lập đủ dùng về capability của chính SKU này. | Chưa xác minh. | Không suy thông số từ CMP 50HX hoặc một GPU GA102 khác. Chỉ mở rộng sau xác minh bằng tài liệu gắn đúng SKU. |

## Bằng chứng trong codebase — và giới hạn của nó

- `windows-v3.0/tools/40hxcore/const.go:38-60`: core chỉ có profile CMP 40HX (`10DE:1F0B`, TU106, max Gen2, firmware flag true) và CMP 30HX (`10DE:2189`, TU116, max Gen2, firmware flag false). Không có profile P106 hay CMP 50/70/90HX.
- `windows-v3.0/tools/40hxcore/link.go:150-161`: đàm phán PCIe kẹp target theo trần profile; TU116 bị hạn chế stage 2. `regs.go:216-224` kiểm tra target so với capability endpoint/root port. Đây là bảo vệ của triển khai hiện tại, không phải chứng minh hardware outcome.
- `windows-v3.0/tools/40hxcore/compute.go:38-103`: đường đọc compute chỉ chạy nếu profile bật `FirmwareUnlock`; sau đó đọc BAR0/BOOT_0 và SS0/SS1. Code trả “unlocked” khi SS0 bằng sentinel `0x88888888`; cần kiểm chứng ý nghĩa sentinel bằng workload, không chỉ dựa vào báo cáo code.
- `windows-v3.0/tools/40hxcore/compute_test.go:7-39`: test nạp các giá trị vào `MockHardwareBus`; xác nhận xử lý dữ liệu giả lập, không xác nhận Tensor Core trên phần cứng thật.
- `scripts/vga-report/report.cjs:75-111`: collector biết CMP 30HX/40HX và P106-100/P106-090. P106-100 hiện ánh xạ sang `10DE:1C07`, nhưng driver 470.256.02 ghi P106-100 là `1B87`; cần xác minh/mở rộng mapping theo bằng chứng thực tế trước khi dùng ID làm điều kiện cho đường ghi.
- `docs/specs/cmp30hx-gen3-observations.md:3-7`: quan sát Gen3 chỉ thuộc mẫu TU116 đã thử; không xác định nguyên nhân và không chứng minh khả năng của CMP 40HX hay SKU khác. Đặc tả `docs/specs/pcie-gen2-and-tensor-unlock-spec.md` có nêu eFuse, nhưng không nên xem đó là nguyên nhân đã chứng minh khi chính ghi chú quan sát nói chưa phân biệt được eFuse, strap hay khởi tạo.

## Trình tự triển khai an toàn được đề xuất

1. **Chỉ đọc và nhận dạng chính xác:** ghi vendor/device/subsystem ID, board maker/model/revision, VBIOS version và driver. Không ghép tên GPU từ một PCI ID mâu thuẫn nếu chưa có xác nhận.
2. **Đo trạng thái PCIe trước khi thay đổi:** lấy capability tối đa và width của endpoint + Root Port; lấy target/current speed/current width; thu ít nhất lúc nhàn rỗi và dưới tải để phân biệt tiết kiệm điện với giới hạn capability. Nếu endpoint hoặc Root Port không quảng bá Gen2, dừng hướng ép Gen2.
3. **Chứng minh riêng từng SKU:** so sánh read-only baseline, một thay đổi mỗi lần chỉ khi có phê duyệt riêng, readback sau thương lượng, độ ổn định dưới tải, và log sau reboot/sleep-wake. Không bật tính năng cho nhóm card bằng suy luận từ một mẫu.
4. **Tensor chỉ khi silicon đã được xác nhận:** trước hết xác thực die/khối tính toán của đúng SKU từ tài liệu đáng tin cậy; sau đó kiểm tra trạng thái driver/firmware và chạy workload phù hợp, xác minh tính đúng đắn và bằng chứng đường thực thi Tensor. Nếu thiếu một mắt xích, ghi “chưa xác minh” thay vì “đã unlock”.
5. **Cổng an toàn:** không flash VBIOS, sửa strap/eFuse, ghi MMIO hay thay đổi cấu hình bảo mật trong phạm vi nghiên cứu hiện tại. Mọi thử nghiệm có ghi cần xác nhận riêng, cảnh báo rủi ro tiếng Việt, baseline before/after và rollback.

## Nguồn

### NVIDIA — định danh P106 trong hai phiên bản driver

- [NVIDIA Linux driver 470.256.02 — Supported Chips](https://us.download.nvidia.com/XFree86/Linux-x86_64/470.256.02/README/supportedchips.html): ghi `P106-100 | 1B87 | H` và `P106-090 | 1C09 | H`.
- [NVIDIA Linux driver 525.147.05 — Supported Chips](https://us.download.nvidia.com/XFree86/Linux-x86_64/525.147.05/README/supportedchips.html): ghi `P106-100 | 1C07 | H` và `P106-090 | 1C09 | H`. Đây là danh sách driver, không phải bảng PCIe capability/Tensor Core; khác biệt ID P106-100 cần đối chiếu theo card/driver.
- [GIGABYTE GV-NP106D5-6G rev. 1.0](https://www.gigabyte.com/sg/Graphics-Card/GV-NP106D5-6G-rev-10/sp) được [tài liệu dự án tại commit `8973a3e`](https://github.com/ngthaihoc/CMP30HXmodtoGEN2/blob/8973a3e57129d6575c3f6edfd8943c4ee934d48a/docs/vga-report/modding-data-plan.md#L218) trích dẫn cho giao diện PCIe 1.1 của đúng board revision. Trang trả lỗi truy cập trong lần nghiên cứu này, vì vậy thông tin này chưa được xác minh trực tiếp lại.

### NVIDIA — Tensor Core

- [NVIDIA Tensor Cores](https://www.nvidia.com/en-us/data-center/tensor-cores/): mô tả Tensor Core theo thế hệ kiến trúc và kiểu dữ liệu. Tài liệu kiến trúc tổng quát không xác nhận Tensor Core hiện diện trên một board CMP/P106 cụ thể.
- [NVIDIA Pascal Tuning Guide](https://docs.nvidia.com/cuda/pascal-tuning-guide/index.html): tham chiếu kiến trúc Pascal; dùng cùng bằng chứng die của đúng SKU, không suy từ tên P106 đơn lẻ.

## Trạng thái nghiên cứu

- WebSearch của phiên đã hết hạn mức; ghi chú này không tìm cách vượt hạn mức. Các nguồn ngoài được trích là nguồn đã truy cập trong nghiên cứu trước hoặc URL được tài liệu dự án viện dẫn; nguồn nào không đọc được đã được ghi rõ.
- Chưa có xác minh thực nghiệm trên card P106/CMP nào ngoài các quan sát TU116 cụ thể được ghi trong repo. Không có thay đổi code, firmware hay phần cứng được thực hiện.
