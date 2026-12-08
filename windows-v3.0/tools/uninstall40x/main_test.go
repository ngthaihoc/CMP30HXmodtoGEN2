package main

import (
	"strings"
	"testing"

	"40hxcore/i18n"
)

func TestUninstall40xLanguageResolutionAndSecurityOriginal(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	if err := i18n.SaveUserLang("zh"); err != nil {
		t.Fatal(err)
	}
	t.Setenv("CMP_UI_LANG", "en")

	opts := parseUninstallOpts([]string{"40HXUninstaller.exe", "-silent", "-lang", "vi"})
	if !opts.silent || opts.lang != "vi" {
		t.Fatalf("parseUninstallOpts CLI=%+v", opts)
	}
	optsEnv := parseUninstallOpts([]string{"40HXUninstaller.exe"})
	if optsEnv.silent || optsEnv.lang != "en" {
		t.Fatalf("parseUninstallOpts env=%+v", optsEnv)
	}
	t.Setenv("CMP_UI_LANG", "bogus")
	optsSaved := parseUninstallOpts([]string{"40HXUninstaller.exe"})
	if optsSaved.lang != "zh" {
		t.Fatalf("parseUninstallOpts fallback lang.txt=%q want zh", optsSaved.lang)
	}

	// Security/persistence warnings keep original Vietnamese text in EN/ZH
	seenTitles := map[string]string{}
	for _, lang := range []string{"vi", "en", "zh"} {
		seenTitles[lang] = i18n.T(lang, "uninstall.app_title")
		espMsg := formatUninstallEspFail(lang, "disk locked")
		doneMsg := formatUninstallSummaryMsg(lang, "leftover-task", `C:\Temp\40HX_uninstaller.log`)
		if !strings.Contains(espMsg, "disk locked") || !strings.Contains(doneMsg, "leftover-task") {
			t.Fatalf("[%s] missing dynamic error/leftover details", lang)
		}
		if lang != "vi" && !strings.Contains(doneMsg, "Fast Startup") {
			t.Fatalf("[%s] expected Fast Startup technical term in %q", lang, doneMsg)
		}
		if lang != "vi" && !strings.Contains(espMsg, "Khôi phục EFI thất bại") {
			t.Fatalf("[%s] expected Vietnamese original persistence warning preserved in %q", lang, espMsg)
		}
	}
	if seenTitles["vi"] == seenTitles["en"] || seenTitles["en"] == seenTitles["zh"] {
		t.Fatalf("app titles must differ across languages: %+v", seenTitles)
	}
}
