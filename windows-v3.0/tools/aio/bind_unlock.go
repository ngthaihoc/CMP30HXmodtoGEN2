package main

import (
	"fmt"

	hxcore "40hxcore"
)

const (
	taskName30HX = "CMP30HX_Gen2_Unlock"
	taskName40HX = "40HX PCIe Gen2 Bring-up"
)

// UnlockResult chứa kết quả sau khi thực thi mở khoá
type UnlockResult struct {
	Success    bool   `json:"success"`
	Speed      uint32 `json:"speed"`
	Width      uint32 `json:"width"`
	Message    string `json:"message"`
	SessionID  string `json:"sessionId,omitempty"`
	FailedStep string `json:"failedStep,omitempty"`
	StatusCode   string `json:"statusCode,omitempty"`
	ErrorCode    string `json:"errorCode,omitempty"`
	CanRetryXP3G bool   `json:"canRetryXP3G,omitempty"`
}

// UnlockGen2Now thực thi mở khoá PCIe Gen2 x16 và tối ưu DEVCTL MRRS 512B
func (a *App) UnlockGen2Now() UnlockResult {
	if !a.tryAcquire("Mở khoá Gen2 ngay") {
		return UnlockResult{Success: false, Message: a.tr("aio.be.busy")}
	}
	defer a.releaseOp()

	a.Log("[PCIe] Bắt đầu kích hoạt mở khoá Gen2 phiên hiện tại...")
	return a.executeUnlock(false)
}

// ForceRootGen2 ép Root Port huấn luyện lại với chuỗi MMIO shadow
func (a *App) ForceRootGen2() UnlockResult {
	if !a.tryAcquire("Ép mở khoá Gen2 qua Root Port") {
		return UnlockResult{Success: false, Message: a.tr("aio.be.busy")}
	}
	defer a.releaseOp()

	a.Log("[PCIe] ⚡ Bắt đầu ép mở khoá Gen2 qua Root Port (-force-root-gen2)...")
	return a.executeUnlock(true)
}

// RetryGen2WithXP3G chạy thử Pass 2 XP3G đúng 1 lần trên CMP 30HX khi người dùng đã xác nhận rủi ro.
func (a *App) RetryGen2WithXP3G(confirmed bool) UnlockResult {
	if !confirmed {
		return UnlockResult{
			Success:   false,
			ErrorCode: "CONFIRMATION_REQUIRED",
			Message:   a.tr("aio.xp3g.confirm_required"),
		}
	}
	if !a.tryAcquire("Thử khôi phục XP3G (CMP 30HX)") {
		return UnlockResult{Success: false, Message: a.tr("aio.be.busy")}
	}
	defer a.releaseOp()

	a.Log("[XP3G-30HX] " + a.tr("aio.xp3g.warn"))
	return a.executeUnlockWithOptions(true, true)
}

func (a *App) attachAppLogs(sess *hxcore.DiagSession) {
	if sess == nil {
		return
	}
	if p := a.LogFilePath(); p != "" {
		sess.AddLogPath("aio_log", p)
	}
	if p := a.PrevLogFilePath(); p != "" {
		sess.AddLogPath("aio_prev_log", p)
	}
}

func formatUnlockRawError(message, diagReport string) string {
	if diagReport == "" {
		return message
	}
	if message == "" {
		return diagReport
	}
	return message + " | " + diagReport
}

func (a *App) executeUnlock(forceRoot bool) UnlockResult {
	return a.executeUnlockWithOptions(forceRoot, false)
}

func (a *App) executeUnlockWithOptions(forceRoot, expXP3G bool) UnlockResult {
	sess := hxcore.NewDiagSession("UnlockAIO", a.GetAppVersion(), a.currentRunMode())
	a.attachAppLogs(sess)
	sess.RecordStep("driver_session")

	var result UnlockResult
	var verdictStatus hxcore.StatusContract
	var diagReport string

	err := hxcore.RunScopedBus(true, func(bus hxcore.HardwareBus) error {
		sess.RecordStep("gen2_negotiate")
		verdict, negErr := hxcore.NewLinkNegotiator(bus).Unlock(hxcore.NegotiationOptions{
			TargetGen: 2, ForceRoot: forceRoot,
			AllowStage2:      hxcore.ConfigInt("Gen2AutoHard", 1) != 0,
			UserIsAdmin:      hxcore.IsAdmin(),
			ExperimentalXP3G: expXP3G,
		})
		verdictStatus = verdict.StatusContract
		if verdict.Profile.DeviceID != 0 {
			sess.DeviceID = fmt.Sprintf("%04X", verdict.Profile.DeviceID)
		}
		diagReport = verdict.DiagnosticReport
		if err := hxcore.WriteStructuredGen2Status(verdictStatus); err != nil {
			a.Log(fmt.Sprintf("[!] Không thể lưu trạng thái mở khóa: %v", err))
		}
		if negErr != nil {
			a.Log(fmt.Sprintf("[PCIe][!] Lỗi đàm phán liên kết: %v", negErr))
		}
		if verdict.DiagnosticReport != "" {
			a.Log("[PCIe][Chẩn đoán] " + verdict.DiagnosticReport)
		}
		a.Log("[PCIe] " + verdict.Verdict)
		result = UnlockResult{
			Success:      verdict.Success,
			Speed:        verdict.CurrentSpeed,
			Width:        verdict.CurrentWidth,
			Message:      verdict.Verdict,
			StatusCode:   string(verdictStatus.StatusCode),
			ErrorCode:    verdictStatus.ErrorCode,
			CanRetryXP3G: verdict.CanRetryXP3G,
		}
		return nil
	})
	if err != nil {
		errCode := hxcore.ClassifyDriverErrorCode(err.Error())
		a.Log(fmt.Sprintf("[!] Lỗi nạp phiên driver: %v", err))
		if writeErr := hxcore.WriteStructuredGen2Status(hxcore.StatusContract{
			StatusCode: hxcore.StatusDrvFail, ErrorCode: errCode, Details: []string{err.Error()},
		}); writeErr != nil {
			a.Log(fmt.Sprintf("[!] Không thể lưu trạng thái lỗi driver: %v", writeErr))
		}
		_, _ = sess.SaveOutcome(1, string(hxcore.StatusDrvFail), errCode, err.Error())
		a.setLastFailure(sess)
		return UnlockResult{
			Success:    false,
			Message:    err.Error(),
			SessionID:  sess.SessionID,
			FailedStep: sess.LastStep,
			StatusCode: string(hxcore.StatusDrvFail),
			ErrorCode:  errCode,
		}
	}
	if !result.Success {
		rawErr := formatUnlockRawError(result.Message, diagReport)
		_, _ = sess.SaveOutcome(1, result.StatusCode, result.ErrorCode, rawErr)
		a.setLastFailure(sess)
		result.SessionID = sess.SessionID
		result.FailedStep = sess.LastStep
		return result
	}
	_, _ = sess.SaveOutcome(0, string(hxcore.StatusGen2Success), "NONE", "")
	return result
}

// RegisterAutostartTask registers one SYSTEM task for the current AIO executable.
func (a *App) RegisterAutostartTask() error {
	a.Log("[Tự khởi động] Đang đăng ký tác vụ khi đăng nhập...")
	if err := registerAutostart(defaultStartupDependencies()); err != nil {
		a.Log("[!] " + err.Error())
		return err
	}
	a.Log("[Tự khởi động] Đã đăng ký tác vụ SYSTEM. Run key cũ thuộc ứng dụng đã được dọn.")
	return nil
}

// UnregisterAutostartTask removes only tasks and the old Run value owned by this AIO executable.
func (a *App) UnregisterAutostartTask() error {
	a.Log("[Tự khởi động] Đang gỡ tác vụ khi đăng nhập...")
	if err := unregisterAutostart(defaultStartupDependencies()); err != nil {
		a.Log("[!] " + err.Error())
		return err
	}
	a.Log("[Tự khởi động] Đã gỡ tác vụ và Run key cũ thuộc ứng dụng.")
	return nil
}

// PolicyConfig gom các thiết lập chiến lược driver và chu kỳ retry.
type PolicyConfig struct {
	Strategy      int `json:"strategy"`
	RetryCount    int `json:"retryCount"`
	RetryInterval int `json:"retryInterval"`
	AutoHard      int `json:"autoHard"`
}

// SavePolicy lưu thiết lập chiến lược driver và chu kỳ retry.
func (a *App) SavePolicy(cfg PolicyConfig) error {
	if err := hxcore.SetConfigInt("DriverStrategy", cfg.Strategy); err != nil {
		return fmt.Errorf("%s", a.tr("aio.be.save_policy_err", map[string]any{"error": err}))
	}
	_ = hxcore.SetConfigInt("Gen2AutoHard", cfg.AutoHard)
	_ = hxcore.SetConfigInt("Gen2RetryCount", cfg.RetryCount)
	_ = hxcore.SetConfigInt("Gen2RetryIntervalMin", cfg.RetryInterval)

	a.Log(fmt.Sprintf("[Cấu hình] Đã lưu chính sách: Chiến lược=%d, Tự động Stage2=%d, Thử lại=%d lần / Giãn cách=%d phút",
		cfg.Strategy, cfg.AutoHard, cfg.RetryCount, cfg.RetryInterval))
	return nil
}
