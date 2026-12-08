package main

import (
	"fmt"
	"strings"
	"testing"

	hxcore "40hxcore"
)

func TestSafetyProfilePrioritizes30HXAndFailsClosed(t *testing.T) {
	profile40, _ := hxcore.LookupGPUProfile(0x10DE, 0x1F0B)
	fallback := func() (hxcore.GPUProfile, bool) { return profile40, true }
	for _, tc := range []struct {
		name   string
		names  []string
		err    error
		wantID uint16
		found  bool
	}{
		{"hai GPU", []string{"VEN_10DE&DEV_1F0B", "VEN_10DE&DEV_2189"}, nil, 0x2189, true},
		{"40HX", []string{"VEN_10DE&DEV_1F0B"}, nil, 0x1F0B, true},
		{"không đọc được danh sách", nil, fmt.Errorf("không truy cập được"), 0, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			p, found := safetyProfile(func() ([]string, error) { return tc.names, tc.err }, fallback)
			if found != tc.found || p.DeviceID != tc.wantID {
				t.Fatalf("Phát hiện GPU không an toàn: %+v, %t", p, found)
			}
		})
	}
}

func TestCMP30HXBootEntryStatus(t *testing.T) {
	t.Setenv("AIO_LANG", "")
	t.Setenv("CMP_UI_LANG", "vi")
	oldFind, oldBoot := findGPUProfile, readFirmwareEntries
	t.Cleanup(func() { findGPUProfile, readFirmwareEntries = oldFind, oldBoot })
	findGPUProfile = func() (hxcore.GPUProfile, bool) { p, _ := hxcore.LookupGPUProfile(0x10DE, 0x2189); return p, true }
	for _, tc := range []struct {
		name, output string
		err          error
		ok           bool
		want         string
	}{
		{"mục dư", "description  40HX Unlock", nil, false, "40HX Unlock"},
		{"không có mục", "description Windows Boot Manager", nil, true, "Không có"},
		{"đọc lỗi", "", fmt.Errorf("access denied"), false, "Không đọc được"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			readFirmwareEntries = func() (string, error) { return tc.output, tc.err }
			for _, item := range NewApp().ScanEnvironment().Items {
				if item.Name == "Mục khởi động BIOS" {
					if item.Ok != tc.ok || !strings.Contains(item.Note, tc.want) {
						t.Fatalf("Mục khởi động sai: %+v", item)
					}
					return
				}
			}
			t.Fatal("Thiếu trạng thái mục khởi động")
		})
	}
}

func TestMixedGPUBlocksEFISigningAndRecommendations(t *testing.T) {
	old := findGPUProfile
	t.Cleanup(func() { findGPUProfile = old })
	profile40, _ := hxcore.LookupGPUProfile(0x10DE, 0x1F0B)
	findGPUProfile = func() (hxcore.GPUProfile, bool) {
		return safetyProfile(func() ([]string, error) {
			return []string{"VEN_10DE&DEV_1F0B", "VEN_10DE&DEV_2189"}, nil
		}, func() (hxcore.GPUProfile, bool) { return profile40, true })
	}
	app := NewApp()
	if err := app.RiotSignEFI("XAC NHAN KY EFI"); err == nil {
		t.Fatal("Không được ký EFI khi có CMP 30HX")
	}
	report := app.ScanEnvironment()
	if !report.Is30HX || report.Recommendations["gsp"] || report.Recommendations["efi"] {
		t.Fatalf("Khuyến nghị không an toàn khi có cả hai GPU: %+v", report)
	}
	riot := app.GetRiotStatus()
	if riot.Model != "CMP 30HX" || riot.NeedsEFISigning || strings.Contains(riot.Recommendation, "Ký Chữ Ký Số EFI") {
		t.Fatalf("Trạng thái Riot không an toàn khi có CMP 30HX: %+v", riot)
	}
}

func TestRiotOptimizeRejectsUnknownGPUBeforeSystemChanges(t *testing.T) {
	t.Setenv("AIO_LANG", "")
	t.Setenv("CMP_UI_LANG", "vi")
	old := findGPUProfile
	t.Cleanup(func() { findGPUProfile = old })
	findGPUProfile = func() (hxcore.GPUProfile, bool) { return hxcore.GPUProfile{}, false }
	err := NewApp().RiotOptimize(true)
	if err == nil || !strings.Contains(err.Error(), "GPU CMP") {
		t.Fatalf("Phải dừng nếu chưa xác định GPU CMP: %v", err)
	}
}
