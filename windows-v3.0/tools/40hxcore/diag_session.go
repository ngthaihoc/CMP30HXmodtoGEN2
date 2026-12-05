package hxcore

import (
	"crypto/rand"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
	"syscall"
	"time"
)

// DiagSession lưu bằng chứng của một phiên thực thi (GUI/Web/CLI/Batch/SYSTEM).
type DiagSession struct {
	SessionID   string            `json:"session_id"`
	StartedUTC  string            `json:"started_utc"`
	FinishedUTC string            `json:"finished_utc"`
	ToolName    string            `json:"tool_name"`
	ToolVersion string            `json:"tool_version"`
	RunMode     string            `json:"run_mode"`
	DeviceID    string            `json:"device_id,omitempty"`
	LastStep    string            `json:"last_step"`
	ExitCode    int               `json:"exit_code"`
	StatusCode  string            `json:"status_code"`
	ErrorCode   string            `json:"error_code"`
	RawError    string            `json:"raw_error,omitempty"`
	LogPaths    map[string]string `json:"log_paths,omitempty"`
	SessionFile string            `json:"session_file,omitempty"`
}

// FailurePromptText chứa toàn bộ chuỗi hiển thị cho hộp thoại hỏi người dùng (vi/en/zh).
type FailurePromptText struct {
	Lang            string `json:"lang"`
	Title           string `json:"title"`
	Summary         string `json:"summary"`
	Body            string `json:"body"`
	Disclosure      string `json:"disclosure"`
	SendLabel       string `json:"sendLabel"`
	SaveLabel       string `json:"saveLabel"`
	SkipLabel       string `json:"skipLabel"`
	RetryLabel      string `json:"retryLabel"`
	OpenFolderLabel string `json:"openFolderLabel"`
}

// CollectorExecResult phản ánh kết quả chạy Collect_VGA_Report.bat cho phiên lỗi.
type CollectorExecResult struct {
	Action       string   `json:"action"`
	Status       string   `json:"status"`
	ReportID     string   `json:"report_id,omitempty"`
	IssueURL     string   `json:"issue_url,omitempty"`
	ZipPath      string   `json:"zip_path,omitempty"`
	ZipOk        bool     `json:"zip_ok"`
	ZipError     string   `json:"zip_error,omitempty"`
	JsonPath     string   `json:"json_path,omitempty"`
	SummaryPath  string   `json:"summary_path,omitempty"`
	ManifestPath string   `json:"manifest_path,omitempty"`
	PendingPath  string   `json:"pending_path,omitempty"`
	SavedFiles   []string `json:"saved_files,omitempty"`
	Error        string   `json:"error,omitempty"`
}

var (
	// CollectorRunnerHook cho phép unit test giả lập việc chạy Collect_VGA_Report.bat.
	CollectorRunnerHook func(sess *DiagSession, action, lang, pendingPath string) *CollectorExecResult
	// OpenFolderHook cho phép unit test chặn thao tác mở Explorer.
	OpenFolderHook func(targetPath string) error

	procGetUserDefaultUILanguage = syscall.NewLazyDLL("kernel32.dll").NewProc("GetUserDefaultUILanguage")
)

func newSessionUUID() string {
	var b [16]byte
	if _, err := rand.Read(b[:]); err != nil {
		now := time.Now().UTC().UnixNano()
		return fmt.Sprintf("%08x-0000-4000-8000-%012x", uint32(now>>32), uint64(now)&0xFFFFFFFFFFFF)
	}
	b[6] = (b[6] & 0x0f) | 0x40
	b[8] = (b[8] & 0x3f) | 0x80
	return fmt.Sprintf("%08x-%04x-%04x-%04x-%012x",
		b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}

// DiagRootDir trả về thư mục lưu phiên chẩn đoán (%ProgramData%\40HXUnlock\diagnostics hoặc fallback).
func DiagRootDir() string {
	if env := strings.TrimSpace(os.Getenv("CMP_DIAG_ROOT")); env != "" {
		_ = os.MkdirAll(env, 0o755)
		return env
	}
	pd := os.Getenv("ProgramData")
	if pd == "" {
		pd = `C:\ProgramData`
	}
	cand := filepath.Join(pd, "40HXUnlock", "diagnostics")
	if err := os.MkdirAll(cand, 0o755); err == nil {
		probe := filepath.Join(cand, ".write_probe_"+newSessionUUID())
		if f, werr := os.Create(probe); werr == nil {
			_ = f.Close()
			_ = os.Remove(probe)
			return cand
		}
	}
	localBase, err := os.UserCacheDir()
	if err != nil || localBase == "" {
		localBase = os.TempDir()
	}
	fallback := filepath.Join(localBase, "40HXUnlock", "diagnostics")
	_ = os.MkdirAll(fallback, 0o755)
	return fallback
}

// LogsRootDir trả về thư mục lưu nhật ký cục bộ của công cụ.
func LogsRootDir() string {
	if env := strings.TrimSpace(os.Getenv("CMP_LOGS_ROOT")); env != "" {
		_ = os.MkdirAll(env, 0o755)
		return env
	}
	pd := os.Getenv("ProgramData")
	if pd == "" {
		pd = `C:\ProgramData`
	}
	cand := filepath.Join(pd, "40HXUnlock", "logs")
	if err := os.MkdirAll(cand, 0o755); err == nil {
		probe := filepath.Join(cand, ".write_probe_"+newSessionUUID())
		if f, werr := os.Create(probe); werr == nil {
			_ = f.Close()
			_ = os.Remove(probe)
			return cand
		}
	}
	localBase, err := os.UserCacheDir()
	if err != nil || localBase == "" {
		localBase = os.TempDir()
	}
	fallback := filepath.Join(localBase, "40HXUnlock", "logs")
	_ = os.MkdirAll(fallback, 0o755)
	return fallback
}

// RotateAndOpenLog giữ lại bản sao phiên trước (<path>.prev) trước khi tạo tệp log mới.
func RotateAndOpenLog(path string) (*os.File, string, error) {
	absPath, err := filepath.Abs(path)
	if err == nil {
		path = absPath
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return nil, "", err
	}
	prevPath := ""
	if fi, statErr := os.Stat(path); statErr == nil && !fi.IsDir() && fi.Size() > 0 {
		candPrev := path + ".prev"
		_ = os.Remove(candPrev)
		if renErr := os.Rename(path, candPrev); renErr == nil {
			prevPath = candPrev
		} else if raw, readErr := os.ReadFile(path); readErr == nil {
			if wErr := os.WriteFile(candPrev, raw, 0o644); wErr == nil {
				prevPath = candPrev
			}
		}
	}
	f, err := os.Create(path)
	if err != nil {
		return nil, prevPath, err
	}
	return f, prevPath, nil
}

// ClassifyDriverErrorCode phân loại lỗi phiên driver thành mã chẩn đoán cụ thể.
func ClassifyDriverErrorCode(raw string) string {
	low := strings.ToLower(strings.TrimSpace(raw))
	switch {
	case low == "":
		return "DRIVER_SESSION_FAILED"
	case strings.Contains(low, "mmio_unavailable"):
		return "MMIO_UNAVAILABLE"
	case strings.Contains(low, "lnkctl2_write_failed"):
		return "LNKCTL2_WRITE_FAILED"
	case strings.Contains(low, "root_port_not_found"):
		return "ROOT_PORT_NOT_FOUND"
	case strings.Contains(low, "root_port_cap_missing"):
		return "ROOT_PORT_CAP_MISSING"
	case strings.Contains(low, "retrain_failed"):
		return "RETRAIN_FAILED"
	case strings.Contains(low, "hvci") || strings.Contains(low, "deviceguard") || strings.Contains(low, "1275"):
		return "HVCI_DRIVER_BLOCKED"
	case strings.Contains(low, "access_denied") || strings.Contains(low, "access is denied") ||
		strings.Contains(low, "error 5") || strings.Contains(low, "lỗi 5") ||
		strings.Contains(low, "577") || strings.Contains(low, "blocked"):
		return "ACCESS_DENIED_OR_DRIVER_BLOCKED"
	case strings.Contains(low, "1072"):
		return "SERVICE_MARKED_FOR_DELETE"
	case strings.Contains(low, "throttlestop"):
		return "THROTTLESTOP_DRIVER_FAILED"
	case strings.Contains(low, "winring0"):
		return "WINRING0_DRIVER_FAILED"
	default:
		return "DRIVER_SESSION_FAILED"
	}
}

// NewDiagSession khởi tạo phiên ghi nhận bằng chứng mới.
func NewDiagSession(toolName, toolVersion, runMode string) *DiagSession {
	mode := strings.ToLower(strings.TrimSpace(runMode))
	switch mode {
	case "gui", "web", "cli", "batch", "system":
	default:
		mode = "cli"
	}
	return &DiagSession{
		SessionID:   newSessionUUID(),
		StartedUTC:  time.Now().UTC().Format("2006-01-02T15:04:05Z"),
		ToolName:    toolName,
		ToolVersion: toolVersion,
		RunMode:     mode,
		LastStep:    "init",
		LogPaths:    make(map[string]string),
	}
}

// RecordStep cập nhật bước cuối cùng đang thực thi.
func (s *DiagSession) RecordStep(step string) {
	if s == nil || strings.TrimSpace(step) == "" {
		return
	}
	s.LastStep = strings.TrimSpace(step)
}

// AddLogPath ghi nhận đường dẫn tệp log thực tế thuộc phiên hiện tại.
func (s *DiagSession) AddLogPath(key, path string) {
	if s == nil || strings.TrimSpace(key) == "" || strings.TrimSpace(path) == "" {
		return
	}
	if s.LogPaths == nil {
		s.LogPaths = make(map[string]string)
	}
	if abs, err := filepath.Abs(path); err == nil {
		path = abs
	}
	s.LogPaths[key] = path
}

// IsFailure cho biết phiên chạy kết thúc ở trạng thái lỗi cần hỗ trợ.
func (s *DiagSession) IsFailure() bool {
	if s == nil {
		return false
	}
	if s.ExitCode != 0 {
		return true
	}
	sc := strings.ToUpper(strings.TrimSpace(s.StatusCode))
	return sc != "" && sc != string(StatusGen2Success) && sc != string(StatusGen2Skipped) && sc != "OK" && sc != "UNINSTALLED"
}

// SaveOutcome lưu bằng chứng phiên ra đĩa trước khi hiển thị bất kỳ hộp thoại nào.
func (s *DiagSession) SaveOutcome(exitCode int, statusCode, errorCode, rawError string) (string, error) {
	if s == nil {
		return "", fmt.Errorf("nil DiagSession")
	}
	s.FinishedUTC = time.Now().UTC().Format("2006-01-02T15:04:05Z")
	s.ExitCode = exitCode
	if strings.TrimSpace(statusCode) != "" {
		s.StatusCode = strings.TrimSpace(statusCode)
	} else if exitCode == 0 {
		s.StatusCode = string(StatusGen2Success)
	} else {
		s.StatusCode = "FAILED"
	}
	if strings.TrimSpace(errorCode) != "" {
		s.ErrorCode = strings.TrimSpace(errorCode)
	} else if exitCode != 0 {
		s.ErrorCode = "EXECUTION_FAILED"
	} else {
		s.ErrorCode = "NONE"
	}
	s.RawError = strings.TrimSpace(rawError)

	// Ghi nhận thêm đường dẫn trạng thái nếu tồn tại trên máy
	gen2Path := Gen2StatusPath()
	if _, err := os.Stat(gen2Path); err == nil {
		s.AddLogPath("gen2_status", gen2Path)
	}
	batchPath := filepath.Join(filepath.Dir(gen2Path), "cmp30hx_batch_status.txt")
	if _, err := os.Stat(batchPath); err == nil {
		s.AddLogPath("batch_status", batchPath)
	}

	root := DiagRootDir()
	sessDir := filepath.Join(root, "sessions")
	if err := os.MkdirAll(sessDir, 0o755); err != nil {
		return "", err
	}
	sessFile := filepath.Join(sessDir, s.SessionID+".json")
	s.SessionFile = sessFile

	data, err := json.MarshalIndent(s, "", "  ")
	if err != nil {
		return "", err
	}
	if err := os.WriteFile(sessFile, data, 0o644); err != nil {
		return "", err
	}
	_ = os.WriteFile(filepath.Join(root, "latest_session.json"), data, 0o644)

	// Chế độ nền (SYSTEM) chỉ lưu pending_prompt để hỏi ở lần mở GUI tiếp theo, tuyệt đối không tự gửi.
	if s.IsFailure() && s.RunMode == "system" {
		_ = SavePendingFailurePrompt(s)
	}
	return sessFile, nil
}

// SavePendingFailurePrompt đánh dấu lỗi nền để hỏi người dùng ở lần mở giao diện tiếp theo.
func SavePendingFailurePrompt(s *DiagSession) error {
	if s == nil {
		return nil
	}
	root := DiagRootDir()
	if err := os.MkdirAll(root, 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(s, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(filepath.Join(root, "pending_prompt.json"), data, 0o644)
}

func candidateDiagRoots() []string {
	var roots []string
	seen := map[string]bool{}
	add := func(p string) {
		if p == "" {
			return
		}
		clean := filepath.Clean(p)
		key := strings.ToLower(clean)
		if !seen[key] {
			seen[key] = true
			roots = append(roots, clean)
		}
	}
	if env := strings.TrimSpace(os.Getenv("CMP_DIAG_ROOT")); env != "" {
		add(env)
		return roots
	}
	pd := os.Getenv("ProgramData")
	if pd == "" {
		pd = `C:\ProgramData`
	}
	add(filepath.Join(pd, "40HXUnlock", "diagnostics"))
	if localBase, err := os.UserCacheDir(); err == nil && localBase != "" {
		add(filepath.Join(localBase, "40HXUnlock", "diagnostics"))
	}
	return roots
}

// LoadDiagSession đọc phiên lỗi từ đường dẫn tệp hoặc session_id.
func LoadDiagSession(pathOrID string) (*DiagSession, error) {
	target := strings.TrimSpace(pathOrID)
	if target == "" {
		return nil, fmt.Errorf("empty session reference")
	}
	var candidates []string
	if strings.HasSuffix(strings.ToLower(target), ".json") || strings.ContainsAny(target, `\/`) {
		candidates = append(candidates, target)
	} else {
		for _, root := range candidateDiagRoots() {
			candidates = append(candidates, filepath.Join(root, "sessions", target+".json"))
		}
	}
	for _, c := range candidates {
		b, err := os.ReadFile(c)
		if err != nil {
			continue
		}
		var sess DiagSession
		if err := json.Unmarshal(b, &sess); err != nil {
			return nil, err
		}
		if sess.SessionFile == "" {
			sess.SessionFile = c
		}
		return &sess, nil
	}
	return nil, os.ErrNotExist
}

// LoadLatestDiagSession đọc phiên thực thi gần nhất.
func LoadLatestDiagSession() (*DiagSession, error) {
	for _, root := range candidateDiagRoots() {
		p := filepath.Join(root, "latest_session.json")
		b, err := os.ReadFile(p)
		if err != nil {
			continue
		}
		var sess DiagSession
		if err := json.Unmarshal(b, &sess); err != nil {
			return nil, err
		}
		return &sess, nil
	}
	return nil, os.ErrNotExist
}

// ReadPendingFailurePrompt đọc lỗi chạy nền chưa hỏi người dùng (nếu có).
func ReadPendingFailurePrompt() (*DiagSession, error) {
	for _, root := range candidateDiagRoots() {
		p := filepath.Join(root, "pending_prompt.json")
		b, err := os.ReadFile(p)
		if err != nil {
			continue
		}
		var sess DiagSession
		if err := json.Unmarshal(b, &sess); err != nil {
			return nil, err
		}
		return &sess, nil
	}
	return nil, nil
}

// ClearPendingFailurePrompt xóa cờ chờ hỏi sau khi người dùng đã phản hồi hoặc bỏ qua.
func ClearPendingFailurePrompt() error {
	for _, root := range candidateDiagRoots() {
		p := filepath.Join(root, "pending_prompt.json")
		if err := os.Remove(p); err != nil && !os.IsNotExist(err) {
			return err
		}
	}
	return nil
}

// NormalizeLang chuẩn hóa mã ngôn ngữ về vi, en hoặc zh.
func NormalizeLang(lang string) string {
	l := strings.ToLower(strings.TrimSpace(lang))
	switch {
	case strings.HasPrefix(l, "en"):
		return "en"
	case strings.HasPrefix(l, "zh"), l == "cn", l == "chs", l == "cht", strings.Contains(l, "china"):
		return "zh"
	case strings.HasPrefix(l, "vi"), l == "vn":
		return "vi"
	default:
		return "vi"
	}
}

// DetectSystemLanguage nhận diện ngôn ngữ giao diện hệ thống (ưu tiên CMP_UI_LANG, mặc định vi).
func DetectSystemLanguage() string {
	if env := strings.TrimSpace(os.Getenv("CMP_UI_LANG")); env != "" {
		return NormalizeLang(env)
	}
	r, _, _ := procGetUserDefaultUILanguage.Call()
	primary := uint16(r) & 0x3ff
	switch primary {
	case 0x04: // LANG_CHINESE
		return "zh"
	case 0x09: // LANG_ENGLISH
		return "en"
	case 0x2a: // LANG_VIETNAMESE
		return "vi"
	default:
		return "vi"
	}
}

// FormatFailurePrompt tạo nội dung hỏi người dùng 3 lựa chọn bằng tiếng Việt, Anh hoặc Trung.
func FormatFailurePrompt(s *DiagSession, lang string) FailurePromptText {
	norm := NormalizeLang(lang)
	step := "unknown"
	statusCode := "FAILED"
	errCode := "UNKNOWN"
	rawErr := ""
	if s != nil {
		if s.LastStep != "" {
			step = s.LastStep
		}
		if s.StatusCode != "" {
			statusCode = s.StatusCode
		}
		if s.ErrorCode != "" {
			errCode = s.ErrorCode
		}
		rawErr = s.RawError
	}
	codeSummary := statusCode
	if errCode != "" && errCode != "NONE" && errCode != statusCode {
		codeSummary = fmt.Sprintf("%s / %s", statusCode, errCode)
	}

	switch norm {
	case "en":
		summary := fmt.Sprintf("Operation failed (%s) at step '%s'.", codeSummary, step)
		disclosure := "Destination: public GitHub Issue on ngthaihoc/CMP30HXmodtoGEN2 (via Worker).\n" +
			"Publicly visible data: VGA/PCIe specs, failed step, error code, and PII-redacted log excerpts. The full diagnostic ZIP stays local on your PC."
		detail := ""
		if rawErr != "" {
			detail = fmt.Sprintf("\nOriginal error: %s\n", rawErr)
		}
		body := fmt.Sprintf("%s%s\nWould you like to submit a VGA diagnostic report with error details to a public GitHub Issue so the author can investigate?\n\n%s\n\n"+
			"• [Yes] Send error report (one-time consent for this report)\n"+
			"• [No] Save locally only (100%% offline ZIP)\n"+
			"• [Cancel / Close] Skip (0 network requests)",
			summary, detail, disclosure)
		return FailurePromptText{
			Lang:            "en",
			Title:           "CMP Diagnostic & Error Report",
			Summary:         summary,
			Body:            body,
			Disclosure:      disclosure,
			SendLabel:       "Send error report",
			SaveLabel:       "Save locally only",
			SkipLabel:       "Skip",
			RetryLabel:      "Retry sending same report",
			OpenFolderLabel: "Open saved folder",
		}
	case "zh":
		summary := fmt.Sprintf("操作在步骤“%s”失败（%s）。", step, codeSummary)
		disclosure := "接收位置：公开 GitHub Issue（ngthaihoc/CMP30HXmodtoGEN2，经由开源 Worker 提交）。\n" +
			"公开内容：VGA/PCIe 参数、失败步骤、错误代码及已脱敏的日志片段；完整诊断 ZIP 仅保存在本机。"
		detail := ""
		if rawErr != "" {
			detail = fmt.Sprintf("\n原始错误：%s\n", rawErr)
		}
		body := fmt.Sprintf("%s%s\n是否将 VGA 诊断报告连同错误详情发送至公开 GitHub Issue 供作者排查？\n\n%s\n\n"+
			"• [是 / Yes] 发送错误报告（仅对本次报告生效一次）\n"+
			"• [否 / No] 仅保存在本地（100%% 离线 ZIP）\n"+
			"• [取消 / 关闭窗口] 跳过（0 次网络请求）",
			summary, detail, disclosure)
		return FailurePromptText{
			Lang:            "zh",
			Title:           "CMP 故障诊断与报告提交",
			Summary:         summary,
			Body:            body,
			Disclosure:      disclosure,
			SendLabel:       "发送错误报告",
			SaveLabel:       "仅保存在本地",
			SkipLabel:       "跳过",
			RetryLabel:      "重试发送同一报告",
			OpenFolderLabel: "打开保存目录",
		}
	default:
		summary := fmt.Sprintf("Thao tác thất bại (%s) tại bước '%s'.", codeSummary, step)
		disclosure := "Nơi nhận: GitHub Issue công khai tại ngthaihoc/CMP30HXmodtoGEN2 (qua Worker mã nguồn mở).\n" +
			"Nội dung công khai: thông số VGA/PCIe, bước lỗi, mã lỗi và trích đoạn log đã lọc thông tin cá nhân; gói ZIP đầy đủ chỉ lưu trên máy của bạn."
		detail := ""
		if rawErr != "" {
			detail = fmt.Sprintf("\nChi tiết lỗi gốc: %s\n", rawErr)
		}
		body := fmt.Sprintf("%s%s\nBạn có muốn gửi báo cáo VGA kèm chi tiết lỗi lên GitHub công khai để tác giả kiểm tra không?\n\n%s\n\n"+
			"• [Yes] Gửi báo cáo lỗi (hiệu lực đúng 1 báo cáo)\n"+
			"• [No] Chỉ lưu trên máy (gói ZIP 100%% offline)\n"+
			"• [Cancel / Đóng hộp thoại] Bỏ qua (0 kết nối mạng)",
			summary, detail, disclosure)
		return FailurePromptText{
			Lang:            "vi",
			Title:           "Báo cáo chẩn đoán lỗi CMP",
			Summary:         summary,
			Body:            body,
			Disclosure:      disclosure,
			SendLabel:       "Gửi báo cáo lỗi",
			SaveLabel:       "Chỉ lưu trên máy",
			SkipLabel:       "Bỏ qua",
			RetryLabel:      "Gửi lại cùng báo cáo",
			OpenFolderLabel: "Mở thư mục lưu",
		}
	}
}

// SavedEvidenceFiles liệt kê các tệp bằng chứng thực sự tồn tại trên đĩa của phiên lỗi.
func (s *DiagSession) SavedEvidenceFiles() []string {
	if s == nil {
		return nil
	}
	seen := map[string]bool{}
	var out []string
	add := func(p string) {
		if strings.TrimSpace(p) == "" {
			return
		}
		if fi, err := os.Stat(p); err == nil && !fi.IsDir() {
			key := strings.ToLower(filepath.Clean(p))
			if !seen[key] {
				seen[key] = true
				out = append(out, filepath.Clean(p))
			}
		}
	}
	if s.SessionFile != "" {
		add(s.SessionFile)
	}
	keys := make([]string, 0, len(s.LogPaths))
	for k := range s.LogPaths {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		add(s.LogPaths[k])
	}
	return out
}

// FindCollectorBat tìm tệp Collect_VGA_Report.bat xung quanh tệp thực thi hoặc thư mục làm việc.
func FindCollectorBat() string {
	if env := strings.TrimSpace(os.Getenv("CMP_COLLECTOR_BAT")); env != "" {
		if fi, err := os.Stat(env); err == nil && !fi.IsDir() {
			return env
		}
		return ""
	}
	var dirs []string
	if exe, err := os.Executable(); err == nil {
		exeDir := filepath.Dir(exe)
		dirs = append(dirs,
			exeDir,
			filepath.Join(exeDir, ".."),
			filepath.Join(exeDir, "..", ".."),
			filepath.Join(exeDir, "..", "..", ".."),
		)
	}
	if cwd, err := os.Getwd(); err == nil {
		dirs = append(dirs, cwd, filepath.Join(cwd, ".."), filepath.Join(cwd, "..", ".."))
	}
	for _, d := range dirs {
		cand := filepath.Clean(filepath.Join(d, "Collect_VGA_Report.bat"))
		if fi, err := os.Stat(cand); err == nil && !fi.IsDir() {
			return cand
		}
	}
	return ""
}

// RunCollectorForFailure thực thi Collect_VGA_Report.bat độc lập (không cần Admin, không kích hoạt lại unlock).
func RunCollectorForFailure(s *DiagSession, action, lang, pendingPath string) *CollectorExecResult {
	act := strings.ToLower(strings.TrimSpace(action))
	normLang := NormalizeLang(lang)
	if act == "" || act == "skip" || act == "cancel" {
		return &CollectorExecResult{
			Action: "skip",
			Status: "skipped",
		}
	}
	if CollectorRunnerHook != nil {
		return CollectorRunnerHook(s, act, normLang, pendingPath)
	}

	batPath := FindCollectorBat()
	if batPath == "" {
		return &CollectorExecResult{
			Action:     act,
			Status:     "collector_launch_failed",
			Error:      "Collect_VGA_Report.bat not found",
			SavedFiles: s.SavedEvidenceFiles(),
		}
	}

	resFile, err := os.CreateTemp("", "vga_collector_res_*.json")
	if err != nil {
		return &CollectorExecResult{
			Action:     act,
			Status:     "collector_launch_failed",
			Error:      err.Error(),
			SavedFiles: s.SavedEvidenceFiles(),
		}
	}
	resPath := resFile.Name()
	_ = resFile.Close()
	defer os.Remove(resPath)

	args := []string{"/d", "/c", "call", batPath, "-Lang", normLang, "-JsonResultOut", resPath}
	if act == "resend" && strings.TrimSpace(pendingPath) != "" {
		args = append(args, "-ResendPending", pendingPath)
	} else {
		if s != nil && s.SessionFile != "" {
			args = append(args, "-FailureSession", s.SessionFile)
		}
		if act == "save" {
			args = append(args, "-ErrorActionChoice", "save", "-SaveOnly")
		} else if act == "send" {
			args = append(args, "-ErrorActionChoice", "send")
		}
	}

	comSpec := os.Getenv("ComSpec")
	if comSpec == "" {
		comSpec = "cmd.exe"
	}
	cmd := exec.Command(comSpec, args...)
	cmd.Dir = filepath.Dir(batPath)
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	outBytes, runErr := cmd.CombinedOutput()

	if rawRes, readErr := os.ReadFile(resPath); readErr == nil && len(rawRes) > 0 {
		var parsed CollectorExecResult
		if jErr := json.Unmarshal(rawRes, &parsed); jErr == nil && parsed.Status != "" {
			if len(parsed.SavedFiles) == 0 && !parsed.ZipOk {
				parsed.SavedFiles = s.SavedEvidenceFiles()
			}
			return &parsed
		}
	}

	errMsg := strings.TrimSpace(string(outBytes))
	if runErr != nil {
		if errMsg != "" {
			errMsg = fmt.Sprintf("%v: %s", runErr, errMsg)
		} else {
			errMsg = runErr.Error()
		}
	}
	if errMsg == "" {
		errMsg = "collector exited without result payload"
	}
	return &CollectorExecResult{
		Action:     act,
		Status:     "collector_launch_failed",
		Error:      errMsg,
		SavedFiles: s.SavedEvidenceFiles(),
	}
}

// OpenSavedFolder mở Windows Explorer trỏ vào tệp ZIP hoặc thư mục chứa log.
func OpenSavedFolder(targetPath string) error {
	if OpenFolderHook != nil {
		return OpenFolderHook(targetPath)
	}
	clean := filepath.Clean(strings.TrimSpace(targetPath))
	if clean == "" || clean == "." {
		return fmt.Errorf("empty target path")
	}
	fi, err := os.Stat(clean)
	if err != nil {
		return err
	}
	var cmd *exec.Cmd
	if fi.IsDir() {
		cmd = exec.Command("explorer.exe", clean)
	} else {
		cmd = exec.Command("explorer.exe", "/select,"+clean)
	}
	return cmd.Start()
}

// FormatCollectorOutcome tạo thông báo kết quả sau khi chạy VGA Collector bằng vi/en/zh.
func FormatCollectorOutcome(res *CollectorExecResult, s *DiagSession, lang string) (title, body string, isErr bool) {
	norm := NormalizeLang(lang)
	prompt := FormatFailurePrompt(s, norm)
	title = prompt.Title
	if res == nil || res.Status == "skipped" {
		return title, "", false
	}

	switch res.Status {
	case "sent", "duplicate":
		switch norm {
		case "en":
			body = fmt.Sprintf("Diagnostic error report submitted.\n\nGitHub Issue: %s\nReport ID: %s", res.IssueURL, res.ReportID)
			if res.ZipPath != "" {
				body += fmt.Sprintf("\nLocal ZIP backup: %s", res.ZipPath)
			}
		case "zh":
			body = fmt.Sprintf("错误诊断报告已提交成功。\n\nGitHub Issue 链接：%s\n报告 ID：%s", res.IssueURL, res.ReportID)
			if res.ZipPath != "" {
				body += fmt.Sprintf("\n本地备份 ZIP：%s", res.ZipPath)
			}
		default:
			body = fmt.Sprintf("Đã gửi báo cáo chẩn đoán lỗi thành công.\n\nLiên kết GitHub Issue: %s\nMã báo cáo: %s", res.IssueURL, res.ReportID)
			if res.ZipPath != "" {
				body += fmt.Sprintf("\nGói ZIP lưu cục bộ: %s", res.ZipPath)
			}
		}
		return title, body, false

	case "saved":
		switch norm {
		case "en":
			body = fmt.Sprintf("Diagnostic package saved locally (100%% offline, 0 network calls).\n\nZIP path: %s\nReport ID: %s", res.ZipPath, res.ReportID)
		case "zh":
			body = fmt.Sprintf("诊断包已保存在本地（100%% 离线，0 次网络请求）。\n\nZIP 路径：%s\n报告 ID：%s", res.ZipPath, res.ReportID)
		default:
			body = fmt.Sprintf("Đã lưu gói chẩn đoán cục bộ (100%% offline, 0 kết nối mạng).\n\nĐường dẫn ZIP: %s\nMã báo cáo: %s", res.ZipPath, res.ReportID)
		}
		return title, body, false

	case "zip_failed":
		filesList := strings.Join(res.SavedFiles, "\n  - ")
		switch norm {
		case "en":
			body = fmt.Sprintf("ZIP packaging failed: %s\n\nSaved diagnostic files on disk:\n  - %s", res.ZipError, filesList)
		case "zh":
			body = fmt.Sprintf("导出 ZIP 压缩包失败：%s\n\n已保存在磁盘上的诊断文件：\n  - %s", res.ZipError, filesList)
		default:
			body = fmt.Sprintf("Xuất gói ZIP thất bại: %s\n\nCác tệp chẩn đoán đã lưu thật trên máy:\n  - %s", res.ZipError, filesList)
		}
		return title, body, true

	case "collector_launch_failed":
		files := res.SavedFiles
		if len(files) == 0 && s != nil {
			files = s.SavedEvidenceFiles()
		}
		filesList := strings.Join(files, "\n  - ")
		switch norm {
		case "en":
			body = fmt.Sprintf("Could not launch VGA Collector (%s).\n\nSaved logs for this failed run:\n  - %s", res.Error, filesList)
		case "zh":
			body = fmt.Sprintf("无法启动 VGA 采集器（%s）。\n\n本次失败运行已保存的日志位置：\n  - %s", res.Error, filesList)
		default:
			body = fmt.Sprintf("Không khởi chạy được VGA Collector (%s).\n\nVị trí các log đã lưu của đúng lần lỗi này:\n  - %s", res.Error, filesList)
		}
		return title, body, true

	default:
		// offline, retry_later, rejected, rejected_local
		localRef := res.PendingPath
		if localRef == "" {
			localRef = res.ZipPath
		}
		switch norm {
		case "en":
			body = fmt.Sprintf("Submission failed (%s): %s\n\nReport ID: %s\nLocal copy kept at: %s", res.Status, res.Error, res.ReportID, localRef)
		case "zh":
			body = fmt.Sprintf("提交未成功（%s）：%s\n\n报告 ID：%s\n本地副本已保留在：%s", res.Status, res.Error, res.ReportID, localRef)
		default:
			body = fmt.Sprintf("Gửi báo cáo thất bại (%s): %s\n\nMã báo cáo: %s\nBản cục bộ được giữ an toàn tại: %s", res.Status, res.Error, res.ReportID, localRef)
		}
		return title, body, true
	}
}

// PromptFailureAndHandleMsgBox hiển thị hộp thoại 3 lựa chọn (Yes=Gửi, No=Chỉ lưu, Cancel/Đóng=Bỏ qua) cho Win32 GUI/CLI.
func PromptFailureAndHandleMsgBox(s *DiagSession, lang string) *CollectorExecResult {
	if s == nil || !s.IsFailure() {
		return nil
	}
	norm := NormalizeLang(lang)
	prompt := FormatFailurePrompt(s, norm)
	choice := MsgBoxYesNoCancel(prompt.Title, prompt.Body)

	var action string
	switch choice {
	case IdYes:
		action = "send"
	case IdNo:
		action = "save"
	default:
		// Đóng hộp thoại hoặc bấm Cancel tương đương Bỏ qua (0 kết nối mạng).
		return &CollectorExecResult{Action: "skip", Status: "skipped"}
	}

	res := RunCollectorForFailure(s, action, norm, "")
	for res != nil && action == "send" && res.Status != "sent" && res.Status != "duplicate" && res.Status != "collector_launch_failed" && res.PendingPath != "" {
		title, body, _ := FormatCollectorOutcome(res, s, norm)
		retryQuestion := map[string]string{
			"vi": "\n\nBạn có muốn gửi lại cùng báo cáo này ngay bây giờ không?",
			"en": "\n\nWould you like to retry sending this exact report now?",
			"zh": "\n\n是否立即重试发送同一份报告？",
		}[norm]
		if !MsgBoxYesNo(title, body+retryQuestion) {
			return res
		}
		res = RunCollectorForFailure(s, "resend", norm, res.PendingPath)
	}

	if res != nil && res.Status != "skipped" {
		title, body, isErr := FormatCollectorOutcome(res, s, norm)
		if res.Status == "saved" && res.ZipOk && res.ZipPath != "" {
			openAsk := map[string]string{
				"vi": "\n\nBạn có muốn mở thư mục chứa tệp ZIP ngay không?",
				"en": "\n\nOpen the folder containing the ZIP file now?",
				"zh": "\n\n是否立即打开包含该 ZIP 文件的目录？",
			}[norm]
			if MsgBoxYesNo(title, body+openAsk) {
				_ = OpenSavedFolder(res.ZipPath)
			}
			return res
		}
		icon := uint(MbIconInfo)
		if isErr {
			icon = MbIconWarn
		}
		MsgBox(title, body, icon)
	}
	return res
}
