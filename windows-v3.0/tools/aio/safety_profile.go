package main

import (
	hxcore "40hxcore"
	"golang.org/x/sys/windows/registry"
	"strings"
)

// Ưu tiên 30HX kể cả khi registry còn lưu nhiều GPU; lỗi đọc sẽ chặn thao tác firmware.
func safetyProfile(readNames func() ([]string, error), fallback func() (hxcore.GPUProfile, bool)) (hxcore.GPUProfile, bool) {
	names, err := readNames()
	if err != nil {
		return hxcore.GPUProfile{}, false
	}
	for _, name := range names {
		if strings.Contains(strings.ToUpper(name), hxcore.GpuVenDev30HX) {
			return hxcore.LookupGPUProfile(0x10DE, 0x2189)
		}
	}
	return fallback()
}

func findSafetyGPUProfile() (hxcore.GPUProfile, bool) {
	return safetyProfile(func() ([]string, error) {
		key, err := registry.OpenKey(registry.LOCAL_MACHINE, hxcore.GpuEnumBase, registry.ENUMERATE_SUB_KEYS)
		if err != nil {
			return nil, err
		}
		defer key.Close()
		return key.ReadSubKeyNames(-1)
	}, hxcore.FindGPUWithProfile)
}

var readFirmwareEntries = func() (string, error) { return hxcore.RunOut("bcdedit.exe", "/enum", "firmware") }

func bootEntryAudit() EnvCheckItem {
	item := EnvCheckItem{Name: "Mục khởi động BIOS"}
	out, err := readFirmwareEntries()
	if err != nil {
		item.Note = "Không đọc được mục khởi động firmware; cần kiểm tra thủ công"
	} else if strings.Contains(strings.ToLower(out), "40hx unlock") || strings.Contains(strings.ToLower(out), "40hxunlk.efi") {
		item.Note = "Phát hiện mục 40HX Unlock không phù hợp với CMP 30HX; kiểm tra trước khi gỡ"
	} else {
		item.Ok = true
		item.Note = "Không có mục 40HX Unlock"
	}
	return item
}
