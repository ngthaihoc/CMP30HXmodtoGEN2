package main

import (
	"strings"
	"testing"

	hxcore "40hxcore"
)

func TestCMP30HXEnvironmentDoesNotRecommend40HXFirmware(t *testing.T) {
	t.Setenv("AIO_LANG", "")
	t.Setenv("CMP_UI_LANG", "vi")
	old := findGPUProfile
	findGPUProfile = func() (hxcore.GPUProfile, bool) {
		profile, _ := hxcore.LookupGPUProfile(0x10DE, 0x2189)
		return profile, true
	}
	t.Cleanup(func() { findGPUProfile = old })
	report := NewApp().ScanEnvironment()
	if report.Recommendations["gsp"] || report.Recommendations["efi"] {
		t.Fatalf("CMP 30HX không được khuyến nghị GSP hoặc EFI 40HX: %+v", report.Recommendations)
	}
	for _, item := range report.Items {
		if item.Name == "GSP (EnableGpuFirmware)" && strings.Contains(item.Note, "Code 43") {
			t.Fatalf("Cảnh báo GSP không áp dụng cho CMP 30HX: %+v", item)
		}
		if item.Name == "ESP EFI Mở khoá" && !item.Ok {
			t.Fatalf("Không có EFI 40HX không phải lỗi trên CMP 30HX: %+v", item)
		}
	}
}

func TestRiotSignEFIRejectsCMP30HXBeforeSystemChanges(t *testing.T) {
	old := findGPUProfile
	findGPUProfile = func() (hxcore.GPUProfile, bool) {
		profile, _ := hxcore.LookupGPUProfile(0x10DE, 0x2189)
		return profile, true
	}
	t.Cleanup(func() { findGPUProfile = old })
	err := NewApp().RiotSignEFI("XAC NHAN KY EFI")
	if err == nil || !strings.Contains(err.Error(), "40HX") {
		t.Fatalf("Ký EFI phải bị chặn với 30HX: %v", err)
	}
}

func TestFirmwareAuditForCMP30HXWithLeftoverEFI(t *testing.T) {
	gsp, efi, recommendGSP, recommendEFI := firmwareAudit(true, true, false, true)
	if !gsp.Ok || efi.Ok || recommendGSP || recommendEFI || !strings.Contains(efi.Note, "40HXUNLK.EFI") {
		t.Fatalf("Phải cảnh báo EFI dư mà không khuyến nghị cài GSP/EFI: %+v %+v %t %t", gsp, efi, recommendGSP, recommendEFI)
	}
}

func TestFirmwareAuditKeeps40HXRecommendationsAndHandlesUnknown(t *testing.T) {
	for _, tc := range []struct {
		name                             string
		is40, gsp, efi, wantGSP, wantEFI bool
	}{
		{"40HX thiếu cấu hình", true, false, false, true, true},
		{"40HX đã cấu hình", true, true, true, false, false},
		{"GPU chưa xác định", false, false, false, false, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, _, recommendGSP, recommendEFI := firmwareAudit(false, tc.is40, tc.gsp, tc.efi)
			if recommendGSP != tc.wantGSP || recommendEFI != tc.wantEFI {
				t.Fatalf("Khuyến nghị không đúng: gsp=%t efi=%t", recommendGSP, recommendEFI)
			}
		})
	}
}

func TestRiotSignEFIRejectsUnknownGPUBeforeSystemChanges(t *testing.T) {
	old := findGPUProfile
	findGPUProfile = func() (hxcore.GPUProfile, bool) { return hxcore.GPUProfile{}, false }
	t.Cleanup(func() { findGPUProfile = old })
	if err := NewApp().RiotSignEFI("XAC NHAN KY EFI"); err == nil {
		t.Fatal("Không được ký EFI khi không xác định GPU")
	}
}

func TestScanEnvironmentSecureBootDependsOnGPU(t *testing.T) {
	t.Setenv("AIO_LANG", "")
	t.Setenv("CMP_UI_LANG", "vi")
	oldFind, oldSecureBoot := findGPUProfile, secureBootOn
	t.Cleanup(func() { findGPUProfile, secureBootOn = oldFind, oldSecureBoot })
	for _, tc := range []struct {
		name            string
		id              uint16
		enabled, wantOK bool
	}{
		{"30HX bật", 0x2189, true, true},
		{"30HX tắt", 0x2189, false, true},
		{"40HX bật", 0x1F0B, true, false},
		{"40HX tắt", 0x1F0B, false, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			findGPUProfile = func() (hxcore.GPUProfile, bool) {
				p, _ := hxcore.LookupGPUProfile(0x10DE, tc.id)
				return p, true
			}
			secureBootOn = func() bool { return tc.enabled }
			for _, item := range NewApp().ScanEnvironment().Items {
				if item.Name == "Secure Boot" {
					if item.Ok != tc.wantOK {
						t.Fatalf("Secure Boot hiển thị sai: %+v", item)
					}
					return
				}
			}
			t.Fatal("Thiếu trạng thái Secure Boot")
		})
	}
}
