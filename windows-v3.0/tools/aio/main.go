package main

import (
	"embed"
	"encoding/json"
	"fmt"
	"os"
	"strings"

	hxcore "40hxcore"

	"github.com/wailsapp/go-webview2/webviewloader"
	"github.com/wailsapp/wails/v2"
	"github.com/wailsapp/wails/v2/pkg/options"
	"github.com/wailsapp/wails/v2/pkg/options/assetserver"
	"github.com/wailsapp/wails/v2/pkg/options/windows"
)

//go:embed all:frontend
var assets embed.FS

func parseAIOLaunchArgs(args []string) (cliLang string, isBatch30HX bool, hasCLIAction bool) {
	if len(args) == 4 && args[1] == "-gen2-30hx" && args[2] == "-silent" && args[3] == "-batch" {
		return "", true, false
	}
	for i := 1; i < len(args); i++ {
		arg := args[i]
		lower := strings.ToLower(strings.TrimSpace(arg))
		switch {
		case (lower == "-lang" || lower == "/lang" || lower == "--lang") && i+1 < len(args):
			cliLang = args[i+1]
			i++
		case strings.HasPrefix(lower, "-lang=") || strings.HasPrefix(lower, "/lang=") || strings.HasPrefix(lower, "--lang="):
			parts := strings.SplitN(arg, "=", 2)
			if len(parts) == 2 {
				cliLang = parts[1]
			}
		case lower == "-elevated" || lower == "/elevated":
			// Preserve elevation marker without entering CLI-only mode.
		case arg == "-gen2" || arg == "-gen2-30hx" || arg == "-force-root-gen2" ||
			arg == "-optimize" || arg == "-json-status" || arg == "-uninstall" || arg == "-status":
			hasCLIAction = true
		}
	}
	return cliLang, false, hasCLIAction
}

func main() {
	cliLang, isBatch30HX, hasCLIAction := parseAIOLaunchArgs(os.Args)

	// 1. Xử lý chế độ batch CMP 30HX (tác vụ tự chạy khi Logon và kịch bản)
	if isBatch30HX {
		if err := runCMP30HXBatchUnlock(); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
		return
	}

	app := NewApp()
	if cliLang != "" {
		app.setCLILang(cliLang)
	}

	// 0. Hỗ trợ wails build sinh bindings tự động
	if os.Getenv("tsoutputtype") != "" {
		_ = wails.Run(&options.App{
			Bind: []interface{}{app},
		})
		return
	}

	if hasCLIAction {
		handleCLIArgs(app, os.Args)
		return
	}

	// 2. Chế độ GUI: Bắt buộc quyền Administrator
	if !hxcore.IsAdmin() {
		app.closeLogFile()
		var extra []string
		if cliLang == "" {
			extra = []string{"-lang", app.activeLang()}
		}
		hxcore.SelfElevate("CMP Unlock Control Center AIO", extra...)
		return
	}

	// 3. Kiểm tra tính khả dụng của WebView2 Runtime
	wv2Ver, errVer := webviewloader.GetAvailableCoreWebView2BrowserVersionString("")
	if errVer != nil || wv2Ver == "" {
		// Thiếu WebView2 Runtime -> Kích hoạt Hybrid Fallback Web UI (mở trình duyệt mặc định, không popup)
		runFallbackWebServer(app)
		return
	}

	err := wails.Run(&options.App{
		Title:     "CMP Unlock Control Center AIO — NVIDIA 30HX & 40HX",
		Width:     1120,
		Height:    780,
		MinWidth:  980,
		MinHeight: 680,
		AssetServer: &assetserver.Options{
			Assets: assets,
		},
		BackgroundColour: &options.RGBA{R: 11, G: 15, B: 20, A: 255},
		OnStartup:        app.startup,
		OnShutdown:       app.shutdown,
		Bind: []interface{}{
			app,
		},
		Windows: &windows.Options{
			WebviewIsTransparent: false,
			WindowIsTranslucent:  false,
			DisableWindowIcon:    false,
		},
	})

	if err != nil {
		fmt.Fprintln(os.Stderr, app.tr("aio.be.cli_launch_err", map[string]any{"error": err}))
	}
}

func handleCLIArgs(app *App, args []string) {
	InitEmbeddedDriverHook()
	defer CleanupToolAssets()
	defer hxcore.CleanupByovd()

	for i := 1; i < len(args); i++ {
		arg := args[i]
		lower := strings.ToLower(strings.TrimSpace(arg))
		if (lower == "-lang" || lower == "/lang" || lower == "--lang") && i+1 < len(args) {
			app.setCLILang(args[i+1])
			i++
			continue
		}
		if strings.HasPrefix(lower, "-lang=") || strings.HasPrefix(lower, "/lang=") || strings.HasPrefix(lower, "--lang=") {
			parts := strings.SplitN(arg, "=", 2)
			if len(parts) == 2 {
				app.setCLILang(parts[1])
			}
			continue
		}
	}

	for _, a := range args[1:] {
		switch a {
		case "-gen2", "-gen2-30hx":
			res := app.UnlockGen2Now()
			fmt.Println(app.tr("aio.be.cli_gen2_result", map[string]any{"success": res.Success, "speed": res.Speed, "width": res.Width, "message": res.Message}))
			return
		case "-force-root-gen2":
			res := app.ForceRootGen2()
			fmt.Printf("Kết quả ép Root Port Gen2: %v (Tốc độ=%d, Độ rộng=%d): %s\n", res.Success, res.Speed, res.Width, res.Message)
			return
		case "-optimize":
			confirmed := false
			for _, flag := range os.Args[1:] {
				if flag == "-y" || flag == "-confirm-riot" {
					confirmed = true
					break
				}
			}
			if !confirmed {
				fmt.Fprintln(os.Stderr, "Tối ưu Riot sẽ thay đổi cấu hình đồ họa và game.cfg Liên Minh Huyền Thoại. Thêm -y để xác nhận.")
				return
			}
			if err := app.RiotOptimize(true); err != nil {
				fmt.Fprintf(os.Stderr, "Tối ưu Riot thất bại: %v\n", err)
			}
			return
		case "-json-status":
			st := app.GetRiotStatus()
			_ = json.NewEncoder(os.Stdout).Encode(st)
			return
		case "-uninstall":
			res := app.UninstallAll()
			fmt.Printf("Gỡ cài đặt hoàn tất: %s\n", res.Message)
			return
		case "-status":
			rep := app.ScanEnvironment()
			fmt.Printf("GPU: %s (Phát hiện: %v, Gen2: %v)\n", rep.GPUName, rep.GPUDetected, rep.IsGen2)
			for _, it := range rep.Items {
				statusStr := "✗"
				if it.Ok {
					statusStr = "✓"
				}
				fmt.Printf("  [%s] %s: %s\n", statusStr, it.Name, it.Note)
			}
			return
		}
	}
}
