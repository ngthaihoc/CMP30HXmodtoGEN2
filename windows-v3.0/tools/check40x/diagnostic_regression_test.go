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

func TestDrvLogEvidence(t *testing.T) {
	const header = "==== 40HX Gen2 Ket qua 2026-12-10 12:00:00 ====\n"
	for _, tc := range []struct {
		name, status, installer, wantSource string
	}{
		{"thiếu cả hai log", "", "", ""},
		{"Gen1 kèm tiêu đề Gen2", "STATUS_CODE=GEN1_STUCK\n" + header + "❌ Gen2 chưa đạt\n", "", ""},
		{"Gen1 kèm TLS Gen2", "STATUS_CODE=GEN1_STUCK\nTLS=Gen2\n", "", ""},
		{"Gen1 kèm speed 2", "STATUS_CODE=GEN1_STUCK\nSPEED_CURRENT=2\nTLS_TARGET=2\n" + header, "", ""},
		{"giới hạn phần cứng kèm speed 2", "STATUS_CODE=GEN2_HARDWARE_LIMIT\nSPEED_CURRENT=2\n" + header, "", ""},
		{"lỗi driver kèm speed 2", "STATUS_CODE=DRV_FAIL\nSPEED_CURRENT=2\n" + header, "", ""},
		{"trạng thái lạ kèm TLS Gen2", "STATUS_CODE=INVALID\nSPEED_CURRENT=2\nTLS=Gen2\n" + header, "", ""},
		{"bỏ qua phiên trùng", "STATUS_CODE=GEN2_SKIPPED\nERROR_CODE=ANOTHER_INSTANCE_RUNNING\nTLS=Gen2\n" + header, "", ""},
		{"bỏ qua phiên trùng kèm speed 2", "STATUS_CODE=GEN2_SKIPPED\nERROR_CODE=ANOTHER_INSTANCE_RUNNING\nSPEED_CURRENT=2\n" + header, "", ""},
		{"chỉ tiêu đề", header, "", ""},
		{"chỉ TLS Gen2 thiếu STATUS_CODE", "TLS=Gen2\n", "", ""},
		{"tiêu đề và TLS Gen2 thiếu STATUS_CODE", header + "GPU TLS=Gen2\n", "", ""},
		{"chỉ speed 2 thiếu STATUS_CODE", header + "SPEED_CURRENT=2\nTLS_TARGET=2\n", "", ""},
		{"TLS và speed 2 thiếu STATUS_CODE", header + "SPEED_CURRENT=2\nGPU TLS=Gen2\n", "", ""},
		{"thành công không có speed", "STATUS_CODE=GEN2_SUCCESS\n", "", "Lịch sử tác vụ:"},
		{"thành công không có speed kèm TLS", "STATUS_CODE=GEN2_SUCCESS\nTLS=Gen2\n", "", "Lịch sử tác vụ:"},
		{"thành công Gen2", "STATUS_CODE=GEN2_SUCCESS\nSPEED_CURRENT=2\n" + header, "", "Lịch sử tác vụ:"},
		{"thành công Gen3", "STATUS_CODE=GEN2_SUCCESS\nSPEED_CURRENT=3\n" + header, "", "Lịch sử tác vụ:"},
		{"thành công mâu thuẫn speed Gen1", "STATUS_CODE=GEN2_SUCCESS\nSPEED_CURRENT=1\nTLS_TARGET=2\n" + header, "", ""},
		{"legacy thành công rõ ràng", header + "Ket qua: da dat muc tieu Gen2 thanh cong\n", "", "Lịch sử tác vụ:"},
		{"legacy chưa đạt Gen2", header + "Trang thai: chua dat muc tieu Gen2\nGPU TLS=Gen1\n", "", ""},
		{"chỉ lỗi service", "", "启动服务 ThrottleStop 失败 (1072)\n", ""},
		{"chỉ kiểm tra BAR0", "", "BAR0 校验通过\n", ""},
		{"lỗi service và kiểm tra BAR0", "", "启动服务 ThrottleStop 失败\nBAR0 校验通过\n", ""},
		{"installer đạt Gen2", "", "GEN2 ACHIEVED\n", "installer.log:"},
		{"installer đạt Gen3", "", "GEN3 ACHIEVED\n", "installer.log:"},
		{"installer đạt Gen2 kèm khoảng trắng CRLF", "", "log line\r\n  GEN2 ACHIEVED  \r\n", "installer.log:"},
		{"installer đạt Gen3 giữa nhiều dòng", "", "start\nGEN3 ACHIEVED\nend\n", "installer.log:"},
		{"installer phủ định GEN2 ACHIEVED", "", "NOT GEN2 ACHIEVED\n", ""},
		{"installer phủ định GEN3 ACHIEVED", "", "CHECK: NOT GEN3 ACHIEVED\n", ""},
		{"installer chứa chuỗi con không độc lập", "", "echo GEN2 ACHIEVED failed\n", ""},
		{"Gen1 nhưng installer có bằng chứng độc lập", "STATUS_CODE=GEN1_STUCK\n" + header, "GEN2 ACHIEVED\n", "installer.log:"},
		{"phiên trùng nhưng installer có bằng chứng độc lập", "STATUS_CODE=GEN2_SKIPPED\nERROR_CODE=ANOTHER_INSTANCE_RUNNING\n" + header, "GEN3 ACHIEVED\n", "installer.log:"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			programData, temp := t.TempDir(), t.TempDir()
			t.Setenv("ProgramData", programData)
			for _, key := range []string{"TMP", "TEMP", "TMPDIR"} {
				t.Setenv(key, temp)
			}
			if got := filepath.Clean(os.TempDir()); got != temp {
				t.Fatalf("Đường dẫn temp chưa được cô lập: %q, muốn %q", got, temp)
			}
			if tc.status != "" {
				path := hxcore.Gen2StatusPath()
				if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(path, []byte(tc.status), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			if tc.installer != "" {
				if err := os.WriteFile(filepath.Join(temp, "40HX_installer.log"), []byte(tc.installer), 0o600); err != nil {
					t.Fatal(err)
				}
			}

			got, evidence := drvLogEvidence()
			if got != (tc.wantSource != "") {
				t.Fatalf("drvLogEvidence() = (%v, %q), muốn nguồn %q", got, evidence, tc.wantSource)
			}
			if !got && evidence != "" {
				t.Fatalf("Không có bằng chứng nhưng vẫn trả mô tả: %q", evidence)
			}
			if got && !strings.Contains(evidence, tc.wantSource) {
				t.Fatalf("Sai nguồn bằng chứng: %q, muốn %q", evidence, tc.wantSource)
			}
		})
	}
}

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
		bar0:              0x168000A1,
		bar0 + 0x0008860C: 0x11223344,
		bar0 + 0x00088610: 0xBADF5040,
		bar0 + 0x00088700: 0x12345678,
		bar0 + 0x00088FE8: 0xFFFFFFFF,
		bar0 + 0x0008E110: 0xAABBCCDD,
		bar0 + 0x0082057C: 0x00000006,
		bar0 + 0x0008C4BC: 0x01020304,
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
		"VSEC_DEVICE(0x08860C)=0x11223344",
		"VSEC_HIERARCHY(0x088610)=0xBADF5040 [PLM/PRIV_MASKED: chưa xác minh nguyên nhân]",
		"XVE_700(0x088700)=0x12345678",
		"XVE_D0_PLM(0x088FE8)=0xFFFFFFFF",
		"XP3G_OVR0(0x08E110)=0xAABBCCDD",
		"OPT_GEN23_RAW(0x82057C)=0x00000006",
		"PHY_LANE3(0x08C4BC)=0x01020304",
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

func TestFormatMMIOShadowDumpSafety(t *testing.T) {
	for _, tc := range []struct {
		name    string
		bar0    uint64
		boot    uint32
		readErr bool
	}{
		{"khác họ chip", 0x100000000, 0x13000000, false},
		{"BOOT_0 bằng zero", 0x100000000, 0, false},
		{"BOOT_0 all ones", 0x100000000, 0xFFFFFFFF, false},
		{"BOOT_0 bị che", 0x100000000, 0xBADF5040, false},
		{"BOOT_0 lỗi đọc", 0x100000000, 0, true},
		{"địa chỉ tràn", ^uint64(0) - 0x100, 0x168000A1, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := formatMMIOShadowDump(tc.bar0, func(addr uint64) (uint32, error) {
				if addr != tc.bar0 {
					t.Errorf("đã đọc địa chỉ không an toàn %#x", addr)
				}
				if tc.readErr {
					return 0, errors.New("BOOT timeout")
				}
				return tc.boot, nil
			})
			if got == "" {
				t.Fatal("thiếu lý do bỏ qua dump")
			}
		})
	}
}

func TestFormatMMIOShadowDumpExtended(t *testing.T) {
	got := formatMMIOShadowDump(0x1F5000000, func(addr uint64) (uint32, error) {
		if addr == 0x1F5000000 {
			return 0x168000A1, nil
		}
		if addr == 0x1F5000000+0x88610 {
			return 0xBADF5040, nil
		}
		if addr == 0x1F5000000+0x8E110 {
			return 0, errors.New("partial")
		}
		return uint32(addr), nil
	})
	for _, want := range []string{"VSEC_HIERARCHY(0x088610)=0xBADF5040", "PLM/PRIV_MASKED", "XVE_D0_PLM", "XP3G_VAL3", "PHY_LANE3", "OPT_GEN23_RAW", "XP3G_OVR0(0x08E110): lỗi đọc (partial)"} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %q", want)
		}
	}
}

func TestPCIePortRoleLabel(t *testing.T) {
	for _, tc := range []struct {
		name    string
		capReg  uint32
		readErr bool
		want    string
	}{
		{"Root Port", (4 << 20) | 0x10, false, "Root Port"},
		{"Upstream Switch Port", (5 << 20) | 0x10, false, "Upstream Switch Port"},
		{"Downstream Switch Port", (6 << 20) | 0x10, false, "Downstream Switch Port"},
		{"Unknown bridge type", (7 << 20) | 0x10, false, "PCIe Bridge"},
		{"Read error", 0, true, "PCIe Bridge"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := pciePortRoleLabel(0x58, func(off uint32) (uint32, error) {
				if off != 0x58 {
					t.Fatalf("unexpected offset %#x", off)
				}
				if tc.readErr {
					return 0, errors.New("read fail")
				}
				return tc.capReg, nil
			})
			if got != tc.want {
				t.Fatalf("got %q, want %q", got, tc.want)
			}
		})
	}
}
