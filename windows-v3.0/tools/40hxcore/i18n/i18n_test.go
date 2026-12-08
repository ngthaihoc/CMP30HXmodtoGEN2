package i18n_test

import (
	"errors"
	"os"
	"path/filepath"
	"sync"
	"testing"

	"40hxcore/i18n"
)

func TestParseAndNormalizeLang(t *testing.T) {
	cases := []struct {
		input    string
		want     string
		wantOK   bool
		wantNorm string
	}{
		{"vi", "vi", true, "vi"},
		{"vi-VN", "vi", true, "vi"},
		{"vi_VN", "vi", true, "vi"},
		{"vn", "vi", true, "vi"},
		{"VN", "vi", true, "vi"},
		{"en", "en", true, "en"},
		{"en-US", "en", true, "en"},
		{"en_GB", "en", true, "en"},
		{"zh", "zh", true, "zh"},
		{"zh-CN", "zh", true, "zh"},
		{"zh-Hans", "zh", true, "zh"},
		{"zh_Hans_CN", "zh", true, "zh"},
		{"cn", "zh", true, "zh"},
		{"chs", "zh", true, "zh"},
		{"cht", "zh", true, "zh"},
		{"", "", false, "vi"},
		{"   ", "", false, "vi"},
		{"fr-FR", "", false, "vi"},
		{"virus", "", false, "vi"},
		{"enable", "", false, "vi"},
		{"invalid-code", "", false, "vi"},
	}
	for _, tc := range cases {
		got, ok := i18n.ParseLang(tc.input)
		if got != tc.want || ok != tc.wantOK {
			t.Errorf("ParseLang(%q) = (%q, %v), want (%q, %v)", tc.input, got, ok, tc.want, tc.wantOK)
		}
		if norm := i18n.NormalizeLang(tc.input); norm != tc.wantNorm {
			t.Errorf("NormalizeLang(%q) = %q, want %q", tc.input, norm, tc.wantNorm)
		}
	}
}

func TestResolvePrecedenceAndInvalidFallthrough(t *testing.T) {
	tmp := t.TempDir()
	userFile := filepath.Join(tmp, "local", "40HXUnlock", "lang.txt")
	pdFile := filepath.Join(tmp, "pd", "40HXUnlock", "lang.txt")

	// Write valid user file and programdata file
	if err := i18n.SaveLangToFile(userFile, "zh-Hans"); err != nil {
		t.Fatalf("SaveLangToFile user: %v", err)
	}
	if err := i18n.SaveLangToFile(pdFile, "vi"); err != nil {
		t.Fatalf("SaveLangToFile pd: %v", err)
	}

	// 1. Explicit wins over env, saved, OS
	t.Setenv("CMP_UI_LANG", "vi")
	got := i18n.Resolve(i18n.ResolveOptions{
		Explicit:            "en-US",
		EnvVars:             []string{"CMP_UI_LANG"},
		UserPrefPath:        userFile,
		ProgramDataPrefPath: pdFile,
		DetectOS:            func() string { return "vi" },
	})
	if got != "en" {
		t.Fatalf("explicit should win, got %q", got)
	}

	// 2. Invalid explicit falls through to env
	got = i18n.Resolve(i18n.ResolveOptions{
		Explicit:            "bogus",
		EnvVars:             []string{"CMP_UI_LANG"},
		UserPrefPath:        userFile,
		ProgramDataPrefPath: pdFile,
		DetectOS:            func() string { return "en" },
	})
	if got != "vi" {
		t.Fatalf("invalid explicit should fall through to env 'vi', got %q", got)
	}

	// 3. Invalid env falls through to saved user lang.txt
	t.Setenv("CMP_UI_LANG", "bad-env")
	got = i18n.Resolve(i18n.ResolveOptions{
		EnvVars:             []string{"CMP_UI_LANG"},
		UserPrefPath:        userFile,
		ProgramDataPrefPath: pdFile,
		DetectOS:            func() string { return "en" },
	})
	if got != "zh" {
		t.Fatalf("invalid env should fall through to saved 'zh', got %q", got)
	}

	// 4. Corrupt user file falls through to OS language ('en-US' -> 'en')
	if err := os.WriteFile(userFile, []byte("{corrupt\ncontent}"), 0o644); err != nil {
		t.Fatalf("write corrupt file: %v", err)
	}
	got = i18n.Resolve(i18n.ResolveOptions{
		EnvVars:             []string{"CMP_UI_LANG"},
		UserPrefPath:        userFile,
		ProgramDataPrefPath: pdFile,
		AllowProgramData:    false,
		DetectOS:            func() string { return "en-US" },
	})
	if got != "en" {
		t.Fatalf("corrupt user file + en-US Windows should resolve 'en', got %q", got)
	}

	// 5. Elevated session with missing personal file reads ProgramData fallback,
	//    but personal choice wins over ProgramData when both exist.
	_ = os.Remove(userFile)
	got = i18n.Resolve(i18n.ResolveOptions{
		UserPrefPath:        userFile,
		ProgramDataPrefPath: pdFile,
		AllowProgramData:    true,
		DetectOS:            func() string { return "en" },
	})
	if got != "vi" {
		t.Fatalf("elevated missing personal file should fall back to ProgramData 'vi', got %q", got)
	}

	if err := i18n.SaveLangToFile(userFile, "zh"); err != nil {
		t.Fatalf("SaveLangToFile user: %v", err)
	}
	got = i18n.Resolve(i18n.ResolveOptions{
		UserPrefPath:        userFile,
		ProgramDataPrefPath: pdFile,
		AllowProgramData:    true,
		DetectOS:            func() string { return "en" },
	})
	if got != "zh" {
		t.Fatalf("personal choice should override ProgramData, got %q", got)
	}

	// 6. All invalid/missing -> default 'vi'
	_ = os.Remove(userFile)
	_ = os.Remove(pdFile)
	got = i18n.Resolve(i18n.ResolveOptions{
		UserPrefPath:        userFile,
		ProgramDataPrefPath: pdFile,
		DetectOS:            func() string { return "ja-JP" },
	})
	if got != "vi" {
		t.Fatalf("all invalid should default to 'vi', got %q", got)
	}
}

func TestSaveLangToFile_AtomicConcurrencyAndPreservesOnFailure(t *testing.T) {
	tmp := t.TempDir()
	path := filepath.Join(tmp, "40HXUnlock", "lang.txt")

	if err := i18n.SaveLangToFile(path, "en"); err != nil {
		t.Fatalf("initial SaveLangToFile: %v", err)
	}
	if got, ok := i18n.ReadLangFile(path); !ok || got != "en" {
		t.Fatalf("ReadLangFile = (%q, %v), want ('en', true)", got, ok)
	}

	// Concurrent writes must leave one valid code
	var wg sync.WaitGroup
	langs := []string{"vi", "en", "zh"}
	for i := 0; i < 24; i++ {
		wg.Add(1)
		go func(idx int) {
			defer wg.Done()
			if err := i18n.SaveLangToFile(path, langs[idx%len(langs)]); err != nil {
				t.Errorf("concurrent SaveLangToFile(%d): %v", idx, err)
			}
		}(i)
	}
	wg.Wait()

	finalLang, ok := i18n.ReadLangFile(path)
	if !ok {
		t.Fatalf("after concurrent writes, ReadLangFile returned ok=false")
	}
	if finalLang != "vi" && finalLang != "en" && finalLang != "zh" {
		t.Fatalf("unexpected final lang %q", finalLang)
	}

	// Failed write (via WriteHook or invalid code) must preserve existing file on disk
	if err := i18n.SaveLangToFile(path, "zh"); err != nil {
		t.Fatalf("set zh: %v", err)
	}
	if err := i18n.SaveLangToFile(path, "invalid"); err == nil {
		t.Fatal("expected error saving invalid lang")
	}
	if got, ok := i18n.ReadLangFile(path); !ok || got != "zh" {
		t.Fatalf("invalid save must preserve 'zh', got (%q, %v)", got, ok)
	}

	errBoom := errors.New("disk full")
	if err := i18n.SaveLangToFileWithRename(path, "vi", func(string, string) error { return errBoom }); !errors.Is(err, errBoom) {
		t.Fatalf("expected errBoom, got %v", err)
	}
	if got, ok := i18n.ReadLangFile(path); !ok || got != "zh" {
		t.Fatalf("failed atomic rename must preserve previous 'zh' on disk, got (%q, %v)", got, ok)
	}
}

func TestReadLangFile_IgnoresBOMAndTrailingWhitespaceRejectsMultiLine(t *testing.T) {
	tmp := t.TempDir()
	p := filepath.Join(tmp, "lang.txt")

	// UTF-8 BOM + CRLF
	if err := os.WriteFile(p, []byte("\xEF\xBB\xBFzh\r\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if got, ok := i18n.ReadLangFile(p); !ok || got != "zh" {
		t.Fatalf("expected ('zh', true), got (%q, %v)", got, ok)
	}

	// Multi-line or extra junk -> invalid
	if err := os.WriteFile(p, []byte("vi\nen\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if got, ok := i18n.ReadLangFile(p); ok {
		t.Fatalf("expected multi-line file to be rejected, got (%q, %v)", got, ok)
	}

	// Empty file -> invalid
	if err := os.WriteFile(p, []byte("  \r\n "), 0o644); err != nil {
		t.Fatal(err)
	}
	if got, ok := i18n.ReadLangFile(p); ok {
		t.Fatalf("expected empty file to be rejected, got (%q, %v)", got, ok)
	}
}

func TestResolveDoesNotWriteLangFile(t *testing.T) {
	tmp := t.TempDir()
	userFile := filepath.Join(tmp, "40HXUnlock", "lang.txt")
	t.Setenv("LOCALAPPDATA", tmp)

	got := i18n.Resolve(i18n.ResolveOptions{
		Explicit:     "en",
		UserPrefPath: userFile,
	})
	if got != "en" {
		t.Fatalf("got %q want 'en'", got)
	}
	if _, err := os.Stat(userFile); !os.IsNotExist(err) {
		t.Fatalf("Resolve must not create lang.txt on disk, stat err=%v", err)
	}
}

func TestHTMLLang(t *testing.T) {
	if got := i18n.HTMLLang("vi"); got != "vi" {
		t.Fatalf("HTMLLang(vi) = %q", got)
	}
	if got := i18n.HTMLLang("en"); got != "en" {
		t.Fatalf("HTMLLang(en) = %q", got)
	}
	if got := i18n.HTMLLang("zh"); got != "zh-CN" {
		t.Fatalf("HTMLLang(zh) = %q", got)
	}
}

func TestHelpersAndPathsAndSaveUserLang(t *testing.T) {
	supported := i18n.SupportedLangs()
	if len(supported) != 3 || supported[0] != "vi" || supported[1] != "en" || supported[2] != "zh" {
		t.Fatalf("unexpected SupportedLangs: %v", supported)
	}
	if i18n.DisplayName("vi") != "Tiếng Việt" || i18n.DisplayName("en") != "English" || i18n.DisplayName("zh") != "简体中文" {
		t.Fatalf("unexpected DisplayName values")
	}

	tmp := t.TempDir()
	t.Setenv("LOCALAPPDATA", tmp)
	t.Setenv("ProgramData", tmp)
	if got := i18n.UserLangFilePath(); got != filepath.Join(tmp, "40HXUnlock", "lang.txt") {
		t.Fatalf("UserLangFilePath() = %q", got)
	}
	if got := i18n.ProgramDataLangFilePath(); got != filepath.Join(tmp, "40HXUnlock", "lang.txt") {
		t.Fatalf("ProgramDataLangFilePath() = %q", got)
	}

	// Fallback when LOCALAPPDATA/ProgramData are empty
	t.Setenv("LOCALAPPDATA", "")
	t.Setenv("ProgramData", "")
	if p := i18n.UserLangFilePath(); p == "" {
		t.Fatal("UserLangFilePath fallback should not be empty")
	}
	if p := i18n.ProgramDataLangFilePath(); p != `C:\ProgramData\40HXUnlock\lang.txt` {
		t.Fatalf("ProgramDataLangFilePath fallback = %q", p)
	}

	t.Setenv("LOCALAPPDATA", tmp)
	if err := i18n.SaveUserLang("en"); err != nil {
		t.Fatalf("SaveUserLang: %v", err)
	}
	t.Setenv("CMP_UI_LANG", "")
	if got := i18n.ResolveForEntry("", "CMP_UI_LANG"); got != "en" {
		t.Fatalf("ResolveForEntry() = %q, want 'en'", got)
	}
	if got := i18n.ResolveForEntry("zh", "CMP_UI_LANG"); got != "zh" {
		t.Fatalf("ResolveForEntry(zh) = %q, want 'zh'", got)
	}

	// Edge cases for ReadLangFile and SaveLangToFile
	if _, ok := i18n.ReadLangFile(""); ok {
		t.Fatal("empty path should return ok=false")
	}
	if _, ok := i18n.ReadLangFile(filepath.Join(tmp, "does-not-exist.txt")); ok {
		t.Fatal("missing file should return ok=false")
	}
	bigFile := filepath.Join(tmp, "big.txt")
	if err := os.WriteFile(bigFile, make([]byte, 300), 0o644); err != nil {
		t.Fatal(err)
	}
	if _, ok := i18n.ReadLangFile(bigFile); ok {
		t.Fatal("oversized file should return ok=false")
	}
	if err := i18n.SaveLangToFile("", "vi"); err == nil {
		t.Fatal("expected error for empty save path")
	}

	// Exercise DetectWindowsUILanguage and IsElevated (smoke, valid values)
	if osLang := i18n.DetectWindowsUILanguage(); osLang != "" && osLang != "vi" && osLang != "en" && osLang != "zh" {
		t.Fatalf("unexpected DetectWindowsUILanguage: %q", osLang)
	}
	_ = i18n.IsElevated()
}

