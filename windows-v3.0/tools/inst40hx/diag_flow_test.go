package main

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	hxcore "40hxcore"
)

func TestSetupLogRotatesAndHonorsCustomLogFlag(t *testing.T) {
	tmp := t.TempDir()
	customLog := filepath.Join(tmp, "custom-40hx.log")
	if err := os.WriteFile(customLog, []byte("previous session log\n"), 0o600); err != nil {
		t.Fatal(err)
	}

	origArgs := os.Args
	origStdout, origStderr := os.Stdout, os.Stderr
	t.Cleanup(func() {
		os.Args = origArgs
		os.Stdout = origStdout
		os.Stderr = origStderr
		if logSyncCancel != nil {
			logSyncCancel()
			logSyncCancel = nil
		}
	})

	os.Args = []string{"40HXInstaller.exe", "-log", customLog}
	setupLog("40hx_log.txt")
	if logSyncCancel != nil {
		logSyncCancel()
		logSyncCancel = nil
	}
	if os.Stdout != nil && os.Stdout != origStdout {
		_ = os.Stdout.Close()
		os.Stdout = origStdout
		os.Stderr = origStderr
	}

	if activeLogPath != customLog {
		t.Fatalf("activeLogPath = %q, want %q", activeLogPath, customLog)
	}
	if _, err := os.Stat(customLog + ".prev"); err != nil {
		t.Fatalf("expected rotated log %s.prev: %v", customLog, err)
	}
	raw, err := os.ReadFile(customLog)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(raw), "==== 40HX tool") {
		t.Fatalf("expected header in fresh rotated log, got %q", string(raw))
	}
}

func TestRecordInstallerFailureSilentSavesPendingWithoutMsgBox(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))
	activeLogPath = filepath.Join(tmp, "logs", "40hx_log.txt")
	_ = os.MkdirAll(filepath.Dir(activeLogPath), 0o700)
	_ = os.WriteFile(activeLogPath, []byte("installer log line\n"), 0o600)
	t.Cleanup(func() { activeLogPath = "" })

	msgBoxCalled := false
	oldHook := hxcore.MsgBoxPromptHook
	hxcore.MsgBoxPromptHook = func(string, string) int {
		msgBoxCalled = true
		return hxcore.IdCancel
	}
	t.Cleanup(func() { hxcore.MsgBoxPromptHook = oldHook })

	sess := recordInstallerFailure("cli", "gen2_negotiate", string(hxcore.StatusGen1Stuck), "ROOT_PORT_NOT_FOUND", "missing root port", false)
	if sess == nil {
		t.Fatal("expected DiagSession")
	}
	if msgBoxCalled {
		t.Fatal("silent failure must not call MsgBoxPromptHook")
	}
	pending, err := hxcore.ReadPendingFailurePrompt()
	if err != nil || pending == nil || pending.SessionID != sess.SessionID {
		t.Fatalf("pending = %+v err = %v, want session %q", pending, err, sess.SessionID)
	}
}

func TestRecordInstallerFailureInteractivePromptsAndRunsCollector(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))
	t.Setenv("SESSIONNAME", "Console")
	activeLogPath = ""

	oldMsgBox := hxcore.MsgBoxPromptHook
	hxcore.MsgBoxPromptHook = func(title, text string) int {
		return hxcore.IdNo // "save"
	}
	t.Cleanup(func() { hxcore.MsgBoxPromptHook = oldMsgBox })

	var gotAction string
	oldCollector := hxcore.CollectorRunnerHook
	hxcore.CollectorRunnerHook = func(sess *hxcore.DiagSession, action, lang, pending string) *hxcore.CollectorExecResult {
		gotAction = action
		return &hxcore.CollectorExecResult{Action: action, Status: "saved", ZipOk: true, ZipPath: filepath.Join(tmp, "r.zip")}
	}
	t.Cleanup(func() { hxcore.CollectorRunnerHook = oldCollector })

	oldInfo := hxcore.MsgBoxHook
	hxcore.MsgBoxHook = func(string, string, uint) {}
	t.Cleanup(func() { hxcore.MsgBoxHook = oldInfo })

	oldYesNo := hxcore.MsgBoxYesNoHook
	hxcore.MsgBoxYesNoHook = func(string, string) bool { return false }
	t.Cleanup(func() { hxcore.MsgBoxYesNoHook = oldYesNo })

	sess := recordInstallerFailure("gui", "install_driver", string(hxcore.StatusDrvFail), "DRV_BLOCKED", "driver blocked", true)
	if sess == nil {
		t.Fatal("expected DiagSession")
	}
	if gotAction != "save" {
		t.Fatalf("collector action = %q, want save", gotAction)
	}
}

func TestInstallerDiagWebRoutes(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))

	sess := hxcore.NewDiagSession("40HXInstaller", "v3.0.0", "web")
	sess.RecordStep("install_gsp")
	if _, err := sess.SaveOutcome(1, string(hxcore.StatusDrvFail), "GSP_FAIL", "gsp error"); err != nil {
		t.Fatal(err)
	}
	if err := hxcore.SavePendingFailurePrompt(sess); err != nil {
		t.Fatal(err)
	}

	pendingFile := filepath.Join(hxcore.DiagRootDir(), "vga-report-inst.pending.json")
	if err := os.WriteFile(pendingFile, []byte(`{"schema_version":2}`), 0o600); err != nil {
		t.Fatal(err)
	}
	wantPendingFile, err := filepath.EvalSymlinks(pendingFile)
	if err != nil {
		t.Fatal(err)
	}

	var actions []string
	oldCollector := hxcore.CollectorRunnerHook
	hxcore.CollectorRunnerHook = func(_ *hxcore.DiagSession, action, lang, pending string) *hxcore.CollectorExecResult {
		actions = append(actions, action+":"+pending)
		return &hxcore.CollectorExecResult{Action: action, Status: "sent", IssueURL: "https://github.com/example/issues/7"}
	}
	t.Cleanup(func() { hxcore.CollectorRunnerHook = oldCollector })

	api := http.NewServeMux()
	registerInstallerDiagRoutes(api)
	const addr = "127.0.0.1:50921"
	const origin = "http://" + addr
	handler := legacyWebHandler(addr, api, http.NotFoundHandler())

	post := func(path string, body any, withOrigin bool) *httptest.ResponseRecorder {
		raw, _ := json.Marshal(body)
		r := httptest.NewRequest(http.MethodPost, origin+path, bytes.NewReader(raw))
		if withOrigin {
			r.Header.Set("Origin", origin)
		}
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		return w
	}

	// Missing origin must be rejected by legacyWebHandler
	if w := post("/api/pending-prompt", map[string]string{"lang": "vi"}, false); w.Code != http.StatusForbidden {
		t.Fatalf("missing origin status=%d, want 403", w.Code)
	}
	// Pending prompt returns our session
	w := post("/api/pending-prompt", map[string]string{"lang": "vi"}, true)
	if w.Code != http.StatusOK || !strings.Contains(w.Body.String(), sess.SessionID) {
		t.Fatalf("pending-prompt status=%d body=%s", w.Code, w.Body.String())
	}
	// Send action works
	if w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "send", "lang": "en"}, true); w.Code != http.StatusOK {
		t.Fatalf("send status=%d body=%s", w.Code, w.Body.String())
	}
	// Resend rejects non-pending file
	if w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "resend", "lang": "en", "pendingPath": filepath.Join(tmp, "evil.json")}, true); w.Code != http.StatusBadRequest {
		t.Fatalf("bad resend status=%d, want 400", w.Code)
	}
	// Resend accepts allowlisted .pending.json
	if w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "resend", "lang": "en", "pendingPath": pendingFile}, true); w.Code != http.StatusOK {
		t.Fatalf("resend status=%d body=%s", w.Code, w.Body.String())
	}
	if len(actions) != 2 || actions[0] != "send:" || actions[1] != "resend:"+wantPendingFile {
		t.Fatalf("collector actions = %v, want [send: resend:%s]", actions, wantPendingFile)
	}
}

func TestInstallerDiagSaveLanguageAndNonMutation(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("LOCALAPPDATA", tmp)
	t.Setenv("ProgramData", tmp)
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))
	t.Setenv("CMP_UI_LANG", "")

	sess := hxcore.NewDiagSession("40HXInstaller", "v3.0.0", "web")
	if _, err := sess.SaveOutcome(1, string(hxcore.StatusDrvFail), "DRV_BLOCKED", "blocked"); err != nil {
		t.Fatal(err)
	}
	oldCollector := hxcore.CollectorRunnerHook
	hxcore.CollectorRunnerHook = func(_ *hxcore.DiagSession, action, lang, _ string) *hxcore.CollectorExecResult {
		return &hxcore.CollectorExecResult{Action: action, Status: "saved", ZipOk: true, ZipPath: filepath.Join(tmp, "r.zip")}
	}
	t.Cleanup(func() { hxcore.CollectorRunnerHook = oldCollector })

	api := http.NewServeMux()
	registerInstallerDiagRoutes(api)
	const addr = "127.0.0.1:50922"
	const origin = "http://" + addr
	handler := legacyWebHandler(addr, api, http.NotFoundHandler())
	post := func(path string, body any) *httptest.ResponseRecorder {
		raw, _ := json.Marshal(body)
		r := httptest.NewRequest(http.MethodPost, origin+path, bytes.NewReader(raw))
		r.Header.Set("Origin", origin)
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		return w
	}

	if w := post("/api/save-language", map[string]string{"lang": "en-US"}); w.Code != http.StatusOK {
		t.Fatalf("save-language status=%d body=%s", w.Code, w.Body.String())
	}
	langFile := filepath.Join(tmp, "40HXUnlock", "lang.txt")
	if raw, err := os.ReadFile(langFile); err != nil || string(raw) != "en\n" {
		t.Fatalf("lang.txt = %q err=%v", string(raw), err)
	}

	// Switching failure prompt/action to zh/vi must not alter lang.txt
	for _, lang := range []string{"vi", "en", "zh"} {
		if w := post("/api/failure-prompt", map[string]string{"sessionId": sess.SessionID, "lang": lang}); w.Code != http.StatusOK {
			t.Fatalf("failure-prompt(%s) status=%d", lang, w.Code)
		}
		if w := post("/api/failure-action", map[string]string{"sessionId": sess.SessionID, "action": "skip", "lang": lang}); w.Code != http.StatusOK {
			t.Fatalf("failure-action(%s) status=%d", lang, w.Code)
		}
	}
	if raw, _ := os.ReadFile(langFile); string(raw) != "en\n" {
		t.Fatalf("failure flow modified lang.txt: %q", string(raw))
	}
}

func TestFormatPlatformProbeExtendedSnapshot(t *testing.T) {
	got := formatPlatformProbe(hxcore.PlatformDiagnostics{
		GPUName: "CMP 30HX", BAR0Address: 0x1F5000000,
		LNKCAP: hxcore.DiagnosticField{Value: 0x00453D01}, RootLNKCAP2: hxcore.DiagnosticField{Error: "partial root read"},
		MMIORegisters: []hxcore.MMIORegSnapshot{{Name: "VSEC_HIERARCHY", Offset: 0x88610, Value: 0xBADF5040, PrivMasked: true}, {Name: "PHY_LANE3", Offset: 0x8C4BC, Value: 0x25000000}},
	})
	for _, want := range []string{"BAR0=0x00000001F5000000", "GPU LNKCAP=0x00453D01", "Root LNKCAP2: lỗi đọc (partial root read)", "VSEC_HIERARCHY", "PLM/PRIV_MASKED", "PHY_LANE3", "chưa được xác minh"} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %q", want)
		}
	}
}

func TestFormatPlatformProbePreservesRejectedBootRaw(t *testing.T) {
	got := formatPlatformProbe(hxcore.PlatformDiagnostics{BOOT0: hxcore.DiagnosticField{Value: 0xBADF5040, Error: hxcore.ErrFamilyMismatch.Error()}})
	if !strings.Contains(got, "NV_PMC_BOOT_0=0xBADF5040") || !strings.Contains(got, "PLM/PRIV_MASKED") {
		t.Fatalf("raw BOOT_0 lost: %s", got)
	}
	if strings.Contains(got, "Thanh ghi raw") {
		t.Fatalf("không được in tiêu đề khi không có thanh ghi MMIO: %s", got)
	}
}

func TestExpXP3G30HXFlagAndClamp(t *testing.T) {
	def := buildGen2StartupInputFromCheck(func(flag string) bool { return flag == "-gen2-30hx" }, true, false, 0)
	if def.ExperimentalXP3G {
		t.Fatal("ExperimentalXP3G must default to false")
	}

	exp := buildGen2StartupInputFromCheck(func(flag string) bool {
		return flag == "-gen2-30hx" || flag == "-exp-xp3g-30hx" || flag == "-gen3" || flag == "-hard"
	}, true, true, 0)
	if !exp.ExperimentalXP3G {
		t.Fatal("expected ExperimentalXP3G=true when -exp-xp3g-30hx is passed")
	}
	if !exp.ForceRoot {
		t.Fatal("expected ForceRoot=true")
	}
	if !strings.Contains(expXP3G30HXRiskWarning, "CẢNH BÁO") || !strings.Contains(expXP3G30HXRiskWarning, "XP3G") {
		t.Fatalf("missing Vietnamese risk warning for -exp-xp3g-30hx: %q", expXP3G30HXRiskWarning)
	}

	opts := buildNegotiationOptionsForProfile(exp, hxcore.GPUProfile{DeviceID: 0x2189, Family: "TU116", MaxSupportedGen: 2, RequiresMMIO: true})
	if opts.TargetGen > 2 {
		t.Fatalf("CMP 30HX TargetGen must clamp to <= 2, got %d", opts.TargetGen)
	}
	if opts.AllowStage2 {
		t.Fatal("CMP 30HX AllowStage2 must remain false")
	}
	if !opts.ExperimentalXP3G {
		t.Fatal("expected ExperimentalXP3G=true in NegotiationOptions")
	}
}

func TestHandleExpXP3G30HX(t *testing.T) {
	prof30 := hxcore.GPUProfile{DeviceID: 0x2189, Family: "TU116", MaxSupportedGen: 2, RequiresMMIO: true}
	prof40 := hxcore.GPUProfile{DeviceID: 0x1F0B, Family: "TU106", MaxSupportedGen: 3, RequiresMMIO: true}

	call := func(body string, deps expXP3GDeps) *httptest.ResponseRecorder {
		r := httptest.NewRequest(http.MethodPost, "/api/exp-xp3g-30hx", strings.NewReader(body))
		w := httptest.NewRecorder()
		handleExpXP3G30HX(w, r, deps)
		return w
	}

	t.Run("rejects missing false unknown and trailing json", func(t *testing.T) {
		for _, body := range []string{"", `{"confirmed":false}`, `{"confirmed":true,"x":1}`, `{"confirmed":true} {}`} {
			w := call(body, expXP3GDeps{})
			if w.Code != http.StatusBadRequest {
				t.Fatalf("body=%q status=%d want 400", body, w.Code)
			}
		}
	})

	t.Run("rejects non-30HX and missing GPU", func(t *testing.T) {
		for _, tc := range []struct {
			name string
			prof hxcore.GPUProfile
			ok   bool
		}{
			{"40HX", prof40, true},
			{"missing", hxcore.GPUProfile{}, false},
		} {
			t.Run(tc.name, func(t *testing.T) {
				w := call(`{"confirmed":true}`, expXP3GDeps{
					findGPU:    func() (hxcore.GPUProfile, bool) { return tc.prof, tc.ok },
					isEligible: func() bool { return true },
				})
				if w.Code != http.StatusBadRequest {
					t.Fatalf("status=%d want 400 body=%s", w.Code, w.Body.String())
				}
			})
		}
	})

	t.Run("rejects ineligible or busy state", func(t *testing.T) {
		w := call(`{"confirmed":true}`, expXP3GDeps{
			findGPU:    func() (hxcore.GPUProfile, bool) { return prof30, true },
			isEligible: func() bool { return false },
		})
		if w.Code != http.StatusConflict {
			t.Fatalf("ineligible status=%d want 409", w.Code)
		}
		w = call(`{"confirmed":true}`, expXP3GDeps{
			findGPU:    func() (hxcore.GPUProfile, bool) { return prof30, true },
			isEligible: func() bool { return true },
			acquireOp:  func(string) bool { return false },
		})
		if w.Code != http.StatusConflict {
			t.Fatalf("busy status=%d want 409", w.Code)
		}
	})

	t.Run("confirmed eligible 30HX clears flag and runs once", func(t *testing.T) {
		eligible := true
		cleared := 0
		ran := make(chan struct{}, 1)
		released := make(chan struct{}, 1)
		w := call(`{"confirmed":true}`, expXP3GDeps{
			lang:       func() string { return "vi" },
			findGPU:    func() (hxcore.GPUProfile, bool) { return prof30, true },
			isEligible: func() bool { return eligible },
			clearRetry: func() { eligible = false; cleared++ },
			acquireOp:  func(string) bool { return true },
			releaseOp:  func() { released <- struct{}{} },
			runXP3G:    func() { ran <- struct{}{} },
		})
		if w.Code != http.StatusOK || !strings.Contains(w.Body.String(), `"started"`) {
			t.Fatalf("status=%d body=%s", w.Code, w.Body.String())
		}
		<-ran
		<-released
		if eligible || cleared != 1 {
			t.Fatalf("expected flag cleared once, eligible=%v cleared=%d", eligible, cleared)
		}
	})
}
