package main

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"40hxcore/i18n"
)

func setupRiotTestLangEnv(t *testing.T, langFileContent, cmpEnv string) {
	t.Helper()
	tmp := t.TempDir()
	localApp := filepath.Join(tmp, "LocalAppData")
	if err := os.MkdirAll(filepath.Join(localApp, "40HXUnlock"), 0755); err != nil {
		t.Fatalf("mkdir: %v", err)
	}
	if langFileContent != "" {
		if err := os.WriteFile(filepath.Join(localApp, "40HXUnlock", "lang.txt"), []byte(langFileContent), 0644); err != nil {
			t.Fatalf("write lang.txt: %v", err)
		}
	}
	t.Setenv("LOCALAPPDATA", localApp)
	t.Setenv("ProgramData", filepath.Join(tmp, "ProgramData"))
	t.Setenv("CMP_UI_LANG", cmpEnv)
}

func TestResolveRiotLangPriority(t *testing.T) {
	setupRiotTestLangEnv(t, "vi\n", "zh")
	if got := resolveRiotLang("en"); got != "en" {
		t.Fatalf("explicit en should beat env/file, got %q", got)
	}
	if got := resolveRiotLang("invalid-lang"); got != "zh" {
		t.Fatalf("invalid explicit should fall through to CMP_UI_LANG=zh, got %q", got)
	}

	setupRiotTestLangEnv(t, "zh\n", "invalid-env")
	if got := resolveRiotLang(""); got != "zh" {
		t.Fatalf("invalid env should fall through to lang.txt=zh, got %q", got)
	}
}

func TestParseFlagsWithLangAndElevated(t *testing.T) {
	opts, err := ParseFlags([]string{"-lang", "zh", "-elevated", "-silent", "-optimize", "-confirm-riot"})
	if err != nil {
		t.Fatalf("ParseFlags failed: %v", err)
	}
	if opts.Lang != "zh" || !opts.Elevated || !opts.Silent || !opts.Optimize || !opts.Confirmed {
		t.Fatalf("unexpected opts: %+v", opts)
	}
}

func TestEvaluateRiotStatusForLangAcrossLanguages(t *testing.T) {
	for _, tc := range []struct {
		name     string
		deviceID uint16
		sbOn     bool
		win11    bool
		wantSB   string
	}{
		{"40hx_win10_sb_off", DeviceIDCMP40HX, false, false, "DISABLED"},
		{"40hx_win11_sb_on", DeviceIDCMP40HX, true, true, "CUSTOM_ENROLL_ENABLED"},
		{"30hx_win11_sb_on", DeviceIDCMP30HX, true, true, "ENABLED"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			seen := map[string]RiotStatus{}
			for _, lang := range []string{i18n.LangVI, i18n.LangEN, i18n.LangZH} {
				st := EvaluateRiotStatusForLang(lang, tc.deviceID, "", tc.sbOn, tc.win11)
				seen[lang] = st
				if st.RecommendedSecureBoot != tc.wantSB {
					t.Fatalf("[%s] RecommendedSecureBoot = %q, want %q", lang, st.RecommendedSecureBoot, tc.wantSB)
				}
				if strings.TrimSpace(st.BannerText) == "" || strings.TrimSpace(st.CompletionDetail) == "" {
					t.Fatalf("[%s] empty banner or completion detail", lang)
				}
			}
			if seen[i18n.LangVI].BannerText == seen[i18n.LangEN].BannerText || seen[i18n.LangEN].BannerText == seen[i18n.LangZH].BannerText {
				t.Fatalf("expected distinct localized BannerText across vi/en/zh")
			}
		})
	}
}

func TestGuidesAndConfirmationsPreserveVIAndTechnicalTerms(t *testing.T) {
	res := &SigningResult{
		CertPathC:       `C:\CMP40HX_Key.cer`,
		CertPathDesktop: `C:\Users\Test\Desktop\CMP40HX_Key.cer`,
		CertPathESP:     `S:\CMP40HX_Key.cer`,
	}
	for _, lang := range []string{i18n.LangVI, i18n.LangEN, i18n.LangZH} {
		bios := GetBiosRebootGuideForLang(lang, res)
		for _, tok := range []string{"40HXUNLK.EFI", "CMP40HX_Key.cer", "Key Management", "Authorized Signatures (db)", "Secure Boot", `S:\CMP40HX_Key.cer`} {
			if !strings.Contains(bios, tok) {
				t.Fatalf("[%s] bios guide missing %q", lang, tok)
			}
		}

		tensor := GetTensorGuideForLang(lang, true, true)
		for _, tok := range []string{"40HXUNLK.EFI", "SS0=0x88888888", "Key Management", "Append db", "Dual Boot"} {
			if !strings.Contains(tensor, tok) {
				t.Fatalf("[%s] tensor guide missing %q", lang, tok)
			}
		}

		aspm := GetGen2AspmExplanationForLang(lang)
		for _, tok := range []string{"ASPM", "Render Test", "PCIe x16 2.0"} {
			if !strings.Contains(aspm, tok) {
				t.Fatalf("[%s] ASPM guide missing %q", lang, tok)
			}
		}

		optTitle, optWarn := getRiotConfirmOptimize(lang)
		efiTitle, efiWarn := getRiotConfirmEFISign(lang)
		if strings.TrimSpace(optTitle) == "" || strings.TrimSpace(efiTitle) == "" {
			t.Fatalf("[%s] empty confirm dialog title", lang)
		}
		if lang != i18n.LangVI {
			if !strings.Contains(optWarn, "Bản gốc VI:") || !strings.Contains(efiWarn, "Bản gốc VI:") {
				t.Fatalf("[%s] security/persistence confirmation must keep original VI notice:\nopt=%s\nefi=%s", lang, optWarn, efiWarn)
			}
		}
	}
}

func TestRunCLIMultiLangErrorsAndJSON(t *testing.T) {
	setupRiotTestLangEnv(t, "vi\n", "")

	// Unconfirmed optimize error across vi/en/zh still points to -confirm-riot / -y.
	var errMsgs []string
	for _, lang := range []string{i18n.LangVI, i18n.LangEN, i18n.LangZH} {
		var buf bytes.Buffer
		err := RunCLI(CLIOptions{Optimize: true, Lang: lang}, &buf, &mockUEFIManager{})
		if err == nil || !strings.Contains(err.Error(), "-confirm-riot") {
			t.Fatalf("[%s] expected -confirm-riot confirmation error, got %v", lang, err)
		}
		errMsgs = append(errMsgs, err.Error())
	}
	if errMsgs[0] == errMsgs[1] || errMsgs[1] == errMsgs[2] {
		t.Fatalf("expected distinct localized confirmation errors, got %v", errMsgs)
	}

	// JSON status invariants across all three languages + invalid lang fallthrough.
	var payloads []RiotStatus
	for _, lang := range []string{"vi", "en", "zh", "invalid-code"} {
		var buf bytes.Buffer
		if err := RunCLI(CLIOptions{Silent: true, JSONStatus: true, Lang: lang}, &buf, nil); err != nil {
			t.Fatalf("[%s] JSONStatus failed: %v", lang, err)
		}
		var st RiotStatus
		if err := json.Unmarshal(buf.Bytes(), &st); err != nil {
			t.Fatalf("[%s] invalid JSON output: %v\n%s", lang, err, buf.String())
		}
		payloads = append(payloads, st)
	}
	for i := 1; i < len(payloads); i++ {
		if payloads[i].Model != payloads[0].Model ||
			payloads[i].RecommendedSecureBoot != payloads[0].RecommendedSecureBoot ||
			payloads[i].NeedsEFISigning != payloads[0].NeedsEFISigning {
			t.Fatalf("JSON invariant fields changed between runs: base=%+v got=%+v", payloads[0], payloads[i])
		}
	}
}
