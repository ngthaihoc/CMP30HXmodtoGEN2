package main

// firmwareAudit chỉ khuyến nghị firmware sau khi đã xác định GPU tương ứng.
func firmwareAudit(is30HX, is40HX, gspOK, espEFI bool) (EnvCheckItem, EnvCheckItem, bool, bool) {
	gsp := EnvCheckItem{Name: "GSP (EnableGpuFirmware)"}
	efi := EnvCheckItem{Name: "ESP EFI Mở khoá"}
	if is30HX {
		gsp.Ok = true
		gsp.Note = "Không áp dụng cho CMP 30HX"
		efi.Ok = !espEFI
		efi.Note = "Không cần EFI 40HX cho CMP 30HX"
		if espEFI {
			efi.Note = "Phát hiện 40HXUNLK.EFI không dành cho CMP 30HX; cần kiểm tra cấu hình khởi động"
		}
		return gsp, efi, false, false
	}
	if !is40HX {
		gsp.Note = "Chưa xác định GPU hỗ trợ"
		efi.Note = "Chưa xác định GPU hỗ trợ"
		return gsp, efi, false, false
	}
	gsp.Ok = gspOK
	gsp.Note = map[bool]string{true: "Đã bật (OK)", false: "Chưa bật — Nguy cơ lỗi Code 43"}[gspOK]
	efi.Ok = espEFI
	efi.Note = map[bool]string{true: "\\EFI\\40HX\\40HXUNLK.EFI đã có trong ESP", false: "Chưa nạp vào ESP"}[espEFI]
	return gsp, efi, !gspOK, !espEFI
}
