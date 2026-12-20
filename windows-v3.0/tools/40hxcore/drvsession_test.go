package hxcore

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"

	"golang.org/x/sys/windows"
	"golang.org/x/sys/windows/svc"
)

func TestThrottleStopAppRunning_DoesNotPanic(t *testing.T) {
	_ = ThrottleStopAppRunning()
}

func TestDriverFileProvider_HookCanBeRegistered(t *testing.T) {
	origProvider := DriverFileProvider
	defer func() { DriverFileProvider = origProvider }()

	called := false
	DriverFileProvider = func(filename string) ([]byte, error) {
		called = true
		return []byte("dummy driver data"), nil
	}

	data, err := DriverFileProvider("WinRing0x64.sys")
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !called {
		t.Fatalf("expected provider to be called")
	}
	if string(data) != "dummy driver data" {
		t.Fatalf("expected dummy driver data, got %s", string(data))
	}
}

type fakeOwnedDriverService struct {
	state     svc.State
	queryErr  error
	events    *[]string
	startErr  error
	stopErr   error
	deleteErr error
}

func (s *fakeOwnedDriverService) Start(...string) error {
	*s.events = append(*s.events, "start")
	return s.startErr
}

func (s *fakeOwnedDriverService) Control(command svc.Cmd) (svc.Status, error) {
	*s.events = append(*s.events, "stop")
	return svc.Status{State: svc.Stopped}, s.stopErr
}

func (s *fakeOwnedDriverService) Query() (svc.Status, error) {
	return svc.Status{State: s.state}, s.queryErr
}

func (s *fakeOwnedDriverService) Delete() error {
	*s.events = append(*s.events, "delete")
	return s.deleteErr
}

func (s *fakeOwnedDriverService) Close() error {
	*s.events = append(*s.events, "close service")
	return nil
}

func missingDriverService(string, uint32) (ownedDriverService, error) {
	return nil, windows.ERROR_SERVICE_DOES_NOT_EXIST
}

func runningDriverService(string, uint32) (ownedDriverService, error) {
	return &fakeOwnedDriverService{events: new([]string), state: svc.Running}, nil
}

func TestLoadDriverSharedSCM(t *testing.T) {
	oldOpen, oldCreate, oldQueryImg := openDriverService, createDriverService, queryDriverServiceImagePath
	t.Cleanup(func() { openDriverService, createDriverService, queryDriverServiceImagePath = oldOpen, oldCreate, oldQueryImg })
	queryDriverServiceImagePath = func(string) string { return "" }
	createDriverService = func(string, string) (ownedDriverService, error) {
		t.Fatal("must not create or replace a shared service")
		return nil, nil
	}
	for _, tc := range []struct {
		name                                      string
		openErr, queryErr, openStartErr, startErr error
		file                                      bool
		wantErr                                   error
		code, detail, events                      string
	}{
		{"running", nil, nil, nil, nil, false, nil, "", "", "close service"},
		{"open denied", windows.ERROR_ACCESS_DENIED, nil, nil, nil, false, windows.ERROR_ACCESS_DENIED, "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Win32 5", ""},
		{"query missing", nil, windows.ERROR_FILE_NOT_FOUND, nil, nil, false, windows.ERROR_FILE_NOT_FOUND, "DRIVER_FILE_NOT_FOUND", "không có tệp", "close service"},
		{"query present", nil, windows.ERROR_FILE_NOT_FOUND, nil, nil, true, windows.ERROR_FILE_NOT_FOUND, "DRIVER_FILE_NOT_FOUND", "vẫn có tệp", "close service"},
		{"query service vanished", nil, windows.ERROR_SERVICE_DOES_NOT_EXIST, nil, nil, true, windows.ERROR_SERVICE_DOES_NOT_EXIST, "THROTTLESTOP_DRIVER_FAILED", "Win32 1060", "close service"},
		{"open start vanished", nil, nil, windows.ERROR_SERVICE_DOES_NOT_EXIST, nil, true, windows.ERROR_SERVICE_DOES_NOT_EXIST, "THROTTLESTOP_DRIVER_FAILED", "Win32 1060", "close service"},
		{"open start denied", nil, nil, windows.ERROR_ACCESS_DENIED, nil, true, windows.ERROR_ACCESS_DENIED, "ACCESS_DENIED_OR_DRIVER_BLOCKED", "Win32 5", "close service"},
		{"start missing", nil, nil, nil, windows.ERROR_FILE_NOT_FOUND, false, windows.ERROR_FILE_NOT_FOUND, "DRIVER_FILE_NOT_FOUND", "không có tệp", "start,close service,close service"},
		{"start failure", nil, nil, nil, windows.ERROR_GEN_FAILURE, true, windows.ERROR_GEN_FAILURE, "DRIVER_START_GEN_FAILURE", "Win32 31", "start,close service,close service"},
		{"already running", nil, nil, nil, windows.ERROR_SERVICE_ALREADY_RUNNING, true, nil, "", "", "start,close service,close service"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			t.Setenv("SystemRoot", root)
			path := filepath.Join(root, "System32", "drivers", "ThrottleStop.sys")
			if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
				t.Fatal(err)
			}
			if tc.file {
				if err := os.WriteFile(path, []byte("shared"), 0600); err != nil {
					t.Fatal(err)
				}
			}
			var events []string
			openDriverService = func(name string, access uint32) (ownedDriverService, error) {
				if tc.openErr != nil {
					return nil, tc.openErr
				}
				if name != "ThrottleStop" || (access != windows.SERVICE_QUERY_STATUS && access != windows.SERVICE_START) {
					t.Fatalf("unexpected open %s rights=%x", name, access)
				}
				if access == windows.SERVICE_START && tc.openStartErr != nil {
					return nil, tc.openStartErr
				}
				state := svc.Stopped
				if tc.name == "running" {
					state = svc.Running
				}
				return &fakeOwnedDriverService{events: &events, state: state, queryErr: tc.queryErr, startErr: tc.startErr}, nil
			}
			d, err := loadDriver("ThrottleStop", "ThrottleStop.sys", false)
			if !errors.Is(err, tc.wantErr) {
				t.Fatalf("got %v, want %v", err, tc.wantErr)
			}
			if err != nil && (ClassifyDriverErrorCode(err.Error()) != tc.code || !strings.Contains(err.Error(), tc.detail)) {
				t.Fatalf("%v: expected %s and %s", err, tc.code, tc.detail)
			}
			if err := d.cleanup(false); err != nil {
				t.Fatal(err)
			}
			if got := strings.Join(events, ","); got != tc.events {
				t.Errorf("got %s, want %s", got, tc.events)
			}
			if b, err := os.ReadFile(path); (tc.file && string(b) != "shared") || (!tc.file && !errors.Is(err, os.ErrNotExist)) {
				t.Fatalf("shared file changed: %q %v", b, err)
			}
		})
	}
}

func TestDriverSessionCleansOnlyOwnedResources(t *testing.T) {
	for _, tc := range []struct {
		name            string
		preexistingFile bool
		resident        bool
		forceTransient  bool
		startErr        error
		stopErr         error
		wantErr         error
		wantEvents      string
		wantFile        bool
	}{
		{name: "transient", wantEvents: "start,close device,stop,delete,close service"},
		{name: "shared file", preexistingFile: true, wantEvents: "start,close device,stop,delete,close service", wantFile: true},
		{name: "resident", resident: true, wantEvents: "start,close device,close service", wantFile: true},
		{name: "transient overrides resident", resident: true, forceTransient: true, wantEvents: "start,close device,stop,delete,close service"},
		{name: "start failure", resident: true, startErr: windows.ERROR_ACCESS_DENIED, wantErr: windows.ERROR_ACCESS_DENIED, wantEvents: "start,stop,delete,close service"},
		{name: "stop failure", stopErr: windows.ERROR_DEPENDENT_SERVICES_RUNNING, wantErr: windows.ERROR_DEPENDENT_SERVICES_RUNNING, wantEvents: "start,close device,stop,close service", wantFile: true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			t.Setenv("SystemRoot", root)
			t.Setenv("ProgramData", t.TempDir())
			path := filepath.Join(root, "System32", "drivers", "WinRing0x64.sys")
			if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
				t.Fatal(err)
			}
			if tc.preexistingFile {
				if err := os.WriteFile(path, []byte("shared driver"), 0o644); err != nil {
					t.Fatal(err)
				}
			}

			originalService, originalCreate := openDriverService, createDriverService
			originalOpen, originalClose := openWinRing0, driverCloseHandle
			originalStrategy, originalProvider := driverStrategyGetter, DriverFileProvider
			t.Cleanup(func() {
				openDriverService, createDriverService = originalService, originalCreate
				openWinRing0, driverCloseHandle = originalOpen, originalClose
				driverStrategyGetter, DriverFileProvider = originalStrategy, originalProvider
			})
			openDriverService = missingDriverService
			var events []string
			createDriverService = func(name, binaryPath string) (ownedDriverService, error) {
				if name != "WinRing0_1_2_0" || binaryPath != path {
					t.Errorf("unexpected service: %q %q", name, binaryPath)
				}
				return &fakeOwnedDriverService{events: &events, startErr: tc.startErr, stopErr: tc.stopErr}, nil
			}
			openWinRing0 = func() (syscall.Handle, error) { return 111, nil }
			driverCloseHandle = func(syscall.Handle) { events = append(events, "close device") }
			DriverFileProvider = func(string) ([]byte, error) { return []byte("session driver"), nil }
			driverStrategyGetter = func() int {
				if tc.resident {
					return DriverStrategyResident
				}
				return DriverStrategyTransient
			}

			run := RunScopedBus
			if tc.forceTransient {
				run = RunTransientDriverSession
			}
			err := run(false, func(HardwareBus) error { return nil })
			if !errors.Is(err, tc.wantErr) {
				t.Fatalf("session returned %v, want %v", err, tc.wantErr)
			}
			if got := strings.Join(events, ","); got != tc.wantEvents {
				t.Errorf("lifecycle = %q, want %q", got, tc.wantEvents)
			}
			data, readErr := os.ReadFile(path)
			if tc.wantFile {
				if readErr != nil {
					t.Fatalf("driver file should remain: %v", readErr)
				}
				if tc.preexistingFile && string(data) != "shared driver" {
					t.Errorf("shared driver was replaced: %q", data)
				}
			} else if !errors.Is(readErr, os.ErrNotExist) {
				t.Errorf("session-owned driver file remains: %q, %v", data, readErr)
			}
		})
	}
}

func TestTransientDriverSessionLeavesStoppedSharedServiceUntouched(t *testing.T) {
	originalService := openDriverService
	t.Cleanup(func() { openDriverService = originalService })
	openDriverService = func(_ string, access uint32) (ownedDriverService, error) {
		if access != windows.SERVICE_QUERY_STATUS {
			t.Fatal("unexpected service modification")
		}
		return &fakeOwnedDriverService{events: new([]string), state: svc.Stopped}, nil
	}

	err := RunTransientDriverSession(false, func(HardwareBus) error {
		t.Fatal("hardware operation reached with a stopped driver")
		return nil
	})
	if err == nil || !strings.Contains(err.Error(), "WinRing0") {
		t.Fatalf("expected stopped WinRing0 error, got %v", err)
	}
}

func TestTransientDriverUsesBundledSourceAndPreservesExistingFile(t *testing.T) {
	t.Setenv("ProgramData", t.TempDir())
	filename := "WinRing0x64.sys"
	if err := os.MkdirAll(PdDrvDir(), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(PdDrvDir(), filename), []byte("stale backup"), 0o644); err != nil {
		t.Fatal(err)
	}
	origProvider := DriverFileProvider
	t.Cleanup(func() { DriverFileProvider = origProvider })
	DriverFileProvider = func(string) ([]byte, error) { return []byte("embedded driver"), nil }

	d := &loadedDriver{path: filepath.Join(t.TempDir(), filename)}
	if err := d.stage(filename, true); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(d.path); err != nil || string(data) != "embedded driver" {
		t.Fatalf("staged %q, err = %v", data, err)
	}
	if err := d.cleanup(false); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(d.path, []byte("existing driver"), 0o644); err != nil {
		t.Fatal(err)
	}
	other := &loadedDriver{path: d.path}
	if err := other.stage(filename, true); err == nil {
		t.Fatal("bundled-only session accepted a pre-existing System32 file")
	}
	if err := other.cleanup(false); err != nil {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(d.path); err != nil || string(data) != "existing driver" {
		t.Fatalf("shared file changed: %q, err = %v", data, err)
	}
}

func TestDriverSessionExcludesAnotherProjectProcess(t *testing.T) {
	release, err := acquireDriverSession()
	if err != nil {
		t.Fatal(err)
	}
	defer release()
	if another, err := acquireDriverSession(); err == nil {
		another()
		t.Fatal("a second driver session acquired the same lock")
	}
}

func TestDriverSessionPreservesPreexistingService(t *testing.T) {
	t.Setenv("SystemRoot", t.TempDir())
	origService := openDriverService
	origOpenWR := openWinRing0
	origClose := driverCloseHandle
	origStrategy := driverStrategyGetter
	t.Cleanup(func() {
		openDriverService = origService
		openWinRing0 = origOpenWR
		driverCloseHandle = origClose
		driverStrategyGetter = origStrategy
	})
	driverStrategyGetter = func() int { return DriverStrategyTransient }
	openDriverService = runningDriverService
	openWinRing0 = func() (syscall.Handle, error) { return 111, nil }
	driverCloseHandle = func(syscall.Handle) {}

	err := RunScopedBus(false, func(HardwareBus) error { return nil })
	if err != nil {
		t.Fatal(err)
	}
}

func TestDriverSession_RunScopedBus_RAIICleanupOnClosureError(t *testing.T) {
	t.Setenv("SystemRoot", t.TempDir())
	origService := openDriverService
	origOpenWR := openWinRing0
	origOpenTS := openThrottleStop
	origClose := driverCloseHandle
	origAppRunning := isThrottleStopAppRunning
	defer func() {
		openDriverService = origService
		openWinRing0 = origOpenWR
		openThrottleStop = origOpenTS
		driverCloseHandle = origClose
		isThrottleStopAppRunning = origAppRunning
	}()

	isThrottleStopAppRunning = func() bool { return false }
	openDriverService = runningDriverService

	closedHandles := []syscall.Handle{}
	openWinRing0 = func() (syscall.Handle, error) { return 111, nil }
	openThrottleStop = func() (syscall.Handle, error) { return 222, nil }
	driverCloseHandle = func(h syscall.Handle) {
		closedHandles = append(closedHandles, h)
	}

	expectedErr := errors.New("simulated failure inside closure")

	err := RunScopedBus(true, func(bus HardwareBus) error {
		return expectedErr
	})

	if !errors.Is(err, expectedErr) {
		t.Fatalf("expected error %v, got %v", expectedErr, err)
	}
	has111, has222 := false, false
	for _, h := range closedHandles {
		if h == 111 {
			has111 = true
		}
		if h == 222 {
			has222 = true
		}
	}
	if !has111 || !has222 {
		t.Fatalf("expected handles 111 and 222 to be closed, got %v", closedHandles)
	}
}

func TestDriverSession_RunScoped_EnablesMMIOForTU116(t *testing.T) {
	t.Setenv("SystemRoot", t.TempDir())
	origService := openDriverService
	origOpenWR := openWinRing0
	origOpenTS := openThrottleStop
	origClose := driverCloseHandle
	defer func() {
		openDriverService = origService
		openWinRing0 = origOpenWR
		openThrottleStop = origOpenTS
		driverCloseHandle = origClose
	}()

	openDriverService = runningDriverService
	openWinRing0 = func() (syscall.Handle, error) { return 111, nil }
	tsOpened := false
	openThrottleStop = func() (syscall.Handle, error) {
		tsOpened = true
		return 222, nil
	}
	driverCloseHandle = func(h syscall.Handle) {}

	prof30 := GPUProfile{DeviceID: 0x2189, Family: "TU116", RequiresMMIO: true}

	err := RunScoped(prof30, func(bus HardwareBus) error {
		return nil
	})

	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !tsOpened {
		t.Fatalf("expected ThrottleStop to be opened for CMP 30HX profile requiring MMIO")
	}
}

func TestDriverSession_RunScopedBus_FallbackWhenThrottleStopFails(t *testing.T) {
	t.Setenv("SystemRoot", t.TempDir())
	origService := openDriverService
	origOpenWR := openWinRing0
	origOpenTS := openThrottleStop
	origClose := driverCloseHandle
	defer func() {
		openDriverService = origService
		openWinRing0 = origOpenWR
		openThrottleStop = origOpenTS
		driverCloseHandle = origClose
	}()

	openDriverService = func(name string, access uint32) (ownedDriverService, error) {
		if name == "ThrottleStop" {
			return nil, windows.ERROR_GEN_FAILURE
		}
		return runningDriverService(name, access)
	}
	openWinRing0 = func() (syscall.Handle, error) { return 111, nil }
	openThrottleStop = func() (syscall.Handle, error) { return 0, errors.New("driver not started") }
	driverCloseHandle = func(h syscall.Handle) {}

	called := false
	err := RunScopedBus(true, func(bus HardwareBus) error {
		called = true
		prod, ok := bus.(*ProductionBus)
		if !ok {
			t.Fatalf("expected bus to be *ProductionBus")
		}
		if prod.wh != 111 {
			t.Errorf("expected WinRing0 handle 111, got %v", prod.wh)
		}
		if prod.th != 0 {
			t.Errorf("expected ThrottleStop handle 0, got %v", prod.th)
		}
		return nil
	})

	if err != nil {
		t.Fatalf("expected RunScopedBus to succeed with fallback, got error: %v", err)
	}
	if !called {
		t.Fatalf("expected closure to be executed despite ThrottleStop failure")
	}
}

func mockMMIOError(t *testing.T, err error) {
	t.Helper()
	old := devIoCtrl
	t.Cleanup(func() { devIoCtrl = old })
	devIoCtrl = func(_ syscall.Handle, _ uint32, _ *byte, _ uint32, _ *byte, _ uint32, _ *uint32, _ *syscall.Overlapped) error {
		return err
	}
}

func TestProductionBus_MMIO_FallbackToWinRing0(t *testing.T) {
	mockMMIOError(t, windows.ERROR_INVALID_PARAMETER)
	// Khi cả hai handle = 0
	busNoHandles := NewProductionBus(0, 0)
	if _, err := busNoHandles.ReadMMIO(0x1000); err == nil {
		t.Errorf("expected error when both handles are zero")
	}
	if err := busNoHandles.WriteMMIO(0x1000, 0x123); err == nil {
		t.Errorf("expected error when both handles are zero")
	}

	// Khi th = 0 nhưng wh != 0, ProductionBus phải uỷ quyền sang WinRing0 (WRReadMem / WRWriteMem)
	busFallback := NewProductionBus(999, 0)
	if busFallback.th != 0 || busFallback.wh != 999 {
		t.Fatalf("unexpected handles: wh=%v, th=%v", busFallback.wh, busFallback.th)
	}
	_, rErr := busFallback.ReadMMIO(0x1000)
	for _, err := range []error{rErr, busFallback.WriteMMIO(0x1000, 0x123)} {
		if !errors.Is(err, windows.ERROR_INVALID_PARAMETER) || strings.Contains(err.Error(), "ThrottleStop") {
			t.Errorf("expected original WinRing0 error without ThrottleStop context: %v", err)
		}
	}
	busFallback.tsInitErr = windows.ERROR_GEN_FAILURE
	_, rErr = busFallback.ReadMMIO(0x1000)
	if rErr == nil || !strings.Contains(rErr.Error(), "ioctl 0x9c406104") {
		t.Fatalf("missing read IOCTL: %v", rErr)
	}
	for _, err := range []error{rErr, busFallback.WriteMMIO(0x1000, 0x123)} {
		if !errors.Is(err, windows.ERROR_GEN_FAILURE) || !errors.Is(err, windows.ERROR_INVALID_PARAMETER) || !strings.Contains(err.Error(), "MMIO vật lý") {
			t.Errorf("missing causes or WinRing0 hint: %v", err)
		}
	}
	mockMMIOError(t, nil)
	if _, err := busFallback.ReadMMIO(0x1000); err != nil {
		t.Fatal(err)
	}
	if err := busFallback.WriteMMIO(0x1000, 0x123); err != nil {
		t.Fatal(err)
	}
}

func TestDriverSession_RunScoped_Delegates(t *testing.T) {
	t.Setenv("SystemRoot", t.TempDir())
	origService := openDriverService
	origOpenWR, origOpenTS := openWinRing0, openThrottleStop
	origClose := driverCloseHandle
	defer func() {
		openDriverService = origService
		openWinRing0, openThrottleStop = origOpenWR, origOpenTS
		driverCloseHandle = origClose
	}()

	openDriverService = runningDriverService
	openWinRing0 = func() (syscall.Handle, error) { return 111, nil }
	openThrottleStop = func() (syscall.Handle, error) { return 222, nil }
	driverCloseHandle = func(h syscall.Handle) {}

	session := NewDriverSession()
	called := false
	err := session.RunScoped(GPUProfile{DeviceID: 0x1F0B, Family: "TU106"}, func(bus HardwareBus) error {
		if bus.(*ProductionBus).th != 222 {
			t.Fatal("expected the mocked ThrottleStop handle")
		}
		called = true
		return nil
	})
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !called {
		t.Fatalf("expected closure to be called")
	}
}

func TestClassifyDriverLoadError_KnownCodes(t *testing.T) {
	cases := []struct {
		errStr   string
		contains string
	}{
		{"Failed with error 1275", "1275"},
		{"System blocked error 577", "577"},
		{"Service disabled 1058", "1058"},
		{"Service marked for deletion 1072", "1072"},
		{"Access is denied", "HVCI"},
		{"Service error 1060 not found", "1060"},
		{"WinRing0 error: không thể khởi động dịch vụ WinRing0_1_2_0: The system cannot find the file specified.", "có thể bị thiếu"},
		{"không tìm thấy nguồn driver hợp lệ cho WinRing0x64.sys", "nguồn driver"},
		{"Random unknown error", "Random unknown error"},
	}

	for _, c := range cases {
		classified := ClassifyDriverLoadError(c.errStr)
		if !strings.Contains(classified, c.contains) {
			t.Errorf("expected %q to contain %q, got: %s", c.errStr, c.contains, classified)
		}
	}
}

func TestClassifyDriverLoadError_PreservesRawContext(t *testing.T) {
	for _, tc := range []struct {
		raw  string
		hint string
	}{
		{"ThrottleStop.sys: không thể mở dịch vụ (Win32 5): Access is denied || WinRing0x64.sys: fallback detail", "Lỗi 5"},
		{"ThrottleStop.sys: lỗi 1275 || WinRing0x64.sys: fallback detail", "Lỗi 1275"},
		{"ThrottleStop.sys: lỗi 577 || WinRing0x64.sys: fallback detail", "Lỗi 577"},
		{"ThrottleStop.sys: lỗi 1058 || WinRing0x64.sys: fallback detail", "Lỗi 1058"},
		{"ThrottleStop.sys: lỗi 1072 || WinRing0x64.sys: fallback detail", "Lỗi 1072"},
		{"ThrottleStop.sys: lỗi 1060 || WinRing0x64.sys: fallback detail", "Lỗi 1060"},
	} {
		got := ClassifyDriverLoadError(tc.raw)
		if !strings.Contains(got, tc.hint) || !strings.Contains(got, tc.raw) {
			t.Errorf("ClassifyDriverLoadError(%q) = %q; want hint %q and full raw error", tc.raw, got, tc.hint)
		}
	}
}

func TestLoadedDriverServiceError_UsesLstatForSymlink(t *testing.T) {
	dir := t.TempDir()
	target := filepath.Join(dir, "real.sys")
	if err := os.WriteFile(target, []byte("driver"), 0o600); err != nil {
		t.Fatal(err)
	}
	validLink := filepath.Join(dir, "valid.sys")
	if err := os.Symlink(target, validLink); err != nil {
		if errors.Is(err, windows.ERROR_PRIVILEGE_NOT_HELD) {
			t.Skipf("OS từ chối tạo symlink (thiếu quyền/Developer Mode): %v", err)
		}
		t.Fatalf("không thể tạo symlink hợp lệ: %v", err)
	}
	danglingLink := filepath.Join(dir, "dangling.sys")
	if err := os.Symlink(filepath.Join(dir, "missing.sys"), danglingLink); err != nil {
		t.Fatalf("không thể tạo symlink hỏng: %v", err)
	}

	validErr := (&loadedDriver{name: "ThrottleStop", path: validLink}).serviceError("khởi động", windows.ERROR_FILE_NOT_FOUND)
	if !strings.Contains(validErr.Error(), "symlink") || strings.Contains(validErr.Error(), "vẫn có tệp") {
		t.Errorf("valid symlink misreported: %v", validErr)
	}
	danglingErr := (&loadedDriver{name: "ThrottleStop", path: danglingLink}).serviceError("khởi động", windows.ERROR_FILE_NOT_FOUND)
	if !strings.Contains(danglingErr.Error(), "symlink hỏng") || strings.Contains(danglingErr.Error(), "không có tệp") {
		t.Errorf("dangling symlink misreported: %v", danglingErr)
	}
}

func TestRejectedDriverDoesNotFallBackToUncheckedBackup(t *testing.T) {
	t.Setenv("ProgramData", t.TempDir())
	const file = "WinRing0x64.sys"
	if err := os.MkdirAll(PdDrvDir(), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(PdDrvDir(), file), []byte("unchecked"), 0o600); err != nil {
		t.Fatal(err)
	}
	previous := DriverFileProvider
	t.Cleanup(func() { DriverFileProvider = previous })
	rejected := errors.New("SHA-256 không khớp")
	DriverFileProvider = func(string) ([]byte, error) { return nil, rejected }
	d := &loadedDriver{path: filepath.Join(t.TempDir(), file)}
	if err := d.stage(file, false); !errors.Is(err, rejected) {
		t.Fatalf("Không giữ lỗi xác minh nguồn: %v", err)
	}
	if _, err := os.Stat(d.path); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("Không được ghi tệp khi nguồn bị từ chối: %v", err)
	}
}

func TestEnsureDiagnosticDriversPreservesRawLoadErrors(t *testing.T) {
	t.Setenv("SystemRoot", t.TempDir())
	t.Setenv("ProgramData", t.TempDir())
	origInfo := diagnosticServiceInfo
	t.Cleanup(func() { diagnosticServiceInfo = origInfo })
	diagnosticServiceInfo = func(string) (bool, string, string) { return false, "", "" }
	origCreate := createDriverService
	t.Cleanup(func() { createDriverService = origCreate })
	createDriverService = func(string, string) (ownedDriverService, error) {
		t.Fatal("Không được tạo dịch vụ khi thiếu nguồn driver")
		return nil, nil
	}
	origService := openDriverService
	origProvider := DriverFileProvider
	t.Cleanup(func() {
		openDriverService = origService
		DriverFileProvider = origProvider
	})
	DriverFileProvider = func(name string) ([]byte, error) {
		return nil, fmt.Errorf("không tìm thấy nguồn driver hợp lệ cho %s", name)
	}
	openDriverService = missingDriverService
	t.Cleanup(CleanupByovd)
	_, ok, fail := EnsureDiagnosticDrivers()
	if ok || !strings.Contains(fail, "không tìm thấy nguồn driver hợp lệ") {
		t.Fatalf("phải giữ lỗi nguồn driver gốc: ok=%v fail=%q", ok, fail)
	}
	if strings.Contains(fail, "HIPS") || strings.Contains(fail, "phần mềm diệt virus") {
		t.Fatalf("không được suy đoán nguyên nhân bảo mật: %q", fail)
	}
}

func TestDriverSession_RecordsThrottleStopInitErrorOnMMIOFallbackFailure(t *testing.T) {
	mockMMIOError(t, windows.ERROR_INVALID_HANDLE)
	t.Setenv("SystemRoot", t.TempDir())
	origService := openDriverService
	origOpenWR := openWinRing0
	origOpenTS := openThrottleStop
	origClose := driverCloseHandle
	defer func() {
		openDriverService = origService
		openWinRing0 = origOpenWR
		openThrottleStop = origOpenTS
		driverCloseHandle = origClose
	}()

	openDriverService = func(name string, access uint32) (ownedDriverService, error) {
		if name == "ThrottleStop" {
			return nil, windows.ERROR_ACCESS_DENIED
		}
		return runningDriverService(name, access)
	}
	openWinRing0 = func() (syscall.Handle, error) { return 999, nil }
	openThrottleStop = func() (syscall.Handle, error) { return 0, windows.ERROR_FILE_NOT_FOUND }
	driverCloseHandle = func(h syscall.Handle) {}

	err := RunScopedBus(true, func(bus HardwareBus) error {
		_, readErr := bus.ReadMMIO(0x1000)
		if readErr == nil {
			t.Fatal("expected ReadMMIO error with dummy WinRing0 handle")
		}
		for _, err := range []error{readErr, bus.WriteMMIO(0x1000, 1)} {
			if !errors.Is(err, windows.ERROR_ACCESS_DENIED) || !strings.HasPrefix(err.Error(), "ThrottleStop không khả dụng:") || !strings.Contains(err.Error(), "WinRing0") || !strings.Contains(err.Error(), "ioctl 0x") {
				t.Errorf("expected ThrottleStop cause before WinRing0 fallback: %v", err)
			}
		}
		return nil
	})
	if err != nil {
		t.Fatalf("unexpected RunScopedBus error: %v", err)
	}
}

type retryFileDriverService struct {
	events   *[]string
	filePath string
	attempt  int
	results  []error
}

func (s *retryFileDriverService) Start(...string) error {
	*s.events = append(*s.events, "start")
	idx := s.attempt
	s.attempt++
	if idx < len(s.results) {
		if errors.Is(s.results[idx], windows.ERROR_FILE_NOT_FOUND) {
			_ = os.Remove(s.filePath)
		}
		return s.results[idx]
	}
	return nil
}

func (s *retryFileDriverService) Control(svc.Cmd) (svc.Status, error) {
	*s.events = append(*s.events, "stop")
	return svc.Status{State: svc.Stopped}, nil
}

func (s *retryFileDriverService) Query() (svc.Status, error) {
	return svc.Status{State: svc.Stopped}, nil
}

func (s *retryFileDriverService) Delete() error {
	*s.events = append(*s.events, "delete")
	return nil
}

func (s *retryFileDriverService) Close() error {
	*s.events = append(*s.events, "close service")
	return nil
}

func TestLoadDriver_FileNotFoundDoesNotRetryOrChangeDefenderPolicy(t *testing.T) {
	root := t.TempDir()
	t.Setenv("SystemRoot", root)
	t.Setenv("ProgramData", t.TempDir())
	path := filepath.Join(root, "System32", "drivers", "WinRing0x64.sys")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}

	origService, origCreate := openDriverService, createDriverService
	origOpen, origClose := openWinRing0, driverCloseHandle
	origStrategy, origProvider := driverStrategyGetter, DriverFileProvider
	t.Cleanup(func() {
		openDriverService, createDriverService = origService, origCreate
		openWinRing0, driverCloseHandle = origOpen, origClose
		driverStrategyGetter, DriverFileProvider = origStrategy, origProvider
	})

	driverStrategyGetter = func() int { return DriverStrategyTransient }
	DriverFileProvider = func(string) ([]byte, error) { return []byte("driver bytes"), nil }
	openDriverService = missingDriverService
	openWinRing0 = func() (syscall.Handle, error) { return 1, nil }
	driverCloseHandle = func(syscall.Handle) {}

	var events []string
	svcMock := &retryFileDriverService{
		events:   &events,
		filePath: path,
		results:  []error{windows.ERROR_FILE_NOT_FOUND, nil},
	}
	createDriverService = func(name, binaryPath string) (ownedDriverService, error) {
		return svcMock, nil
	}

	err := RunScopedBus(false, func(HardwareBus) error { return nil })
	if err == nil {
		t.Fatal("expected ERROR_FILE_NOT_FOUND to be returned without retry")
	}
	if !errors.Is(err, windows.ERROR_FILE_NOT_FOUND) {
		t.Fatalf("expected wrapped ERROR_FILE_NOT_FOUND, got: %v", err)
	}
	if svcMock.attempt != 1 {
		t.Fatalf("expected one service start attempt, got %d", svcMock.attempt)
	}
}

func TestLoadDriver_FileNotFoundExplainsMissingFile(t *testing.T) {
	root := t.TempDir()
	t.Setenv("SystemRoot", root)
	t.Setenv("ProgramData", t.TempDir())
	path := filepath.Join(root, "System32", "drivers", "WinRing0x64.sys")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}

	origService, origCreate, origQueryImg := openDriverService, createDriverService, queryDriverServiceImagePath
	origStrategy, origProvider := driverStrategyGetter, DriverFileProvider
	t.Cleanup(func() {
		openDriverService, createDriverService, queryDriverServiceImagePath = origService, origCreate, origQueryImg
		driverStrategyGetter, DriverFileProvider = origStrategy, origProvider
	})
	queryDriverServiceImagePath = func(string) string { return "" }

	driverStrategyGetter = func() int { return DriverStrategyTransient }
	DriverFileProvider = func(string) ([]byte, error) { return []byte("driver bytes"), nil }
	openDriverService = missingDriverService
	var events []string
	svcMock := &retryFileDriverService{
		events:   &events,
		filePath: path,
		results:  []error{windows.ERROR_FILE_NOT_FOUND, windows.ERROR_FILE_NOT_FOUND},
	}
	createDriverService = func(name, binaryPath string) (ownedDriverService, error) {
		return svcMock, nil
	}

	err := RunScopedBus(false, func(HardwareBus) error { return nil })
	if err == nil {
		t.Fatal("expected error when driver file keeps disappearing")
	}
	if !errors.Is(err, windows.ERROR_FILE_NOT_FOUND) {
		t.Fatalf("expected wrapped ERROR_FILE_NOT_FOUND, got: %v", err)
	}
	if !strings.Contains(err.Error(), "Windows Defender") {
		t.Fatalf("expected Defender/AV guidance in error, got: %v", err)
	}
	if got := ClassifyDriverErrorCode(err.Error()); got != "DRIVER_FILE_NOT_FOUND" {
		t.Fatalf("expected DRIVER_FILE_NOT_FOUND, got %q", got)
	}
}

func TestLoadedDriverServiceError_IncludesSCMImagePathOnFileNotFound(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "System32", "drivers", "WinRing0x64.sys")
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	origQuery := queryDriverServiceImagePath
	t.Cleanup(func() { queryDriverServiceImagePath = origQuery })
	queryDriverServiceImagePath = func(name string) string {
		if name == "WinRing0_1_2_0" {
			return `\??\C:\LegacyApp\WinRing0x64.sys`
		}
		return ""
	}
	d := &loadedDriver{name: "WinRing0_1_2_0", path: path}
	err := d.serviceError("khởi động", windows.ERROR_FILE_NOT_FOUND)
	if !strings.Contains(err.Error(), `ImagePath=\??\C:\LegacyApp\WinRing0x64.sys`) {
		t.Fatalf("expected SCM ImagePath in Win32 2 error, got: %v", err)
	}
	if !strings.Contains(err.Error(), "không có tệp") {
		t.Fatalf("expected missing System32 file detail preserved, got: %v", err)
	}
}
