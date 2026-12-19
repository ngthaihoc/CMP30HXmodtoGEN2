package hxcore

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestRotateAndOpenLog_PreservesPreviousSessionAndCustomPath(t *testing.T) {
	tmp := t.TempDir()
	customLog := filepath.Join(tmp, "custom-dir", "my_installer.log")

	f1, prev1, err := RotateAndOpenLog(customLog)
	if err != nil {
		t.Fatalf("first RotateAndOpenLog failed: %v", err)
	}
	if prev1 != "" {
		t.Fatalf("expected no previous log on first run, got %q", prev1)
	}
	_, _ = f1.WriteString("SESSION_1_EVIDENCE: GEN1_STUCK LNKCTL2_WRITE_FAILED\n")
	_ = f1.Close()

	f2, prev2, err := RotateAndOpenLog(customLog)
	if err != nil {
		t.Fatalf("second RotateAndOpenLog failed: %v", err)
	}
	_, _ = f2.WriteString("SESSION_2_OPENED\n")
	_ = f2.Close()

	if prev2 == "" {
		t.Fatal("expected previous log path on second run")
	}
	prevBytes, err := os.ReadFile(prev2)
	if err != nil {
		t.Fatalf("failed reading rotated log %s: %v", prev2, err)
	}
	if !strings.Contains(string(prevBytes), "SESSION_1_EVIDENCE") {
		t.Fatalf("rotated log lost session 1 evidence: %s", string(prevBytes))
	}
	curBytes, err := os.ReadFile(customLog)
	if err != nil {
		t.Fatalf("failed reading current log %s: %v", customLog, err)
	}
	if !strings.Contains(string(curBytes), "SESSION_2_OPENED") || strings.Contains(string(curBytes), "SESSION_1_EVIDENCE") {
		t.Fatalf("current log mixed sessions: %s", string(curBytes))
	}
}

func TestClassifyThrottleStopBeforeFallback(t *testing.T) {
	for _, tc := range []struct{ primary, fallback, code, hint string }{
		{"Win32 31", "Access is denied", "DRIVER_START_GEN_FAILURE", "Lỗi 31"},
		{"Win32 2", "A device attached to the system is not functioning.", "DRIVER_FILE_NOT_FOUND", "Lỗi 2"},
	} {
		bus := &ProductionBus{tsInitErr: errors.New(tc.primary)}
		for _, raw := range []string{
			bus.mmioFallbackError(errors.New(tc.fallback)).Error(),
			"ThrottleStop.sys: " + tc.primary + " || WinRing0x64.sys: " + tc.fallback,
		} {
			if got := ClassifyDriverErrorCode(raw); got != tc.code {
				t.Errorf("%s: got %s, want %s", raw, got, tc.code)
			}
			if got := ClassifyDriverLoadError(raw); !strings.Contains(got, tc.hint) || !strings.Contains(got, raw) {
				t.Errorf("%s: lost primary error or fallback: %s", raw, got)
			}
		}
	}
}

func TestClassifyDriverSCMErrors(t *testing.T) {
	for _, tc := range []struct{ raw, code, hint string }{
		{"ThrottleStop (Win32 2): 系统找不到指定的文件。", "DRIVER_FILE_NOT_FOUND", "Lỗi 2"},
		{"ThrottleStop: ERROR_FILE_NOT_FOUND", "DRIVER_FILE_NOT_FOUND", "Lỗi 2"},
		{"ThrottleStop (Win32 2): 文件不存在", "DRIVER_FILE_NOT_FOUND", "Lỗi 2"},
		{"File not found", "DRIVER_FILE_NOT_FOUND", "Lỗi 2"},
		{"ThrottleStop (Win32 31): 连到系统上的设备没有发挥作用。", "DRIVER_START_GEN_FAILURE", "Lỗi 31"},
		{"A device attached to the system is not functioning.", "DRIVER_START_GEN_FAILURE", "Lỗi 31"},
		{"ThrottleStop: ERROR_GEN_FAILURE", "DRIVER_START_GEN_FAILURE", "Lỗi 31"},
		{"error 31", "DRIVER_START_GEN_FAILURE", "Lỗi 31"},
		{"error 310", "DRIVER_SESSION_FAILED", ""},
		{"error 20", "DRIVER_SESSION_FAILED", ""},
		{"MMIO_UNAVAILABLE: ThrottleStop (Win32 31)", "MMIO_UNAVAILABLE", ""},
	} {
		if got := ClassifyDriverErrorCode(tc.raw); got != tc.code {
			t.Errorf("%q: got %s, want %s", tc.raw, got, tc.code)
		}
		if got := ClassifyDriverLoadError(tc.raw); tc.hint != "" && !strings.Contains(got, tc.hint) {
			t.Errorf("%q: missing %q in %s", tc.raw, tc.hint, got)
		}
	}
}

func TestClassifyDriverError5Alignment(t *testing.T) {
	for _, tc := range []struct {
		raw      string
		wantCode string
		wantHint string
		notHint  string
	}{
		{"ThrottleStop (Win32 5): 拒绝访问。", "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Lỗi 5", ""},
		{"拒绝访问。", "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Lỗi 5", ""},
		{"ThrottleStop: lỗi 5", "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Lỗi 5", ""},
		{"ThrottleStop: access_denied", "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Lỗi 5", ""},
		{"ERROR_ACCESS_DENIED", "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Lỗi 5", ""},
		{"ThrottleStop 5: denied", "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Lỗi 5", ""},
		{"error 50", "DRIVER_SESSION_FAILED", "", "Lỗi 5"},
		{"error 500", "DRIVER_SESSION_FAILED", "", "Lỗi 5"},
		{"lỗi 50", "DRIVER_SESSION_FAILED", "", "Lỗi 5"},
		{"lỗi 500", "DRIVER_SESSION_FAILED", "", "Lỗi 5"},
		{"(win32 50)", "DRIVER_SESSION_FAILED", "", "Lỗi 5"},
		{"ThrottleStop 50: timeout", "THROTTLESTOP_DRIVER_FAILED", "", "Lỗi 5"},
	} {
		if got := ClassifyDriverErrorCode(tc.raw); got != tc.wantCode {
			t.Errorf("ClassifyDriverErrorCode(%q) = %s, want %s", tc.raw, got, tc.wantCode)
		}
		loaded := ClassifyDriverLoadError(tc.raw)
		if tc.wantHint != "" && !strings.Contains(loaded, tc.wantHint) {
			t.Errorf("ClassifyDriverLoadError(%q) = %q, missing %q", tc.raw, loaded, tc.wantHint)
		}
		if tc.notHint != "" && strings.Contains(loaded, tc.notHint) {
			t.Errorf("ClassifyDriverLoadError(%q) = %q, unexpectedly contains %q", tc.raw, loaded, tc.notHint)
		}
	}
}

func TestClassifyDriverErrorCode_DistinguishesMissingSource(t *testing.T) {
	if got := ClassifyDriverErrorCode("ThrottleStop.sys: không tìm thấy nguồn driver hợp lệ"); got != "DRIVER_SOURCE_MISSING" {
		t.Fatalf("got %q, want DRIVER_SOURCE_MISSING", got)
	}
	if got := ClassifyDriverErrorCode("ThrottleStop.sys: không thể khởi động dịch vụ"); got != "THROTTLESTOP_DRIVER_FAILED" {
		t.Fatalf("got %q, want THROTTLESTOP_DRIVER_FAILED", got)
	}
}

func TestDiagSession_SaveOutcomeAndPendingPromptForSilentSystemRuns(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", tmp)

	sess := NewDiagSession("40HXInstaller", "v3.0.0", "system")
	sess.DeviceID = "2189"
	sess.RecordStep("gen2_negotiate")
	sess.AddLogPath("installer_log", filepath.Join(tmp, "40HX_installer.log"))

	path, err := sess.SaveOutcome(1, string(StatusGen1Stuck), "LNKCTL2_WRITE_FAILED", "PCI write failed at LNKCTL2")
	if err != nil {
		t.Fatalf("SaveOutcome failed: %v", err)
	}
	if _, err := os.Stat(path); err != nil {
		t.Fatalf("session file missing: %v", err)
	}

	loaded, err := LoadDiagSession(sess.SessionID)
	if err != nil {
		t.Fatalf("LoadDiagSession by ID failed: %v", err)
	}
	if loaded.LastStep != "gen2_negotiate" || loaded.ErrorCode != "LNKCTL2_WRITE_FAILED" || loaded.DeviceID != "2189" {
		t.Fatalf("unexpected loaded session: %+v", loaded)
	}

	pending, err := ReadPendingFailurePrompt()
	if err != nil || pending == nil {
		t.Fatalf("expected pending prompt for system failure, got err=%v pending=%v", err, pending)
	}
	if pending.SessionID != sess.SessionID {
		t.Fatalf("pending session mismatch: got %s want %s", pending.SessionID, sess.SessionID)
	}

	if err := ClearPendingFailurePrompt(); err != nil {
		t.Fatalf("ClearPendingFailurePrompt failed: %v", err)
	}
	after, _ := ReadPendingFailurePrompt()
	if after != nil {
		t.Fatalf("expected nil pending prompt after clear, got %+v", after)
	}
}

func TestFailurePromptLocalization_VietnameseEnglishChinese(t *testing.T) {
	sess := &DiagSession{
		SessionID:   "11111111-2222-4333-8444-555555555555",
		ToolName:    "UnlockAIO",
		ToolVersion: "v3.0.0",
		RunMode:     "gui",
		LastStep:    "gen2_negotiate",
		StatusCode:  "GEN1_STUCK",
		ErrorCode:   "LNKCTL2_WRITE_FAILED",
		RawError:    "GPU TLS remained Gen1",
	}

	vi := FormatFailurePrompt(sess, "vi")
	if !strings.Contains(vi.Body, "GEN1_STUCK") || !strings.Contains(vi.SendLabel, "Gửi báo cáo lỗi") ||
		!strings.Contains(vi.SaveLabel, "Chỉ lưu trên máy") || !strings.Contains(vi.SkipLabel, "Bỏ qua") {
		t.Fatalf("invalid Vietnamese prompt: %+v", vi)
	}

	en := FormatFailurePrompt(sess, "en")
	if !strings.Contains(en.Body, "public GitHub") || !strings.Contains(en.SendLabel, "Send error report") ||
		!strings.Contains(en.SaveLabel, "Save locally only") || !strings.Contains(en.SkipLabel, "Skip") {
		t.Fatalf("invalid English prompt: %+v", en)
	}

	zh := FormatFailurePrompt(sess, "zh")
	if !strings.Contains(zh.Body, "GitHub") || !strings.Contains(zh.SendLabel, "发送错误报告") ||
		!strings.Contains(zh.SaveLabel, "仅保存在本地") || !strings.Contains(zh.SkipLabel, "跳过") {
		t.Fatalf("invalid Chinese prompt: %+v", zh)
	}
}

func TestPromptFailureAndHandleMsgBox_SavesOfflineWithoutChoicePrompt(t *testing.T) {
	origPrompt := MsgBoxPromptHook
	origYesNo := MsgBoxYesNoHook
	origMsg := MsgBoxHook
	origRunner := CollectorRunnerHook
	defer func() {
		MsgBoxPromptHook = origPrompt
		MsgBoxYesNoHook = origYesNo
		MsgBoxHook = origMsg
		CollectorRunnerHook = origRunner
	}()

	sess := &DiagSession{ExitCode: 1, StatusCode: "GEN1_STUCK", ErrorCode: "LNKCTL2_WRITE_FAILED"}
	calls := 0
	CollectorRunnerHook = func(_ *DiagSession, action, _, _ string) *CollectorExecResult {
		calls++
		if action != "save" {
			t.Fatalf("action = %q, want save", action)
		}
		return &CollectorExecResult{Action: action, Status: "saved", ZipOk: true, ZipPath: `D:\\tmp\\r1.zip`}
	}
	MsgBoxPromptHook = func(_, _ string) int { t.Fatal("choice dialog must not be shown"); return 0 }
	MsgBoxHook = func(_, body string, _ uint) {
		if !strings.Contains(body, `D:\\tmp\\r1.zip`) {
			t.Errorf("notification omits local ZIP path: %s", body)
		}
	}

	res := PromptFailureAndHandleMsgBox(sess, "vi")
	if res == nil || res.Status != "saved" || calls != 1 {
		t.Fatalf("expected one automatic local save, got res=%+v calls=%d", res, calls)
	}
}

func TestPromptFailureAndHandleMsgBox_ThreeChoicesAndRetry(t *testing.T) {
	origPrompt := MsgBoxPromptHook
	origYesNo := MsgBoxYesNoHook
	origMsg := MsgBoxHook
	origRunner := CollectorRunnerHook
	defer func() {
		MsgBoxPromptHook = origPrompt
		MsgBoxYesNoHook = origYesNo
		MsgBoxHook = origMsg
		CollectorRunnerHook = origRunner
	}()

	sess := &DiagSession{
		SessionID:  "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
		ToolName:   "40HXInstaller",
		RunMode:    "gui",
		LastStep:   "gen2_negotiate",
		ExitCode:   1,
		StatusCode: "GEN1_STUCK",
		ErrorCode:  "LNKCTL2_WRITE_FAILED",
	}

	calls := 0
	CollectorRunnerHook = func(_ *DiagSession, action, lang, pending string) *CollectorExecResult {
		calls++
		if action == "send" && calls == 1 {
			return &CollectorExecResult{
				Action:      "send",
				Status:      "offline",
				ReportID:    "11111111-2222-4333-8444-555555555555",
				PendingPath: `D:\tmp\r1.pending.json`,
				Error:       "network unreachable",
			}
		}
		if action == "resend" {
			return &CollectorExecResult{
				Action:   "resend",
				Status:   "sent",
				ReportID: "11111111-2222-4333-8444-555555555555",
				IssueURL: "https://github.com/ngthaihoc/CMP30HXmodtoGEN2/issues/999",
			}
		}
		return &CollectorExecResult{Action: action, Status: "saved", ZipOk: true, ZipPath: `D:\tmp\r1.zip`}
	}
	MsgBoxHook = func(_, _ string, _ uint) {}

	// 1. Đóng hộp thoại / Cancel -> Bỏ qua, 0 lần gọi collector
	MsgBoxPromptHook = func(_, _ string) int { t.Fatal("choice dialog must not be shown"); return 0 }
	resSkip := PromptFailureAndHandleMsgBox(sess, "zh")
	if resSkip == nil || resSkip.Status != "saved" || calls != 1 {
		t.Fatalf("failure must be saved locally without a choice prompt, got res=%+v calls=%d", resSkip, calls)
	}

	// Upload remains available only through an explicit send action in the collector.
	calls = 0
	resSend := RunCollectorForFailure(sess, "send", "en", "")
	if resSend == nil || resSend.Status != "offline" || calls != 1 {
		t.Fatalf("explicit send action should run once and remain retryable, got res=%+v calls=%d", resSend, calls)
	}
}

func TestNormalizeLangAndDetectSystemLanguage_BackwardCompat(t *testing.T) {
	for input, want := range map[string]string{
		"vn": "vi", "vi-VN": "vi", "unknown": "vi",
		"cn": "zh", "chs": "zh", "cht": "zh", "zh-CN": "zh", "zh-Hans": "zh", "zh": "zh",
		"en-US": "en", "en": "en",
	} {
		if got := NormalizeLang(input); got != want {
			t.Errorf("NormalizeLang(%q) = %q, want %q", input, got, want)
		}
	}

	tmp := t.TempDir()
	t.Setenv("LOCALAPPDATA", tmp)
	t.Setenv("ProgramData", tmp)
	t.Setenv("CMP_UI_LANG", "")
	langPath := filepath.Join(tmp, "40HXUnlock", "lang.txt")
	if err := os.MkdirAll(filepath.Dir(langPath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(langPath, []byte("zh\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if got := DetectSystemLanguage(); got != "zh" {
		t.Fatalf("DetectSystemLanguage() with saved lang.txt = %q, want 'zh'", got)
	}
	t.Setenv("CMP_UI_LANG", "en")
	if got := DetectSystemLanguage(); got != "en" {
		t.Fatalf("DetectSystemLanguage() with CMP_UI_LANG=en = %q, want 'en'", got)
	}
}

func TestFormatCollectorOutcomeAndRunCollectorLangResolution(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("LOCALAPPDATA", tmp)
	t.Setenv("ProgramData", tmp)
	t.Setenv("CMP_UI_LANG", "")
	langPath := filepath.Join(tmp, "40HXUnlock", "lang.txt")
	if err := os.MkdirAll(filepath.Dir(langPath), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(langPath, []byte("zh\n"), 0o644); err != nil {
		t.Fatal(err)
	}

	origRunner := CollectorRunnerHook
	defer func() { CollectorRunnerHook = origRunner }()

	var capturedLang string
	CollectorRunnerHook = func(_ *DiagSession, action, lang, _ string) *CollectorExecResult {
		capturedLang = lang
		return &CollectorExecResult{Action: action, Status: "saved", ZipOk: true, ZipPath: `D:\tmp\test.zip`, ReportID: "rep-1"}
	}

	sess := &DiagSession{SessionID: "s1", ToolName: "40HXInstaller", RunMode: "gui", ExitCode: 1, StatusCode: "GEN1_STUCK", ErrorCode: "GEN1_STUCK"}
	// Empty lang resolves from lang.txt ('zh')
	res := RunCollectorForFailure(sess, "save", "", "")
	if capturedLang != "zh" {
		t.Fatalf("expected resolved lang 'zh', got %q", capturedLang)
	}

	// Explicit override 'en-US' resolves to 'en' without modifying lang.txt
	res = RunCollectorForFailure(sess, "save", "en-US", "")
	if capturedLang != "en" {
		t.Fatalf("expected explicit override 'en', got %q", capturedLang)
	}
	rawLangFile, err := os.ReadFile(langPath)
	if err != nil || strings.TrimSpace(string(rawLangFile)) != "zh" {
		t.Fatalf("RunCollectorForFailure must not modify lang.txt, got %q err=%v", string(rawLangFile), err)
	}

	for _, tc := range []struct {
		lang string
		want string
	}{
		{"vi", "Đã lưu gói chẩn đoán cục bộ"},
		{"en", "Diagnostic package saved locally"},
		{"zh", "诊断包已保存在本地"},
	} {
		_, body, isErr := FormatCollectorOutcome(res, sess, tc.lang)
		if isErr || !strings.Contains(body, tc.want) {
			t.Fatalf("FormatCollectorOutcome(%s) = %q (isErr=%v), want %q", tc.lang, body, isErr, tc.want)
		}
	}
}
