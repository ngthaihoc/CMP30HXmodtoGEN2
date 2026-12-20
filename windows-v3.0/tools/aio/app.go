package main

import (
	"context"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

var cleanupKernelDrivers = hxcore.CleanupByovd

// App struct chính điều phối toàn bộ binding giữa Wails và Go Core
type App struct {
	ctx             context.Context
	isWails         bool
	isWebFallback   bool
	opMu            sync.Mutex
	busyBy          string
	telemetryCancel context.CancelFunc
	shutdownOnce    sync.Once

	logMu       sync.Mutex
	logFile     *os.File
	logFilePath string
	prevLogPath string

	diagMu      sync.Mutex
	lastFailure *hxcore.DiagSession

	langMu  sync.RWMutex
	cliLang string
	uiLang  string

	updateMu            sync.Mutex
	updateDone          bool
	updateInFlight      chan struct{}
	updateResult        UpdateCheckResult
	updateOfferedTag    string
	updateDismissed     string
	updateReleasesURL   string
	updateHTTPClient    *http.Client
	updateTimeout       time.Duration
	updateVersionFn     func() string
	updateDismissPathFn func() string
}

// NewApp khởi tạo thể hiện App
func NewApp() *App {
	a := &App{}
	a.ensureLogFile()
	return a
}

func (a *App) ensureLogFile() {
	a.logMu.Lock()
	defer a.logMu.Unlock()
	if a.logFile != nil {
		return
	}
	target := filepath.Join(hxcore.LogsRootDir(), "aio.log")
	f, prev, err := hxcore.RotateAndOpenLog(target)
	if err == nil {
		a.logFile = f
		a.logFilePath = target
		a.prevLogPath = prev
		_, _ = fmt.Fprintf(f, "==== UnlockAIO %s %s ====\n", a.GetAppVersion(), time.Now().Format("2006-01-02 15:04:05"))
		_ = f.Sync()
	}
}

func (a *App) closeLogFile() {
	a.logMu.Lock()
	defer a.logMu.Unlock()
	if a.logFile != nil {
		_ = a.logFile.Sync()
		_ = a.logFile.Close()
		a.logFile = nil
	}
}

// LogFilePath trả về đường dẫn tệp log hiện tại của AIO.
func (a *App) LogFilePath() string {
	a.logMu.Lock()
	defer a.logMu.Unlock()
	return a.logFilePath
}

// PrevLogFilePath trả về đường dẫn tệp log của phiên AIO liền trước (nếu có).
func (a *App) PrevLogFilePath() string {
	a.logMu.Lock()
	defer a.logMu.Unlock()
	return a.prevLogPath
}

func (a *App) currentRunMode() string {
	if a.isWails {
		return "gui"
	}
	if a.isWebFallback {
		return "web"
	}
	return "cli"
}

func (a *App) setLastFailure(s *hxcore.DiagSession) {
	a.diagMu.Lock()
	defer a.diagMu.Unlock()
	a.lastFailure = s
}

// startup được Wails gọi khi ứng dụng khởi chạy
func (a *App) startup(ctx context.Context) {
	a.isWails = true
	a.ctx = ctx
	a.ensureLogFile()
	InitEmbeddedDriverHook()
	a.Log(fmt.Sprintf("[KHỞI ĐỘNG] CMP Unlock Control Center AIO %s sẵn sàng.", hxcore.AppVersion))
	a.startTelemetryLoop()
}

// shutdown được Wails gọi khi ứng dụng đóng
func (a *App) shutdown(ctx context.Context) {
	a.shutdownOnce.Do(func() {
		a.isWails = false
		if a.telemetryCancel != nil {
			a.telemetryCancel()
		}
		CleanupToolAssets()
		cleanupKernelDrivers()
		a.closeLogFile()
	})
}

// tryAcquire chiếm quyền thực thi thao tác phần cứng (chống xung đột song song)
func (a *App) tryAcquire(what string) bool {
	a.opMu.Lock()
	defer a.opMu.Unlock()
	if a.busyBy != "" {
		a.Log(fmt.Sprintf("[!] Hệ thống đang bận thực hiện %q — Bỏ qua yêu cầu %q", a.busyBy, what))
		return false
	}
	a.busyBy = what
	return true
}

// releaseOp giải phóng quyền thực thi
func (a *App) releaseOp() {
	a.opMu.Lock()
	defer a.opMu.Unlock()
	a.busyBy = ""
}

// Log đẩy thông điệp nhật ký thời gian thực sang giao diện Wails/Web SSE đồng thời ghi ra tệp cục bộ.
func (a *App) Log(line string) {
	a.ensureLogFile()
	a.logMu.Lock()
	if a.logFile != nil {
		clean := strings.TrimRight(line, "\r\n")
		_, _ = fmt.Fprintf(a.logFile, "[%s] %s\n", time.Now().Format("2006-01-02 15:04:05"), clean)
		_ = a.logFile.Sync()
	}
	a.logMu.Unlock()
	a.emitEvent("log:entry", line)
}

// GetAppVersion trả về phiên bản hiện tại
func (a *App) GetAppVersion() string {
	return hxcore.AppVersion
}

func (a *App) activeLang() string {
	a.langMu.RLock()
	uiLang := a.uiLang
	cliLang := a.cliLang
	a.langMu.RUnlock()
	if uiLang != "" {
		return uiLang
	}
	return i18n.ResolveForEntry(cliLang, "AIO_LANG", "CMP_UI_LANG")
}

func (a *App) setUILang(lang string) {
	if code, ok := i18n.ParseLang(lang); ok {
		a.langMu.Lock()
		a.uiLang = code
		a.langMu.Unlock()
	}
}

func (a *App) setCLILang(lang string) {
	if code, ok := i18n.ParseLang(lang); ok {
		a.langMu.Lock()
		a.cliLang = code
		a.langMu.Unlock()
	}
}

func (a *App) tr(key string, args ...map[string]any) string {
	return i18n.T(a.activeLang(), key, args...)
}
