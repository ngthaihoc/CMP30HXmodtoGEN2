package main

import (
	"context"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"

	hxcore "40hxcore"
	"github.com/wailsapp/wails/v2/pkg/runtime"
	"golang.org/x/sys/windows/registry"
)

var (
	findGPUProfile = findSafetyGPUProfile
	mountESP       = hxcore.MountESP
	secureBootOn   = hxcore.SecureBootOn
)

// TelemetryData chứa thông số trạng thái thời gian thực được đẩy qua event
type TelemetryData struct {
	GPUDetected    bool     `json:"gpuDetected"`
	GPUName        string   `json:"gpuName"`
	PCIBusID       string   `json:"pciBusId"`
	DeviceID       uint16   `json:"deviceId"`
	Is30HX         bool     `json:"is30HX"`
	Is40HX         bool     `json:"is40HX"`
	GSPActive      bool     `json:"gspActive"`
	IsGen2         bool     `json:"isGen2"`
	LinkSpeed      uint32   `json:"linkSpeed"`
	LinkWidth      uint32   `json:"linkWidth"`
	ThroughputMBs  uint32   `json:"throughputMBs"`
	ClockMHz       uint32   `json:"clockMHz"`
	TemperatureC   uint32   `json:"temperatureC"`
	Lanes          [16]bool `json:"lanes"`
	MRRS           uint32   `json:"mrrs"`
	DriverStrategy int      `json:"driverStrategy"`
	Timestamp      string   `json:"timestamp"`
}

// EnvCheckItem mô tả từng mục kiểm tra môi trường
type EnvCheckItem struct {
	Name string `json:"name"`
	Ok   bool   `json:"ok"`
	Note string `json:"note"`
}

// EnvironmentReport chứa toàn bộ báo cáo chẩn đoán môi trường
type EnvironmentReport struct {
	GPUDetected     bool                  `json:"gpuDetected"`
	GPUName         string                `json:"gpuName"`
	PCIBusID        string                `json:"pciBusId"`
	DetectedModel   string                `json:"detectedModel"`
	DeviceID        uint16                `json:"deviceId"`
	Is30HX          bool                  `json:"is30HX"`
	Is40HX          bool                  `json:"is40HX"`
	GSPActive       bool                  `json:"gspActive"`
	IsGen2          bool                  `json:"isGen2"`
	DriverStrategy  int                   `json:"driverStrategy"`
	AutoHard        bool                  `json:"autoHard"`
	RetryCount      int                   `json:"retryCount"`
	RetryInterval   int                   `json:"retryInterval"`
	Items           []EnvCheckItem        `json:"items"`
	Recommendations map[string]bool       `json:"recommendations"`
	Compute         *hxcore.ComputeReport `json:"compute,omitempty"`
}

// HVCIReport phản hồi trạng thái Memory Integrity (HVCI)
type HVCIReport struct {
	Enabled     bool   `json:"enabled"`
	StatusText  string `json:"statusText"`
	GuideText   string `json:"guideText"`
	CanAutoTurn bool   `json:"canAutoTurn"`
}

func (a *App) startTelemetryLoop() {
	ctx, cancel := context.WithCancel(context.Background())
	a.telemetryCancel = cancel

	go func() {
		ticker := time.NewTicker(1500 * time.Millisecond)
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				data := a.gatherTelemetry()
				a.emitEvent("telemetry:tick", data)
			}
		}
	}()
}

func (a *App) emitEvent(event string, data interface{}) {
	if a.isWails && a.ctx != nil {
		runtime.EventsEmit(a.ctx, event, data)
	}
	broadcastEvent(event, data)
}

func (a *App) gatherTelemetry() TelemetryData {
	prof, found := findGPUProfile()
	data := TelemetryData{
		GPUDetected:    found,
		GPUName:        "Chưa phát hiện GPU CMP",
		PCIBusID:       "Không khả dụng",
		DeviceID:       0,
		GSPActive:      hxcore.GspEnabled(),
		DriverStrategy: hxcore.DriverStrategy(),
		Timestamp:      time.Now().Format("15:04:05"),
	}

	if !found {
		return data
	}

	data.GPUName = fmt.Sprintf("%s (%s)", prof.Name, prof.Family)
	data.PCIBusID = prof.HardwareID
	data.DeviceID = prof.DeviceID
	data.Is30HX = prof.DeviceID == 0x2189 || prof.Family == "TU116"
	data.Is40HX = prof.DeviceID == 0x1F0B || prof.Family == "TU106"

	state := hxcore.ParseStatus(hxcore.ReadGen2Status()).LinkState(prof.DeviceID)
	data.LinkSpeed, data.LinkWidth, data.MRRS = state.Speed, state.Width, state.MRRS
	data.IsGen2, data.ThroughputMBs = state.Configured, state.ThroughputMBs
	data.Timestamp = "Không rõ thời điểm"
	if !state.ObservedAt.IsZero() {
		data.Timestamp = state.ObservedAt.Local().Format("02/01/2006 15:04:05")
	}
	for i := range data.Lanes {
		data.Lanes[i] = uint32(i) < state.Width
	}

	// Đọc xung nhịp và nhiệt độ GPU
	clock, temp := queryGPUSensors()
	data.ClockMHz = clock
	data.TemperatureC = temp

	return data
}

// ScanEnvironment quét toàn bộ môi trường và trả về danh sách chỉ số chi tiết
func (a *App) ScanEnvironment() EnvironmentReport {
	legacy := hxcore.FirmwareIsLegacy()
	sbOn := secureBootOn()
	gpuProf, gpuFound := findGPUProfile()
	gspOK := hxcore.GspEnabled()
	is30HX := gpuFound && (gpuProf.DeviceID == 0x2189 || gpuProf.Family == "TU116")
	is40HX := gpuFound && (gpuProf.DeviceID == 0x1F0B || gpuProf.Family == "TU106")
	secureBootNote := map[bool]string{true: "Đang Bật (Cần kiểm tra tương thích key)", false: "Đã Tắt (OK)"}[sbOn]
	if is30HX {
		secureBootNote = map[bool]string{true: "Đang bật", false: "Đã tắt"}[sbOn] + " — CMP 30HX không cần EFI 40HX"
	}

	// Kiểm tra trạng thái Microsoft Vulnerable Driver Blocklist
	blocklistProtected := true
	blocklistNote := "Windows quản lý theo chính sách mặc định"
	kCi, errCi := registry.OpenKey(registry.LOCAL_MACHINE, `SYSTEM\CurrentControlSet\Control\CI\Config`, registry.QUERY_VALUE)
	if errCi == nil {
		v, _, errVal := kCi.GetIntegerValue("VulnerableDriverBlocklistEnable")
		switch {
		case errVal == nil && v == 0:
			blocklistProtected = false
			blocklistNote = "Đã tắt trong Registry"
		case errVal == nil && v == 1:
			blocklistNote = "Đang bật"
		case errors.Is(errVal, registry.ErrNotExist):
			// Windows chooses the default when no explicit policy is set.
		default:
			blocklistProtected = false
			blocklistNote = "Không xác định được chính sách"
		}
		kCi.Close()
	} else if !errors.Is(errCi, registry.ErrNotExist) {
		blocklistProtected = false
		blocklistNote = "Không đọc được chính sách"
	}

	items := []EnvCheckItem{
		{
			Name: "Chế độ Boot",
			Ok:   !legacy,
			Note: map[bool]string{true: "UEFI (OK)", false: "Legacy+MBR — Cần chuyển sang GPT bằng mbr2gpt"}[!legacy],
		},
		{
			Name: "Secure Boot",
			Ok:   is30HX || !sbOn,
			Note: secureBootNote,
		},
		{
			Name: "Danh sách chặn driver (Blocklist)",
			Ok:   blocklistProtected,
			Note: blocklistNote,
		},
		{
			Name: "Card đồ hoạ",
			Ok:   gpuFound,
			Note: map[bool]string{true: fmt.Sprintf("Phát hiện %s [%s]", gpuProf.Name, gpuProf.Family), false: "Chưa phát hiện — Kiểm tra khe cắm & driver"}[gpuFound],
		},
	}

	// Kiểm tra ESP EFI
	espEFI := false
	if esp := mountESP(); esp != "" {
		if _, err := os.Stat(filepath.Join(esp, "EFI", "40HX", "40HXUNLK.EFI")); err == nil {
			espEFI = true
		}
		hxcore.UnmountESP(esp)
	}
	gspItem, efiItem, recommendGSP, recommendEFI := firmwareAudit(is30HX, is40HX, gspOK, espEFI)
	items = append(items, gspItem, efiItem)
	if is30HX {
		items = append(items, bootEntryAudit())
	}

	// Tác vụ tự khởi động
	taskOK, taskStatus, _ := hxcore.TaskInfo("CMP30HX_Gen2_Unlock")
	if !taskOK {
		taskOK, taskStatus, _ = hxcore.TaskInfo("40HX PCIe Gen2 Bring-up")
	}
	taskNote := "Chưa đăng ký — Sẽ không tự mở khoá khi bật máy"
	if taskOK {
		taskNote = "Trạng thái: " + taskStatus + " (Đã đăng ký)"
	}
	items = append(items, EnvCheckItem{
		Name: "Tác vụ tự khởi động",
		Ok:   taskOK,
		Note: taskNote,
	})

	// ASPM
	aspmOK := true
	if ac, dc, ok := hxcore.ASPMSavings(); ok {
		aspmOK = (ac == 0 && dc == 0)
	}
	items = append(items, EnvCheckItem{
		Name: "Tiết kiệm điện PCIe (ASPM)",
		Ok:   aspmOK,
		Note: map[bool]string{true: "Đã tắt (Tối đa hiệu năng)", false: "Đang bật (Nguy cơ rớt link Gen1 khi rảnh)"}[aspmOK],
	})

	// Fast startup
	fastOK := !hxcore.FastStartupOn()
	items = append(items, EnvCheckItem{
		Name: "Khởi động nhanh (Fast Startup)",
		Ok:   fastOK,
		Note: map[bool]string{true: "Đã tắt (OK)", false: "Đang bật (Có thể làm kẹt link Gen1 sau reboot)"}[fastOK],
	})

	strat := hxcore.DriverStrategy()
	autoHard := hxcore.ConfigInt("Gen2AutoHard", 1) != 0
	cnt, interval := hxcore.Gen2RetryPolicy()

	gpuName := "Chưa phát hiện GPU CMP"
	pciBusId := "Không khả dụng"
	detectedModel := "Unknown"
	deviceID := uint16(0)
	if gpuFound {
		gpuName = fmt.Sprintf("%s (%s)", gpuProf.Name, gpuProf.Family)
		pciBusId = gpuProf.HardwareID
		detectedModel = gpuProf.Name
		deviceID = gpuProf.DeviceID
	}

	// ScanEnvironment remains read-only: RunScoped loads kernel drivers, so this
	// environment summary deliberately omits live compute inspection.
	var computeReport *hxcore.ComputeReport
	state := hxcore.ParseStatus(hxcore.ReadGen2Status()).LinkState(deviceID)

	return EnvironmentReport{
		GPUDetected:    gpuFound,
		GPUName:        gpuName,
		PCIBusID:       pciBusId,
		DetectedModel:  detectedModel,
		DeviceID:       deviceID,
		Is30HX:         is30HX,
		Is40HX:         is40HX,
		GSPActive:      gspOK,
		IsGen2:         gpuFound && state.Configured,
		Compute:        computeReport,
		DriverStrategy: strat,
		AutoHard:       autoHard,
		RetryCount:     cnt,
		RetryInterval:  interval,
		Items:          items,
		Recommendations: map[string]bool{
			"gsp":  recommendGSP,
			"drv":  hxcore.Gen2DriversNeedDeploy(),
			"efi":  recommendEFI,
			"task": !taskOK,
			"fast": !fastOK,
			"aspm": !aspmOK,
			"perf": !hxcore.HighPerfPlanActive(),
		},
	}
}

// CheckHVCIStatus kiểm tra tính năng Memory Integrity (Core Isolation)
func (a *App) CheckHVCIStatus() HVCIReport {
	enabled := false
	k, err := registry.OpenKey(registry.LOCAL_MACHINE, `SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity`, registry.QUERY_VALUE)
	if err == nil {
		defer k.Close()
		val, _, err := k.GetIntegerValue("Enabled")
		if err == nil && val == 1 {
			enabled = true
		}
	}

	report := HVCIReport{
		Enabled:     enabled,
		CanAutoTurn: false, // TUYỆT ĐỐI KHÔNG TỰ TẮT theo yêu cầu an toàn
	}

	if enabled {
		report.StatusText = "Memory Integrity (HVCI) ĐANG BẬT"
		report.GuideText = "Windows đang bật Memory Integrity (HVCI). Tính năng này bảo vệ kernel nhưng sẽ chặn driver phần cứng ghi thanh ghi BAR0 MMIO.\n\n👉 HƯỚNG DẪN THỦ CÔNG:\n1. Bấm nút [Mở Windows Security] bên dưới\n2. Trong mục Core isolation -> Chuyển 'Memory integrity' sang TẮT (Off)\n3. Khởi động lại máy tính để thay đổi có hiệu lực."
	} else {
		report.StatusText = "Memory Integrity (HVCI) ĐÃ TẮT"
		report.GuideText = "Hệ thống sẵn sàng cho việc ghi cấu hình phần cứng qua kernel driver."
	}

	return report
}

// OpenCoreIsolationSettings mở trang cài đặt Core Isolation của Windows
func (a *App) OpenCoreIsolationSettings() error {
	cmd := exec.Command("cmd.exe", "/c", "start", "windowsdefender://coreisolation")
	if err := cmd.Start(); err != nil {
		return fmt.Errorf("không thể mở cài đặt Core Isolation: %w", err)
	}
	return nil
}

func queryGPUSensors() (uint32, uint32) {
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()

	cmd := exec.CommandContext(ctx, "nvidia-smi.exe", "--query-gpu=clocks.current.graphics,temperature.gpu", "--format=csv,noheader,nounits")
	out, err := cmd.Output()
	if err != nil {
		return 0, 0
	}

	parts := strings.Split(strings.TrimSpace(string(out)), ",")
	if len(parts) >= 2 {
		var clock, temp uint32
		fmt.Sscanf(strings.TrimSpace(parts[0]), "%d", &clock)
		fmt.Sscanf(strings.TrimSpace(parts[1]), "%d", &temp)
		return clock, temp
	}

	return 0, 0
}
