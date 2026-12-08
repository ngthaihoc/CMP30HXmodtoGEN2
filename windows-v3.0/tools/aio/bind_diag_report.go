package main

import (
	"fmt"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

// FailurePromptPayload đóng gói thông tin phiên lỗi và bản dịch 3 ngôn ngữ cho giao diện AIO/Web.
type FailurePromptPayload struct {
	SessionID   string                             `json:"sessionId"`
	ToolName    string                             `json:"toolName"`
	ToolVersion string                             `json:"toolVersion"`
	RunMode     string                             `json:"runMode"`
	FailedStep  string                             `json:"failedStep"`
	StatusCode  string                             `json:"statusCode"`
	ErrorCode   string                             `json:"errorCode"`
	RawError    string                             `json:"rawError"`
	DefaultLang string                             `json:"defaultLang"`
	Texts       map[string]hxcore.FailurePromptText `json:"texts"`
}

func buildFailurePromptPayload(s *hxcore.DiagSession, preferredLang string) *FailurePromptPayload {
	if s == nil || !s.IsFailure() {
		return nil
	}
	defLang := i18n.ResolveForEntry(preferredLang, "CMP_UI_LANG")
	return &FailurePromptPayload{
		SessionID:   s.SessionID,
		ToolName:    s.ToolName,
		ToolVersion: s.ToolVersion,
		RunMode:     s.RunMode,
		FailedStep:  s.LastStep,
		StatusCode:  s.StatusCode,
		ErrorCode:   s.ErrorCode,
		RawError:    s.RawError,
		DefaultLang: defLang,
		Texts: map[string]hxcore.FailurePromptText{
			"vi": hxcore.FormatFailurePrompt(s, "vi"),
			"en": hxcore.FormatFailurePrompt(s, "en"),
			"zh": hxcore.FormatFailurePrompt(s, "zh"),
		},
	}
}

// GetDefaultLanguage trả về ngôn ngữ mặc định (vi, en hoặc zh).
func (a *App) GetDefaultLanguage() string {
	return a.activeLang()
}

// SaveLanguagePreference lưu lựa chọn ngôn ngữ tường minh của người dùng vào lang.txt.
func (a *App) SaveLanguagePreference(lang string) (string, error) {
	code, ok := i18n.ParseLang(lang)
	if !ok {
		return "", fmt.Errorf("%s", a.tr("aio.be.invalid_lang", map[string]any{"lang": lang}))
	}
	if err := i18n.SaveUserLang(code); err != nil {
		return "", err
	}
	a.setUILang(code)
	return code, nil
}

// GetI18nBundles trả về bộ từ điển vi/en/zh nhúng cho giao diện Web.
func (a *App) GetI18nBundles() map[string]map[string]string {
	return i18n.AllDictionaries()
}

// GetPendingFailurePrompt kiểm tra xem có lỗi nền (SYSTEM / silent) đang chờ hỏi người dùng hay không.
func (a *App) GetPendingFailurePrompt(lang string) *FailurePromptPayload {
	sess, err := hxcore.ReadPendingFailurePrompt()
	if err != nil || sess == nil {
		return nil
	}
	return buildFailurePromptPayload(sess, lang)
}

// DismissPendingFailurePrompt xóa trạng thái chờ hỏi lỗi nền (tương đương Bỏ qua, 0 kết nối mạng).
func (a *App) DismissPendingFailurePrompt() error {
	return hxcore.ClearPendingFailurePrompt()
}

// GetFailurePromptBySession dựng dữ liệu hỏi 3 ngôn ngữ cho một phiên lỗi cụ thể.
func (a *App) GetFailurePromptBySession(sessionID, lang string) *FailurePromptPayload {
	var sess *hxcore.DiagSession
	if sessionID != "" {
		sess, _ = hxcore.LoadDiagSession(sessionID)
	}
	if sess == nil {
		a.diagMu.Lock()
		sess = a.lastFailure
		a.diagMu.Unlock()
	}
	if sess == nil {
		sess, _ = hxcore.LoadLatestDiagSession()
	}
	return buildFailurePromptPayload(sess, lang)
}

// HandleFailureReportAction thực thi lựa chọn của người dùng (send | save | skip | resend) cho đúng 1 báo cáo.
func (a *App) HandleFailureReportAction(sessionID, action, lang, pendingPath string) *hxcore.CollectorExecResult {
	_ = hxcore.ClearPendingFailurePrompt()
	var sess *hxcore.DiagSession
	if sessionID != "" {
		sess, _ = hxcore.LoadDiagSession(sessionID)
	}
	if sess == nil {
		a.diagMu.Lock()
		sess = a.lastFailure
		a.diagMu.Unlock()
	}
	if sess == nil {
		sess, _ = hxcore.LoadLatestDiagSession()
	}
	res := hxcore.RunCollectorForFailure(sess, action, lang, pendingPath)
	if res != nil {
		_, body, _ := hxcore.FormatCollectorOutcome(res, sess, lang)
		if body != "" {
			a.Log("[VGA-REPORT] " + body)
		}
	}
	return res
}

// OpenDiagnosticPath mở thư mục chứa tệp ZIP hoặc log trên Windows Explorer.
func (a *App) OpenDiagnosticPath(targetPath string) error {
	return hxcore.OpenSavedFolder(targetPath)
}
