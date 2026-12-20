package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"os/signal"
	"strings"
	"sync"
	"syscall"
	"time"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

type eventPayload struct {
	Event string      `json:"event"`
	Data  interface{} `json:"data"`
}

var (
	eventListenersMu sync.Mutex
	eventListeners   = make(map[chan eventPayload]bool)
)

func broadcastEvent(event string, data interface{}) {
	eventListenersMu.Lock()
	defer eventListenersMu.Unlock()
	p := eventPayload{Event: event, Data: data}
	for ch := range eventListeners {
		select {
		case ch <- p:
		default:
		}
	}
}

func validFallbackMutation(r *http.Request) bool {
	if r.Method != http.MethodPost || r.Header.Get("Origin") == "" || r.Host == "" {
		return false
	}
	origin, err := url.Parse(r.Header.Get("Origin"))
	if err != nil || origin.Scheme != "http" || origin.Host != r.Host || origin.User != nil || origin.Path != "" && origin.Path != "/" || origin.RawQuery != "" || origin.Fragment != "" {
		return false
	}
	host, _, err := net.SplitHostPort(r.Host)
	if err != nil || net.ParseIP(host) == nil || !net.ParseIP(host).IsLoopback() {
		return false
	}
	return true
}

func fallbackLang(app *App) string {
	if app != nil {
		return app.activeLang()
	}
	return i18n.ResolveForEntry("", "AIO_LANG", "CMP_UI_LANG")
}

func fallbackMutationGuard(next http.Handler) http.Handler {
	return fallbackMutationGuardForApp(nil, next)
}

func fallbackMutationGuardForApp(app *App, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		lang := fallbackLang(app)
		if strings.HasPrefix(r.URL.Path, "/api/") && r.URL.Path != "/api/events/stream" && !validFallbackMutation(r) {
			http.Error(w, i18n.T(lang, "aio.be.http.forbidden_api"), http.StatusForbidden)
			return
		}
		if r.URL.Path == "/api/events/stream" {
			host, _, err := net.SplitHostPort(r.Host)
			ip := net.ParseIP(host)
			origin := r.Header.Get("Origin")
			if r.Method != http.MethodGet || err != nil || ip == nil || !ip.IsLoopback() || origin != "" && origin != "http://"+r.Host {
				http.Error(w, i18n.T(lang, "aio.be.http.forbidden_sse"), http.StatusForbidden)
				return
			}
		}
		next.ServeHTTP(w, r)
	})
}

var fallbackConfirmKeys = map[string][2]string{
	"unlock":          {"aio.be.confirm.unlock.title", "aio.be.confirm.unlock.warn"},
	"force_root":      {"aio.be.confirm.force_root.title", "aio.be.confirm.force_root.warn"},
	"xp3g_retry":      {"aio.xp3g.title", "aio.xp3g.warn"},
	"register_task":   {"aio.be.confirm.register_task.title", "aio.be.confirm.register_task.warn"},
	"unregister_task": {"aio.be.confirm.unregister_task.title", "aio.be.confirm.unregister_task.warn"},
	"save_policy":     {"aio.be.confirm.save_policy.title", "aio.be.confirm.save_policy.warn"},
	"riot_opt":        {"aio.be.confirm.riot_opt.title", "aio.be.confirm.riot_opt.warn"},
	"riot_revert":     {"aio.be.confirm.riot_revert.title", "aio.be.confirm.riot_revert.warn"},
	"riot_sign":       {"aio.be.confirm.riot_sign.title", "aio.be.confirm.riot_sign.warn"},
	"reboot_bios":     {"aio.be.confirm.reboot_bios.title", "aio.be.confirm.reboot_bios.warn"},
	"fix_csm":         {"aio.be.confirm.fix_csm.title", "aio.be.confirm.fix_csm.warn"},
	"setup_rebar":     {"aio.be.confirm.setup_rebar.title", "aio.be.confirm.setup_rebar.warn"},
	"revert_rebar":    {"aio.be.confirm.revert_rebar.title", "aio.be.confirm.revert_rebar.warn"},
	"uninstall":       {"aio.be.confirm.uninstall.title", "aio.be.confirm.uninstall.warn"},
}

func localizedFallbackConfirm(actionKey, lang string) (string, string) {
	pair, ok := fallbackConfirmKeys[actionKey]
	if !ok {
		return actionKey, i18n.T(lang, "aio.be.http.confirm_denied")
	}
	title := i18n.T(lang, pair[0])
	warning := i18n.T(lang, pair[1])
	return title, i18n.T(lang, "aio.be.http.confirm_suffix", map[string]any{"warning": warning})
}

func confirmFallbackOperation(title, warning string) bool {
	lang := i18n.ResolveForEntry("", "AIO_LANG", "CMP_UI_LANG")
	return hxcore.MsgBoxYesNo(title, i18n.T(lang, "aio.be.http.confirm_suffix", map[string]any{"warning": warning}))
}

func confirmFallbackAction(app *App, actionKey string) bool {
	title, body := localizedFallbackConfirm(actionKey, app.activeLang())
	return hxcore.MsgBoxYesNo(title, body)
}

func requireFallbackConfirmation(w http.ResponseWriter, confirm func() bool) bool {
	return requireFallbackConfirmationForApp(nil, w, confirm)
}

func requireFallbackConfirmationForApp(app *App, w http.ResponseWriter, confirm func() bool) bool {
	if confirm() {
		return true
	}
	lang := fallbackLang(app)
	http.Error(w, i18n.T(lang, "aio.be.http.confirm_denied"), http.StatusForbidden)
	return false
}

func runFallbackWebServer(app *App) {
	app.isWebFallback = true
	InitEmbeddedDriverHook()
	app.startTelemetryLoop()
	defer app.shutdown(context.Background())
	app.Log(fmt.Sprintf("[KHỞI ĐỘNG] CMP Unlock Control Center AIO %s (Web Mode) sẵn sàng.", hxcore.AppVersion))
	subFS, err := fs.Sub(assets, "frontend")
	if err != nil {
		fmt.Printf("[!] Lỗi nạp tài nguyên frontend: %v\n", err)
		return
	}

	mux := http.NewServeMux()

	// 1. Static Web Files
	fsServer := http.FileServer(http.FS(subFS))
	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		p := r.URL.Path
		if strings.HasSuffix(p, ".html") || p == "/" || p == "" {
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
		} else if strings.HasSuffix(p, ".js") {
			w.Header().Set("Content-Type", "application/javascript; charset=utf-8")
		} else if strings.HasSuffix(p, ".css") {
			w.Header().Set("Content-Type", "text/css; charset=utf-8")
		}
		fsServer.ServeHTTP(w, r)
	})

	// 2. Real-time Events SSE Stream
	mux.HandleFunc("/api/events/stream", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/event-stream; charset=utf-8")
		w.Header().Set("Cache-Control", "no-cache")
		w.Header().Set("Connection", "keep-alive")

		flusher, ok := w.(http.Flusher)
		if !ok {
			http.Error(w, app.tr("aio.be.http.sse_unsupported"), http.StatusInternalServerError)
			return
		}

		ch := make(chan eventPayload, 100)
		eventListenersMu.Lock()
		eventListeners[ch] = true
		eventListenersMu.Unlock()

		defer func() {
			eventListenersMu.Lock()
			delete(eventListeners, ch)
			close(ch)
			eventListenersMu.Unlock()
		}()

		flusher.Flush()

		notify := r.Context().Done()
		for {
			select {
			case <-notify:
				return
			case p, ok := <-ch:
				if !ok {
					return
				}
				b, _ := json.Marshal(p)
				fmt.Fprintf(w, "data: %s\n\n", string(b))
				flusher.Flush()
			}
		}
	})

	registerFallbackDiagnosticRoutes(mux, app)

	jsonResp := func(w http.ResponseWriter, v interface{}) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		_ = json.NewEncoder(w).Encode(v)
	}

	mux.HandleFunc("/api/unlock-now", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "unlock")
		}) {
			return
		}
		jsonResp(w, app.UnlockGen2Now())
	})
	mux.HandleFunc("/api/force-root-gen2", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "force_root")
		}) {
			return
		}
		jsonResp(w, app.ForceRootGen2())
	})
	registerFallbackXP3GRoute(mux, app, func() bool {
		return confirmFallbackAction(app, "xp3g_retry")
	}, func() UnlockResult {
		return app.RetryGen2WithXP3G(true)
	})
	mux.HandleFunc("/api/register-task", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "register_task")
		}) {
			return
		}
		err := app.RegisterAutostartTask()
		jsonResp(w, map[string]interface{}{"success": err == nil, "error": fmt.Sprint(err)})
	})
	mux.HandleFunc("/api/unregister-task", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "unregister_task")
		}) {
			return
		}
		err := app.UnregisterAutostartTask()
		jsonResp(w, map[string]interface{}{"success": err == nil, "error": fmt.Sprint(err)})
	})
	mux.HandleFunc("/api/save-policy", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "save_policy")
		}) {
			return
		}
		var req PolicyConfig
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
			jsonResp(w, map[string]interface{}{"success": false, "error": app.tr("aio.be.http.bad_policy")})
			return
		}
		err := app.SavePolicy(req)
		jsonResp(w, map[string]interface{}{"success": err == nil, "error": fmt.Sprint(err)})
	})
	mux.HandleFunc("/api/scan", func(w http.ResponseWriter, r *http.Request) {
		jsonResp(w, app.ScanEnvironment())
	})
	mux.HandleFunc("/api/hvci", func(w http.ResponseWriter, r *http.Request) {
		jsonResp(w, app.CheckHVCIStatus())
	})
	mux.HandleFunc("/api/open-core-isolation", func(w http.ResponseWriter, r *http.Request) {
		if err := app.OpenCoreIsolationSettings(); err != nil {
			jsonResp(w, map[string]interface{}{"success": false, "error": err.Error()})
			return
		}
		jsonResp(w, map[string]bool{"success": true})
	})
	mux.HandleFunc("/api/riot-status", func(w http.ResponseWriter, r *http.Request) {
		jsonResp(w, app.GetRiotStatus())
	})
	mux.HandleFunc("/api/riot-optimize", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "riot_opt")
		}) {
			return
		}
		err := app.RiotOptimize(true)
		jsonResp(w, map[string]interface{}{"success": err == nil, "error": fmt.Sprint(err)})
	})
	mux.HandleFunc("/api/riot-revert", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "riot_revert")
		}) {
			return
		}
		err := app.RiotRevertOptimization()
		jsonResp(w, map[string]interface{}{"success": err == nil, "error": fmt.Sprint(err)})
	})
	mux.HandleFunc("/api/riot-sign-efi", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Phrase string `json:"phrase"`
		}
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
			jsonResp(w, map[string]interface{}{"success": false, "error": app.tr("aio.be.http.bad_request")})
			return
		}
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "riot_sign")
		}) {
			return
		}
		err := app.RiotSignEFI(req.Phrase)
		jsonResp(w, map[string]interface{}{"success": err == nil, "error": fmt.Sprint(err)})
	})
	mux.HandleFunc("/api/reboot-bios", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "reboot_bios")
		}) {
			return
		}
		if err := app.RebootToBIOS(); err != nil {
			jsonResp(w, map[string]interface{}{"success": false, "error": err.Error()})
			return
		}
		jsonResp(w, map[string]bool{"success": true})
	})
	mux.HandleFunc("/api/fix-csm", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "fix_csm")
		}) {
			return
		}
		jsonResp(w, app.FixCSMError43())
	})
	mux.HandleFunc("/api/setup-rebar", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			BarSizeGB int  `json:"barSizeGB"`
			Confirmed bool `json:"confirmed"`
		}
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
			jsonResp(w, map[string]interface{}{"success": false, "error": app.tr("aio.be.http.bad_rebar_confirm")})
			return
		}
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "setup_rebar")
		}) {
			return
		}
		jsonResp(w, app.SetupReBar(req.BarSizeGB))
	})
	mux.HandleFunc("/api/revert-rebar", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "revert_rebar")
		}) {
			return
		}
		jsonResp(w, app.RevertReBar())
	})
	mux.HandleFunc("/api/uninstall", func(w http.ResponseWriter, r *http.Request) {
		if !requireFallbackConfirmationForApp(app, w, func() bool {
			return confirmFallbackAction(app, "uninstall")
		}) {
			return
		}
		jsonResp(w, app.UninstallAll())
	})

	// 4. Khởi chạy HTTP Server trên localhost
	port := 40100
	listener, err := net.Listen("tcp", fmt.Sprintf("127.0.0.1:%d", port))
	if err != nil {
		listener, err = net.Listen("tcp", "127.0.0.1:0")
		if err != nil {
			fmt.Printf("[!] Không thể tạo máy chủ web nội bộ: %v\n", err)
			return
		}
	}

	addr := listener.Addr().String()
	url := fmt.Sprintf("http://%s", addr)

	fmt.Println("================================================================")
	fmt.Println("  [i] Phát hiện hệ thống chưa cài đặt WebView2 Runtime.")
	fmt.Println("  [✓] Tự động kích hoạt Hybrid Fallback Web UI (Zero Overhead)!")
	fmt.Printf("  [✓] Giao diện đang chạy tại: %s\n", url)
	fmt.Println("      Đang mở trình duyệt mặc định... (Đóng console để thoát)")
	fmt.Println("================================================================")

	go func() {
		time.Sleep(300 * time.Millisecond)
		openBrowser(url)
	}()

	server := &http.Server{Handler: fallbackMutationGuardForApp(app, mux)}

	sigChan := make(chan os.Signal, 1)
	signal.Notify(sigChan, os.Interrupt, syscall.SIGTERM)
	go func() {
		<-sigChan
		_ = server.Close()
	}()

	if err := server.Serve(listener); err != nil && !errors.Is(err, http.ErrServerClosed) {
		app.Log(fmt.Sprintf("[LỖI] Máy chủ web nội bộ dừng bất thường: %v", err))
	}
}

func registerFallbackXP3GRoute(mux *http.ServeMux, app *App, confirm func() bool, run func() UnlockResult) {
	mux.HandleFunc("/api/exp-xp3g-30hx", func(w http.ResponseWriter, r *http.Request) {
		rejectConfirm := func() {
			w.Header().Set("Content-Type", "application/json; charset=utf-8")
			w.WriteHeader(http.StatusBadRequest)
			_ = json.NewEncoder(w).Encode(UnlockResult{
				Success:   false,
				ErrorCode: "CONFIRMATION_REQUIRED",
				Message:   app.tr("aio.xp3g.confirm_required"),
			})
		}
		var req struct {
			Confirmed bool `json:"confirmed"`
		}
		dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096))
		dec.DisallowUnknownFields()
		if err := dec.Decode(&req); err != nil || !req.Confirmed {
			rejectConfirm()
			return
		}
		var trailing interface{}
		if err := dec.Decode(&trailing); err != io.EOF {
			rejectConfirm()
			return
		}
		if !requireFallbackConfirmationForApp(app, w, confirm) {
			return
		}
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		_ = json.NewEncoder(w).Encode(run())
	})
}

func openBrowser(url string) {
	cmd := exec.Command("cmd", "/c", "start", "", url)
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	if err := cmd.Start(); err != nil {
		_ = exec.Command("rundll32", "url.dll,FileProtocolHandler", url).Start()
	}
}
