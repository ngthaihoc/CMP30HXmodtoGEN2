package main

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"path/filepath"
	"strings"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

func decodeFallbackJSON(w http.ResponseWriter, r *http.Request, dst any) bool {
	return decodeFallbackJSONForApp(nil, w, r, dst)
}

func decodeFallbackJSONForApp(app *App, w http.ResponseWriter, r *http.Request, dst any) bool {
	lang := fallbackLang(app)
	r.Body = http.MaxBytesReader(w, r.Body, 8<<10)
	dec := json.NewDecoder(r.Body)
	dec.DisallowUnknownFields()
	if err := dec.Decode(dst); err != nil {
		http.Error(w, i18n.T(lang, "aio.be.http.bad_request"), http.StatusBadRequest)
		return false
	}
	var extra any
	if err := dec.Decode(&extra); err != io.EOF {
		http.Error(w, i18n.T(lang, "aio.be.http.bad_request"), http.StatusBadRequest)
		return false
	}
	return true
}

func fallbackJSON(w http.ResponseWriter, value any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	_ = json.NewEncoder(w).Encode(value)
}

func validFailureSessionID(id string) bool {
	id = strings.TrimSpace(id)
	return id != "" && len(id) <= 128 && !strings.ContainsAny(id, `/\\`) && strings.IndexByte(id, 0) < 0 && !strings.HasSuffix(strings.ToLower(id), ".json")
}

func loadFallbackFailureSession(id string) (*hxcore.DiagSession, bool) {
	if !validFailureSessionID(id) {
		return nil, false
	}
	sess, err := hxcore.LoadDiagSession(id)
	return sess, err == nil && sess.IsFailure()
}

func diagnosticPath(target string) (string, bool) {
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

func registerFallbackDiagnosticRoutes(mux *http.ServeMux, app *App) {
	mux.HandleFunc("/api/default-language", func(w http.ResponseWriter, _ *http.Request) {
		fallbackJSON(w, app.GetDefaultLanguage())
	})
	mux.HandleFunc("/api/save-language", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Lang string `json:"lang"`
		}
		if !decodeFallbackJSONForApp(app, w, r, &req) {
			return
		}
		code, err := app.SaveLanguagePreference(req.Lang)
		if err != nil {
			http.Error(w, app.tr("aio.be.http.bad_lang"), http.StatusBadRequest)
			return
		}
		fallbackJSON(w, map[string]any{"success": true, "lang": code})
	})
	mux.HandleFunc("/api/i18n-bundles", func(w http.ResponseWriter, _ *http.Request) {
		fallbackJSON(w, app.GetI18nBundles())
	})
	mux.HandleFunc("/api/pending-prompt", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Lang string `json:"lang"`
		}
		if !decodeFallbackJSONForApp(app, w, r, &req) {
			return
		}
		fallbackJSON(w, app.GetPendingFailurePrompt(req.Lang))
	})
	mux.HandleFunc("/api/dismiss-pending-prompt", func(w http.ResponseWriter, _ *http.Request) {
		if err := app.DismissPendingFailurePrompt(); err != nil {
			fallbackJSON(w, map[string]any{"success": false, "error": app.tr("aio.be.http.dismiss_err")})
			return
		}
		fallbackJSON(w, map[string]bool{"success": true})
	})
	mux.HandleFunc("/api/failure-prompt", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			SessionID string `json:"sessionId"`
			Lang      string `json:"lang"`
		}
		if !decodeFallbackJSONForApp(app, w, r, &req) {
			return
		}
		if _, ok := loadFallbackFailureSession(req.SessionID); !ok {
			http.Error(w, app.tr("aio.be.http.bad_session"), http.StatusBadRequest)
			return
		}
		fallbackJSON(w, app.GetFailurePromptBySession(req.SessionID, req.Lang))
	})
	mux.HandleFunc("/api/failure-action", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			SessionID   string `json:"sessionId"`
			Action      string `json:"action"`
			Lang        string `json:"lang"`
			PendingPath string `json:"pendingPath"`
		}
		if !decodeFallbackJSONForApp(app, w, r, &req) {
			return
		}
		if _, ok := loadFallbackFailureSession(req.SessionID); !ok {
			http.Error(w, app.tr("aio.be.http.bad_session"), http.StatusBadRequest)
			return
		}
		action := strings.ToLower(strings.TrimSpace(req.Action))
		pendingPath := strings.TrimSpace(req.PendingPath)
		switch action {
		case "send", "save", "skip":
			if pendingPath != "" {
				http.Error(w, app.tr("aio.be.http.bad_action"), http.StatusBadRequest)
				return
			}
			fallbackJSON(w, app.HandleFailureReportAction(req.SessionID, action, req.Lang, ""))
		case "resend":
			resolvedPending, ok := diagnosticPath(pendingPath)
			if !ok || !strings.HasSuffix(strings.ToLower(filepath.Base(resolvedPending)), ".pending.json") {
				http.Error(w, app.tr("aio.be.http.bad_action"), http.StatusBadRequest)
				return
			}
			fallbackJSON(w, app.HandleFailureReportAction(req.SessionID, action, req.Lang, resolvedPending))
		default:
			http.Error(w, app.tr("aio.be.http.bad_action"), http.StatusBadRequest)
		}
	})
	mux.HandleFunc("/api/open-path", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Path string `json:"path"`
		}
		if !decodeFallbackJSONForApp(app, w, r, &req) {
			return
		}
		target, ok := diagnosticPath(strings.TrimSpace(req.Path))
		if !ok {
			http.Error(w, app.tr("aio.be.http.bad_path"), http.StatusBadRequest)
			return
		}
		if err := app.OpenDiagnosticPath(target); err != nil {
			fallbackJSON(w, map[string]any{"success": false, "error": app.tr("aio.be.http.open_err")})
			return
		}
		fallbackJSON(w, map[string]bool{"success": true})
	})
	registerFallbackUpdateRoutes(mux, app)
}

func registerFallbackUpdateRoutes(mux *http.ServeMux, app *App) {
	mux.HandleFunc("/api/check-update", func(w http.ResponseWriter, _ *http.Request) {
		fallbackJSON(w, app.CheckForUpdate())
	})
	mux.HandleFunc("/api/dismiss-update", func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Tag string `json:"tag"`
		}
		if !decodeFallbackJSONForApp(app, w, r, &req) {
			return
		}
		if err := app.DismissUpdateNotification(req.Tag); err != nil {
			if errors.Is(err, errInvalidDismissTag) {
				http.Error(w, app.tr("aio.be.http.bad_request"), http.StatusBadRequest)
				return
			}
			http.Error(w, app.tr("aio.be.http.dismiss_err"), http.StatusInternalServerError)
			return
		}
		fallbackJSON(w, map[string]bool{"success": true})
	})
}

