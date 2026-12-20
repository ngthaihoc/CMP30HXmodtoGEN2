package main

import (
	"embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"

	"40hxcore"
	"40hxcore/i18n"

	"golang.org/x/sys/windows/registry"
)

//go:embed web/*
var webFS embed.FS

// Global lock to prevent overlapping hardware operations
var (
	opMutex  sync.Mutex
	opBusyBy string
)

func tryAcquireOp(what string) bool {
	opMutex.Lock()
	defer opMutex.Unlock()
	if opBusyBy != "" {
		fmt.Printf("[!] Đang bận thao tác '%s' — Bỏ qua yêu cầu '%s'\n", opBusyBy, what)
		return false
	}
	opBusyBy = what
	return true
}

func releaseOp() {
	opMutex.Lock()
	defer opMutex.Unlock()
	opBusyBy = ""
}

// Log Hub: broadcasts real-time stdout/stderr to all connected Web UI SSE clients
type sseLogHub struct {
	mu      sync.Mutex
	clients map[chan string]bool
	history []string
}

var hub = &sseLogHub{
	clients: make(map[chan string]bool),
	history: make([]string, 0, 300),
}

func (h *sseLogHub) Write(p []byte) (int, error) {
	s := string(p)
	lines := strings.Split(strings.ReplaceAll(s, "\r\n", "\n"), "\n")

	h.mu.Lock()
	defer h.mu.Unlock()

	for _, l := range lines {
		if strings.TrimSpace(l) == "" {
			continue
		}
		if len(h.history) >= 300 {
			h.history = h.history[1:]
		}
		h.history = append(h.history, l)

		// Broadcast to all active SSE client channels
		for ch := range h.clients {
			select {
			case ch <- l:
			default:
			}
		}
	}
	return len(p), nil
}

func (h *sseLogHub) addClient() (chan string, []string) {
	h.mu.Lock()
	defer h.mu.Unlock()
	ch := make(chan string, 100)
	h.clients[ch] = true
	histCopy := make([]string, len(h.history))
	copy(histCopy, h.history)
	return ch, histCopy
}

func (h *sseLogHub) removeClient(ch chan string) {
	h.mu.Lock()
	defer h.mu.Unlock()
	delete(h.clients, ch)
	close(ch)
}

func legacyWebHandler(addr string, api, static http.Handler) http.Handler {
	mux := http.NewServeMux()
	mux.Handle("/api/", api)
	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodGet && r.Method != http.MethodHead {
			w.Header().Set("Allow", "GET, HEAD")
			http.Error(w, i18n.T(installerActiveLang(), "inst.be.method_not_allowed"), http.StatusMethodNotAllowed)
			return
		}
		static.ServeHTTP(w, r)
	})
	allowedOrigin := "http://" + addr

	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		origins := r.Header.Values("Origin")
		var validOrigin bool
		switch len(origins) {
		case 0:
			validOrigin = r.Method == http.MethodGet || r.Method == http.MethodHead
		case 1:
			validOrigin = origins[0] == allowedOrigin
		}
		fetchSite := r.Header.Get("Sec-Fetch-Site")
		if r.Host != addr || !validOrigin || fetchSite == "cross-site" || fetchSite == "same-site" {
			http.Error(w, i18n.T(installerActiveLang(), "inst.be.forbidden"), http.StatusForbidden)
			return
		}
		mux.ServeHTTP(w, r)
	})
}

func requireFirmwareSigningProfile(w http.ResponseWriter, profile hxcore.GPUProfile, found bool) bool {
	if firmwareAllowed(profile, found) {
		return true
	}
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(http.StatusForbidden)
	json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.sign_40hx_only")})
	return false
}

func requireRiotOptimizationConfirmation(w http.ResponseWriter, _ *http.Request) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(http.StatusConflict)
	json.NewEncoder(w).Encode(map[string]string{
		"message": i18n.T(installerActiveLang(), "inst.be.riot_confirm_required"),
	})
}

func resolveInstallerWebFSFromExe(exePath string) (fs.FS, error) {
	if exePath != "" {
		exeDir := filepath.Dir(exePath)
		for _, cand := range []string{
			filepath.Join(exeDir, "web"),
			filepath.Join(exeDir, "..", "tools", "inst40hx", "web"),
			filepath.Join(exeDir, "..", "..", "windows-v3.0", "tools", "inst40hx", "web"),
		} {
			if fi, err := os.Stat(filepath.Join(cand, "index.html")); err == nil && !fi.IsDir() {
				fmt.Printf("[Web] Nạp giao diện trực tiếp từ đĩa: %s\n", cand)
				return os.DirFS(cand), nil
			}
		}
	}
	return fs.Sub(webFS, "web")
}

func runWebGUI() {
	if !isAdmin() {
		selfElevate()
		return
	}

	AttachLogSink(hub)
	fmt.Println("Khởi chạy CMP 40HX / 30HX Modern Web Control Center...")

	exePathArg, _ := os.Executable()
	staticFS, err := resolveInstallerWebFSFromExe(exePathArg)
	if err != nil {
		fmt.Println("[!] Lỗi nạp tài nguyên web nhúng:", err)
		runGUI() // Fallback to classic walk GUI
		return
	}

	api := http.NewServeMux()

	// 1. Static Web Files
	fsServer := http.FileServer(http.FS(staticFS))
	staticHandler := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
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

	// 2. Real-time Logs SSE Stream
	api.HandleFunc("GET /api/logs/stream", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/event-stream; charset=utf-8")
		w.Header().Set("Cache-Control", "no-cache")
		w.Header().Set("Connection", "keep-alive")
		if r.Method == http.MethodHead {
			return
		}

		flusher, ok := w.(http.Flusher)
		if !ok {
			http.Error(w, "SSE not supported", http.StatusInternalServerError)
			return
		}

		ch, history := hub.addClient()
		defer hub.removeClient(ch)

		// Send initial history
		for _, line := range history {
			fmt.Fprintf(w, "data: %s\n\n", line)
		}
		flusher.Flush()

		notify := r.Context().Done()
		for {
			select {
			case <-notify:
				return
			case line, ok := <-ch:
				if !ok {
					return
				}
				fmt.Fprintf(w, "data: %s\n\n", line)
				flusher.Flush()
			}
		}
	})

	// 3. Status API
	api.HandleFunc("GET /api/status", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		lang := installerActiveLang()
		items := scanStatusForLang(lang)

		flags := make(map[string]bool)
		for _, it := range items {
			if it.Key != "" {
				flags[it.Key] = it.Ok
			}
			flags[it.Name] = it.Ok
		}

		strat := hxcore.DriverStrategy()
		autoHard := hxcore.ConfigInt("Gen2AutoHard", 1) != 0
		cnt, interval := hxcore.Gen2RetryPolicy()

		gpuFound := flags["gpu"]
		gspActive := hxcore.GspEnabled()

		gpuName := i18n.T(lang, "inst.web.gpu_not_detected")
		pciBusId := i18n.T(lang, "aio.be.bus_na")
		detectedModel := "Unknown"
		deviceID := uint16(0)
		if prof, ok := findInstallationGPU(); ok {
			gpuFound = true
			gpuName = fmt.Sprintf("%s (%s)", prof.Name, prof.Family)
			pciBusId = prof.HardwareID
			detectedModel = prof.Name
			deviceID = prof.DeviceID
		}

		state := hxcore.ParseStatus(hxcore.ReadGen2Status()).LinkState(deviceID)
		if !gpuFound {
			state = hxcore.LinkState{}
		}

		aspmOK := true
		if v, ok := flags["aspm"]; ok {
			aspmOK = v
		}

		needGsp := !gspActive
		needDrv := hxcore.Gen2DriversNeedDeploy()
		needEfi := false
		if flags["boot"] {
			needEfi = !flags["efi"] || !flags["boot_entry"]
		}
		profile, profileFound := findInstallationGPU()
		components := filterSelectedComponentsForProfile(map[string]bool{"gsp": needGsp, "efi": needEfi}, profile, profileFound)
		needGsp, needEfi = components["gsp"], components["efi"]
		needTask := !flags["task"]
		needFast := !flags["fast_startup"]
		needAspm := !aspmOK
		needPerf := !hxcore.HighPerfPlanActive()

		resp := map[string]interface{}{
			"gpuDetected":    gpuFound,
			"gpuName":        gpuName,
			"pciBusId":       pciBusId,
			"detectedModel":  detectedModel,
			"deviceID":       deviceID,
			"is30HX":         deviceID == 0x2189,
			"is40HX":         deviceID == 0x1F0B,
			"canRetryXP3G":   deviceID == 0x2189 && lastGen2CanRetryXP3G.Load(),
			"gspActive":      gspActive,
			"isGen2":         state.Configured,
			"linkSpeed":      state.Speed,
			"linkWidth":      state.Width,
			"mrrs":           state.MRRS,
			"throughputMBs":  state.ThroughputMBs,
			"observedAt":     state.ObservedAt,
			"driverStrategy": strat,
			"autoHard":       autoHard,
			"retryCount":     cnt,
			"retryInterval":  interval,
			"items":          items,
			"recommendations": map[string]bool{
				"gsp":    needGsp,
				"drv":    needDrv,
				"efi":    needEfi,
				"task":   needTask,
				"fast":   needFast,
				"aspm":   needAspm,
				"perf":   needPerf,
				"defoff": false,
			},
		}
		json.NewEncoder(w).Encode(resp)
	})

	// 4. Unlock Gen2 Now
	api.HandleFunc("POST /api/unlock-now", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		if !tryAcquireOp("Mở khoá PCIe ngay") {
			w.WriteHeader(http.StatusConflict)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.busy")})
			return
		}
		go func() {
			defer releaseOp()
			fmt.Println("[PCIe] Bắt đầu kích hoạt mở khóa Gen2 ngay...")
			gen2Main()
		}()
		json.NewEncoder(w).Encode(map[string]string{"status": "started"})
	})

	// 4b. Force Root Port Retrain (Tự động phát hiện 30HX/40HX & cách ly an toàn)
	api.HandleFunc("POST /api/force-root-gen2", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		if !tryAcquireOp("Ép mở khoá Gen2 qua Root Port") {
			w.WriteHeader(http.StatusConflict)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.busy")})
			return
		}
		go func() {
			defer releaseOp()
			// Nhận diện phần cứng card đồ họa trước khi thao tác
			prof, hasProf := hxcore.FindGPUWithProfile()
			if hasProf {
				fmt.Printf("[PCIe] 🛡️ Tự động nhận diện phần cứng: %s [%s] (DEV_%04X)\n", prof.Name, prof.Family, prof.DeviceID)
				if prof.DeviceID == 0x2189 || prof.Family == "TU116" {
					fmt.Println("[PCIe] 🔒 Kích hoạt ranh giới bảo vệ CMP 30HX:")
					fmt.Println("  [✓] Công cụ chỉ nhắm tới Gen2 (5.0 GT/s) trên CMP 30HX")
					fmt.Println("  [✓] Không áp dụng microcode hay EFI payload của 40HX")
					fmt.Println("  [✓] Tắt toàn bộ reset PnP và Root Link Disable nguy hiểm")
					fmt.Println("  [✓] Nạp chuỗi thanh ghi MMIO TU116ShadowSequence và ép Root Port huấn luyện lại!")
				} else if prof.DeviceID == 0x1F0B || prof.Family == "TU106" {
					fmt.Println("[PCIe] ⚡ Kích hoạt chế độ mở khóa CMP 40HX:")
					fmt.Println("  [✓] Bỏ qua cản trở LNKCAP Gen1 ban đầu")
					fmt.Println("  [✓] Nạp chuỗi thanh ghi MMIO Shadow TU106PL0Sequence chuẩn xác")
					fmt.Println("  [✓] Tối ưu DMA MRRS 512B và ép Root Port huấn luyện lại lên Gen2 x16!")
				}
			} else {
				fmt.Println("[PCIe] ⚡ Bắt đầu Ép Mở Khoá Gen2 qua Root Port (-force-root-gen2)...")
				fmt.Println("[PCIe] Công cụ sẽ quét toàn bộ PCI Bus và tự động kích hoạt bảo vệ theo đúng silicon ID phát hiện được.")
			}
			origArgs := os.Args
			os.Args = append(os.Args, "-force-root-gen2")
			defer func() { os.Args = origArgs }()
			gen2Main()
		}()
		json.NewEncoder(w).Encode(map[string]string{"status": "started"})
	})

	// 4c. Experimental XP3G single-shot retry (CMP 30HX only, explicit confirmation + eligible state required)
	api.HandleFunc("POST /api/exp-xp3g-30hx", func(w http.ResponseWriter, r *http.Request) {
		handleExpXP3G30HX(w, r, expXP3GDeps{
			lang:       installerActiveLang,
			findGPU:    findInstallationGPU,
			isEligible: lastGen2CanRetryXP3G.Load,
			clearRetry: func() { lastGen2CanRetryXP3G.Store(false) },
			acquireOp:  tryAcquireOp,
			releaseOp:  releaseOp,
			runXP3G:    func() { gen2MainWithOptions(true) },
		})
	})

	// 5. Full Install 1-Click
	api.HandleFunc("POST /api/full-install", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		if !tryAcquireOp("Cài đặt toàn bộ") {
			w.WriteHeader(http.StatusConflict)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.busy")})
			return
		}
		go func() {
			defer releaseOp()
			fmt.Println("== Cài đặt toàn bộ tự động (Một chạm) ==")
			install()
		}()
		json.NewEncoder(w).Encode(map[string]string{"status": "started"})
	})

	// 6. Gen2 and Autostart Task
	api.HandleFunc("POST /api/gen2-and-task", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		if !tryAcquireOp("Mở khoá & Cài tự khởi động") {
			w.WriteHeader(http.StatusConflict)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.busy")})
			return
		}
		go func() {
			defer releaseOp()
			fmt.Println("== Mở khoá PCIe và cài đặt tự khởi động ==")
			fmt.Println("[PCIe] Bước 1/2: Mở khoá phiên hiện tại...")
			gen2Main()
			fmt.Println("[PCIe] Bước 2/2: Cài đặt tự khởi động khi đăng nhập Windows...")
			if err := installDrivers(); err != nil {
				fmt.Println("  [Driver] Không thể chuẩn bị:", err)
				return
			}
			fmt.Println("  [Defender] Không tự thay đổi chính sách loại trừ; nếu driver bị chặn, kiểm tra log bảo mật")
			setRunKey()
			if err := setupGen2Task(); err != nil {
				fmt.Println("  [!] Đăng ký tác vụ tự chạy thất bại:", err)
			} else {
				fmt.Println("  [Tự chạy] Đăng ký thành công — Tự động mở khoá PCIe khi đăng nhập")
			}
		}()
		json.NewEncoder(w).Encode(map[string]string{"status": "started"})
	})

	// 7. Install Selected Components
	api.HandleFunc("POST /api/install", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		var sel map[string]bool
		if err := json.NewDecoder(r.Body).Decode(&sel); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		if !tryAcquireOp("Cài đặt thành phần đã chọn") {
			w.WriteHeader(http.StatusConflict)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.busy")})
			return
		}
		go func() {
			defer releaseOp()
			executeInstallSelected(sel)
		}()
		json.NewEncoder(w).Encode(map[string]string{"status": "started"})
	})

	// 8. Save Policy
	api.HandleFunc("POST /api/save-policy", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		var req struct {
			Strategy      int `json:"strategy"`
			AutoHard      int `json:"autoHard"`
			RetryCount    int `json:"retryCount"`
			RetryInterval int `json:"retryInterval"`
		}
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}

		if err := hxcore.SetConfigInt("DriverStrategy", req.Strategy); err != nil {
			http.Error(w, i18n.T(installerActiveLang(), "inst.be.save_policy_err", map[string]any{"error": err}), http.StatusInternalServerError)
			return
		}
		hxcore.SetConfigInt("Gen2AutoHard", req.AutoHard)
		hxcore.SetConfigInt("Gen2RetryCount", req.RetryCount)
		hxcore.SetConfigInt("Gen2RetryIntervalMin", req.RetryInterval)

		fmt.Printf("[Cấu hình] Đã lưu: Chiến lược=%d Gen2AutoHard=%d Thử lại=%d lần / Giãn cách=%d phút\n",
			req.Strategy, req.AutoHard, req.RetryCount, req.RetryInterval)
		json.NewEncoder(w).Encode(map[string]string{"status": "saved"})
	})

	// 9. Riot Games & Vanguard Status Query
	api.HandleFunc("GET /api/riot/status", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		lang := installerActiveLang()
		exePath := findUnlockRiotExe()
		if exePath != "" {
			cmd := exec.Command(exePath, "-lang", lang, "-json-status")
			out, err := cmd.Output()
			if err == nil && len(out) > 0 {
				w.Write(out)
				return
			}
		}

		// Fallback: direct evaluation
		prof, _ := hxcore.FindGPUWithProfile()
		sbOn := hxcore.SecureBootOn()
		isWin11 := isWindows11()
		is40HX := (prof.DeviceID == 0x1F0B || strings.Contains(strings.ToUpper(prof.Name), "40HX"))
		is30HX := (prof.DeviceID == 0x2189 || strings.Contains(strings.ToUpper(prof.Name), "30HX"))

		model := "Unknown"
		if is40HX {
			model = "CMP 40HX"
		} else if is30HX {
			model = "CMP 30HX"
		}

		osName := "Windows 10"
		if isWin11 {
			osName = "Windows 11"
		}
		sbDesc := i18n.T(lang, "aio.be.riot.sb_disabled")
		if sbOn {
			sbDesc = i18n.T(lang, "aio.be.riot.sb_enabled")
		}

		st := RiotStatusJSON{
			Model:                  model,
			IsWin11:                isWin11,
			SecureBootOn:           sbOn,
			CanPlayLeagueOfLegends: true,
			OsDesc:                 osName,
			SecureBootDesc:         sbDesc,
			LoLDesc:                i18n.T(lang, "inst.be.riot.lol_ready"),
		}

		if is40HX {
			st.HasTensorCore = true
			st.GpuDesc = i18n.T(lang, "aio.be.riot.40hx_gpu")
			if !isWin11 {
				st.CanPlayValorant = true
				st.ValorantDesc = i18n.T(lang, "inst.be.riot.val_40_win10")
				st.Recommendation = i18n.T(lang, "inst.be.riot.rec_40_win10")
			} else {
				st.NeedsEFISigning = true
				if sbOn {
					st.CanPlayValorant = true
					st.ValorantDesc = i18n.T(lang, "inst.be.riot.val_40_win11_on")
					st.Recommendation = i18n.T(lang, "inst.be.riot.rec_40_win11_on")
				} else {
					st.CanPlayValorant = false
					st.ValorantDesc = i18n.T(lang, "inst.be.riot.val_40_win11_off")
					st.Recommendation = i18n.T(lang, "inst.be.riot.rec_40_win11_off")
				}
			}
		} else if is30HX {
			st.GpuDesc = i18n.T(lang, "inst.be.riot.gpu_30")
			st.CanPlayValorant = (!isWin11 || sbOn)
			if !isWin11 || sbOn {
				st.ValorantDesc = i18n.T(lang, "inst.be.riot.val_30_ok")
				st.Recommendation = i18n.T(lang, "inst.be.riot.rec_30_ok")
			} else {
				st.ValorantDesc = i18n.T(lang, "inst.be.riot.val_30_sb")
				st.Recommendation = i18n.T(lang, "inst.be.riot.rec_30_sb")
			}
		} else {
			st.GpuDesc = prof.Name
			st.CanPlayValorant = (!isWin11 || sbOn)
			st.ValorantDesc = i18n.T(lang, "inst.be.riot.other_val")
			st.Recommendation = i18n.T(lang, "inst.be.riot.other_rec")
		}

		json.NewEncoder(w).Encode(st)
	})

	// 10. Chuyển người dùng sang giao diện Riot để xác nhận thay đổi bảo mật.
	api.HandleFunc("POST /api/riot/optimize", requireRiotOptimizationConfirmation)

	// 11. Riot EFI Signing (Authenticode)
	api.HandleFunc("POST /api/riot/sign-efi", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		profile, found := findInstallationGPU()
		if !requireFirmwareSigningProfile(w, profile, found) {
			return
		}
		if !tryAcquireOp("Ký chữ ký số EFI cá nhân") {
			w.WriteHeader(http.StatusConflict)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.busy")})
			return
		}
		go func() {
			defer releaseOp()
			fmt.Println("== [UEFI Key] Bắt đầu tự động tạo chứng chỉ và ký Authenticode cho 40HXUNLK.EFI ==")
			exePath := findUnlockRiotExe()
			if exePath != "" {
				cmd := exec.Command(exePath, "-silent", "-auto-sign")
				cmd.Stdout = hub
				cmd.Stderr = hub
				if err := cmd.Run(); err != nil {
					fmt.Fprintf(hub, "[!] Lỗi khi chạy tự động ký EFI: %v\n", err)
				}
			} else {
				fmt.Fprintf(hub, "[!] Không tìm thấy UnlockRiotGame.exe để thực thi ký EFI.\n")
			}
		}()
		json.NewEncoder(w).Encode(map[string]string{"status": "started"})
	})

	// 12. Reboot to BIOS Firmware Setup
	api.HandleFunc("POST /api/riot/reboot-bios", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		fmt.Println("[BIOS] Nhận yêu cầu khởi động lại máy tính vào BIOS Setup...")
		cmd := exec.Command("shutdown", "/r", "/fw", "/t", "2")
		if err := cmd.Run(); err != nil {
			exec.Command("shutdown", "/r", "/t", "2").Run()
		}
		json.NewEncoder(w).Encode(map[string]string{"status": "rebooting"})
	})

	// 13. Launch standalone UnlockRiotGame.exe GUI
	api.HandleFunc("POST /api/riot/launch-gui", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		exePath := findUnlockRiotExe()
		if exePath == "" {
			w.WriteHeader(http.StatusNotFound)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.unlock_riot_missing")})
			return
		}
		cmd := exec.Command(exePath, "-lang", installerActiveLang())
		if err := cmd.Start(); err != nil {
			w.WriteHeader(http.StatusInternalServerError)
			json.NewEncoder(w).Encode(map[string]string{"message": err.Error()})
			return
		}
		json.NewEncoder(w).Encode(map[string]string{"status": "launched"})
	})

	// 14. Launch Classic Walk Go GUI
	api.HandleFunc("POST /api/launch-classic-gui", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		exePath, err := os.Executable()
		if err != nil {
			w.WriteHeader(http.StatusInternalServerError)
			json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(installerActiveLang(), "inst.be.exe_not_found")})
			return
		}
		cmd := exec.Command(exePath, "-gui-classic", "-lang", installerActiveLang())
		if err := cmd.Start(); err != nil {
			w.WriteHeader(http.StatusInternalServerError)
			json.NewEncoder(w).Encode(map[string]string{"message": err.Error()})
			return
		}
		json.NewEncoder(w).Encode(map[string]string{"status": "launched"})
	})

	// Bind to localhost port
	port := 40100
	listener, err := net.Listen("tcp", fmt.Sprintf("127.0.0.1:%d", port))
	if err != nil {
		// Try dynamic port if 40100 is occupied
		listener, err = net.Listen("tcp", "127.0.0.1:0")
		if err != nil {
			fmt.Println("[!] Không thể tạo máy chủ web nội bộ:", err)
			runGUI() // Fallback to walk GUI
			return
		}
	}

	addr := listener.Addr().String()
	url := fmt.Sprintf("http://%s", addr)
	fmt.Printf("\n============================================================\n")
	fmt.Printf(" [✓] CMP Control Center Web UI đang chạy tại: %s\n", url)
	fmt.Printf("     Tự động mở trình duyệt... (Đóng cửa sổ này để thoát)\n")
	fmt.Printf("============================================================\n\n")

	// Auto launch browser
	go func() {
		time.Sleep(400 * time.Millisecond)
		openBrowser(url)
	}()

	registerInstallerDiagRoutes(api)
	server := &http.Server{Handler: legacyWebHandler(addr, api, staticHandler)}
	if err := server.Serve(listener); err != nil && !errors.Is(err, http.ErrServerClosed) {
		fmt.Println("[!] Máy chủ web dừng:", err)
	}
}

type expXP3GDeps struct {
	lang       func() string
	findGPU    func() (hxcore.GPUProfile, bool)
	isEligible func() bool
	clearRetry func()
	acquireOp  func(string) bool
	releaseOp  func()
	runXP3G    func()
}

func handleExpXP3G30HX(w http.ResponseWriter, r *http.Request, deps expXP3GDeps) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	lang := "vi"
	if deps.lang != nil {
		lang = deps.lang()
	}
	var req struct {
		Confirmed bool `json:"confirmed"`
	}
	dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&req); err != nil || !req.Confirmed {
		w.WriteHeader(http.StatusBadRequest)
		_ = json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(lang, "aio.xp3g.confirm_required")})
		return
	}
	var trailing interface{}
	if err := dec.Decode(&trailing); err != io.EOF {
		w.WriteHeader(http.StatusBadRequest)
		_ = json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(lang, "aio.xp3g.confirm_required")})
		return
	}
	if deps.findGPU != nil {
		if prof, ok := deps.findGPU(); !ok || (prof.DeviceID != 0x2189 && prof.Family != "TU116") {
			w.WriteHeader(http.StatusBadRequest)
			_ = json.NewEncoder(w).Encode(map[string]string{"message": "XP3G experimental retry is restricted to CMP 30HX (TU116)."})
			return
		}
	}
	if deps.isEligible == nil || !deps.isEligible() {
		w.WriteHeader(http.StatusConflict)
		_ = json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(lang, "inst.web.xp3g_btn_sub")})
		return
	}
	if !deps.acquireOp("Thử khôi phục XP3G (CMP 30HX)") {
		w.WriteHeader(http.StatusConflict)
		_ = json.NewEncoder(w).Encode(map[string]string{"message": i18n.T(lang, "inst.be.busy")})
		return
	}
	if deps.clearRetry != nil {
		deps.clearRetry()
	}
	go func() {
		defer deps.releaseOp()
		deps.runXP3G()
	}()
	_ = json.NewEncoder(w).Encode(map[string]string{"status": "started"})
}

func openBrowser(url string) {
	cmd := exec.Command("cmd", "/c", "start", "", url)
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	if err := cmd.Start(); err != nil {
		exec.Command("rundll32", "url.dll,FileProtocolHandler", url).Start()
	}
}

type RiotStatusJSON struct {
	Model                  string `json:"model"`
	IsWin11                bool   `json:"isWin11"`
	SecureBootOn           bool   `json:"secureBootOn"`
	HasTensorCore          bool   `json:"hasTensorCore"`
	CanPlayValorant        bool   `json:"canPlayValorant"`
	CanPlayLeagueOfLegends bool   `json:"canPlayLeagueOfLegends"`
	NeedsEFISigning        bool   `json:"needsEFISigning"`
	RecommendedSecureBoot  string `json:"recommendedSecureBoot"`
	GpuDesc                string `json:"gpuDesc"`
	DisplayHostDesc        string `json:"displayHostDesc,omitempty"`
	OsDesc                 string `json:"osDesc"`
	SecureBootDesc         string `json:"secureBootDesc"`
	ValorantDesc           string `json:"valorantDesc"`
	LoLDesc                string `json:"lolDesc"`
	Recommendation         string `json:"recommendation"`
}

func findUnlockRiotExe() string {
	exe, err := os.Executable()
	var dir string
	if err == nil {
		dir = filepath.Dir(exe)
	}
	candidates := []string{
		filepath.Join(dir, "UnlockRiotGame.exe"),
		filepath.Join(dir, "..", "release", "UnlockRiotGame.exe"),
		filepath.Join(dir, "windows-v3.0", "release", "UnlockRiotGame.exe"),
		`D:\ClodeGithub\CMP40HX-Unlock-main\windows-v3.0\release\UnlockRiotGame.exe`,
		"UnlockRiotGame.exe",
	}
	for _, c := range candidates {
		if fi, err := os.Stat(c); err == nil && !fi.IsDir() {
			return c
		}
	}
	return ""
}

func isWindows11() bool {
	k, err := registry.OpenKey(registry.LOCAL_MACHINE, `SOFTWARE\Microsoft\Windows NT\CurrentVersion`, registry.QUERY_VALUE)
	if err != nil {
		return false
	}
	defer k.Close()
	buildStr, _, err := k.GetStringValue("CurrentBuild")
	if err != nil {
		buildStr, _, err = k.GetStringValue("CurrentBuildNumber")
	}
	if err != nil {
		return false
	}
	var b int
	fmt.Sscanf(buildStr, "%d", &b)
	return b >= 22000
}
