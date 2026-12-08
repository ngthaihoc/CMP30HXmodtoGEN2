package i18n

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"

	"golang.org/x/sys/windows"
)

const (
	LangVI = "vi"
	LangEN = "en"
	LangZH = "zh"
)

var (
	procGetUserDefaultUILanguage = syscall.NewLazyDLL("kernel32.dll").NewProc("GetUserDefaultUILanguage")
	saveMu                       sync.Mutex
)

// SupportedLangs returns the internal language keys in display order.
func SupportedLangs() []string {
	return []string{LangVI, LangEN, LangZH}
}

// HTMLLang returns the BCP 47 tag suitable for the HTML lang attribute.
func HTMLLang(lang string) string {
	switch NormalizeLang(lang) {
	case LangEN:
		return "en"
	case LangZH:
		return "zh-CN"
	default:
		return "vi"
	}
}

// DisplayName returns the native label for a supported language code.
func DisplayName(lang string) string {
	switch NormalizeLang(lang) {
	case LangEN:
		return "English"
	case LangZH:
		return "简体中文"
	default:
		return "Tiếng Việt"
	}
}

// ParseLang normalizes known language codes and aliases, returning false for invalid/empty input.
func ParseLang(raw string) (string, bool) {
	l := strings.ToLower(strings.TrimSpace(strings.TrimPrefix(raw, "\xEF\xBB\xBF")))
	if l == "" {
		return "", false
	}
	switch {
	case l == "en" || l == "english" || strings.HasPrefix(l, "en-") || strings.HasPrefix(l, "en_"):
		return LangEN, true
	case l == "zh" || l == "cn" || l == "chs" || l == "cht" || l == "chinese" ||
		strings.HasPrefix(l, "zh-") || strings.HasPrefix(l, "zh_") || strings.Contains(l, "china"):
		return LangZH, true
	case l == "vi" || l == "vn" || l == "vietnamese" || strings.HasPrefix(l, "vi-") || strings.HasPrefix(l, "vi_"):
		return LangVI, true
	default:
		return "", false
	}
}

// NormalizeLang normalizes raw into vi, en, or zh, falling back to vi for unknown codes.
func NormalizeLang(raw string) string {
	if code, ok := ParseLang(raw); ok {
		return code
	}
	return LangVI
}

// UserLangFilePath returns %LOCALAPPDATA%\40HXUnlock\lang.txt (or cache/temp fallback).
func UserLangFilePath() string {
	base := strings.TrimSpace(os.Getenv("LOCALAPPDATA"))
	if base == "" {
		if uc, err := os.UserCacheDir(); err == nil && uc != "" {
			base = uc
		} else {
			base = os.TempDir()
		}
	}
	return filepath.Join(base, "40HXUnlock", "lang.txt")
}

// ProgramDataLangFilePath returns %ProgramData%\40HXUnlock\lang.txt.
func ProgramDataLangFilePath() string {
	pd := strings.TrimSpace(os.Getenv("ProgramData"))
	if pd == "" {
		pd = `C:\ProgramData`
	}
	return filepath.Join(pd, "40HXUnlock", "lang.txt")
}

// ReadLangFile reads a 1-line plain UTF-8 lang.txt preference file safely.
func ReadLangFile(path string) (string, bool) {
	if strings.TrimSpace(path) == "" {
		return "", false
	}
	raw, err := os.ReadFile(path)
	if err != nil || len(raw) == 0 || len(raw) > 256 {
		return "", false
	}
	s := strings.TrimPrefix(string(raw), "\xEF\xBB\xBF")
	s = strings.TrimRight(s, "\r\n \t")
	s = strings.TrimLeft(s, " \t")
	if s == "" || strings.ContainsAny(s, "\r\n") {
		return "", false
	}
	return ParseLang(s)
}

// SaveLangToFile atomically writes a normalized single-line language code to path.
func SaveLangToFile(path, lang string) error {
	return SaveLangToFileWithRename(path, lang, nil)
}

// SaveLangToFileWithRename atomically writes lang using a custom rename hook (for tests).
func SaveLangToFileWithRename(path, lang string, renameFn func(oldpath, newpath string) error) error {
	code, ok := ParseLang(lang)
	if !ok {
		return fmt.Errorf("unsupported language: %q", lang)
	}
	if strings.TrimSpace(path) == "" {
		return fmt.Errorf("empty language file path")
	}

	saveMu.Lock()
	defer saveMu.Unlock()

	dir := filepath.Dir(path)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	tmp, err := os.CreateTemp(dir, ".lang.*.tmp")
	if err != nil {
		return err
	}
	tmpName := tmp.Name()
	cleanupTmp := func() {
		_ = os.Remove(tmpName)
	}

	if _, err := tmp.WriteString(code + "\n"); err != nil {
		_ = tmp.Close()
		cleanupTmp()
		return err
	}
	if err := tmp.Sync(); err != nil {
		_ = tmp.Close()
		cleanupTmp()
		return err
	}
	if err := tmp.Close(); err != nil {
		cleanupTmp()
		return err
	}

	if renameFn != nil {
		if err := renameFn(tmpName, path); err != nil {
			cleanupTmp()
			return err
		}
		return nil
	}

	var lastErr error
	for attempt := 0; attempt < 5; attempt++ {
		if err := os.Rename(tmpName, path); err == nil {
			return nil
		} else {
			lastErr = err
		}
		time.Sleep(5 * time.Millisecond)
	}
	cleanupTmp()
	return lastErr
}

// SaveUserLang atomically persists the user's explicit language selection to %LOCALAPPDATA%\40HXUnlock\lang.txt.
func SaveUserLang(lang string) error {
	return SaveLangToFile(UserLangFilePath(), lang)
}

// IsElevated reports whether the current process has an elevated administrator token.
func IsElevated() bool {
	tok := windows.GetCurrentProcessToken()
	return tok.IsElevated()
}

// DetectWindowsUILanguage returns the OS UI language if it maps to vi/en/zh, or "" otherwise.
func DetectWindowsUILanguage() string {
	r, _, _ := procGetUserDefaultUILanguage.Call()
	primary := uint16(r) & 0x3ff
	switch primary {
	case 0x04: // LANG_CHINESE
		return LangZH
	case 0x09: // LANG_ENGLISH
		return LangEN
	case 0x2a: // LANG_VIETNAMESE
		return LangVI
	default:
		return ""
	}
}

// ResolveOptions configures language priority resolution without side effects.
type ResolveOptions struct {
	Explicit            string
	EnvVars             []string
	UserPrefPath        string
	ProgramDataPrefPath string
	AllowProgramData    bool
	DetectOS            func() string
}

// Resolve chooses the active language following:
// explicit arg -> session env vars -> saved user lang.txt -> (elevated ProgramData fallback) -> Windows UI lang -> vi.
func Resolve(opts ResolveOptions) string {
	if code, ok := ParseLang(opts.Explicit); ok {
		return code
	}
	for _, envName := range opts.EnvVars {
		if strings.TrimSpace(envName) == "" {
			continue
		}
		if code, ok := ParseLang(os.Getenv(envName)); ok {
			return code
		}
	}
	userPath := opts.UserPrefPath
	if userPath == "" {
		userPath = UserLangFilePath()
	}
	if code, ok := ReadLangFile(userPath); ok {
		return code
	}
	if opts.AllowProgramData {
		pdPath := opts.ProgramDataPrefPath
		if pdPath == "" {
			pdPath = ProgramDataLangFilePath()
		}
		if code, ok := ReadLangFile(pdPath); ok {
			return code
		}
	}
	detectOS := opts.DetectOS
	if detectOS == nil {
		detectOS = DetectWindowsUILanguage
	}
	if code, ok := ParseLang(detectOS()); ok {
		return code
	}
	return LangVI
}

// ResolveForEntry resolves the language for a tool entry point with standard paths and elevation fallback.
func ResolveForEntry(explicit string, envVars ...string) string {
	return Resolve(ResolveOptions{
		Explicit:         explicit,
		EnvVars:          envVars,
		AllowProgramData: IsElevated(),
	})
}
