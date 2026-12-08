package i18n

import (
	"embed"
	"encoding/json"
	"fmt"
	"strings"
	"sync"
)

//go:embed locales/*.json
var localeFS embed.FS

var (
	catalogOnce sync.Once
	catalogData map[string]map[string]string
)

func loadCatalog() map[string]map[string]string {
	catalogOnce.Do(func() {
		catalogData = make(map[string]map[string]string, 3)
		for _, lang := range SupportedLangs() {
			m := make(map[string]string)
			raw, err := localeFS.ReadFile("locales/" + lang + ".json")
			if err == nil {
				_ = json.Unmarshal(raw, &m)
			}
			catalogData[lang] = m
		}
	})
	return catalogData
}

// MergeWithFallback merges target over fallback (vi), preserving fallback strings for missing/empty keys.
func MergeWithFallback(fallback, target map[string]string) map[string]string {
	out := make(map[string]string, len(fallback)+len(target))
	for k, v := range fallback {
		out[k] = v
	}
	for k, v := range target {
		if strings.TrimSpace(v) != "" {
			out[k] = v
		}
	}
	return out
}

// Dictionary returns a copy of the dictionary for lang merged with vi fallback.
func Dictionary(lang string) map[string]string {
	cats := loadCatalog()
	norm := NormalizeLang(lang)
	return MergeWithFallback(cats[LangVI], cats[norm])
}

// AllDictionaries returns merged dictionaries for vi, en, and zh.
func AllDictionaries() map[string]map[string]string {
	out := make(map[string]map[string]string, 3)
	for _, lang := range SupportedLangs() {
		out[lang] = Dictionary(lang)
	}
	return out
}

// FormatTemplate replaces {name} placeholders in tmpl using args in a single pass.
func FormatTemplate(tmpl string, args map[string]any) string {
	if len(args) == 0 || !strings.ContainsRune(tmpl, '{') {
		return tmpl
	}
	var b strings.Builder
	b.Grow(len(tmpl))
	for i := 0; i < len(tmpl); {
		if tmpl[i] == '{' {
			if end := strings.IndexByte(tmpl[i+1:], '}'); end > 0 {
				name := tmpl[i+1 : i+1+end]
				if val, ok := args[name]; ok {
					b.WriteString(fmt.Sprint(val))
					i = i + 1 + end + 1
					continue
				}
			}
		}
		b.WriteByte(tmpl[i])
		i++
	}
	return b.String()
}

// T looks up key in lang (falling back to vi, then key itself) and substitutes optional named args.
func T(lang, key string, args ...map[string]any) string {
	cats := loadCatalog()
	norm := NormalizeLang(lang)
	tmpl := ""
	if dict, ok := cats[norm]; ok {
		tmpl = dict[key]
	}
	if strings.TrimSpace(tmpl) == "" {
		if viDict, ok := cats[LangVI]; ok {
			tmpl = viDict[key]
		}
	}
	if strings.TrimSpace(tmpl) == "" {
		tmpl = key
	}
	if len(args) > 0 && args[0] != nil {
		return FormatTemplate(tmpl, args[0])
	}
	return tmpl
}

// Format is an alias for T with explicit parameter map.
func Format(lang, key string, args map[string]any) string {
	return T(lang, key, args)
}
