package main

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	hxcore "40hxcore"
)

func TestCheckNoSupportedGPUSavesFailureWithoutHardwareAccess(t *testing.T) {
	t.Setenv("LOCALAPPDATA", t.TempDir())
	t.Setenv("CMP_DIAG_ROOT", t.TempDir())
	t.Setenv("CMP_UI_LANG", "vi")
	t.Setenv("CMP_CHECK_SUPPRESS_PROMPT", "1")
	t.Setenv("ProgramData", t.TempDir())
	oldFind, oldSecure := findCheckGPU, checkSecureBootOn
	oldEnsure, oldRead := ensureDiagnosticDrivers, readCheckUnlockState
	oldMount, oldMsg := mountCheckESP, hxcore.MsgBoxHook
	t.Cleanup(func() {
		findCheckGPU, checkSecureBootOn = oldFind, oldSecure
		ensureDiagnosticDrivers, readCheckUnlockState = oldEnsure, oldRead
		mountCheckESP, hxcore.MsgBoxHook = oldMount, oldMsg
	})
	findCheckGPU = func() (hxcore.GPUProfile, bool) {
		// Inventory Issue24 chỉ có Microsoft Basic Display Adapter 1AE0:A001.
		return hxcore.LookupGPUProfile(0x1AE0, 0xA001)
	}
	checkSecureBootOn = func() bool { t.Fatal("NO_GPU đã đi vào chẩn đoán firmware"); return false }
	ensureDiagnosticDrivers = func() (bool, bool, string) { t.Fatal("NO_GPU đã nạp driver"); return false, false, "" }
	readCheckUnlockState = func(int, int) *hxcore.UnlockState { t.Fatal("NO_GPU đã đọc MMIO/PCIe"); return nil }
	mountCheckESP = func() string { t.Fatal("NO_GPU đã mount ESP"); return "" }
	var popup string
	hxcore.MsgBoxHook = func(_ string, text string, _ uint) { popup = text }

	check()

	diagPath := filepath.Join(logsDir(), "diagnose.txt")
	data, err := os.ReadFile(diagPath)
	if err != nil {
		t.Fatal(err)
	}
	for _, text := range []string{string(data), popup} {
		if !strings.Contains(text, "GPU_NOT_FOUND") || !strings.Contains(text, "NO_GPU") {
			t.Fatalf("Thiếu mã NO_GPU/GPU_NOT_FOUND: %q", text)
		}
		for _, forbidden := range []string{"FullInstall", "GSP", "EFI", "WinRing0", "ThrottleStop", "Secure Boot", "HIPS"} {
			if strings.Contains(text, forbidden) {
				t.Errorf("NO_GPU còn tư vấn %q: %s", forbidden, text)
			}
		}
	}
	archives, err := filepath.Glob(filepath.Join(logsDir(), "diagnose_*.txt"))
	if err != nil || len(archives) != 1 {
		t.Fatalf("Không lưu bản báo cáo có thời gian: %v, %v", archives, err)
	}
	sess, err := hxcore.LoadLatestDiagSession()
	if err != nil || sess == nil {
		t.Fatalf("Không lưu phiên lỗi: %+v, %v", sess, err)
	}
	if sess.StatusCode != string(hxcore.StatusNoGPU) || sess.ErrorCode != "GPU_NOT_FOUND" || sess.DeviceID != "" {
		t.Fatalf("Sai phiên NO_GPU: %+v", sess)
	}
	if sess.LogPaths["diagnose_txt"] != diagPath {
		t.Fatalf("Sai đường dẫn báo cáo: %+v", sess.LogPaths)
	}
}

func TestEnsureDriversUsesPackagedSourceAndRestoresProvider(t *testing.T) {
	t.Setenv("ProgramData", t.TempDir())
	root := t.TempDir()
	dir := filepath.Join(root, "gen2", "drivers")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	packaged := make(map[string][]byte)
	for _, name := range []string{fileTS, fileWR} {
		data, err := os.ReadFile(filepath.Join("..", "..", "release", "gen2", "drivers", name))
		if err != nil {
			t.Fatal(err)
		}
		packaged[name] = data
		if err := os.WriteFile(filepath.Join(dir, name), data, 0o600); err != nil {
			t.Fatal(err)
		}
	}
	oldExe, oldEnsure, oldProvider := checkExecutable, ensureDiagnosticDrivers, hxcore.DriverFileProvider
	t.Cleanup(func() {
		checkExecutable, ensureDiagnosticDrivers, hxcore.DriverFileProvider = oldExe, oldEnsure, oldProvider
	})
	checkExecutable = func() (string, error) { return filepath.Join(root, "40HXCheck.exe"), nil }
	hxcore.DriverFileProvider = func(string) ([]byte, error) { return []byte("previous"), nil }
	ensureDiagnosticDrivers = func() (bool, bool, string) {
		for _, name := range []string{fileTS, fileWR} {
			data, err := hxcore.DriverFileProvider(name)
			if err != nil || !bytes.Equal(data, packaged[name]) {
				t.Fatalf("Không cấp đúng driver đóng gói %s: %v", name, err)
			}
			data[0] ^= 1
			if err := os.WriteFile(filepath.Join(dir, name), data, 0o600); err != nil {
				t.Fatal(err)
			}
			if got, err := hxcore.DriverFileProvider(name); err == nil || len(got) != 0 {
				t.Errorf("Chấp nhận driver bị sửa: %s", name)
			}
		}
		return true, false, "lỗi gốc từ mock"
	}
	deployed, ok, fail := ensureDrivers()
	if !deployed || ok || fail != "lỗi gốc từ mock" {
		t.Fatalf("Wrapper làm đổi kết quả: %v, %v, %q", deployed, ok, fail)
	}
	data, err := hxcore.DriverFileProvider(fileWR)
	if err != nil || string(data) != "previous" {
		t.Fatalf("Không khôi phục provider: %q, %v", data, err)
	}
}

func TestEnsureDriversMissingSourceDoesNotHideRawError(t *testing.T) {
	t.Setenv("ProgramData", t.TempDir())
	oldExe, oldEnsure, oldProvider := checkExecutable, ensureDiagnosticDrivers, hxcore.DriverFileProvider
	t.Cleanup(func() {
		checkExecutable, ensureDiagnosticDrivers, hxcore.DriverFileProvider = oldExe, oldEnsure, oldProvider
	})
	checkExecutable = func() (string, error) { return "", errors.New("mock executable error") }
	hxcore.DriverFileProvider = nil
	ensureDiagnosticDrivers = func() (bool, bool, string) {
		if hxcore.DriverFileProvider == nil {
			t.Error("Checker chưa nối DriverFileProvider")
		} else if _, err := hxcore.DriverFileProvider(fileTS); err == nil {
			t.Error("Thiếu nguồn phải trả lỗi")
		}
		return true, false, "ThrottleStop.sys: không tìm thấy nguồn driver hợp lệ"
	}
	_, ok, fail := ensureDrivers()
	if ok || !strings.Contains(fail, "không tìm thấy nguồn driver hợp lệ") {
		t.Fatalf("Mất lỗi gốc: %q", fail)
	}
}
