package main

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	hxcore "40hxcore"
)

func TestBackendLocalizesAcrossViEnZhAndPreservesMachineFields(t *testing.T) {
	oldFind := findGPUProfile
	oldSB := secureBootOn
	findGPUProfile = func() (hxcore.GPUProfile, bool) {
		return hxcore.LookupGPUProfile(0x10DE, 0x2189)
	}
	secureBootOn = func() bool { return false }
	t.Cleanup(func() {
		findGPUProfile = oldFind
		secureBootOn = oldSB
	})

	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	t.Setenv("AIO_LANG", "")

	seenBootNames := map[string]string{}
	seenRiotRecs := map[string]string{}
	seenBusyMsgs := map[string]string{}
	seenRebarMsgs := map[string]string{}

	for _, lang := range []string{"vi", "en", "zh"} {
		t.Setenv("CMP_UI_LANG", lang)
		app := NewApp()
		t.Cleanup(app.closeLogFile)

		if got := app.GetDefaultLanguage(); got != lang {
			t.Fatalf("GetDefaultLanguage()=%q want %q", got, lang)
		}

		rep := app.ScanEnvironment()
		if !rep.Is30HX || rep.DeviceID != 0x2189 {
			t.Fatalf("[%s] machine fields altered: %+v", lang, rep)
		}
		if len(rep.Items) > 0 {
			seenBootNames[lang] = rep.Items[0].Name
		}

		st := app.GetRiotStatus()
		if st.Model != "CMP 30HX" || !st.CanPlayLeagueOfLegends {
			t.Fatalf("[%s] Riot machine fields altered: %+v", lang, st)
		}
		seenRiotRecs[lang] = st.Recommendation

		if !app.tryAcquire("test-lock") {
			t.Fatalf("[%s] tryAcquire failed", lang)
		}
		busy := app.UnlockGen2Now()
		app.releaseOp()
		if busy.Success {
			t.Fatalf("[%s] busy UnlockGen2Now must fail", lang)
		}
		seenBusyMsgs[lang] = busy.Message

		rebar := executeSetupReBarForLang(lang, 0, rebarDependencies{
			checkLaptop: func() (bool, string) { return false, "Desktop" },
		})
		seenRebarMsgs[lang] = rebar.Message

		if err := app.RiotOptimize(false); err == nil {
			t.Fatalf("[%s] RiotOptimize(false) must error", lang)
		}
	}

	if seenBootNames["vi"] == seenBootNames["en"] || seenBootNames["en"] == seenBootNames["zh"] || seenBootNames["vi"] == seenBootNames["zh"] {
		t.Fatalf("Boot item names must differ per language: %+v", seenBootNames)
	}
	if seenRiotRecs["vi"] == seenRiotRecs["en"] || seenRiotRecs["en"] == seenRiotRecs["zh"] {
		t.Fatalf("Riot recommendations must differ per language: %+v", seenRiotRecs)
	}
	if seenBusyMsgs["vi"] == seenBusyMsgs["en"] || seenBusyMsgs["en"] == seenBusyMsgs["zh"] {
		t.Fatalf("Busy messages must differ per language: %+v", seenBusyMsgs)
	}
	if seenRebarMsgs["vi"] == seenRebarMsgs["en"] || seenRebarMsgs["en"] == seenRebarMsgs["zh"] {
		t.Fatalf("ReBAR messages must differ per language: %+v", seenRebarMsgs)
	}
}

func TestFallbackI18nEndpointsSameOriginAndValidation(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	t.Setenv("CMP_UI_LANG", "vi")

	app := NewApp()
	t.Cleanup(app.closeLogFile)
	mux := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux, app)
	handler := fallbackMutationGuard(mux)

	for _, ep := range []string{"/api/i18n-bundles", "/api/save-language"} {
		// 1. Cross-origin denied
		req := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100"+ep, strings.NewReader(`{"lang":"en"}`))
		req.Header.Set("Origin", "http://evil.example")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, req)
		if w.Code != http.StatusForbidden {
			t.Fatalf("%s cross-origin status=%d want 403", ep, w.Code)
		}

		// 2. GET method denied
		reqGet := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:40100"+ep, nil)
		reqGet.Header.Set("Origin", "http://127.0.0.1:40100")
		wGet := httptest.NewRecorder()
		handler.ServeHTTP(wGet, reqGet)
		if wGet.Code != http.StatusForbidden {
			t.Fatalf("%s GET status=%d want 403", ep, wGet.Code)
		}
	}

	// 3. Invalid language returns 400 and localized message
	t.Setenv("CMP_UI_LANG", "en")
	reqBad := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/save-language", strings.NewReader(`{"lang":"fr"}`))
	reqBad.Header.Set("Origin", "http://127.0.0.1:40100")
	wBad := httptest.NewRecorder()
	handler.ServeHTTP(wBad, reqBad)
	if wBad.Code != http.StatusBadRequest {
		t.Fatalf("invalid lang status=%d want 400", wBad.Code)
	}
	if strings.Contains(wBad.Body.String(), "Mã ngôn ngữ") {
		t.Fatalf("expected English HTTP error when CMP_UI_LANG=en, got %q", wBad.Body.String())
	}

	// 4. Valid same-origin POST to /api/i18n-bundles succeeds
	reqBundles := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/i18n-bundles", nil)
	reqBundles.Header.Set("Origin", "http://127.0.0.1:40100")
	wBundles := httptest.NewRecorder()
	handler.ServeHTTP(wBundles, reqBundles)
	if wBundles.Code != http.StatusOK {
		t.Fatalf("bundles status=%d want 200", wBundles.Code)
	}
	var bundles map[string]map[string]string
	if err := json.Unmarshal(wBundles.Body.Bytes(), &bundles); err != nil {
		t.Fatalf("decode bundles failed: %v", err)
	}
	if len(bundles["vi"]) == 0 || len(bundles["en"]) == 0 || len(bundles["zh"]) == 0 {
		t.Fatalf("expected populated vi/en/zh bundles")
	}

	// 5. Fallback confirmation keeps Vietnamese original alongside EN/ZH security warning
	t.Setenv("CMP_UI_LANG", "en")
	title, body := localizedFallbackConfirm("register_task", app.activeLang())
	if !strings.Contains(title, "Auto-start") || !strings.Contains(body, "quyền cao") {
		t.Fatalf("expected EN warning + VI original preserved, got title=%q body=%q", title, body)
	}
}

func TestFailureDiagnosticPayloadPreservesUntrustedRawErrorWithoutHTML(t *testing.T) {
	sess := &hxcore.DiagSession{
		SessionID:  "diag-xss-1",
		ToolName:   "UnlockAIO",
		RunMode:    "web",
		ExitCode:   1,
		LastStep:   "driver_session",
		StatusCode: "STATUS_DRV_FAIL",
		ErrorCode:  "DRV_BLOCKED",
		RawError:   `<img src=x onerror=alert(1)>`,
	}
	payload := buildFailurePromptPayload(sess, "zh")
	if payload == nil || payload.DefaultLang != "zh" {
		t.Fatalf("unexpected payload: %+v", payload)
	}
	if !strings.Contains(payload.Texts["zh"].Body, `<img src=x onerror=alert(1)>`) {
		t.Fatalf("expected raw error literal intact for safe textContent rendering: %q", payload.Texts["zh"].Body)
	}
	_ = context.Background()
}

func TestParseAIOLaunchArgs_LangAndElevatedOpenGUI(t *testing.T) {
	guiCases := [][]string{
		{"UnlockAIO.exe"},
		{"UnlockAIO.exe", "-lang", "en"},
		{"UnlockAIO.exe", "/lang", "zh"},
		{"UnlockAIO.exe", "-lang=zh", "-elevated"},
		{"UnlockAIO.exe", "-elevated"},
	}
	for _, args := range guiCases {
		_, isBatch, hasAction := parseAIOLaunchArgs(args)
		if isBatch || hasAction {
			t.Fatalf("expected GUI launch for %v, got isBatch=%v hasAction=%v", args, isBatch, hasAction)
		}
	}

	_, isBatch, hasAction := parseAIOLaunchArgs([]string{"UnlockAIO.exe", "-gen2-30hx", "-silent", "-batch"})
	if !isBatch || hasAction {
		t.Fatalf("expected batch30HX=true hasAction=false, got isBatch=%v hasAction=%v", isBatch, hasAction)
	}

	cliLang, isBatch, hasAction := parseAIOLaunchArgs([]string{"UnlockAIO.exe", "-status", "-lang", "en"})
	if isBatch || !hasAction || cliLang != "en" {
		t.Fatalf("expected CLI status with en, got cliLang=%q isBatch=%v hasAction=%v", cliLang, isBatch, hasAction)
	}
}

func TestFallbackWebUsesRuntimeAppLang(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	t.Setenv("AIO_LANG", "")
	t.Setenv("CMP_UI_LANG", "vi")

	app := &App{}
	if _, err := app.SaveLanguagePreference("en"); err != nil {
		t.Fatalf("SaveLanguagePreference failed: %v", err)
	}

	mux := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux, app)
	handler := fallbackMutationGuardForApp(app, mux)

	reqGet := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:40100/api/save-language", nil)
	reqGet.Header.Set("Origin", "http://127.0.0.1:40100")
	wGet := httptest.NewRecorder()
	handler.ServeHTTP(wGet, reqGet)
	if wGet.Code != http.StatusForbidden || strings.Contains(wGet.Body.String(), "chặn") {
		t.Fatalf("expected English 403 from runtime app lang, got code=%d body=%q", wGet.Code, wGet.Body.String())
	}

	reqBad := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/save-language", strings.NewReader(`{"unknown":1}`))
	reqBad.Header.Set("Origin", "http://127.0.0.1:40100")
	wBad := httptest.NewRecorder()
	handler.ServeHTTP(wBad, reqBad)
	if wBad.Code != http.StatusBadRequest || strings.Contains(wBad.Body.String(), "không hợp lệ") {
		t.Fatalf("expected English 400 from runtime app lang, got code=%d body=%q", wBad.Code, wBad.Body.String())
	}
}
