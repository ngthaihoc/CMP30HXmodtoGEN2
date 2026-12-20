package hxcore

import (
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"

	"golang.org/x/sys/windows"
	"golang.org/x/sys/windows/svc"
	"golang.org/x/sys/windows/svc/mgr"
)

// DriverFileProvider: Hàm hook tuỳ chọn cho phép ứng dụng cấp dữ liệu file driver nhúng (embed)
var DriverFileProvider func(filename string) ([]byte, error)

// Test seams for driver execution and lifecycle mocking
var (
	diagnosticServiceInfo       = ServiceInfo
	openDriverService           = openRuntimeDriverService
	queryDriverServiceImagePath = queryRuntimeDriverImagePath
	createDriverService         = createRuntimeDriverService
	openWinRing0             = func() (syscall.Handle, error) { return OpenDevice(`\\.\WinRing0_1_2_0`) }
	openThrottleStop         = func() (syscall.Handle, error) { return OpenThrottleStop() }
	driverCloseHandle        = CloseHandle
	isThrottleStopAppRunning = ThrottleStopAppRunning
	driverStrategyGetter     = DriverStrategy
)

// ThrottleStopAppRunning kiểm tra xem phần mềm ThrottleStop.exe của người dùng có đang chạy không
func ThrottleStopAppRunning() bool {
	out, _ := RunOut("tasklist.exe", "/FI", "IMAGENAME eq ThrottleStop.exe")
	return strings.Contains(out, "ThrottleStop.exe")
}

// mgr.OpenService yêu cầu toàn quyền, kể cả khi chỉ cần đọc trạng thái.
func openRuntimeDriverService(name string, access uint32) (ownedDriverService, error) {
	ptr, err := windows.UTF16PtrFromString(name)
	if err != nil {
		return nil, err
	}
	m, err := windows.OpenSCManager(nil, nil, windows.SC_MANAGER_CONNECT)
	if err != nil {
		return nil, err
	}
	defer windows.CloseServiceHandle(m)
	h, err := windows.OpenService(m, ptr, access)
	if err != nil {
		return nil, err
	}
	return &mgr.Service{Name: name, Handle: h}, nil
}

func queryRuntimeDriverImagePath(name string) string {
	svcObj, err := openRuntimeDriverService(name, windows.SERVICE_QUERY_CONFIG)
	if err != nil {
		return ""
	}
	defer svcObj.Close()
	ms, ok := svcObj.(*mgr.Service)
	if !ok {
		return ""
	}
	cfg, err := ms.Config()
	if err != nil {
		return ""
	}
	return strings.TrimSpace(cfg.BinaryPathName)
}

type ownedDriverService interface {
	Start(...string) error
	Control(svc.Cmd) (svc.Status, error)
	Query() (svc.Status, error)
	Delete() error
	Close() error
}

type loadedDriver struct {
	name    string
	service ownedDriverService
	path    string
	file    os.FileInfo
	started bool
}

func createRuntimeDriverService(name, path string) (ownedDriverService, error) {
	m, err := mgr.Connect()
	if err != nil {
		return nil, err
	}
	defer m.Disconnect()
	service, err := m.CreateService(name, `\SystemRoot\System32\drivers\`+filepath.Base(path), mgr.Config{
		ServiceType:  windows.SERVICE_KERNEL_DRIVER,
		StartType:    mgr.StartManual,
		ErrorControl: mgr.ErrorNormal,
	})
	if err != nil {
		return nil, err
	}
	return service, nil
}

func acquireDriverSession() (func(), error) {
	// The lifetime of this named handle excludes other project processes.
	// We do not take thread ownership of the mutex.
	name, _ := windows.UTF16PtrFromString("Global\\CMPUnlockDriverSession")
	handle, err := windows.CreateMutex(nil, false, name)
	if handle != 0 && err != nil {
		_ = windows.CloseHandle(handle)
	}
	if errors.Is(err, windows.ERROR_ALREADY_EXISTS) {
		return nil, errors.New("một phiên driver CMP khác đang chạy")
	}
	if err != nil {
		return nil, fmt.Errorf("không thể khóa phiên driver CMP: %w", err)
	}
	return func() { _ = windows.CloseHandle(handle) }, nil
}

func (d *loadedDriver) serviceError(step string, err error) error {
	var code windows.Errno
	if !errors.As(err, &code) {
		return fmt.Errorf("không thể %s dịch vụ %s: %w", step, d.name, err)
	}
	detail := ""
	if code == windows.ERROR_FILE_NOT_FOUND {
		if imgPath := strings.TrimSpace(queryDriverServiceImagePath(d.name)); imgPath != "" {
			detail += "; ImagePath=" + imgPath
		}
		// Dịch vụ dùng chung có thể trỏ sang đường dẫn khác.
		info, statErr := os.Lstat(d.path)
		switch {
		case errors.Is(statErr, os.ErrNotExist):
			detail += "; không có tệp tại " + d.path + ". Kiểm tra nguồn driver và nhật ký Windows Defender"
		case statErr != nil:
			detail += fmt.Sprintf("; không kiểm tra được %s: %v", d.path, statErr)
		case info.Mode()&os.ModeSymlink != 0:
			if _, targetErr := os.Stat(d.path); errors.Is(targetErr, os.ErrNotExist) {
				detail += "; symlink hỏng tại " + d.path
			} else {
				detail += "; đường dẫn là symlink tại " + d.path
			}
		case !info.Mode().IsRegular() || info.Size() == 0:
			detail += "; tệp không hợp lệ tại " + d.path
		default:
			detail += "; vẫn có tệp tại " + d.path + ". Kiểm tra đường dẫn cấu hình dịch vụ"
		}
	}
	return fmt.Errorf("không thể %s dịch vụ %s (Win32 %d): %w%s", step, d.name, code, err, detail)
}

func loadDriver(name, filename string, bundledOnly bool) (*loadedDriver, error) {
	d := &loadedDriver{name: name, path: filepath.Join(sysRoot(), "System32", "drivers", filename)}
	shared, err := openDriverService(name, windows.SERVICE_QUERY_STATUS)
	if err == nil {
		// Không gán handle mượn vào d.service: cleanup chỉ quản lý dịch vụ tự tạo.
		defer shared.Close()
		status, err := shared.Query()
		if err != nil {
			return d, d.serviceError("truy vấn", err)
		}
		if status.State == svc.Running {
			return d, nil
		}
		if bundledOnly {
			return d, fmt.Errorf("dịch vụ %s đã tồn tại và chưa chạy", name)
		}
		starter, err := openDriverService(name, windows.SERVICE_START)
		if err != nil {
			return d, d.serviceError("mở để khởi động", err)
		}
		defer starter.Close()
		if err := starter.Start(); err != nil && !errors.Is(err, windows.ERROR_SERVICE_ALREADY_RUNNING) {
			return d, d.serviceError("khởi động", err)
		}
		return d, nil
	}
	if !errors.Is(err, windows.ERROR_SERVICE_DOES_NOT_EXIST) {
		return d, d.serviceError("mở", err)
	}

	if err := d.stage(filename, bundledOnly); err != nil {
		return d, err
	}
	d.service, err = createDriverService(name, d.path)
	if err != nil {
		if errors.Is(err, windows.ERROR_SERVICE_EXISTS) || errors.Is(err, windows.ERROR_SERVICE_MARKED_FOR_DELETE) {
			// Another process registered this name. Its service may use the file.
			d.file = nil
		}
		return d, d.serviceError("tạo", err)
	}
	if err := d.service.Start(); err != nil {
		return d, d.serviceError("khởi động", err)
	}
	d.started = true
	return d, nil
}

func (d *loadedDriver) stage(filename string, bundledOnly bool) error {
	info, err := os.Lstat(d.path)
	if err == nil {
		if bundledOnly {
			return fmt.Errorf("giữ nguyên tệp driver có sẵn: %s", d.path)
		}
		if !info.Mode().IsRegular() || info.Size() == 0 {
			return fmt.Errorf("tệp driver có sẵn không hợp lệ: %s", d.path)
		}
		return nil
	}
	if !errors.Is(err, os.ErrNotExist) {
		return err
	}

	var data []byte
	if DriverFileProvider != nil {
		data, err = DriverFileProvider(filename)
		if err != nil {
			return fmt.Errorf("nguồn driver %s: %w", filename, err)
		}
	} else if !bundledOnly {
		data, err = os.ReadFile(filepath.Join(PdDrvDir(), filename))
	}
	if err != nil || len(data) == 0 {
		return fmt.Errorf("không tìm thấy nguồn driver hợp lệ cho %s", filename)
	}
	f, err := os.OpenFile(d.path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o644)
	if err != nil {
		return err
	}
	d.file, err = f.Stat()
	if err != nil {
		_ = f.Close()
		return err
	}
	_, writeErr := f.Write(data)
	return errors.Join(writeErr, f.Close())
}

func (d *loadedDriver) cleanup(keep bool) error {
	if d.service != nil {
		defer d.service.Close()
		if keep && d.started {
			return nil
		}
		if d.name == "ThrottleStop" && isThrottleStopAppRunning() {
			return errors.New("ThrottleStop đang chạy; giữ nguyên driver của phiên này")
		}
		if err := stopOwnedDriver(d.service); err != nil {
			return fmt.Errorf("không thể dừng dịch vụ %s: %w", d.name, err)
		}
		if err := d.service.Delete(); err != nil && !errors.Is(err, windows.ERROR_SERVICE_MARKED_FOR_DELETE) {
			return fmt.Errorf("không thể xóa dịch vụ %s: %w", d.name, err)
		}
	}
	if d.file == nil {
		return nil
	}
	current, err := os.Lstat(d.path)
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	if err != nil {
		return err
	}
	if !os.SameFile(d.file, current) {
		return fmt.Errorf("tệp driver đã bị thay thế; giữ nguyên %s", d.path)
	}
	return os.Remove(d.path)
}

func stopOwnedDriver(service ownedDriverService) error {
	state, err := service.Control(svc.Stop)
	if errors.Is(err, windows.ERROR_SERVICE_NOT_ACTIVE) {
		return nil
	}
	if err != nil {
		return err
	}
	deadline := time.Now().Add(2 * time.Second)
	for state.State == svc.StopPending && time.Now().Before(deadline) {
		time.Sleep(25 * time.Millisecond)
		state, err = service.Query()
		if err != nil {
			return err
		}
	}
	if state.State != svc.Stopped {
		return fmt.Errorf("dịch vụ chưa dừng (trạng thái %d)", state.State)
	}
	return nil
}

var diagnosticDrivers struct {
	sync.Mutex
	owned   []*loadedDriver
	release func()
}

// EnsureDriverLoaded loads a driver for an explicit diagnostic session.
func EnsureDriverLoaded(name, filename string) error {
	diagnosticDrivers.Lock()
	defer diagnosticDrivers.Unlock()
	if diagnosticDrivers.release == nil {
		release, err := acquireDriverSession()
		if err != nil {
			return err
		}
		diagnosticDrivers.release = release
	}
	d, err := loadDriver(name, filename, false)
	diagnosticDrivers.owned = append(diagnosticDrivers.owned, d)
	return err
}

// CleanupByovd releases only resources created by this process for diagnostics.
func CleanupByovd() {
	diagnosticDrivers.Lock()
	defer diagnosticDrivers.Unlock()
	if diagnosticDrivers.release == nil {
		return
	}
	defer diagnosticDrivers.release()
	keep := driverStrategyGetter() == DriverStrategyResident
	for _, driver := range diagnosticDrivers.owned {
		_ = driver.cleanup(keep)
	}
	diagnosticDrivers.owned = nil
	diagnosticDrivers.release = nil
}

// DriverSession: Deep Module quản lý vòng đời đóng kín (RAII) của driver kernel
type DriverSession struct{}

// NewDriverSession khởi tạo instance DriverSession
func NewDriverSession() *DriverSession {
	return &DriverSession{}
}

// RunScoped thực thi tác vụ với HardwareBus phù hợp với GPUProfile thông qua receiver
func (s *DriverSession) RunScoped(prof GPUProfile, fn func(bus HardwareBus) error) error {
	return RunScoped(prof, fn)
}

// RunScoped thực thi tác vụ với HardwareBus phù hợp với GPUProfile,
// đảm bảo tự động dọn dẹp driver ngay cả khi xảy ra lỗi hoặc panic
func RunScoped(prof GPUProfile, fn func(bus HardwareBus) error) error {
	needsMMIO := prof.RequiresMMIO || prof.HasSafePL0 || prof.DeviceID == 0x2189 || prof.Family == "TU116" || prof.Family == "TU106"
	return RunScopedBus(needsMMIO, fn)
}

// RunScopedBus uses the configured driver strategy for this hardware operation.
func RunScopedBus(needsPL0 bool, fn func(bus HardwareBus) error) error {
	return runDriverSession(needsPL0, driverStrategyGetter() == DriverStrategyResident, false, fn)
}

// RunTransientDriverSession uses the bundled drivers, leaves existing driver
// files and stopped services alone, and does not apply registry policy.
func RunTransientDriverSession(needsPL0 bool, fn func(bus HardwareBus) error) error {
	return runDriverSession(needsPL0, false, true, fn)
}

func runDriverSession(needsPL0, keep, bundledOnly bool, fn func(HardwareBus) error) (result error) {
	release, err := acquireDriverSession()
	if err != nil {
		return err
	}
	defer release()

	wr, err := loadDriver("WinRing0_1_2_0", "WinRing0x64.sys", bundledOnly)
	defer func() { result = errors.Join(result, wr.cleanup(keep)) }()
	if err != nil {
		return fmt.Errorf("WinRing0 error: %w", err)
	}
	wh, err := openWinRing0()
	if err != nil {
		return fmt.Errorf("không thể mở handle WinRing0: %w", err)
	}
	defer driverCloseHandle(wh)

	var th syscall.Handle
	var tsInitErr error
	if needsPL0 {
		ts, err := loadDriver("ThrottleStop", "ThrottleStop.sys", bundledOnly)
		defer func() { result = errors.Join(result, ts.cleanup(keep)) }()
		if err != nil {
			tsInitErr = err
		} else {
			handle, openErr := openThrottleStop()
			if openErr != nil {
				tsInitErr = openErr
			} else {
				th = handle
				defer driverCloseHandle(th)
			}
		}
	}
	bus := NewProductionBus(wh, th)
	bus.tsInitErr = tsInitErr
	return fn(bus)
}

// ClassifyDriverLoadError chuyển đổi mã lỗi nạp driver thô sang nguyên nhân và cách xử lý dễ hiểu (HVCI, Memory Integrity, v.v.)
func ClassifyDriverLoadError(raw string) string {
	r := primaryDriverError(raw)
	switch {
	case strings.Contains(r, "không tìm thấy nguồn driver"):
		return raw
	case driverGenFailure.MatchString(r):
		return "Windows báo thiết bị không hoạt động (Lỗi 31). Kiểm tra nhật ký System và Code Integrity để xác định nguyên nhân. " + raw
	case driverFileMissing.MatchString(r):
		return "Không tìm thấy tệp (Lỗi 2). Tệp .sys có thể bị thiếu hoặc đường dẫn dịch vụ không đúng. " + raw
	case strings.Contains(r, "1275"):
		return "Chính sách bảo mật Windows chặn tải driver (Lỗi 1275). Xem nhật ký Code Integrity để xác định chính sách đang áp dụng. " + raw
	case strings.Contains(r, "577"):
		return "Windows từ chối chữ ký driver (Lỗi 577). Kiểm tra tính toàn vẹn của gói phát hành và nhật ký Code Integrity. " + raw
	case strings.Contains(r, "1058"):
		return "Dịch vụ có sẵn bị vô hiệu hóa (Lỗi 1058). Công cụ giữ nguyên cấu hình dịch vụ. " + raw
	case strings.Contains(r, "1072"):
		return "Dịch vụ đang được đánh dấu để xóa (Lỗi 1072). Đợi Windows hoàn thành hoặc khởi động lại rồi thử lại. " + raw
	case driverAccessDenied.MatchString(r):
		return "Windows từ chối truy cập (Lỗi 5 / Access Denied). Kiểm tra quyền dịch vụ và nhật ký Code Integrity; chưa đủ dữ liệu để kết luận HVCI chặn driver. " + raw
	case strings.Contains(r, "1060"), strings.Contains(r, "不存在"):
		return "Không tìm thấy dịch vụ (Lỗi 1060) — Tệp driver chưa được triển khai thành công, hãy chạy lại trình cài đặt rồi thử lại. " + raw
	}
	return "Khởi động driver thất bại: " + raw + ". Chưa xác định nguyên nhân; hãy gửi nhật ký để kiểm tra."
}

// EnsureDiagnosticDrivers triển khai và khởi động ThrottleStop + WinRing0 cho công cụ chẩn đoán,
// trả về thông tin triển khai, tính sẵn sàng và nguyên nhân lỗi được phân loại chi tiết
func EnsureDiagnosticDrivers() (deployed bool, ok bool, fail string) {
	svcTS := "ThrottleStop"
	svcWR := "WinRing0_1_2_0"
	fileTS := "ThrottleStop.sys"
	fileWR := "WinRing0x64.sys"

	_, _, stTS := diagnosticServiceInfo(svcTS)
	_, _, stWR := diagnosticServiceInfo(svcWR)
	if stTS == "RUNNING" && stWR == "RUNNING" {
		return false, true, ""
	}

	deployed = true
	var fails []string
	if err := EnsureDriverLoaded(svcTS, fileTS); err != nil {
		fails = append(fails, fileTS+": "+err.Error())
	}
	if err := EnsureDriverLoaded(svcWR, fileWR); err != nil {
		fails = append(fails, fileWR+": "+err.Error())
	}

	_, _, stTS = diagnosticServiceInfo(svcTS)
	_, _, stWR = diagnosticServiceInfo(svcWR)
	ok = stTS == "RUNNING" && stWR == "RUNNING"
	if !ok && len(fails) > 0 {
		fail = strings.Join(fails, " || ")
	}
	return deployed, ok, fail
}
