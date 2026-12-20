package main

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"

	hxcore "40hxcore"
)

func TestFallbackDiagnosticRoutes(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))
	app := NewApp()
	t.Cleanup(app.closeLogFile)

	sess := hxcore.NewDiagSession("UnlockAIO", "v3.0.0", "gui")
	sess.RecordStep("gen2_negotiate")
	if _, err := sess.SaveOutcome(1, string(hxcore.StatusGen1Stuck), "ROOT_PORT_NOT_FOUND", "missing root port"); err != nil {
		t.Fatalf("save failure session: %v", err)
	}

	var collectorCalled bool
	oldCollector := hxcore.CollectorRunnerHook
	hxcore.CollectorRunnerHook = func(got *hxcore.DiagSession, action, lang, pendingPath string) *hxcore.CollectorExecResult {
		collectorCalled = got.SessionID == sess.SessionID && action == "save" && lang == "vi" && pendingPath == ""
		return &hxcore.CollectorExecResult{Action: "save", Status: "saved", ZipOk: true, ZipPath: filepath.Join(tmp, "report.zip")}
	}
	t.Cleanup(func() { hxcore.CollectorRunnerHook = oldCollector })

	var openedPath string
	oldOpenFolder := hxcore.OpenFolderHook
	hxcore.OpenFolderHook = func(path string) error { openedPath = path; return nil }
	t.Cleanup(func() { hxcore.OpenFolderHook = oldOpenFolder })

	mux := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux, app)
	handler := fallbackMutationGuard(mux)
	post := func(path string, payload any) *httptest.ResponseRecorder {
		t.Helper()
		body, err := json.Marshal(payload)
		if err != nil {
			t.Fatal(err)
		}
		r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100"+path, bytes.NewReader(body))
		r.Header.Set("Origin", "http://127.0.0.1:40100")
		r.Header.Set("Content-Type", "application/json")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		return w
	}

	t.Run("failure prompt returns session details", func(t *testing.T) {
		w := post("/api/failure-prompt", map[string]string{"sessionId": sess.SessionID, "lang": "vi"})
		var got FailurePromptPayload
		if w.Code != http.StatusOK || json.Unmarshal(w.Body.Bytes(), &got) != nil || got.SessionID != sess.SessionID || got.ErrorCode != "ROOT_PORT_NOT_FOUND" {
			t.Fatalf("status=%d payload=%s", w.Code, w.Body.String())
		}
	})

	t.Run("pending prompt returns saved system failure", func(t *testing.T) {
		pending := hxcore.NewDiagSession("UnlockAIO", "v3.0.0", "system")
		if err := hxcore.SavePendingFailurePrompt(pending); err != nil {
			t.Fatalf("save pending prompt: %v", err)
		}
		if _, err := pending.SaveOutcome(1, string(hxcore.StatusDrvFail), "DRIVER_SESSION_FAILED", "driver failed"); err != nil {
			t.Fatalf("save system session: %v", err)
		}
		w := post("/api/pending-prompt", map[string]string{"lang": "en"})
		var got FailurePromptPayload
		if w.Code != http.StatusOK || json.Unmarshal(w.Body.Bytes(), &got) != nil || got.SessionID != pending.SessionID {
			t.Fatalf("status=%d payload=%s", w.Code, w.Body.String())
		}
	})

	t.Run("send action passes send request to collector", func(t *testing.T) {
		called := false
		oldCollector := hxcore.CollectorRunnerHook
		hxcore.CollectorRunnerHook = func(_ *hxcore.DiagSession, action, lang, pending string) *hxcore.CollectorExecResult {
			called = true
			if action != "send" || lang != "vi" || pending != "" {
				t.Fatalf("unexpected collector args: action=%q lang=%q pending=%q", action, lang, pending)
			}
			return &hxcore.CollectorExecResult{Action: "send", Status: "sent", IssueURL: "https://github.com/example/issues/1"}
		}
		defer func() { hxcore.CollectorRunnerHook = oldCollector }()
		w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "send", "lang": "vi"})
		var got hxcore.CollectorExecResult
		if w.Code != http.StatusOK || json.Unmarshal(w.Body.Bytes(), &got) != nil || got.Status != "sent" || !called {
			t.Fatalf("status=%d payload=%s collectorCalled=%v", w.Code, w.Body.String(), called)
		}
	})

	t.Run("resend action allows allowlisted pending json", func(t *testing.T) {
		pendingFile := filepath.Join(hxcore.DiagRootDir(), "vga-report-test.pending.json")
		if err := os.WriteFile(pendingFile, []byte(`{"schema_version":2}`), 0o600); err != nil {
			t.Fatal(err)
		}
		wantPending, err := filepath.EvalSymlinks(pendingFile)
		if err != nil {
			t.Fatal(err)
		}
		called := false
		oldCollector := hxcore.CollectorRunnerHook
		hxcore.CollectorRunnerHook = func(_ *hxcore.DiagSession, action, lang, pending string) *hxcore.CollectorExecResult {
			called = true
			if action != "resend" || pending != wantPending {
				t.Fatalf("unexpected resend args: action=%q pending=%q want=%q", action, pending, wantPending)
			}
			return &hxcore.CollectorExecResult{Action: "resend", Status: "sent", IssueURL: "https://github.com/example/issues/2"}
		}
		defer func() { hxcore.CollectorRunnerHook = oldCollector }()
		w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "resend", "lang": "en", "pendingPath": pendingFile})
		var got hxcore.CollectorExecResult
		if w.Code != http.StatusOK || json.Unmarshal(w.Body.Bytes(), &got) != nil || got.Status != "sent" || !called {
			t.Fatalf("status=%d payload=%s collectorCalled=%v", w.Code, w.Body.String(), called)
		}
	})
		t.Run("failure action passes one local-save request to collector", func(t *testing.T) {
			w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "save", "lang": "vi"})
			var got hxcore.CollectorExecResult
			if w.Code != http.StatusOK || json.Unmarshal(w.Body.Bytes(), &got) != nil || got.Status != "saved" || !collectorCalled {
				t.Fatalf("status=%d payload=%s collectorCalled=%v", w.Code, w.Body.String(), collectorCalled)
			}
		})

	t.Run("open path uses diagnostic folder handler", func(t *testing.T) {
		target := filepath.Join(hxcore.DiagRootDir(), "report.zip")
		if err := os.WriteFile(target, []byte("fixture"), 0o600); err != nil {
			t.Fatal(err)
		}
		wantOpenedPath, err := filepath.EvalSymlinks(target)
		if err != nil {
			t.Fatal(err)
		}
		w := post("/api/open-path", map[string]string{"path": target})
		var got map[string]bool
		if w.Code != http.StatusOK || json.Unmarshal(w.Body.Bytes(), &got) != nil || !got["success"] || openedPath != wantOpenedPath {
			t.Fatalf("status=%d payload=%s openedPath=%q want=%q", w.Code, w.Body.String(), openedPath, wantOpenedPath)
		}
	})

	t.Run("malformed request is rejected", func(t *testing.T) {
		r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/pending-prompt", bytes.NewBufferString("{"))
		r.Header.Set("Origin", "http://127.0.0.1:40100")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		if w.Code != http.StatusBadRequest {
			t.Fatalf("status=%d, want %d", w.Code, http.StatusBadRequest)
		}
	})

	t.Run("session path is rejected", func(t *testing.T) {
		w := post("/api/failure-prompt", map[string]string{"sessionId": filepath.Join(tmp, "private.json"), "lang": "vi"})
		if w.Code != http.StatusBadRequest {
			t.Fatalf("status=%d, want %d", w.Code, http.StatusBadRequest)
		}
	})

	t.Run("non-pending file cannot be resent", func(t *testing.T) {
		w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "resend", "lang": "vi", "pendingPath": filepath.Join(tmp, "private.json")})
		if w.Code != http.StatusBadRequest {
			t.Fatalf("status=%d, want %d", w.Code, http.StatusBadRequest)
		}
	})

	t.Run("relative path cannot be opened", func(t *testing.T) {
		w := post("/api/open-path", map[string]string{"path": "private.json"})
		if w.Code != http.StatusBadRequest {
			t.Fatalf("status=%d, want %d", w.Code, http.StatusBadRequest)
		}
	})

	t.Run("cross-origin diagnostic call is rejected", func(t *testing.T) {
		r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/pending-prompt", bytes.NewBufferString(`{"lang":"vi"}`))
		r.Header.Set("Origin", "http://attacker.example")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		if w.Code != http.StatusForbidden {
			t.Fatalf("status=%d, want %d", w.Code, http.StatusForbidden)
		}
	})
}

func TestApp_CurrentRunModeUsesFallbackFlag(t *testing.T) {
	app := &App{isWebFallback: true}
	if got := app.currentRunMode(); got != "web" {
		t.Fatalf("currentRunMode() = %q, want web", got)
	}
}

func TestFallbackDiagnosticRoutesRejectInvalidOpenPath(t *testing.T) {
	app := NewApp()
	mux := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux, app)
	handler := fallbackMutationGuard(mux)
	for _, target := range []string{"private.json", "https://example.com/report.zip"} {
		t.Run(target, func(t *testing.T) {
			body, _ := json.Marshal(map[string]string{"path": target})
			r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/open-path", bytes.NewReader(body))
			r.Header.Set("Origin", "http://127.0.0.1:40100")
			w := httptest.NewRecorder()
			handler.ServeHTTP(w, r)
			if w.Code != http.StatusBadRequest {
				t.Fatalf("status=%d, want %d", w.Code, http.StatusBadRequest)
			}
		})
	}
}

func TestFallbackDiagnosticRoutesRejectJSONFilenameSessionID(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))
	cwd := filepath.Join(tmp, "cwd")
	if err := os.MkdirAll(cwd, 0o700); err != nil {
		t.Fatal(err)
	}
	t.Chdir(cwd)
	if err := os.WriteFile("private.json", []byte(`{"session_id":"fixture","exit_code":1,"status_code":"FAILED","error_code":"SECRET"}`), 0o600); err != nil {
		t.Fatal(err)
	}

	app := NewApp()
	t.Cleanup(app.closeLogFile)
	mux := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux, app)
	handler := fallbackMutationGuard(mux)
	body := bytes.NewBufferString(`{"sessionId":"private.json","lang":"vi"}`)
	r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/failure-prompt", body)
	r.Header.Set("Origin", "http://127.0.0.1:40100")
	w := httptest.NewRecorder()
	handler.ServeHTTP(w, r)
	if w.Code != http.StatusBadRequest {
		t.Fatalf("status=%d payload=%s, want %d", w.Code, w.Body.String(), http.StatusBadRequest)
	}
}

func TestFallbackLanguageRoutesAndNonMutationDuringFailureFlow(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("LOCALAPPDATA", tmp)
	t.Setenv("ProgramData", tmp)
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))
	t.Setenv("CMP_UI_LANG", "")

	app := NewApp()
	t.Cleanup(app.closeLogFile)
	sess := hxcore.NewDiagSession("UnlockAIO", "v3.0.0", "web")
	if _, err := sess.SaveOutcome(1, string(hxcore.StatusGen1Stuck), "GEN1_STUCK", "gen1"); err != nil {
		t.Fatal(err)
	}

	var gotLangs []string
	oldCollector := hxcore.CollectorRunnerHook
	hxcore.CollectorRunnerHook = func(_ *hxcore.DiagSession, action, lang, _ string) *hxcore.CollectorExecResult {
		gotLangs = append(gotLangs, action+":"+lang)
		return &hxcore.CollectorExecResult{Action: action, Status: "saved", ZipOk: true, ZipPath: filepath.Join(tmp, "r.zip")}
	}
	t.Cleanup(func() { hxcore.CollectorRunnerHook = oldCollector })

	mux := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux, app)
	handler := fallbackMutationGuard(mux)
	post := func(path string, payload any) *httptest.ResponseRecorder {
		body, _ := json.Marshal(payload)
		r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100"+path, bytes.NewReader(body))
		r.Header.Set("Origin", "http://127.0.0.1:40100")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		return w
	}

	// Explicit save-language persists zh-Hans -> zh
	w := post("/api/save-language", map[string]string{"lang": "zh-Hans"})
	if w.Code != http.StatusOK {
		t.Fatalf("save-language status=%d body=%s", w.Code, w.Body.String())
	}
	langFile := filepath.Join(tmp, "40HXUnlock", "lang.txt")
	if raw, err := os.ReadFile(langFile); err != nil || string(raw) != "zh\n" {
		t.Fatalf("lang.txt = %q err=%v, want 'zh\\n'", string(raw), err)
	}

	// Invalid save-language rejected without overwriting lang.txt
	if w := post("/api/save-language", map[string]string{"lang": "invalid"}); w.Code != http.StatusBadRequest {
		t.Fatalf("invalid save-language status=%d, want 400", w.Code)
	}
	if raw, _ := os.ReadFile(langFile); string(raw) != "zh\n" {
		t.Fatalf("invalid save-language overwrote lang.txt: %q", string(raw))
	}

	// Switching language inside failure action across vi/en/zh does NOT change lang.txt
	for _, lang := range []string{"vi", "en", "zh"} {
		if w := post("/api/failure-prompt", map[string]string{"sessionId": sess.SessionID, "lang": lang}); w.Code != http.StatusOK {
			t.Fatalf("failure-prompt(%s) status=%d", lang, w.Code)
		}
		if w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "save", "lang": lang}); w.Code != http.StatusOK {
			t.Fatalf("failure-action(%s) status=%d", lang, w.Code)
		}
	}
	if len(gotLangs) != 3 || gotLangs[0] != "save:vi" || gotLangs[1] != "save:en" || gotLangs[2] != "save:zh" {
		t.Fatalf("collector received %v", gotLangs)
	}
	if raw, _ := os.ReadFile(langFile); string(raw) != "zh\n" {
		t.Fatalf("failure flow modified lang.txt to %q", string(raw))
	}
}

func TestFallbackExpXP3G30HXRoute(t *testing.T) {
	app := NewApp()
	t.Cleanup(app.closeLogFile)

	var confirmAllow bool
	var confirmCalls, runCalls int
	mux := http.NewServeMux()
	registerFallbackXP3GRoute(mux, app, func() bool {
		confirmCalls++
		return confirmAllow
	}, func() UnlockResult {
		runCalls++
		return UnlockResult{Success: true, Speed: 2, Width: 8, Message: "ok"}
	})
	handler := fallbackMutationGuardForApp(app, mux)
	postRaw := func(rawBody string) *httptest.ResponseRecorder {
		r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/exp-xp3g-30hx", bytes.NewBufferString(rawBody))
		r.Header.Set("Origin", "http://127.0.0.1:40100")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		return w
	}

	for _, tc := range []struct {
		name string
		body string
	}{
		{"empty body", ""},
		{"confirmed false", `{"confirmed":false}`},
		{"unknown field", `{"confirmed":true,"extra":1}`},
		{"trailing json", `{"confirmed":true} {"x":1}`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			w := postRaw(tc.body)
			var got UnlockResult
			if w.Code != http.StatusBadRequest || json.Unmarshal(w.Body.Bytes(), &got) != nil || got.ErrorCode != "CONFIRMATION_REQUIRED" {
				t.Fatalf("status=%d body=%s", w.Code, w.Body.String())
			}
		})
	}
	if confirmCalls != 0 || runCalls != 0 {
		t.Fatalf("invalid requests must not prompt or run: confirm=%d run=%d", confirmCalls, runCalls)
	}

	confirmAllow = false
	if w := postRaw(`{"confirmed":true}`); w.Code != http.StatusForbidden || runCalls != 0 {
		t.Fatalf("cancelled confirm: status=%d runCalls=%d body=%s", w.Code, runCalls, w.Body.String())
	}

	confirmAllow = true
	w := postRaw(`{"confirmed":true}`)
	var got UnlockResult
	if w.Code != http.StatusOK || json.Unmarshal(w.Body.Bytes(), &got) != nil || !got.Success || runCalls != 1 {
		t.Fatalf("confirmed run: status=%d runCalls=%d body=%s", w.Code, runCalls, w.Body.String())
	}
}
