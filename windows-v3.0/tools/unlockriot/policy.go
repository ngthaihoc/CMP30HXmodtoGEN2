package main

import (
	"strings"

	hxcore "40hxcore"
	"40hxcore/i18n"
	"riotcore"
)

// GPUModel biểu thị dòng GPU NVIDIA được nhận diện
type GPUModel string

const (
	GPUModelCMP40HX GPUModel = "CMP 40HX"
	GPUModelCMP30HX GPUModel = "CMP 30HX"
	GPUModelUnknown GPUModel = "Unknown"
)

// RiotStatus chứa kết quả đánh giá tính tương thích và khuyến nghị bảo mật
type RiotStatus struct {
	Model                  GPUModel `json:"model"`
	IsWin11                bool     `json:"isWin11"`
	SecureBootOn           bool     `json:"secureBootOn"`
	HasTensorCore          bool     `json:"hasTensorCore"`
	CanPlayValorant        bool     `json:"canPlayValorant"`
	CanPlayLeagueOfLegends bool     `json:"canPlayLeagueOfLegends"`
	NeedsEFISigning        bool     `json:"needsEFISigning"`
	RecommendedSecureBoot  string   `json:"recommendedSecureBoot"`
	BannerText             string   `json:"bannerText"`
	CompletionTitle        string   `json:"completionTitle"`
	CompletionDetail       string   `json:"completionDetail"`
	GpuDesc                string   `json:"gpuDesc"`
	DisplayHostDesc        string   `json:"displayHostDesc,omitempty"`
	OsDesc                 string   `json:"osDesc"`
	SecureBootDesc         string   `json:"secureBootDesc"`
	ValorantDesc           string   `json:"valorantDesc"`
	LoLDesc                string   `json:"lolDesc"`
	Recommendation         string   `json:"recommendation"`
}

// DetectGPUProfile tra cứu profile GPU chính thức từ hxcore.SupportedGPUProfiles
func DetectGPUProfile(deviceID uint16, name string) hxcore.GPUProfile {
	if prof, ok := hxcore.LookupGPUProfile(0x10DE, deviceID); ok {
		return prof
	}
	upper := strings.ToUpper(name)
	for _, prof := range hxcore.SupportedGPUProfiles {
		if strings.Contains(upper, strings.ToUpper(prof.Name)) || (prof.HardwareID != "" && strings.Contains(upper, prof.HardwareID)) {
			return prof
		}
	}
	return hxcore.GPUProfile{
		VendorID: 0x10DE,
		DeviceID: deviceID,
		Name:     name,
	}
}

// DetectGPUModel nhận diện dòng GPU dựa trên Device ID và tên thiết bị thông qua hxcore GPUProfile
func DetectGPUModel(deviceID uint16, name string) GPUModel {
	prof := DetectGPUProfile(deviceID, name)
	switch prof.DeviceID {
	case 0x1F0B:
		return GPUModelCMP40HX
	case 0x2189:
		return GPUModelCMP30HX
	default:
		upper := strings.ToUpper(prof.Name)
		if strings.Contains(upper, "40HX") {
			return GPUModelCMP40HX
		}
		if strings.Contains(upper, "30HX") {
			return GPUModelCMP30HX
		}
		return GPUModelUnknown
	}
}

// EvaluateRiotStatus đánh giá khả năng chơi game Riot và trạng thái Tensor Core / Gen 2
func EvaluateRiotStatus(deviceID uint16, gpuName string, sbOn, isWin11 bool) RiotStatus {
	return EvaluateRiotStatusForLang(i18n.LangVI, deviceID, gpuName, sbOn, isWin11)
}

// EvaluateRiotStatusForLang evaluates Riot game compatibility in the requested UI language.
func EvaluateRiotStatusForLang(lang string, deviceID uint16, gpuName string, sbOn, isWin11 bool) RiotStatus {
	lang = i18n.NormalizeLang(lang)
	model := DetectGPUModel(deviceID, gpuName)
	osName := "Windows 10"
	if isWin11 {
		osName = "Windows 11"
	}

	sbText := riotT(lang, "riot.status.sb_off")
	if sbOn {
		sbText = riotT(lang, "riot.status.sb_on")
	}

	banner := riotT(lang, "riot.status.banner_os", map[string]any{"os": osName, "sb": sbText})

	status := RiotStatus{
		Model:                  model,
		IsWin11:                isWin11,
		SecureBootOn:           sbOn,
		CanPlayLeagueOfLegends: true,
		OsDesc:                 osName,
		SecureBootDesc:         sbText,
		LoLDesc:                riotT(lang, "riot.status.lol_ready"),
	}

	if topo, err := riotcore.ScanGPUTopology(); err == nil && topo != nil {
		if len(topo.DisplayHosts) > 0 {
			status.DisplayHostDesc = topo.DisplayHosts[0].Desc
			banner += riotT(lang, "riot.status.banner_host", map[string]any{"desc": topo.DisplayHosts[0].Desc})
		}
		if len(topo.RenderGPUs) > 0 {
			banner += riotT(lang, "riot.status.banner_render", map[string]any{"desc": topo.RenderGPUs[0].Desc})
		}
	}

	switch model {
	case GPUModelCMP40HX:
		status.HasTensorCore = true
		status.GpuDesc = riotT(lang, "riot.status.40hx_gpu_desc")
		banner += riotT(lang, "riot.status.40hx_detected_banner")
		if !isWin11 {
			status.CanPlayValorant = true
			status.NeedsEFISigning = false
			status.RecommendedSecureBoot = "DISABLED"
			status.ValorantDesc = riotT(lang, "riot.status.40hx_w10_val")
			status.Recommendation = riotT(lang, "riot.status.40hx_w10_rec")
			status.CompletionTitle = riotT(lang, "riot.status.40hx_w10_comp_title")
			status.CompletionDetail = riotT(lang, "riot.status.40hx_w10_comp_detail")
			banner += riotT(lang, "riot.status.40hx_w10_banner")
		} else {
			status.NeedsEFISigning = true
			status.RecommendedSecureBoot = "CUSTOM_ENROLL_ENABLED"
			status.CompletionTitle = riotT(lang, "riot.status.40hx_w11_comp_title")
			status.CompletionDetail = riotT(lang, "riot.status.40hx_w11_comp_detail")
			if sbOn {
				status.CanPlayValorant = true
				status.ValorantDesc = riotT(lang, "riot.status.40hx_w11_sbon_val")
				status.Recommendation = riotT(lang, "riot.status.40hx_w11_sbon_rec")
				banner += riotT(lang, "riot.status.40hx_w11_sbon_banner")
			} else {
				status.CanPlayValorant = false
				status.ValorantDesc = riotT(lang, "riot.status.40hx_w11_sboff_val")
				status.Recommendation = riotT(lang, "riot.status.40hx_w11_sboff_rec")
				banner += riotT(lang, "riot.status.40hx_w11_sboff_banner")
			}
		}

	case GPUModelCMP30HX:
		status.HasTensorCore = false
		status.NeedsEFISigning = false
		status.RecommendedSecureBoot = "ENABLED"
		status.CanPlayLeagueOfLegends = true
		status.CanPlayValorant = (!isWin11 || sbOn)
		status.GpuDesc = riotT(lang, "riot.status.30hx_gpu_desc")
		if !isWin11 || sbOn {
			status.ValorantDesc = riotT(lang, "riot.status.30hx_val_ready")
			status.Recommendation = riotT(lang, "riot.status.30hx_rec_ready")
		} else {
			status.ValorantDesc = riotT(lang, "riot.status.30hx_val_need_sb")
			status.Recommendation = riotT(lang, "riot.status.30hx_rec_need_sb")
		}
		status.CompletionTitle = riotT(lang, "riot.status.30hx_comp_title")
		status.CompletionDetail = riotT(lang, "riot.status.30hx_comp_detail")
		banner += riotT(lang, "riot.status.30hx_banner")

	default:
		status.HasTensorCore = false
		status.NeedsEFISigning = false
		status.RecommendedSecureBoot = "ENABLED"
		status.CanPlayValorant = (!isWin11 || sbOn)
		status.GpuDesc = riotT(lang, "riot.status.unknown_gpu_desc", map[string]any{"name": gpuName})
		if !isWin11 || sbOn {
			status.ValorantDesc = riotT(lang, "riot.status.unknown_val_ready")
			status.Recommendation = riotT(lang, "riot.status.unknown_rec_ready")
		} else {
			status.ValorantDesc = riotT(lang, "riot.status.unknown_val_need_sb")
			status.Recommendation = riotT(lang, "riot.status.unknown_rec_need_sb")
		}
		status.CompletionTitle = riotT(lang, "riot.status.unknown_comp_title")
		status.CompletionDetail = riotT(lang, "riot.status.unknown_comp_detail")
		banner += riotT(lang, "riot.status.unknown_banner")
	}

	banner += riotT(lang, "riot.status.banner_footer")
	status.BannerText = banner
	return status
}

// GetBiosRebootGuide xuất nội dung hướng dẫn thao tác trong BIOS Setup
func GetBiosRebootGuide(res *SigningResult) string {
	return GetBiosRebootGuideForLang(i18n.LangVI, res)
}

// GetBiosRebootGuideForLang returns the localized BIOS key-enrollment reboot guide.
func GetBiosRebootGuideForLang(lang string, res *SigningResult) string {
	espLine := ""
	if res != nil && res.CertPathESP != "" {
		espLine = riotT(lang, "riot.guide.bios_esp_line", map[string]any{"esp": res.CertPathESP})
	}
	certC, certDesk := "", ""
	if res != nil {
		certC = res.CertPathC
		certDesk = res.CertPathDesktop
	}
	return riotT(lang, "riot.guide.bios_reboot", map[string]any{
		"cert_c":       certC,
		"cert_desktop": certDesk,
		"esp_line":     espLine,
	})
}

// GetTensorGuide tạo nội dung hướng dẫn bảo lưu Gen 2 và Tensor Core
func GetTensorGuide(isWin11, is40HX bool) string {
	return GetTensorGuideForLang(i18n.LangVI, isWin11, is40HX)
}

// GetTensorGuideForLang returns the localized PCIe Gen 2 & Tensor Core preservation guide.
func GetTensorGuideForLang(lang string, isWin11, is40HX bool) string {
	_ = isWin11
	_ = is40HX
	return riotT(lang, "riot.guide.tensor")
}

func getRiotConfirmOptimize(lang string) (string, string) {
	return riotT(lang, "riot.gui.confirm_opt_title"), riotT(lang, "riot.gui.confirm_opt_body")
}

func getRiotConfirmEFISign(lang string) (string, string) {
	return riotT(lang, "riot.gui.confirm_efi_title"), riotT(lang, "riot.gui.confirm_efi_body")
}
