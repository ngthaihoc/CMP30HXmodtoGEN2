package i18n_test

import (
	"strings"
	"testing"

	"40hxcore/i18n"
)

func TestCatalogTranslationAndFallback(t *testing.T) {
	// Direct translation + named placeholder substitution (single pass)
	vi := i18n.T("vi", "error_prompt.summary", map[string]any{"code": "GEN1_STUCK", "step": "gen2_negotiate"})
	if !strings.Contains(vi, "GEN1_STUCK") || !strings.Contains(vi, "gen2_negotiate") {
		t.Fatalf("unexpected vi translation: %q", vi)
	}
	en := i18n.T("en-US", "error_prompt.summary", map[string]any{"code": "GEN1_STUCK", "step": "gen2_negotiate"})
	if en != "Operation failed (GEN1_STUCK) at step 'gen2_negotiate'." {
		t.Fatalf("unexpected en translation: %q", en)
	}
	zh := i18n.T("zh-Hans", "error_prompt.summary", map[string]any{"code": "GEN1_STUCK", "step": "gen2_negotiate"})
	if !strings.Contains(zh, "gen2_negotiate") || !strings.Contains(zh, "GEN1_STUCK") {
		t.Fatalf("unexpected zh translation: %q", zh)
	}

	// Single-pass safety: param value containing {code} must not be re-expanded
	safe := i18n.FormatTemplate("step={step} code={code}", map[string]any{
		"step": "{code}",
		"code": "REAL",
	})
	if safe != "step={code} code=REAL" {
		t.Fatalf("FormatTemplate double-expanded placeholder: %q", safe)
	}

	// Missing key returns key name cleanly
	if got := i18n.T("en", "nonexistent.key"); got != "nonexistent.key" {
		t.Fatalf("missing key = %q, want 'nonexistent.key'", got)
	}

	// Merged dictionary falls back to vi for missing/empty keys in target language
	merged := i18n.MergeWithFallback(
		map[string]string{"a": "Xin chào {x}", "b": "Tạm biệt"},
		map[string]string{"a": "Hello {x}", "b": ""},
	)
	if merged["a"] != "Hello {x}" || merged["b"] != "Tạm biệt" {
		t.Fatalf("unexpected merged dict: %+v", merged)
	}

	all := i18n.AllDictionaries()
	if len(all) != 3 || all["vi"]["common.lang_name"] == "" || all["en"]["common.lang_name"] == "" || all["zh"]["common.lang_name"] == "" {
		t.Fatalf("AllDictionaries incomplete: %+v", all)
	}
}
