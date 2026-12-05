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
