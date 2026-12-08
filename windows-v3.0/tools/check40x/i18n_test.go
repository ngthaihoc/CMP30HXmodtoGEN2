package main

import (
	"strings"
	"testing"

	"40hxcore/i18n"
)

func TestCheck40xLanguageResolutionAndAdvice(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	if err := i18n.SaveUserLang("zh"); err != nil {
		t.Fatal(err)
	}
	t.Setenv("CMP_UI_LANG", "en")

	// 1. CLI arg wins over CMP_UI_LANG and lang.txt without modifying lang.txt
	if got := resolveCheckLang([]string{"40HXCheck.exe", "-lang", "vi"}); got != "vi" {
		t.Fatalf("resolveCheckLang CLI override=%q want vi", got)
	}
	// 2. CMP_UI_LANG wins over lang.txt
	if got := resolveCheckLang([]string{"40HXCheck.exe"}); got != "en" {
		t.Fatalf("resolveCheckLang env override=%q want en", got)
	}
	// 3. Invalid CLI arg falls back to CMP_UI_LANG, and invalid env falls back to lang.txt
	t.Setenv("CMP_UI_LANG", "invalid")
	if got := resolveCheckLang([]string{"40HXCheck.exe", "-lang=bogus"}); got != "zh" {
		t.Fatalf("resolveCheckLang fallback to lang.txt=%q want zh", got)
	}

	// Verify linkAdvice / missingTaskAdvice / knownIssuesBlock translate cleanly across vi/en/zh
	var prev string
	for _, lang := range []string{"vi", "en", "zh"} {
		adv := missingTaskAdviceForLang(lang, true, false, 1, 1)
		lnk := linkAdviceForLang(lang, true, false, false, 1, 2)
		ki := knownIssuesBlockForLang(lang, true)
		if !strings.Contains(adv, "CMP 30HX") || !strings.Contains(lnk, "CMP 30HX") || !strings.Contains(ki, "TU116") {
			t.Fatalf("[%s] missing required technical terms: adv=%q lnk=%q ki=%q", lang, adv, lnk, ki)
		}
		// Never suggest 40HX reset/EFI/Gen3 on CMP 30HX in any language
		combined := adv + "\n" + lnk + "\n" + ki
		for _, forbidden := range []string{"-hard", "Stage2", "Root Link Disable", "Gen3"} {
			if strings.Contains(combined, forbidden) {
				t.Fatalf("[%s] unsafe reset term %q found for CMP 30HX", lang, forbidden)
			}
		}
		if adv == prev {
			t.Fatalf("[%s] advice identical to previous lang (%q)", lang, prev)
		}
		prev = adv
	}
}
