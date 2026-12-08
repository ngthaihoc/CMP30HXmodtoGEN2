package main

import (
	hxcore "40hxcore"
	"40hxcore/i18n"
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
	return bootEntryAuditForLang("vi")
}

func bootEntryAuditForLang(lang string) EnvCheckItem {
	item := EnvCheckItem{Name: i18n.T(lang, "aio.be.scan.bios_boot_name")}
	out, err := readFirmwareEntries()
	if err != nil {
		item.Note = i18n.T(lang, "aio.be.scan.bios_unreadable")
	} else if strings.Contains(strings.ToLower(out), "40hx unlock") || strings.Contains(strings.ToLower(out), "40hxunlk.efi") {
		item.Note = i18n.T(lang, "aio.be.scan.bios_40hx_found")
	} else {
		item.Ok = true
		item.Note = i18n.T(lang, "aio.be.scan.bios_ok")
	}
	return item
}
