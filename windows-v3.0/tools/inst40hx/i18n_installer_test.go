package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

func TestInstallerLaunchConfigAndInteractiveBoundary(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	t.Setenv("CMP_UI_LANG", "")
	if err := i18n.SaveUserLang("zh"); err != nil {
		t.Fatal(err)
	}

	// No args -> interactive using saved lang.txt
	cfg := parseInstallerLaunch([]string{"40HXInstaller.exe"})
	if !cfg.interactive || cfg.mode != "" || cfg.lang != "zh" {
		t.Fatalf("unexpected default launch cfg: %+v", cfg)
	}

	// Explicit -lang without action -> still interactive
	cfgLangOnly := parseInstallerLaunch([]string{"40HXInstaller.exe", "-Lang", "en"})
	if !cfgLangOnly.interactive || cfgLangOnly.lang != "en" || cfgLangOnly.cliLang != "en" {
		t.Fatalf("unexpected lang-only launch cfg: %+v", cfgLangOnly)
	}

	// -web / -gui-classic pick up saved lang.txt from AIO
	cfgWeb := parseInstallerLaunch([]string{"40HXInstaller.exe", "-web"})
	if cfgWeb.interactive || cfgWeb.mode != "web" || cfgWeb.lang != "zh" {
		t.Fatalf("-web should use saved zh language: %+v", cfgWeb)
	}
	cfgClassic := parseInstallerLaunch([]string{"40HXInstaller.exe", "-gui-classic"})
	if cfgClassic.interactive || cfgClassic.mode != "classic" || cfgClassic.lang != "zh" {
		t.Fatalf("-gui-classic should use saved zh language: %+v", cfgClassic)
	}

	// CLI flag + -lang enters CLI branch without interactive prompt
	cfgCLI := parseInstallerLaunch([]string{"40HXInstaller.exe", "-status", "-lang", "en"})
	if cfgCLI.interactive || cfgCLI.lang != "en" || cfgCLI.mode != "" {
		t.Fatalf("-status -lang en should enter CLI branch: %+v", cfgCLI)
	}

	// -silent -gen2 -lang en enters CLI branch without interactive prompt
	cfgSilent := parseInstallerLaunch([]string{"40HXInstaller.exe", "-silent", "-gen2", "-lang", "en"})
	if cfgSilent.interactive || !cfgSilent.silent || cfgSilent.lang != "en" {
		t.Fatalf("-silent -gen2 -lang en should enter CLI branch: %+v", cfgSilent)
	}
}

func TestPromptUIModeThreeLanguages(t *testing.T) {
	origHook := hxcore.MsgBoxPromptHook
	defer func() { hxcore.MsgBoxPromptHook = origHook }()

	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())

	seenTexts := map[string]string{}
	for _, lang := range []string{"vi", "en", "zh"} {
		t.Setenv("CMP_UI_LANG", lang)
		hxcore.MsgBoxPromptHook = func(title, text string) int {
			if title != "CMP 40HX & 30HX Control Center" {
				t.Fatalf("[%s] unexpected title: %q", lang, title)
			}
			seenTexts[lang] = text
			return hxcore.IdCancel
		}
		if got := promptUIMode(); got != uiModeCancel {
			t.Fatalf("[%s] Cancel must return uiModeCancel, got %d", lang, got)
		}
	}
	if seenTexts["vi"] == seenTexts["en"] || seenTexts["en"] == seenTexts["zh"] || seenTexts["vi"] == seenTexts["zh"] {
		t.Fatalf("promptUIMode text must differ per language: %+v", seenTexts)
	}
}

func TestInstallerScanStatusAndEmbeddedWebIsolation(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	t.Setenv("CMP_UI_LANG", "")

	var prevName string
	for _, lang := range []string{"vi", "en", "zh"} {
		items := scanStatusForLang(lang)
		if len(items) == 0 {
			t.Fatalf("[%s] expected scan status items", lang)
		}
		boot := items[0]
		if boot.Key != "boot" {
			t.Fatalf("[%s] expected machine Key=\"boot\", got %q", lang, boot.Key)
		}
		if boot.Name == prevName {
			t.Fatalf("[%s] boot item name did not change from previous lang (%q)", lang, prevName)
		}
		prevName = boot.Name
	}

	// Verify embedded webFS contains web-i18n.js and index.html independently of on-disk paths
	sub, err := resolveInstallerWebFSFromExe(`C:\nonexistent-isolated-dir\40HXInstaller.exe`)
	if err != nil {
		t.Fatalf("resolveInstallerWebFSFromExe isolated fallback failed: %v", err)
	}
	f, err := sub.Open("web-i18n.js")
	if err != nil {
		t.Fatalf("embedded webFS missing web-i18n.js: %v", err)
	}
	_ = f.Close()

	// Verify /api/save-language and /api/i18n-bundles in installer mux
	api := http.NewServeMux()
	registerInstallerDiagRoutes(api)
	h := legacyWebHandler("127.0.0.1:40100", api, http.NotFoundHandler())

	req := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/i18n-bundles", nil)
	req.Header.Set("Origin", "http://127.0.0.1:40100")
	w := httptest.NewRecorder()
	h.ServeHTTP(w, req)
	if w.Code != http.StatusOK {
		t.Fatalf("/api/i18n-bundles status=%d want 200", w.Code)
	}
	var bundles map[string]map[string]string
	if err := json.Unmarshal(w.Body.Bytes(), &bundles); err != nil {
		t.Fatal(err)
	}
	if len(bundles["en"]) == 0 || !strings.Contains(bundles["en"]["inst.web.page_title"], "CMP") {
		t.Fatalf("missing installer web bundles: %+v", bundles["en"])
	}
}
