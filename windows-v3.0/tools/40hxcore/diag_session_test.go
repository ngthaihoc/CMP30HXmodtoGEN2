package hxcore

import (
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
	MsgBoxPromptHook = func(_, _ string) int { return 0 }
	resSkip := PromptFailureAndHandleMsgBox(sess, "zh")
	if resSkip == nil || resSkip.Status != "skipped" || calls != 0 {
		t.Fatalf("closing dialog must skip with 0 collector calls, got res=%+v calls=%d", resSkip, calls)
	}

	// 2. Chọn Gửi -> lỗi mạng lần 1 -> người dùng chọn Gửi lại cùng báo cáo -> thành công
	MsgBoxPromptHook = func(_, _ string) int { return IdYes }
	MsgBoxYesNoHook = func(_, _ string) bool { return true }
	resSend := PromptFailureAndHandleMsgBox(sess, "en")
	if resSend == nil || resSend.Status != "sent" || resSend.IssueURL == "" || calls != 2 {
		t.Fatalf("expected send + resend to succeed, got res=%+v calls=%d", resSend, calls)
	}

	// 3. Chọn Chỉ lưu trên máy -> gọi save đúng 1 lần
	calls = 0
	MsgBoxPromptHook = func(_, _ string) int { return IdNo }
	MsgBoxYesNoHook = func(_, _ string) bool { return false }
	resSave := PromptFailureAndHandleMsgBox(sess, "vi")
	if resSave == nil || resSave.Status != "saved" || calls != 1 {
		t.Fatalf("expected save locally once, got res=%+v calls=%d", resSave, calls)
	}
}

