package main

import (
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	hxcore "40hxcore"
)

func TestDecodeBoot0ChipTag(t *testing.T) {
	for _, tc := range []struct {
		boot uint32
		want string
	}{
		{0x166000A1, "TU106"}, {0x168000A1, "TU116"}, {0xFFFFFFFF, "Không rõ"},
	} {
		if got := decodeBoot0ChipTag(tc.boot); !strings.Contains(got, tc.want) {
			t.Errorf("BOOT_0 %08X: got %q, want %q", tc.boot, got, tc.want)
		}
	}
}

func TestDiagnosticHelpers(t *testing.T) {
	if shouldWarnMissingSS0(true, true, false) || !shouldWarnMissingSS0(false, true, false) || shouldWarnMissingSS0(false, false, false) {
		t.Error("incorrect missing SS0 warning")
	}
	if got := candidateTaskNames(true); !reflect.DeepEqual(got, []string{"CMP30HX_Gen2_Unlock", "CMP30HX_Gen2_Unlock_User", "CMP30HX_Batch_Gen2_Unlock"}) {
		t.Errorf("30HX tasks: %v", got)
	}
	if got := candidateTaskNames(false); !reflect.DeepEqual(got, []string{"40HX PCIe Gen2 Bring-up"}) {
		t.Errorf("40HX tasks: %v", got)
	}
	if !isDiagnosticSuccess(true, false, 2, 1) || isDiagnosticSuccess(true, true, 1, 2) || isDiagnosticSuccess(false, false, 2, 2) || !isDiagnosticSuccess(false, true, 1, 2) {
		t.Error("incorrect diagnostic success")
	}
}

func TestFormatLinkRegisters(t *testing.T) {
	registers := map[uint32]uint32{
		0x48: 0x00002000, // DEVCTL MRRS=512B
		0x4c: 0x00453D01,
		0x50: 0x11010020,
		0x6c: 0x00000006, // LNKCAP2 Gen1+Gen2
		0x70: 0x12340021,
	}
	read := func(off uint32) (uint32, error) {
		if off%4 != 0 {
			t.Fatalf("unaligned offset %x", off)
		}
		return registers[off], nil
	}
	got := formatLinkRegisters(0x40, read)
	for _, want := range []string{"DEVCTL =0x2000", "MRRS=512B", "LNKCAP =0x00453D01", "LNKCTL =0x0020", "LNKSTA =0x1101", "LNKCAP2=0x00000006", "LNKCTL2=0x0021", "LNKSTA2=0x1234"} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %q in %q", want, got)
		}
	}
}

func TestFormatMMIOShadowDump(t *testing.T) {
	const bar0 = uint64(0xFA000000)
	mmio := map[uint64]uint32{
		bar0 + 0x0008841C: 0xE0B42D00,
		bar0 + 0x0008872C: 0x00000006,
		bar0 + 0x0008C040: 0x80085800,
		bar0 + 0x0008C2C0: 0x068731B3,
		bar0 + 0x00088084: 0x00453D01,
		bar0 + 0x000880A4: 0x00000006,
		bar0 + 0x000880A8: 0x00000021,
	}
	got := formatMMIOShadowDump(bar0, func(addr uint64) (uint32, error) {
		if addr == bar0+0x0008C1C0 {
			return 0, errors.New("read timeout")
		}
		return mmio[addr], nil
	})
	for _, want := range []string{
		"PRIV_MISC_1(0x08841C)=0xE0B42D00",
		"XVE_OVR(0x08872C)=0x00000006",
		"LINK_CONFIG_0(0x08C040)=0x80085800",
		"PL_LINK_RATE(0x08C1C0): lỗi đọc (read timeout)",
		"CYA_0(0x08C2C0)=0x068731B3",
		"XVE_LNKCAP(0x088084)=0x00453D01",
		"XVE_LNKCAP2(0x0880A4)=0x00000006",
		"XVE_LNKCTL2(0x0880A8)=0x00000021",
	} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %q in %q", want, got)
		}
	}
}

func TestOpenRotatedCheckLogAndRecordFailureSession(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))

	logDir := filepath.Join(tmp, "logs")
	f1, p1 := openCheckLog(logDir)
	if f1 == nil {
		t.Fatal("expected first check log file")
	}
	_, _ = f1.WriteString("session 1\n")
	_ = f1.Close()

	f2, p2 := openCheckLog(logDir)
	if f2 == nil {
		t.Fatal("expected second check log file")
	}
	_ = f2.Close()
	if p1 != p2 {
		t.Fatalf("log path mismatch: %q vs %q", p1, p2)
	}
	if _, err := os.Stat(p2 + ".prev"); err != nil {
		t.Fatalf("expected rotated %s.prev: %v", p2, err)
	}

	diagPath := filepath.Join(logDir, "diagnose.txt")
	if err := os.WriteFile(diagPath, []byte("diag output\n"), 0o600); err != nil {
		t.Fatal(err)
	}

	msgPromptCalled := false
	oldPrompt := hxcore.MsgBoxPromptHook
	hxcore.MsgBoxPromptHook = func(string, string) int {
		msgPromptCalled = true
		return hxcore.IdCancel
	}
	t.Cleanup(func() { hxcore.MsgBoxPromptHook = oldPrompt })

	sess := recordCheckFailure(diagPath, p2, "10DE:2189", string(hxcore.StatusGen1Stuck), "GEN1_STUCK", ">>> CMP 30HX chưa đạt Gen2", false)
	if sess == nil {
		t.Fatal("expected DiagSession")
	}
	if msgPromptCalled {
		t.Fatal("silent check failure must not call MsgBoxPromptHook")
	}
	loaded, err := hxcore.LoadDiagSession(sess.SessionID)
	if err != nil {
		t.Fatalf("LoadDiagSession failed: %v", err)
	}
	if loaded.ToolName != "40HXCheck" || loaded.DeviceID != "10DE:2189" {
		t.Fatalf("unexpected loaded session: %+v", loaded)
	}
	if loaded.LogPaths["diagnose_txt"] != diagPath || loaded.LogPaths["check_log"] != p2 {
		t.Fatalf("unexpected log paths: %+v", loaded.LogPaths)
	}
	pending, err := hxcore.ReadPendingFailurePrompt()
	if err != nil || pending == nil || pending.SessionID != sess.SessionID {
		t.Fatalf("expected pending prompt for %q, got %+v err=%v", sess.SessionID, pending, err)
	}

	hxcore.MsgBoxPromptHook = func(string, string) int { return hxcore.IdNo }
	oldYesNo := hxcore.MsgBoxYesNoHook
	hxcore.MsgBoxYesNoHook = func(string, string) bool { return false }
	t.Cleanup(func() { hxcore.MsgBoxYesNoHook = oldYesNo })
	oldMsg := hxcore.MsgBoxHook
	hxcore.MsgBoxHook = func(string, string, uint) {}
	t.Cleanup(func() { hxcore.MsgBoxHook = oldMsg })

	var gotAction string
	oldCollector := hxcore.CollectorRunnerHook
	hxcore.CollectorRunnerHook = func(_ *hxcore.DiagSession, action, lang, pendingPath string) *hxcore.CollectorExecResult {
		gotAction = action
		return &hxcore.CollectorExecResult{Action: action, Status: "saved", ZipOk: true, ZipPath: filepath.Join(tmp, "r.zip")}
	}
	t.Cleanup(func() { hxcore.CollectorRunnerHook = oldCollector })

	_ = recordCheckFailure(diagPath, p2, "10DE:2189", string(hxcore.StatusGen1Stuck), "GEN1_STUCK", ">>> CMP 30HX chưa đạt Gen2", true)
	if gotAction != "save" {
		t.Fatalf("interactive check collector action = %q, want save", gotAction)
	}
}
