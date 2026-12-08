package main

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"40hxcore/i18n"
)

func setupFixTestLangEnv(t *testing.T, localAppDataContent string, cmpUILang string) {
	t.Helper()
	tmp := t.TempDir()
	localApp := filepath.Join(tmp, "LocalAppData")
	if err := os.MkdirAll(filepath.Join(localApp, "40HXUnlock"), 0755); err != nil {
		t.Fatalf("mkdir localappdata: %v", err)
	}
	if localAppDataContent != "" {
		if err := os.WriteFile(filepath.Join(localApp, "40HXUnlock", "lang.txt"), []byte(localAppDataContent), 0644); err != nil {
			t.Fatalf("write lang.txt: %v", err)
		}
	}
	t.Setenv("LOCALAPPDATA", localApp)
	t.Setenv("ProgramData", filepath.Join(tmp, "ProgramData"))
	t.Setenv("CMP_UI_LANG", cmpUILang)
}

func TestResolveFixLangPriority(t *testing.T) {
	setupFixTestLangEnv(t, "zh\n", "en")
	if got := resolveFixLang("vi"); got != "vi" {
		t.Fatalf("explicit vi should win over env and file, got %q", got)
	}
	if got := resolveFixLang(""); got != "en" {
		t.Fatalf("CMP_UI_LANG=en should win over lang.txt=zh, got %q", got)
	}
	if got := resolveFixLang("invalid-tag"); got != "en" {
		t.Fatalf("invalid explicit flag should fall through to CMP_UI_LANG=en, got %q", got)
	}

	setupFixTestLangEnv(t, "zh\n", "xx-invalid")
	if got := resolveFixLang(""); got != "zh" {
		t.Fatalf("invalid env should fall through to lang.txt=zh, got %q", got)
	}
}

func TestBuildSelfElevateLangArgs(t *testing.T) {
	args := buildSelfElevateArgs("zh", []string{"-fix", "-scan"})
	joined := strings.Join(args, " ")
	if !strings.Contains(joined, "-lang") || !strings.Contains(joined, "zh") {
		t.Fatalf("expected -lang zh in elevated args, got %v", args)
	}
	argsAlready := buildSelfElevateArgs("zh", []string{"-lang", "zh", "-fix"})
	count := 0
	for _, a := range argsAlready {
		if a == "-lang" || strings.HasPrefix(a, "-lang=") {
			count++
		}
	}
	if count != 0 {
		t.Fatalf("expected no duplicate extra -lang arg when already in os.Args, got %v", argsAlready)
	}
}

func TestFormatStatusReportAcrossLangsAndMachinePreservation(t *testing.T) {
	diag := SystemDiagnostic{
		Firmware: FirmwareInfo{
			IsCSM:       true,
			RawValue:    1,
			SecureBoot:  false,
			IsMBR:       true,
		},
		GPU: CMP30HXStatus{
			Detected:         true,
			IsPresent:        true,
			IsHiddenOrGhost:  false,
			DeviceInstanceID: `PCI\VEN_10DE&DEV_2189&SUBSYS_408A1458\4&1234&0&0008`,
			DriverClassIndex: "0001",
			DriverDesc:       "NVIDIA CMP 30HX",
			DriverVersion:    "32.0.15.6094",
			ProblemCode:      43,
			ProblemDesc:      "CM_PROB_FAILED_POST_START",
			HasD3ColdBlocked: true,
			HasCASOEnabled:   false,
		},
		Watchdog: true,
	}

	reports := map[string]string{}
	for _, lang := range []string{i18n.LangVI, i18n.LangEN, i18n.LangZH} {
		rep := formatStatusReport(lang, diag)
		reports[lang] = rep

		// Machine-readable tokens must remain intact in every language.
		for _, tok := range []string{
			"(Raw: 1)",
			"false",
			"true",
			`PCI\VEN_10DE&DEV_2189&SUBSYS_408A1458\4&1234&0&0008`,
			"0001",
			"NVIDIA CMP 30HX (32.0.15.6094)",
			"Code 43 (CM_PROB_FAILED_POST_START)",
		} {
			if !strings.Contains(rep, tok) {
				t.Fatalf("[%s] missing invariant token %q in report:\n%s", lang, tok, rep)
			}
		}
	}

	if reports[i18n.LangVI] == reports[i18n.LangEN] || reports[i18n.LangVI] == reports[i18n.LangZH] || reports[i18n.LangEN] == reports[i18n.LangZH] {
		t.Fatalf("expected localized status headers across vi/en/zh")
	}
	if !strings.Contains(reports[i18n.LangVI], "BÁO CÁO CHẨN ĐOÁN CMP 30HX") {
		t.Fatalf("vi header mismatch: %s", reports[i18n.LangVI])
	}
	if !strings.Contains(reports[i18n.LangEN], "DIAGNOSTIC REPORT") {
		t.Fatalf("en header mismatch: %s", reports[i18n.LangEN])
	}
	if !strings.Contains(reports[i18n.LangZH], "诊断报告") {
		t.Fatalf("zh header mismatch: %s", reports[i18n.LangZH])
	}
}

func TestFormatStatusBannerAllStatesAndLangs(t *testing.T) {
	states := []struct {
		name  string
		fw    FirmwareInfo
		gpu   CMP30HXStatus
		watch bool
		token string
	}{
		{
			name:  "missing",
			fw:    FirmwareInfo{IsCSM: true},
			gpu:   CMP30HXStatus{Detected: false, IsPresent: false},
			watch: false,
			token: "Code 45",
		},
		{
			name:  "basic_display",
			fw:    FirmwareInfo{IsCSM: true},
			gpu:   CMP30HXStatus{Detected: true, IsPresent: true, IsBasicDisplay: true},
			watch: true,
			token: "DEV_2189",
		},
		{
			name:  "code_43",
			fw:    FirmwareInfo{IsCSM: false},
			gpu:   CMP30HXStatus{Detected: true, IsPresent: true, ProblemCode: 43},
			watch: true,
			token: "Above 4G",
		},
		{
			name:  "healthy",
			fw:    FirmwareInfo{IsCSM: false},
			gpu:   CMP30HXStatus{Detected: true, IsPresent: true, ProblemCode: 0},
			watch: true,
			token: "Device Manager",
		},
	}

	for _, st := range states {
		banners := map[string]string{}
		for _, lang := range []string{i18n.LangVI, i18n.LangEN, i18n.LangZH} {
			b := formatStatusBanner(lang, st.fw, st.gpu, st.watch)
			banners[lang] = b
			if !strings.Contains(b, st.token) {
				t.Fatalf("[%s/%s] missing invariant token %q in banner:\n%s", st.name, lang, st.token, b)
			}
		}
		if banners[i18n.LangVI] == banners[i18n.LangEN] || banners[i18n.LangEN] == banners[i18n.LangZH] {
			t.Fatalf("[%s] expected distinct translations across vi/en/zh", st.name)
		}
	}
}

func TestDialogsAndBiosGuideAcrossLangs(t *testing.T) {
	for _, lang := range []string{i18n.LangVI, i18n.LangEN, i18n.LangZH} {
		title, body := formatBiosGuide(lang)
		if strings.TrimSpace(title) == "" || !strings.Contains(body, "D3cold") || !strings.Contains(body, "Above 4G Decoding") || !strings.Contains(body, "mbr2gpt") {
			t.Fatalf("[%s] bios guide incomplete: title=%q body=%q", lang, title, body)
		}

		ft, fb := formatFixCompleteDialog(lang)
		if strings.TrimSpace(ft) == "" || !strings.Contains(fb, "D3cold") || !strings.Contains(fb, "Device Manager") {
			t.Fatalf("[%s] fix complete dialog incomplete: %q / %q", lang, ft, fb)
		}

		wt1, wb1 := formatWatchdogDialog(lang, true)
		wt0, wb0 := formatWatchdogDialog(lang, false)
		if strings.TrimSpace(wt1) == "" || wb1 == wb0 || strings.TrimSpace(wt0) == "" {
			t.Fatalf("[%s] watchdog dialog invalid", lang)
		}

		mt1, mb1 := formatMBR2GPTDialog(lang, true, "")
		if strings.TrimSpace(mt1) == "" || !strings.Contains(mb1, "mbr2gpt /convert /allowfullos") || !strings.Contains(mb1, "Resizable BAR") {
			t.Fatalf("[%s] mbr2gpt ready dialog missing technical tokens: %q", lang, mb1)
		}
		// Security/system-conversion guidance for EN/ZH must still preserve original VI line or term reference cleanly.
		mt0, mb0 := formatMBR2GPTDialog(lang, false, "MBR2GPT: Disk layout validation failed")
		if strings.TrimSpace(mt0) == "" || !strings.Contains(mb0, "MBR2GPT: Disk layout validation failed") {
			t.Fatalf("[%s] mbr2gpt failure dialog lost raw tool output: %q", lang, mb0)
		}
	}
}

func TestLocalizedStepLogPreservesTechnicalTokens(t *testing.T) {
	var viBuf, enBuf, zhBuf bytes.Buffer
	logFixStart(&viBuf, i18n.LangVI)
	logFixStart(&enBuf, i18n.LangEN)
	logFixStart(&zhBuf, i18n.LangZH)
	if viBuf.String() == enBuf.String() || enBuf.String() == zhBuf.String() {
		t.Fatalf("expected localized step start banners")
	}
	for _, s := range []string{viBuf.String(), enBuf.String(), zhBuf.String()} {
		if !strings.Contains(s, "CMP 30HX") {
			t.Fatalf("expected CMP 30HX preserved in %q", s)
		}
	}
}
