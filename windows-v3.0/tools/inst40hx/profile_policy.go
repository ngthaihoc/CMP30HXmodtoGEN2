package main

import (
	hxcore "40hxcore"
	"40hxcore/i18n"
	"golang.org/x/sys/windows/registry"
	"strings"
)

// Ưu tiên bảo vệ 30HX khi registry có nhiều GPU hoặc thiết bị cũ.
func installationProfileFromNames(names []string) (hxcore.GPUProfile, bool) {
	for _, name := range names {
		if strings.Contains(strings.ToUpper(name), hxcore.GpuVenDev30HX) {
			return hxcore.LookupGPUProfile(0x10DE, 0x2189)
		}
	}
	return hxcore.GPUProfile{}, false
}

func findInstallationGPU() (hxcore.GPUProfile, bool) {
	key, err := registry.OpenKey(registry.LOCAL_MACHINE, hxcore.GpuEnumBase, registry.ENUMERATE_SUB_KEYS)
	if err != nil {
		return hxcore.GPUProfile{}, false
	}
	defer key.Close()
	names, err := key.ReadSubKeyNames(-1)
	if err != nil {
		return hxcore.GPUProfile{}, false
	}
	if profile, ok := installationProfileFromNames(names); ok {
		return profile, true
	}
	return hxcore.FindGPUWithProfile()
}

// Firmware unlock and GSP are only supported for a positively identified 40HX.
func firmwareAllowed(profile hxcore.GPUProfile, found bool) bool {
	return found && profile.DeviceID == 0x1F0B && profile.FirmwareUnlock
}

func filterSelectedComponentsForProfile(selected map[string]bool, profile hxcore.GPUProfile, found bool) map[string]bool {
	filtered := make(map[string]bool, len(selected))
	for key, value := range selected {
		filtered[key] = value
	}
	if !firmwareAllowed(profile, found) {
		filtered["gsp"] = false
		filtered["efi"] = false
	}
	return filtered
}

func firmwareStatusItems(is30, gsp, efi, boot bool, bootNote string) []statusItem {
	return firmwareStatusItemsForLang("vi", is30, gsp, efi, boot, bootNote)
}

func firmwareStatusItemsForLang(lang string, is30, gsp, efi, boot bool, bootNote string) []statusItem {
	if is30 {
		efiNote := i18n.T(lang, "inst.scan.30_efi_none")
		if efi {
			efiNote = i18n.T(lang, "inst.scan.30_efi_found")
		}
		boot30Note := i18n.T(lang, "inst.scan.30_boot_none")
		if boot {
			boot30Note = i18n.T(lang, "inst.scan.30_boot_found")
		}
		return []statusItem{
			{Key: "gsp", Name: i18n.T(lang, "inst.scan.gsp_name"), Ok: true, Note: i18n.T(lang, "inst.scan.30_gsp_ok")},
			{Key: "efi", Name: i18n.T(lang, "inst.scan.efi_name"), Ok: !efi, Note: efiNote},
			{Key: "boot_entry", Name: i18n.T(lang, "inst.scan.boot_entry_name"), Ok: !boot, Note: boot30Note},
		}
	}
	gspNote := i18n.T(lang, "inst.scan.40_gsp_warn")
	if gsp {
		gspNote = i18n.T(lang, "inst.scan.40_gsp_ok")
	}
	efiNote := i18n.T(lang, "inst.scan.40_efi_missing")
	if efi {
		efiNote = i18n.T(lang, "inst.scan.40_efi_ok")
	}
	return []statusItem{
		{Key: "gsp", Name: i18n.T(lang, "inst.scan.gsp_name"), Ok: gsp, Note: gspNote},
		{Key: "efi", Name: i18n.T(lang, "inst.scan.efi_name"), Ok: efi, Note: efiNote},
		{Key: "boot_entry", Name: i18n.T(lang, "inst.scan.boot_entry_name"), Ok: boot, Note: bootNote},
	}
}

func requiresFirmwareSecureBootDisabled(profile hxcore.GPUProfile, found bool) bool {
	return firmwareAllowed(profile, found)
}
