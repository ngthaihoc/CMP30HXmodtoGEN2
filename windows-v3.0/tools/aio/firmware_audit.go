package main

import "40hxcore/i18n"

// firmwareAudit chỉ khuyến nghị firmware sau khi đã xác định GPU tương ứng.
func firmwareAudit(is30HX, is40HX, gspOK, espEFI bool) (EnvCheckItem, EnvCheckItem, bool, bool) {
	return firmwareAuditForLang("vi", is30HX, is40HX, gspOK, espEFI)
}

func firmwareAuditForLang(lang string, is30HX, is40HX, gspOK, espEFI bool) (EnvCheckItem, EnvCheckItem, bool, bool) {
	gsp := EnvCheckItem{Name: i18n.T(lang, "aio.be.scan.gsp_item")}
	efi := EnvCheckItem{Name: i18n.T(lang, "aio.be.scan.efi_item")}
	if is30HX {
		gsp.Ok = true
		gsp.Note = i18n.T(lang, "aio.be.scan.gsp_na_30hx")
		efi.Ok = !espEFI
		efi.Note = i18n.T(lang, "aio.be.scan.efi_na_30hx")
		if espEFI {
			efi.Note = i18n.T(lang, "aio.be.scan.efi_leftover_30hx")
		}
		return gsp, efi, false, false
	}
	if !is40HX {
		gsp.Note = i18n.T(lang, "aio.be.scan.gpu_unidentified")
		efi.Note = i18n.T(lang, "aio.be.scan.gpu_unidentified")
		return gsp, efi, false, false
	}
	gsp.Ok = gspOK
	if gspOK {
		gsp.Note = i18n.T(lang, "aio.be.scan.gsp_ok")
	} else {
		gsp.Note = i18n.T(lang, "aio.be.scan.gsp_warn")
	}
	efi.Ok = espEFI
	if espEFI {
		efi.Note = i18n.T(lang, "aio.be.scan.efi_ok")
	} else {
		efi.Note = i18n.T(lang, "aio.be.scan.efi_missing")
	}
	return gsp, efi, !gspOK, !espEFI
}
