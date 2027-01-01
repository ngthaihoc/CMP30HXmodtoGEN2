# Phân tích TU116 (CMP 30HX `10DE:2189`) — Xác nhận tạo 3-gate payload PCIe Gen3

Ngày: 2026-12-21 · Trạng thái: **Đã sinh thành công offline (3 biến thể), CHƯA kiểm chứng silicon/phần cứng TU116.**

## 1. Nguồn tham chiếu đã clone vào `.local/` (gitignored)

- `.local/nv-uefi-unlocker` — [physicsdolphin/nv-uefi-unlocker](https://github.com/physicsdolphin/nv-uefi-unlocker) (`falcgen v0.3.3`, route `tu11x`).
- `.local/cmp30hx-cmp40hx-cmp50hx-unlock` — [e1magic/cmp30hx-cmp40hx-cmp50hx-unlock](https://github.com/e1magic/cmp30hx-cmp40hx-cmp50hx-unlock) (patch Linux `open-gpu-kernel-modules` `610.43.03` cho `10de:2189`, `1f0b`, `1e09`).
- `.local/cmpunlocker` — [Cyridd/cmpunlocker](https://github.com/Cyridd/cmpunlocker) `v3.0.0` (MIT).

## 2. Khác biệt bắt buộc giữa TU116 (CMP 30HX) và TU106 (CMP 40HX)

Trích từ `.local/nv-uefi-unlocker/assets/src/manifest.rs` (`tu11x_610`) và `assets/src/payload.rs`:

| Tham số | TU106 (CMP 40HX, `10de:1f0b`) | TU116 (CMP 30HX, `10de:2189`) |
|---|---|---|
| Booter archive (`610.43.03`) | `...BooterLoadUcode_TU102.c` (`59,136` B image) | `...BooterLoadUcode_TU116.c` (`58,880` B image, bundle `58,968` B, SHA-256 `2e78e446825e344542f2286d571ef3e05d0cf5af22fa22facfac6a0220ccfdbc`) |
| Vị trí patch signature (`16` B) | **`0x8700`** | **`0x8600`** |
| `GspRmBoot` (24 KiB slice) | `de676bae...` | Dùng chung (`de676bae...`) |
| `sec2_bl_tu10x.bin` (`768` B) | `f21f1cfb...` | Dùng chung (`f21f1cfb...`) |
| Fill / Canary guard | `0x04A7` / `0x6140` | `0x04A7` / `0x6140` |
| Dispatch entry (`$r3`) | `0xFF38` | `0xFF38` (lưu ý: `FF40-$r2` fail canary `mbox0=0x47` trên `#286`) |
| Write mid-entry | `0x10B9` | `0x10B9` (byte-identical) |
| Shuffle / token / release | `0x1F89`, `0xC95`, `0xCBD`, `0xE85`, `0xD27`, `0x1CDD` | Giống địa chỉ entry (`0xD27` từng lệnh giống TU102) |
| Terminal thoát | `0x7EA4` (stock) / `0x7C43` (pivot) | **`0x7E62`** (stock completion đầy đủ D66/CCB/D27) / **`0x7E9A`** (park) / **`0x7EC6`** (exit sau `0xD27` write-only) |
| `e1magic` single-shot exit | `0x7C43` (`1f0b`, `1e09`) | **`0x7EC8`** (`2189`, 3 shot tách rời: `0x409650`, `0x8403C4`, `0x1FA828`) |

## 3. Kết quả xác nhận tạo 3-gate payload cho TU116

Mục tiêu 3 cổng PLM mở cho Row-0 volatile resense (tuyệt đối **không** ghi `0x409650` / `SS0` / `SS1`):
- `0x0210e0 = 0xffffffff` (`DEBUGCTRL_PLM`)
- `0x088ab4 = 0xffffffff` (`XVE_B_PLM`)
- `0x08e1b0 = 0xffffffff` (`XP3G_PLM0`)

Đã biên dịch `.local/nv-uefi-unlocker/tools/falcgen` (`release`, `10.51s`) và sinh thành công cả 3 biến thể tại `.local/tu116-gen3/` (gitignored — không commit payload vào Git):

| Biến thể | Tệp | Kích thước | SHA-256 | Terminal | Đặc điểm |
|---|---|---|---|---|---|
| `--gate six` | `tu116_3gate_six.bin` | `64,000` B | `92e298c54f8e09e6b2d86757c6a66b6fbb6bdcfdb33ece08ec54d272a89b4501` | `0x7E62` | Kế thừa stock completion (chạy đủ D66/CCB/D27/1BDC/1CDD → `0x7EC6`), pad slot 4–6 bằng `0x08e1b0` |
| `--gate four-d27` | `tu116_3gate_four_d27.bin` | `64,000` B | `f444d6661ecbf2640193ffe6c2e9dc099f5d76d12d60a4964da096c3697a8ecb` | `0xD27` → `0xCBD` → `0x1CDD` → `0x7EC6` | Gọn nhất cho đúng 3 cổng + `0x8E18/0x8E08` write-only release (bỏ đọc D66 header nên không kẹt read starvation) |
| `--gate four` | `tu116_3gate_four.bin` | `64,000` B | `a60d8aa8045ed87a66f2b942b611262fda744d6f710c076d63ba6cede9110cd2` | `0x1F89` → `0x7E9A` | Park gọn, không chạy service-release `0xD27` |

## 4. Điểm kiểm chứng DWORD thực tế (`tu116_3gate_four_d27.bin`)

- `off=0xf938 (dmem=0xff38)`: `0x00006140` (canary guard)
- `off=0xf940/0xf944/0xf94c`: `0xffffffff` → `0x000210e0` via `0x10b9` (`DEBUGCTRL_PLM`)
- `off=0xf950/0xf958/0xf95c/0xf964`: `0x6140`, `0xffffffff` → `0x00088ab4` via `0x10b9` (`XVE_B_PLM`)
- `off=0xf968/0xf970/0xf974/0xf97c`: `0x6140`, `0xffffffff` → `0x0008e1b0` via `0x10b9` (`XP3G_PLM0`)
- `off=0xf980/0xf984/0xf994/0xf9b8/0xf9d0/0xf9d4`: `0x8e18`, `0x00c2`, `0x0d27`, `0x0cbd`, `0x1cdd`, `0x7ec6`

## 5. Giới hạn & việc cần làm trước khi thử phần cứng CMP 30HX thật

1. **Chưa replay trên `TU116_sec_plain.bin`** (cần tải asset `610.43.03` và giải mã Booter TU116 nếu muốn chạy `falcgen sim --family 16`).
2. **Chưa kiểm chứng trên card CMP 30HX thật:** cần bước **dump chỉ đọc** trước để xác nhận:
   - `DEBUGCTRL_PLM (0x0210e0)`, `XVE_B_PLM (0x088ab4)`, `XP3G_PLM0 (0x08e1b0)` có nibble ghi `[7:4] == 8` và đọc được.
   - `FUSETIME_RD1/RD2` và 960 DWORD `0x021100..0x021ffc` để xác định danh sách offset Row-0 cần khôi phục trên TU116.
   - Xác nhận trình tự `DEBUGCTRL=0x20` + `CMD_SENSE_CTRL` có thực sự xóa `DISABLE_SW_OVERRIDE` trên TU116 mà không ảnh hưởng khởi động SEC2/GSP.
3. **Chất lượng phần cứng PCIe trên 30HX:** nhiều bản CMP 30HX thiếu tụ AC coupling / đường mạch khác nhau nên kể cả mở được `LnkCap = 8 GT/s` vẫn cần theo dõi AER / lỗi link.
4. **Ranh giới an toàn:** tuyệt đối **không** dùng `40HXUNLK_GEN3.EFI` (TU106) cho CMP 30HX (`10DE:2189`). Nếu xây EFI/Linux module riêng cho CMP 30HX Gen3, phải dùng Booter TU116 (slot `0x8600`), cờ opt-in mặc định tắt, cảnh báo rủi ro tiếng Việt và cơ chế đóng lại 3 cổng PLM.
