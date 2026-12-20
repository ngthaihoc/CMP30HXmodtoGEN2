package main

import (
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

const installerVersion = hxcore.AppVersion

var (
	activeLogPath string
	diagPromptMu  sync.Mutex
	instUILangMu  sync.RWMutex
	instUILang    string
)

func installerActiveLang() string {
	instUILangMu.RLock()
	ui := instUILang
	instUILangMu.RUnlock()
	if ui != "" {
		return ui
	}
	return i18n.ResolveForEntry(instCLILang, "CMP_UI_LANG")
}

func setInstallerUILang(lang string) {
	if code, ok := i18n.ParseLang(lang); ok {
		instUILangMu.Lock()
		instUILang = code
		instUILangMu.Unlock()
	}
}

func isInstallerSilent() bool {
	if hasArg("-silent") || hasArg("-y") {
		return true
	}
	user := strings.ToUpper(strings.TrimSpace(os.Getenv("USERNAME")))
	sessName := strings.ToUpper(strings.TrimSpace(os.Getenv("SESSIONNAME")))
	return user == "SYSTEM" || sessName == "SERVICES"
}

func currentInstallerRunMode() string {
	switch {
	case hasArg("-web"):
		return "web"
	case len(os.Args) > 1 && !hasArg("-gui"):
		return "cli"
	default:
		return "gui"
	}
}

func recordInstallerFailure(runMode, step, statusCode, errorCode, rawErr string, interactive bool) *hxcore.DiagSession {
	if runMode == "" {
		runMode = currentInstallerRunMode()
	}
	sess := hxcore.NewDiagSession("40HXInstaller", installerVersion, runMode)
	if step != "" {
		sess.RecordStep(step)
	}
	if activeLogPath != "" {
		sess.AddLogPath("installer_log", activeLogPath)
	}
	if statusPath := hxcore.Gen2StatusPath(); statusPath != "" {
		if _, err := os.Stat(statusPath); err == nil {
			sess.AddLogPath("gen2_status", statusPath)
		}
	}
	if prof, ok := hxcore.FindGPUWithProfile(); ok {
		sess.DeviceID = fmt.Sprintf("10DE:%04X", prof.DeviceID)
	}
	if _, err := sess.SaveOutcome(1, statusCode, errorCode, rawErr); err != nil {
		fmt.Printf("[CHẨN ĐOÁN] Lưu phiên lỗi thất bại: %v\n", err)
	}
	if !interactive || isInstallerSilent() {
		_ = hxcore.SavePendingFailurePrompt(sess)
		return sess
	}
	if runMode != "web" {
		_ = hxcore.PromptFailureAndHandleMsgBox(sess, installerActiveLang())
	}
	return sess
}

func checkPendingFailurePromptGUI() {
	if isInstallerSilent() {
		return
	}
	diagPromptMu.Lock()
	pending, err := hxcore.ReadPendingFailurePrompt()
	diagPromptMu.Unlock()
	if err != nil || pending == nil {
		return
	}
	_ = hxcore.PromptFailureAndHandleMsgBox(pending, installerActiveLang())
}

func decodeInstJSON(w http.ResponseWriter, r *http.Request, dst any) bool {
	r.Body = http.MaxBytesReader(w, r.Body, 8<<10)
	dec := json.NewDecoder(r.Body)
	dec.DisallowUnknownFields()
	lang := installerActiveLang()
	if err := dec.Decode(dst); err != nil {
		http.Error(w, i18n.T(lang, "inst.be.bad_request"), http.StatusBadRequest)
		return false
	}
	var extra any
	if err := dec.Decode(&extra); err != io.EOF {
		http.Error(w, i18n.T(lang, "inst.be.bad_request"), http.StatusBadRequest)
		return false
	}
	return true
}

func writeInstJSON(w http.ResponseWriter, value any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	_ = json.NewEncoder(w).Encode(value)
}

func validInstSessionID(id string) bool {
	id = strings.TrimSpace(id)
	return id != "" && len(id) <= 128 && !strings.ContainsAny(id, `/\\`) && strings.IndexByte(id, 0) < 0 && !strings.HasSuffix(strings.ToLower(id), ".json")
}

func loadInstFailureSession(id string) (*hxcore.DiagSession, bool) {
	if !validInstSessionID(id) {
		return nil, false
	}
	sess, err := hxcore.LoadDiagSession(id)
	return sess, err == nil && sess.IsFailure()
}

func instDiagPathAllowed(target string) (string, bool) {
	if !filepath.IsAbs(target) {
		return "", false
	}
	resolved, err := filepath.EvalSymlinks(target)
	if err != nil {
		return "", false
	}
	resolved, err = filepath.Abs(resolved)
	if err != nil {
		return "", false
	}
	roots := []string{hxcore.DiagRootDir(), hxcore.LogsRootDir()}
	if bat := hxcore.FindCollectorBat(); bat != "" {
		roots = append(roots, filepath.Join(filepath.Dir(bat), "vga-reports-out"))
	}
	for _, root := range roots {
		root, err = filepath.EvalSymlinks(root)
		if err != nil {
			continue
		}
		root, err = filepath.Abs(root)
		if err != nil {
			continue
		}
		rel, err := filepath.Rel(root, resolved)
		if err == nil && rel != ".." && !strings.HasPrefix(rel, ".."+string(filepath.Separator)) {
			return resolved, true
		}
	}
	return "", false
}

func buildInstPromptPayload(sess *hxcore.DiagSession, preferredLang string) map[string]any {
	if sess == nil || !sess.IsFailure() {
		return nil
	}
	defLang := i18n.ResolveForEntry(preferredLang, "CMP_UI_LANG")
	return map[string]any{
		"sessionId":   sess.SessionID,
		"defaultLang": defLang,
		"texts": map[string]hxcore.FailurePromptText{
			"vi": hxcore.FormatFailurePrompt(sess, "vi"),
			"en": hxcore.FormatFailurePrompt(sess, "en"),
			"zh": hxcore.FormatFailurePrompt(sess, "zh"),
		},
	}
}

func registerInstallerDiagRoutes(api *http.ServeMux) {
	api.HandleFunc("POST /api/default-language", func(w http.ResponseWriter, _ *http.Request) {
		writeInstJSON(w, installerActiveLang())
	})
	api.HandleFunc("POST /api/save-language", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Lang string `json:"lang"`
		}
		if !decodeInstJSON(w, r, &req) {
			return
		}
		code, ok := i18n.ParseLang(req.Lang)
		if !ok {
			http.Error(w, i18n.T(installerActiveLang(), "inst.be.bad_lang"), http.StatusBadRequest)
			return
		}
		if err := i18n.SaveUserLang(code); err != nil {
			writeInstJSON(w, map[string]any{"success": false, "error": err.Error()})
			return
		}
		setInstallerUILang(code)
		writeInstJSON(w, map[string]any{"success": true, "lang": code})
	})
	api.HandleFunc("POST /api/i18n-bundles", func(w http.ResponseWriter, _ *http.Request) {
		writeInstJSON(w, i18n.AllDictionaries())
	})
	api.HandleFunc("POST /api/pending-prompt", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Lang string `json:"lang"`
		}
		if !decodeInstJSON(w, r, &req) {
			return
		}
		sess, err := hxcore.ReadPendingFailurePrompt()
		if err != nil || sess == nil || !sess.IsFailure() {
			writeInstJSON(w, nil)
			return
		}
		writeInstJSON(w, buildInstPromptPayload(sess, req.Lang))
	})
	api.HandleFunc("POST /api/dismiss-pending-prompt", func(w http.ResponseWriter, _ *http.Request) {
		if err := hxcore.ClearPendingFailurePrompt(); err != nil {
			writeInstJSON(w, map[string]any{"success": false, "error": i18n.T(installerActiveLang(), "inst.be.dismiss_err")})
			return
		}
		writeInstJSON(w, map[string]bool{"success": true})
	})
	api.HandleFunc("POST /api/failure-prompt", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			SessionID string `json:"sessionId"`
			Lang      string `json:"lang"`
		}
		if !decodeInstJSON(w, r, &req) {
			return
		}
		sess, ok := loadInstFailureSession(req.SessionID)
		if !ok {
			http.Error(w, "Phiên chẩn đoán không hợp lệ.", http.StatusBadRequest)
			return
		}
		writeInstJSON(w, buildInstPromptPayload(sess, req.Lang))
	})
	api.HandleFunc("POST /api/failure-action", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			SessionID   string `json:"sessionId"`
			Action      string `json:"action"`
			Lang        string `json:"lang"`
			PendingPath string `json:"pendingPath"`
		}
		if !decodeInstJSON(w, r, &req) {
			return
		}
		sess, ok := loadInstFailureSession(req.SessionID)
		if !ok {
			http.Error(w, "Phiên chẩn đoán không hợp lệ.", http.StatusBadRequest)
			return
		}
		_ = hxcore.ClearPendingFailurePrompt()
		action := strings.ToLower(strings.TrimSpace(req.Action))
		pendingPath := strings.TrimSpace(req.PendingPath)
		switch action {
		case "send", "save", "skip":
			if pendingPath != "" {
				http.Error(w, "Lựa chọn báo cáo không hợp lệ.", http.StatusBadRequest)
				return
			}
			writeInstJSON(w, hxcore.RunCollectorForFailure(sess, action, req.Lang, ""))
		case "resend":
			resolvedPending, ok := instDiagPathAllowed(pendingPath)
			if !ok || !strings.HasSuffix(strings.ToLower(filepath.Base(resolvedPending)), ".pending.json") {
				http.Error(w, "Lựa chọn báo cáo không hợp lệ.", http.StatusBadRequest)
				return
			}
			writeInstJSON(w, hxcore.RunCollectorForFailure(sess, action, req.Lang, resolvedPending))
		default:
			http.Error(w, "Lựa chọn báo cáo không hợp lệ.", http.StatusBadRequest)
		}
	})
	api.HandleFunc("POST /api/open-path", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Path string `json:"path"`
		}
		if !decodeInstJSON(w, r, &req) {
			return
		}
		target, ok := instDiagPathAllowed(strings.TrimSpace(req.Path))
		if !ok {
			http.Error(w, "Chỉ có thể mở tệp hoặc thư mục chẩn đoán đã lưu.", http.StatusBadRequest)
			return
		}
		if err := hxcore.OpenSavedFolder(target); err != nil {
			writeInstJSON(w, map[string]any{"success": false, "error": "Không thể mở đường dẫn chẩn đoán."})
			return
		}
		writeInstJSON(w, map[string]bool{"success": true})
	})
}
