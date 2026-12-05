package main

import (
	hxcore "40hxcore"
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
	if is30 {
		return []statusItem{
			{"GSP (EnableGpuFirmware)", true, "CMP 30HX không cần GSP mở khoá 40HX"},
			{"ESP EFI Mở khoá", !efi, map[bool]string{true: "Phát hiện 40HXUNLK.EFI không phù hợp với CMP 30HX; kiểm tra trước khi gỡ", false: "Không có EFI 40HX (OK)"}[efi]},
			{"Mục khởi động BIOS", !boot, map[bool]string{true: "Phát hiện mục 40HX Unlock không phù hợp với CMP 30HX; kiểm tra trước khi gỡ", false: "Không có mục 40HX Unlock (OK)"}[boot]},
		}
	}
	return []statusItem{
		{"GSP (EnableGpuFirmware)", gsp, map[bool]string{true: "Đã bật (OK)", false: "Chưa bật — Có thể bị Code 43 sau mở khoá"}[gsp]},
		{"ESP EFI Mở khoá", efi, map[bool]string{true: "EFI 40HX đã nạp", false: "Chưa nạp (Legacy không hỗ trợ)"}[efi]},
		{"Mục khởi động BIOS", boot, bootNote},
	}
}

func requiresFirmwareSecureBootDisabled(profile hxcore.GPUProfile, found bool) bool {
	return firmwareAllowed(profile, found)
}
