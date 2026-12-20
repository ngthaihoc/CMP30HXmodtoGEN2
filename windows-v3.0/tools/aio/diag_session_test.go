package main

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	hxcore "40hxcore"
)

func TestAppLog_MirrorsToLocalFileAndPreservesPreviousSession(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diag"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))

	app1 := NewApp()
	app1.Log("[PCIe] Session 1 line before crash")
	app1.closeLogFile()

	app2 := NewApp()
	app2.Log("[PCIe] Session 2 fresh line")
	logPath := app2.LogFilePath()
	prevPath := app2.PrevLogFilePath()
	app2.closeLogFile()

	if logPath == "" {
		t.Fatal("expected non-empty AIO log path")
	}
	cur, err := os.ReadFile(logPath)
	if err != nil {
		t.Fatalf("failed reading current AIO log: %v", err)
	}
	if !strings.Contains(string(cur), "Session 2 fresh line") || strings.Contains(string(cur), "Session 1 line") {
		t.Fatalf("unexpected current AIO log content: %s", string(cur))
	}
	if prevPath == "" {
		t.Fatal("expected rotated previous AIO log path")
	}
	prev, err := os.ReadFile(prevPath)
	if err != nil {
		t.Fatalf("failed reading previous AIO log: %v", err)
	}
	if !strings.Contains(string(prev), "Session 1 line before crash") {
		t.Fatalf("previous AIO log lost crash line: %s", string(prev))
	}
}

func TestBatchUnlock_PreservesSpecificDiagnosticCodeOnSessionError(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("ProgramData", tmp)
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "40HXUnlock", "diagnostics"))

	origAdmin := batchIsAdmin
	origSession := batchRunDriverSession
	defer func() {
		batchIsAdmin = origAdmin
		batchRunDriverSession = origSession
	}()

	batchIsAdmin = func() bool { return true }
	batchRunDriverSession = func(_ bool, fn func(hxcore.HardwareBus) error) error {
		return errors.New("ThrottleStop service blocked (Win32 error 5: ERROR_ACCESS_DENIED)")
	}

	err := runCMP30HXBatchUnlock()
	if err == nil {
		t.Fatal("expected error from failed driver session")
	}

	statusBytes, readErr := os.ReadFile(filepath.Join(tmp, "40HXUnlock", "cmp30hx_batch_status.txt"))
	if readErr != nil {
		t.Fatalf("missing cmp30hx_batch_status.txt: %v", readErr)
	}
	parsed := hxcore.ParseStatus(string(statusBytes))
	if parsed.StatusCode != hxcore.StatusDrvFail {
		t.Fatalf("expected DRV_FAIL, got %s", parsed.StatusCode)
	}
	if parsed.ErrorCode != "ACCESS_DENIED_OR_DRIVER_BLOCKED" {
		t.Fatalf("expected detailed error code ACCESS_DENIED_OR_DRIVER_BLOCKED, got %s", parsed.ErrorCode)
	}

	latest, loadErr := hxcore.LoadLatestDiagSession()
	if loadErr != nil || latest == nil {
		t.Fatalf("expected saved diagnostic session for batch unlock failure, got err=%v", loadErr)
	}
	if latest.RunMode != "batch" || latest.ErrorCode != "ACCESS_DENIED_OR_DRIVER_BLOCKED" {
		t.Fatalf("unexpected saved batch session: %+v", latest)
	}
}

func TestBatchUnlock_PreservesPCIeDiagnosticCode(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("ProgramData", tmp)
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "40HXUnlock", "diagnostics"))

	origAdmin, origSession := batchIsAdmin, batchRunDriverSession
	defer func() { batchIsAdmin, batchRunDriverSession = origAdmin, origSession }()
	batchIsAdmin = func() bool { return true }
	batchRunDriverSession = func(_ bool, fn func(hxcore.HardwareBus) error) error {
		bus := hxcore.NewMockHardwareBus()
		const gpuBDF = uint32(0x0400)
		bus.SetPCIConfig(gpuBDF, 0, 0x218910DE)
		bus.SetPCICap(gpuBDF, 0x78)
		bus.SetPCIConfig(gpuBDF, 0x78+0x0C, 0x00453D01)
		bus.SetPCIConfig(gpuBDF, 0x78+0x12, 0x00001101)
		bus.SetPCIConfig(gpuBDF, 0x78+0x30, 0x00000021)
		bus.SetPCIConfig(gpuBDF, 0x10, 0xFA000000)
		bus.SetMMIO(0xFA000000, 0x168000A1)
		return fn(bus)
	}

	if err := runCMP30HXBatchUnlock(); err == nil {
		t.Fatal("expected CMP 30HX unlock failure")
	}
	statusBytes, err := os.ReadFile(filepath.Join(tmp, "40HXUnlock", "cmp30hx_batch_status.txt"))
	if err != nil {
		t.Fatalf("read batch status: %v", err)
	}
	if got := hxcore.ParseStatus(string(statusBytes)).ErrorCode; got != "ROOT_PORT_NOT_FOUND" {
		t.Fatalf("ErrorCode = %q, want ROOT_PORT_NOT_FOUND", got)
	}
}

func TestFormatUnlockRawError_PutsVerdictFirst(t *testing.T) {
	verdict := "❌ Gen2 chưa đạt: Vẫn đang ở Gen1 x16 (GPU TLS=Gen1, Root TLS=Gen2)"
	diag := "pre-write:\n" + strings.Repeat("MMIO PRIV_MISC_1(0x08841C)=0xE0B42D00\n", 20)
	got := formatUnlockRawError(verdict, diag)
	if !strings.HasPrefix(got, verdict+" | ") {
		t.Fatalf("expected verdict before diagReport, got prefix: %.120q", got)
	}
	if !strings.Contains(got, "PRIV_MISC_1") {
		t.Fatalf("expected diagReport kept after verdict")
	}
}

func TestRetryGen2WithXP3G_RequiresExplicitConfirmation(t *testing.T) {
	app := NewApp()
	t.Cleanup(app.closeLogFile)
	res := app.RetryGen2WithXP3G(false)
	if res.Success || res.ErrorCode != "CONFIRMATION_REQUIRED" || res.Message == "" {
		t.Fatalf("expected CONFIRMATION_REQUIRED rejection, got %+v", res)
	}
}

func TestGetAppVersionMatchesCore(t *testing.T) {
	app := NewApp()
	t.Cleanup(app.closeLogFile)
	if got := app.GetAppVersion(); got != hxcore.AppVersion {
		t.Fatalf("GetAppVersion() = %q, want %q", got, hxcore.AppVersion)
	}
}
