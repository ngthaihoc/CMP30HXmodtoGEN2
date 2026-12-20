// 40HX 一键安装工具 v3.0.0 (CMP 40HX Windows Unlock Installer)
// 功能:
//
//	(默认) 安装: GSP 启用(EnableGpuFirmware=1) + ESP 双路部署 40HXUNLK.EFI (V70)
//	      + BootOrder 置顶 + 驱动 + Gen2 自启动
//	-gen2        立即执行 Gen2 解锁(供登录自启动调用, 幂等)
//	-uninstall   卸载(移除启动项/Run键/驱动服务/EnableGpuFirmware)
//	-status      状态检查
//
// 资源 embed (v2.5): 40HXUNLK.EFI (V70 解锁版) / ThrottleStop.sys / WinRing0x64.sys
// v2.6.0 关键修复(社区 #2/#5/#6/#7 + v2.4.5 时代排障结论):
//  1. EFI 部署失败不再中止安装 — Legacy/MBR(无 ESP)只跳过 EFI 两步, Gen2 任务
//     照常注册(此前 [5/8] 直接 return, 是"装了驱动开机却不跑 Gen2"的统一根因)
//  2. 引导模式检测(GetFirmwareType): Legacy → 弹窗给 mbr2gpt 无损转换完整指引
//  3. 计划任务创建后 schtasks query 二次校验 + 重试; -task 失败以非零码退出
//     (命令行调用时的 errorlevel 检查从死代码变为有效)
//  4. 自动关闭快速启动(混合休眠)与 PCIe 链路省电(ASPM) — 前者避免"关机再开
//     不走完整 UEFI 引导", 后者减少空闲降到 Gen1 被误读为解锁失败
//  5. Gen2 核心增强: LNKCTL2 读改写(不清高位) + root/GPU 交替重训最多 4 轮 +
//     以 TLS 目标速率判成败(空闲省电降速 Gen1 不再误报失败)
//
// v2.6.0 关键加固(自启动通道设计与并发安全, 回应"多自启动路径怕出问题"):
//  1. Gen2 单实例内核互斥体(Global\40HXGen2SingleInstance): SYSTEM 任务 / Run 键 /
//     手动 -gen2 即使并发触发, 也仅一个进程进入"加载-卸载 BYOVD 驱动 + 抢 BAR0"
//     临界区, 杜绝双进程争用驱动服务名与链路寄存器导致的状态错乱
//  2. 自启动通道收敛为"两路互斥串行": Run 键登录瞬间先试(可能 GPU 未就绪而失败,
//     静默交权), SYSTEM 任务延迟 30s 再确认; 其余 13 类路径(HKCU/HKLM Run 之外)
//     均运行于用户态、无法 sc start 内核驱动, 故不采用(详见设计文档)
//  3. 定位 40HX 失败重试最多 3 次(间隔 2s), 容忍慢速 GPU 初始化导致的假失败
//
// v2.4 关键变更(社区兼容):
//  1. embed EFI 回到 V70 原版 (793d765e, 用户实测解锁成功) — v2.1/v2.2 精简版失败教训
//  2. ESP 双路部署: \EFI\40HX\40HXUNLK.EFI (BCD 主路径)
//     + \EFI\Boot\bootx64.efi (UEFI 标准 fallback, 原文件备份 .40hx.bak)
//     解决部分主板不认非标准 EFI 路径/忽略 BCD displayorder 导致"装完重启没反应"
//  3. BootOrder 写入后从固件读回验证, 不在首位时明确弹窗提示 BIOS 手动置顶
//  4. 关键 BIOS 操作全部进消息框 (社区用户不看 README/日志)
//
// v2.3 关键: EnableGpuFirmware=1 启用 GSP — 40HX 默认 GSP 关(CPU-RM 模式)时,
//
//	EFI 解锁后 nvlddmkm 拒绝 SEC2 状态 -> Code43 黑屏; GSP-RM 模式能接受解锁.
package main

import (
	"bytes"
	"embed"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync/atomic"
	"syscall"
	"time"
	"unsafe"

	"40hxcore"
	"40hxcore/i18n"
	"golang.org/x/sys/windows"
	"golang.org/x/sys/windows/registry"
)

//go:embed embed/*
var embedded embed.FS

const (
	gpuVenDev = "VEN_10DE&DEV_1F0B"
	efiDir    = "\\EFI\\40HX"
	efiFile   = "40HXUNLK.EFI"
	bootDesc  = "40HX Unlock"
	// v2.4: UEFI 标准回退路径 (固件 BootOrder 全部无效/未签名时自动尝试此路径;
	// 解决部分主板忽略 BCD displayorder / 不认非标准 \EFI\40HX 目录)
	efiStdDir = "\\EFI\\Boot"
	efiStdF   = "bootx64.efi"
	efiBakExt = ".40hx.bak" // bootx64.efi.40hx.bak 原文件备份
	// v2.3: GSP 启用注册表 (EnableGpuFirmware=1) — 解锁不黑屏的关键!
	// 40HX 的显示适配器 Class 子键 (0001 = 40HX; 多卡时需按 AdapterString 找)
	gpuClassPath  = `SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}`
	gpuClassGUID  = `{4d36e968-e325-11ce-bfc1-08002be10318}` // Driver 值反查用
	gpuEnableFw   = "EnableGpuFirmware"
	gpuAdapterStr = "HardwareInformation.AdapterString"
	gpuAdapter40  = "CMP 40HX"
	// v2.4.6: Gen2 的 SYSTEM 计划任务名(卸载时按名字删除)
	gen2TaskName = "40HX PCIe Gen2 Bring-up"
	// v2.6.0: Gen2 失败后的自动重试任务(一次性, 成功即删, 卸载链按名清理)
	gen2RetryTask = "40HXGen2Retry"

	uiModeCancel  = 0
	uiModeWeb     = 1
	uiModeClassic = 2
)

type installerLaunchConfig struct {
	interactive bool
	mode        string
	action      string
	silent      bool
	elevated    bool
	cliLang     string
	lang        string
}

func parseInstallerLaunch(args []string) installerLaunchConfig {
	cfg := installerLaunchConfig{}
	if len(args) > 1 {
		for i := 1; i < len(args); i++ {
			a := args[i]
			lower := strings.ToLower(a)
			switch {
			case (lower == "-lang" || lower == "--lang") && i+1 < len(args):
				if code, ok := i18n.ParseLang(args[i+1]); ok {
					cfg.cliLang = code
				}
				i++
			case strings.HasPrefix(lower, "-lang=") || strings.HasPrefix(lower, "--lang="):
				parts := strings.SplitN(a, "=", 2)
				if len(parts) == 2 {
					if code, ok := i18n.ParseLang(parts[1]); ok {
						cfg.cliLang = code
					}
				}
			case lower == "-log" && i+1 < len(args):
				i++
			case lower == "-elevated":
				cfg.elevated = true
			case lower == "-silent" || lower == "-y":
				cfg.silent = true
			case lower == "-gui-classic" || lower == "-classic" || lower == "-go-ui":
				if cfg.mode == "" {
					cfg.mode = "classic"
				}
			case lower == "-ui" || lower == "-web" || lower == "-ui-web":
				if cfg.mode == "" {
					cfg.mode = "web"
				}
			default:
				if cfg.action == "" {
					cfg.action = a
				}
			}
		}
	}
	cfg.interactive = cfg.mode == "" && cfg.action == "" && !cfg.silent
	cfg.lang = i18n.ResolveForEntry(cfg.cliLang, "CMP_UI_LANG")
	return cfg
}

var instCLILang string

func promptUIMode() int {
	lang := i18n.ResolveForEntry(instCLILang, "CMP_UI_LANG")
	res := hxcore.MsgBoxYesNoCancel(
		i18n.T(lang, "inst.prompt_ui.title"),
		i18n.T(lang, "inst.prompt_ui.body"),
	)
	switch res {
	case hxcore.IdYes:
		return uiModeWeb
	case hxcore.IdNo:
		return uiModeClassic
	default:
		return uiModeCancel
	}
}

func main() {
	hxcore.DriverFileProvider = func(filename string) ([]byte, error) {
		return embedded.ReadFile("embed/" + filename)
	}
	// GUI 无窗口版(v1.1): 输出全部镜像到日志(默认 %TEMP%\40HX_installer.log, 可 -log 指定)
	setupLog("40HX_installer.log")

	launch := parseInstallerLaunch(os.Args)
	instCLILang = launch.cliLang

	// 1. Chỉ định trực tiếp giao diện qua tham số dòng lệnh
	if launch.mode == "classic" {
		runGUI()
		return
	}
	if launch.mode == "web" {
		runWebGUI()
		return
	}

	// 2. Chế độ tương tác khi người dùng nhấp đúp file exe hoặc chạy không kèm cờ lệnh
	if launch.interactive {
		elevLang := []string{}
		if launch.cliLang != "" {
			elevLang = append(elevLang, "-lang", launch.cliLang)
		}
		switch promptUIMode() {
		case uiModeWeb:
			if !isAdmin() {
				args := append([]string{"-web"}, elevLang...)
				selfElevate(args...)
				return
			}
			runWebGUI()
			return
		case uiModeClassic:
			if !isAdmin() {
				args := append([]string{"-gui-classic"}, elevLang...)
				selfElevate(args...)
				return
			}
			runGUI()
			return
		default:
			// Người dùng bấm Cancel hoặc đóng hộp thoại
			return
		}
	}
	// install/-uninstall 需管理员: 非提升时自动 ShellExecute runas 弹 UAC 重启
	needAdmin := true
	if launch.action != "" {
		switch launch.action {
		case "-gen2", "-gen3", "-force-root-gen2", "-force-root-gen3", "-gen2-30hx", "-gen3-30hx", "-exp-xp3g-30hx", "-probe-30hx", "-gspensure", "-status", "-h", "-help", "--help":
			needAdmin = false
		}
		// -task 需管理员(GUI 双击自动 UAC; gen2/status 等只读或 SYSTEM 任务调用无需)
		if launch.action == "-task" || launch.action == "-probe-30hx" || launch.action == "-gen2-30hx" || launch.action == "-gen3-30hx" || launch.action == "-exp-xp3g-30hx" {
			needAdmin = true
		}
	}
	if needAdmin && !isAdmin() {
		if hasArg("-elevated") {
			// 已提权过一次仍失败(如静默提权策略下受限token) -> 禁止再循环, 直接报错
			lang := i18n.ResolveForEntry(instCLILang, "CMP_UI_LANG")
			msgbox(i18n.T(lang, "inst.msg.title"), i18n.T(lang, "inst.msg.admin_failed"), mbIconError)
			return
		}
		selfElevate()
		return
	}
	if launch.action != "" {
		switch launch.action {
		case "-gen2", "-gen3", "-force-root-gen2", "-force-root-gen3", "-gen2-30hx", "-gen3-30hx", "-exp-xp3g-30hx":
			gen2Succeeded = false
			gen2Main()
			if !gen2Succeeded {
				os.Exit(1)
			}
			// v3.0.1: 常驻守护 — 由登录任务带 -guard 启动; 驱动保留并每分钟自查 Gen2
			if hasArg("-guard") && hxcore.DriverStrategy() == hxcore.DriverStrategyResident {
				residentGuard()
			}
			return
		case "-probe-30hx":
			probe30HX()
			return
		case "-gspensure":
			gspEnsureMain()
			return
		case "-reset":
			resetPnpMain()
			return
		case "-uninstall":
			if !uninstall() {
				os.Exit(1)
			}
			return
		case "-status":
			status()
			return
		case "-task":
			// 仅注册 Gen2 登录自启任务(供 -task 模式调用;
			// 由 Go 构造 /TR 引号, 避免 bat 内嵌引号解析出错/闪退)
			regTaskOnly()
			return
		case "-h", "-help", "--help":
			printHelp()
			return
		}
	}
	install()
}

// regTaskOnly: 只注册 Gen2 SYSTEM 任务(不安装驱动/EFI/GSP)。
// -task 模式的最后一步调用本模式 — Go 处理引号。
// v2.6.0: 失败以非零码退出 — bat 的 errorlevel 检查依赖它(此前恒为 0, 检查是死代码)。
func regTaskOnly() {
	lang := i18n.ResolveForEntry(instCLILang, "CMP_UI_LANG")
	if !isAdmin() {
		fmt.Println("[!] Đăng ký tác vụ tự chạy cần quyền Quản trị viên (Administrator).")
		recordInstallerFailure("", "reg_task", string(hxcore.StatusDrvFail), "ADMIN_REQUIRED", "regTaskOnly requires administrator", !isInstallerSilent())
		msgbox(i18n.T(lang, "inst.msg.title"), i18n.T(lang, "inst.msg.reg_task_admin"), mbIconError)
		os.Exit(1)
	}
	if err := setupGen2Task(); err != nil {
		fmt.Println("[!]", err)
		recordInstallerFailure("", "reg_task", string(hxcore.StatusDrvFail), "TASK_REGISTER_FAILED", err.Error(), !isInstallerSilent())
		msgbox(i18n.T(lang, "inst.msg.title"), i18n.T(lang, "inst.msg.reg_task_fail", map[string]any{"error": err.Error()}), mbIconError)
		os.Exit(1)
	}
	setRunKey()
	msgbox(i18n.T(lang, "inst.msg.title"), i18n.T(lang, "inst.msg.reg_task_ok"), mbIconInfo)
}

// selfElevate: Khởi động lại với quyền Admin qua UAC ShellExecute "runas"
func selfElevate(extraArgs ...string) {
	lang := i18n.ResolveForEntry(instCLILang, "CMP_UI_LANG")
	hxcore.SelfElevate(i18n.T(lang, "inst.msg.title"), extraArgs...)
}

var (
	gen2Succeeded bool
)

const (
	mbIconInfo  = hxcore.MbIconInfo
	mbIconError = hxcore.MbIconError
	mbIconWarn  = hxcore.MbIconWarn // MB_ICONWARNING: v2.6.0: EFI 跳过/部分成功等"可继续但要注意"场景
	mbYesNo     = hxcore.MbYesNo    // MB_YESNO → 返回 IDYES=6 / IDNO=7
)

var (
	procCreateMutex = syscall.NewLazyDLL("kernel32.dll").NewProc("CreateMutexW")
)

func msgbox(title, text string, icon uint) {
	// -y / -silent(自动化/自启动) 时不弹框
	if hasArg("-y") || hasArg("-silent") {
		return
	}
	hxcore.MsgBox(title, text, icon)
}

// msgboxYesNo: 是/否询问。自动模式: -y→true(全自动继续), -silent→false(不打扰)。
func msgboxYesNo(title, text string) bool {
	if hasArg("-y") {
		return true
	}
	if hasArg("-silent") {
		return false
	}
	return hxcore.MsgBoxYesNo(title, text)
}

var logSyncCancel func()

// setupLog: 输出镜像到日志文件(默认 %TEMP%/<name>, 命令行 -log <file> 优先)
func setupLog(defName string) {
	p := filepath.Join(os.TempDir(), defName)
	if i := argIndex("-log"); i >= 0 && i+1 < len(os.Args) {
		p = os.Args[i+1]
	}
	activeLogPath = p
	if f, prev, err := hxcore.RotateAndOpenLog(p); err == nil {
		os.Stdout = f
		os.Stderr = f
		fmt.Fprintf(f, "==== 40HX tool %s ====\n", time.Now().Format("2006-01-02 15:04:05"))
		if prev != "" {
			fmt.Fprintf(f, "[Log] Đã lưu bản log phiên trước tại: %s\n", prev)
		}
		if logSyncCancel != nil {
			logSyncCancel()
		}
		logSyncCancel = startLogSync(f, 100*time.Millisecond)
	}
}

// AttachLogSink: v2.6.0 GUI 用 — 用 os.Pipe 把后续 fmt.* 输出分流到 日志文件+UI。
// fmt.* 每次调用读 os.Stdout 变量; 但 os.Stdout 本身是 *os.File 具体类型,
// 不能赋 io.Writer, 故替换为管道写端, 由读协程同时写原文件与 GUI 日志面板。
func AttachLogSink(w io.Writer) {
	r, pw, err := os.Pipe()
	if err != nil {
		return
	}
	orig := os.Stdout // setupLog 建立的日志文件(或 GUI 下的无效控制台句柄)
	os.Stdout = pw
	os.Stderr = pw
	go func() {
		defer r.Close()
		buf := make([]byte, 4096)
		for {
			n, rerr := r.Read(buf)
			if n > 0 {
				orig.Write(buf[:n]) // 落日志文件(GUI 模式下失败可忽略)
				_ = orig.Sync()     // Đồng bộ ngay xuống đĩa để tránh mất dữ liệu pipe khi BSOD
				w.Write(buf[:n])    // 喂 GUI 日志面板
			}
			if rerr != nil {
				return
			}
		}
	}()
}

// lockOnce: 单实例互斥; 返回 nil 表示已有实例在跑
func lockOnce(name string) func() {
	n, _ := syscall.UTF16PtrFromString(name)
	h, _, e := procCreateMutex.Call(0, 0, uintptr(unsafe.Pointer(n)))
	if h == 0 {
		return nil
	}
	if e == syscall.ERROR_ALREADY_EXISTS {
		syscall.CloseHandle(syscall.Handle(h))
		return nil
	}
	return func() { syscall.CloseHandle(syscall.Handle(h)) }
}

func hasArg(name string) bool {
	for _, a := range os.Args {
		if a == name {
			return true
		}
	}
	return false
}

func argIndex(name string) int {
	for i, a := range os.Args {
		if a == name {
			return i
		}
	}
	return -1
}

func printHelp() {
	fmt.Println("Trình Mở Khoá & Kích Hoạt PCIe CMP 40HX / 30HX trên Windows")
	fmt.Println("  Cách dùng: 40HXInstaller.exe                  # Cài đặt giao diện / toàn bộ (cần Admin)")
	fmt.Println("             40HXInstaller.exe -gen2            # Mở khoá Gen2 ngay lập tức")
	fmt.Println("             40HXInstaller.exe -gen3            # (CMP 30HX) Mở khoá Gen3 ngay lập tức")
	fmt.Println("             40HXInstaller.exe -force-root-gen2 # (CMP 30HX) Ép Root Port huấn luyện lại Gen2")
	fmt.Println("             40HXInstaller.exe -force-root-gen3 # (CMP 30HX) Ép Root Port huấn luyện lại Gen3")
	fmt.Println("             40HXInstaller.exe -gen2-30hx       # (CMP 30HX) MMIO ghi đè + Huấn luyện lại Gen2")
	fmt.Println("             40HXInstaller.exe -gen3-30hx       # (CMP 30HX) MMIO ghi đè + Huấn luyện lại Gen3")
	fmt.Println("             40HXInstaller.exe -probe-30hx      # (CMP 30HX) Đọc thanh ghi BAR0 MMIO chẩn đoán")
	fmt.Println("             40HXInstaller.exe -uninstall       # Gỡ cài đặt / Khôi phục hệ thống")
	fmt.Println("             40HXInstaller.exe -status          # Kiểm tra trạng thái hiện tại")
}

// ===================== 底层 =====================

func isAdmin() bool {
	return hxcore.IsAdmin()
}

// enableGsp: 设 EnableGpuFirmware=1 (需管理员)
func enableGsp() error {
	profile, found := findInstallationGPU()
	if !firmwareAllowed(profile, found) {
		return errors.New("GSP 40HX không áp dụng cho GPU này hoặc chưa xác định GPU")
	}
	key := hxcore.FindGpuClassKey()
	if key == "" {
		return errors.New("找不到 40HX 的设备注册表键 (Class 子键)")
	}
	k, err := registry.OpenKey(registry.LOCAL_MACHINE, key, registry.SET_VALUE)
	if err != nil {
		return err
	}
	defer k.Close()
	return k.SetDWordValue(gpuEnableFw, 1)
}

// disableGsp: 删 EnableGpuFirmware (卸载用, 恢复默认关)
func disableGsp() {
	key := hxcore.FindGpuClassKey()
	if key == "" {
		return
	}
	k, err := registry.OpenKey(registry.LOCAL_MACHINE, key, registry.SET_VALUE)
	if err != nil {
		return
	}
	defer k.Close()
	k.DeleteValue(gpuEnableFw)
}

// ensureGspSilent: 确保 GSP 启用 (EnableGpuFirmware=1)。
// 供 -gen2(登录自启动)调用: 若 GSP 被改回(≠1)则重新启用。
// 写 HKLM 需管理员: 当前是管理员直接写; 否则注册一次性 SYSTEM 计划任务
// (SYSTEM 权限写 HKLM 无需 UAC, 无窗口)。
// 返回 true = GSP 已启用或已安排重设。
func ensureGspSilent() bool {
	profile, found := findInstallationGPU()
	if !firmwareAllowed(profile, found) {
		fmt.Println("[GSP] Bỏ qua: GPU không phải CMP 40HX hoặc chưa xác định.")
		return false
	}
	if hxcore.GspEnabled() {
		return true // 已启用
	}
	fmt.Println("[GSP] EnableGpuFirmware 被改回, 重新启用...")
	if isAdmin() {
		if err := enableGsp(); err != nil {
			fmt.Println("[GSP] 重设失败:", err)
			return false
		}
		fmt.Println("[GSP] 已重设 EnableGpuFirmware=1 (重启后 GSP-RM 生效)")
		return true
	}
	// 非管理员: 用 SYSTEM 计划任务一次性重设 (无 UAC 弹窗)
	exe, _ := os.Executable()
	abs, _ := filepath.Abs(exe)
	tn := "40HXGspEnsure"
	if out, err := hxcore.RunOut("schtasks.exe", "/create", "/tn", tn,
		"/tr", fmt.Sprintf("\"%s\" -gspensure -silent", abs),
		"/sc", "once", "/st", "00:00", "/ru", "SYSTEM", "/f"); err != nil {
		fmt.Printf("[GSP] 计划任务创建失败: %s\n", strings.TrimSpace(out))
		return false
	}
	hxcore.RunOut("schtasks.exe", "/run", "/tn", tn)
	hxcore.RunOut("schtasks.exe", "/delete", "/tn", tn, "/f")
	fmt.Println("[GSP] 已通过 SYSTEM 任务重设 EnableGpuFirmware=1")
	return true
}

// gspEnsureMain: -gspensure 模式 (SYSTEM 计划任务调用, 只重设 GSP 后退出)
func gspEnsureMain() {
	if isAdmin() {
		if err := enableGsp(); err != nil {
			fmt.Println("[GSP] gspensure 重设失败:", err)
			return
		}
		fmt.Println("[GSP] gspensure: EnableGpuFirmware=1 已设置")
	}
}

func resetPnpMain() {
	if !isAdmin() {
		return
	}
	if err := hxcore.RunScopedBus(false, resetPnpWithBus); err != nil {
		fmt.Printf("[PnP] Reset thất bại: %v\\n", err)
	}
}

func resetPnpWithBus(bus hxcore.HardwareBus) error {
	gpuBDF, profile, ok := hxcore.FindGPUPCIWithBus(bus)
	if !ok || profile.DeviceID != 0x1F0B {
		return fmt.Errorf("không tìm thấy GPU CMP 40HX để reset PnP")
	}
	if !bus.PnpResetDevice(gpuBDF) {
		return fmt.Errorf("PnP reset thất bại tại BDF %02X:%02X.%X", gpuBDF>>8, (gpuBDF>>3)&0x1F, gpuBDF&7)
	}
	return nil
}

func copyEmbedTo(target string, src string) error {
	data, err := embedded.ReadFile("embed/" + src)
	if err != nil {
		return err
	}
	return os.WriteFile(target, data, 0o644)
}

// deployEspEfi: 双路部署 40HXUNLK.EFI 到已挂载的 ESP <esp>。
//
//	A. \EFI\40HX\40HXUNLK.EFI   — BCD 启动项引用路径
//	B. \EFI\Boot\bootx64.efi    — UEFI 标准回退路径 (固件无条件尝试的最后手段;
//	   解决社区大量"装完重启直接进 Windows 没跑解锁"——主板忽略非标准目录)
//
// 备份规则: 若目标 bootx64.efi 存在且不是本工具部署过的副本, 先备份为
//
//	bootx64.efi.40hx.bak (卸载时恢复)。已部署过(.bak 已存在)则直接覆盖。
//
// 返回 fallback 是否新备份了原文件。
func deployEspEfi(esp string) (backedUp bool, err error) {
	// 读取 embed 一次, 两个路径共用
	data, rerr := embedded.ReadFile("embed/40HXUNLK.EFI")
	if rerr != nil {
		return false, rerr
	}
	// 写盘前校验 embed 数据本身完整 (PE 头 + 长度合理, 防 embed 损坏)
	if len(data) < 0x2000 { // < 8KB 的 EFI 文件必为损坏
		return false, fmt.Errorf("内嵌 40HXUNLK.EFI 数据异常 (%d bytes)", len(data))
	}
	if !bytes.HasPrefix(data, []byte("MZ")) {
		return false, errors.New("内嵌 40HXUNLK.EFI 不是有效 PE 镜像(缺 MZ 头)")
	}

	// A. 主路径
	dirA := esp + ":" + efiDir // Y:\EFI\40HX
	if merr := os.MkdirAll(dirA, 0o644); merr != nil {
		return false, merr
	}
	pA := filepath.Join(dirA, efiFile)
	if werr := writeVerified(pA, data); werr != nil {
		// 写失败或校验不一致 → 删掉可能半截的文件, 避免被 BCD 引用成坏引导
		os.Remove(pA)
		return false, werr
	}
	fmt.Printf("    [A] %s  (%d bytes, 校验 OK)\n", "\\EFI\\40HX\\"+efiFile, len(data))

	// B. 标准回退路径
	dirB := esp + ":" + efiStdDir // Y:\EFI\Boot
	if merr := os.MkdirAll(dirB, 0o644); merr != nil {
		return false, merr
	}
	pB := filepath.Join(dirB, efiStdF) // bootx64.efi
	pBak := pB + efiBakExt             // bootx64.efi.40hx.bak
	if _, berr := os.Stat(pBak); berr != nil {
		// 无备份记录 → 若目标存在且不是我们已部署的副本, 先备份
		if old, oerr := os.ReadFile(pB); oerr == nil && !bytes.Equal(old, data) {
			if cerr := os.Rename(pB, pBak); cerr != nil {
				return false, fmt.Errorf("备份原 %s 失败: %v", pB, cerr)
			}
			fmt.Printf("    [B] 原 %s 已备份为 %s\n", efiStdF, efiStdF+efiBakExt)
			backedUp = true
		} else if oerr != nil {
			// 目标不存在: 无备份(本来就是空位)
		}
	}
	if werr := writeVerified(pB, data); werr != nil {
		os.Remove(pB)
		return backedUp, werr
	}
	fmt.Printf("    [B] %s  (%d bytes, 校验 OK)\n", "\\EFI\\Boot\\"+efiStdF, len(data))
	return backedUp, nil
}

// writeVerified: 写文件后立即读回比对 — 防止写入中断/半截导致引导损坏。
// 不一致则删除并返回错误(调用方据此中止, 不让坏文件留在引导路径)。
func writeVerified(path string, data []byte) error {
	if err := os.WriteFile(path, data, 0o644); err != nil {
		return err
	}
	rb, err := os.ReadFile(path)
	if err != nil {
		return fmt.Errorf("写后校验读取失败 %s: %v", path, err)
	}
	if !bytes.Equal(rb, data) {
		return fmt.Errorf("写后校验不一致 %s (%d ≠ %d bytes)", path, len(rb), len(data))
	}
	return nil
}

// alreadyInstalled: 检测是否已安装过(避免无意义/重复的覆盖安装)。
// 判据: ① 固件启动项 "40HX Unlock" 存在; ② ESP 上已有 \EFI\40HX\40HXUNLK.EFI。
// 任一命中即认为装过 — 用于重入提示(不会因此阻止用户, 仅弹确认)。
func alreadyInstalled() bool {
	// ① bcdedit 固件枚举(不挂 ESP, 快速)
	if out, _ := hxcore.RunOut("bcdedit.exe", "/enum", "firmware"); strings.Contains(out, bootDesc) {
		return true
	}
	// ② ESP 文件
	esp := hxcore.MountESP()
	if esp == "" {
		return false // 挂不上 ESP 时保守视为未装(后面 [5/8] 会报错引导)
	}
	defer hxcore.UnmountESP(esp)
	if _, err := os.Stat(esp + ":" + efiDir + "\\" + efiFile); err == nil {
		return true
	}
	return false
}

// verifyBootEntry: 读回 {fwbootmgr} displayorder, 确认 40HX Unlock 是否在首位。
// 返回 (exists, isFirst, displayOrder描述)。
// 用 bcdedit /enum firmware 读固件 NVRAM — 若固件忽略 bcdedit 的写入,
// 这里会如实反映(不在列表/不在首位), 从而让安装器给出 BIOS 手动指引。
// 注意: bcdedit 输出为 GBK, 中文系统"标识符/说明"是乱码; 但字段值
// (guid / displayorder / 40HX Unlock / path) 均为 ASCII, 按块解析可靠。
func verifyBootEntry() (bool, bool, string) {
	out, err := hxcore.RunOut("bcdedit.exe", "/enum", "firmware")
	if err != nil {
		return false, false, "(bcdedit 读取失败: " + err.Error() + ")"
	}
	lines := strings.Split(out, "\r\n")
	if len(lines) < 2 {
		lines = strings.Split(out, "\n")
	}

	// 1. 收集 displayorder 下的 GUID 序列(固件实际启动顺序)
	var order []string
	for i := 0; i < len(lines); i++ {
		t := strings.TrimSpace(lines[i])
		if strings.HasPrefix(t, "displayorder") {
			// 首个 GUID 可能同行: "displayorder {guid}"
			if m := guidRe().FindString(t); m != "" {
				order = append(order, strings.Trim(m, "{}"))
			}
			// 后续缩进行 {guid}
			for j := i + 1; j < len(lines); j++ {
				s := strings.TrimSpace(lines[j])
				if strings.HasPrefix(s, "{") && strings.HasSuffix(s, "}") {
					order = append(order, strings.Trim(s, "{}"))
				} else if s != "" {
					break
				}
			}
			break // displayorder 只在 {fwbootmgr} 段, 取首个即可
		}
	}

	// 2. 找 description 为 "40HX Unlock" 的块的 GUID
	target := ""
	for i := 0; i < len(lines); i++ {
		if strings.HasPrefix(strings.TrimSpace(lines[i]), "description") &&
			strings.Contains(lines[i], bootDesc) {
			// 往上找最近的 {guid} 行 = 该块 identifier
			for j := i - 1; j >= 0 && j > i-6; j-- {
				if m := guidRe().FindString(lines[j]); m != "" {
					target = strings.Trim(m, "{}")
					break
				}
			}
			break
		}
	}
	if target == "" {
		joined := strings.Join(order, " > ")
		if joined == "" {
			joined = "(固件无 displayorder 条目)"
		}
		return false, false, joined
	}
	if len(order) == 0 {
		return true, false, "(displayorder 为空)"
	}
	isFirst := order[0] == target
	return true, isFirst, strings.Join(order, " > ")
}

var _guidRe = regexp.MustCompile(`\{([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})\}`)

func guidRe() *regexp.Regexp { return _guidRe }

// ===================== 安装 =====================

// applyPowerSettings: 快速启动 + PCIe ASPM 两项电源优化(v2.6.0 [3.6/8] 段抽取,
// v2.6.0 GUI 策略页复用)。幂等: 原本已关则不动; 返回逐项说明行。
func applyPowerSettings() []string {
	notes := []string{}
	if hxcore.FastStartupOn() {
		if err := hxcore.SetFastStartupOff(); err != nil {
			notes = append(notes, fmt.Sprintf("快速启动关闭失败: %v (不影响安装, 建议电源选项手动关)", err))
		} else {
			notes = append(notes, "快速启动已关闭(原为开): 关机将走完整 UEFI 引导; 电源选项可恢复")
		}
	} else {
		notes = append(notes, "快速启动: 原本已关(OK)")
	}
	if ac, dc, ok := hxcore.ASPMSavings(); !ok {
		notes = append(notes, "PCIe ASPM: 本机未公开该设置, 跳过")
	} else if ac == 0 && dc == 0 {
		notes = append(notes, "PCIe ASPM: 原本已关(OK)")
	} else {
		if err := hxcore.SetASPMOff(); err != nil {
			notes = append(notes, fmt.Sprintf("ASPM 关闭失败: %v", err))
		} else {
			notes = append(notes, fmt.Sprintf("PCIe ASPM 已关闭(原 AC=%d/DC=%d): 减少空闲降到 Gen1; 恢复: powercfg 命令见 README", ac, dc))
		}
	}
	return notes
}

// installEFI: ESP 双路部署 40HXUNLK.EFI + 固件启动项(v2.6.0 [5/8]+[6/8] 段抽取,
// v2.6.0 GUI 组件安装页复用)。返回 EFI 是否部署成功;
// [7/8] Gen2 任务注册不依赖此结果(EFI 失败只跳过 EFI 两步 — 社区 #2/#5/#6/#7 统一根因修复)。
func installEFI() bool {
	profile, found := findInstallationGPU()
	if !firmwareAllowed(profile, found) {
		fmt.Println("[!] Bỏ qua EFI 40HX: GPU không phải CMP 40HX hoặc chưa xác định.")
		return false
	}
	//    主路径  \EFI\40HX\40HXUNLK.EFI  — BCD 启动项引用
	//    fallback \EFI\Boot\bootx64.efi   — UEFI 标准回退路径, 解决部分主板
	//    忽略 BCD displayorder / 不认非标准目录(社区"装完重启没反应"主因)。
	//    原 bootx64.efi 备份为 bootx64.efi.40hx.bak, 卸载时恢复。
	efiOK := false
	fmt.Println("    · Triển khai EFI mở khoá vào phân vùng EFI hệ thống (2 đường dẫn)...")
	esp := hxcore.MountESP()
	if esp == "" {
		if hxcore.FirmwareIsLegacy() {
			fmt.Println("[!] Hệ thống đang khởi động kiểu BIOS cũ (Legacy)+MBR — Không có phân vùng EFI, không thể triển khai EFI mở khoá.")
			fmt.Println("    Mở khoá hiệu năng cần UEFI+GPT: Vui lòng chuyển đổi ổ đĩa sang GPT bằng công cụ mbr2gpt (xem hướng dẫn trong hộp thoại),")
			fmt.Println("    Sau khi chuyển đổi và bật UEFI trong BIOS, hãy chạy lại trình cài đặt này.")
			fmt.Println("    [i] Tác vụ tự mở khoá Gen2 khi đăng nhập không bị ảnh hưởng, tiếp tục đăng ký (xem [7/8]).")
			msgbox("Trình Cài Đặt 40HX / 30HX (Cần chuyển đổi ổ đĩa sang GPT)",
				"Hệ thống của bạn đang chạy ở chế độ BIOS cũ (Legacy)+MBR, không có phân vùng EFI,\n"+
					"nên không thể cài đặt EFI mở khoá hiệu năng.\n\n"+
					"Vui lòng chuyển đổi sang UEFI+GPT (công cụ mbr2gpt chính thức của Microsoft, không mất dữ liệu):\n"+
					"  1. Sao lưu dữ liệu quan trọng; Đảm bảo BitLocker đã tắt hoặc tạm ngưng\n"+
					"  2. Mở CMD với quyền Admin và chạy:  mbr2gpt /validate /allowfullos\n"+
					"  3. Khi hiện 'Validation completed successfully', chạy tiếp:\n"+
					"        mbr2gpt /convert /allowfullos\n"+
					"  4. Khởi động lại vào BIOS, chuyển chế độ Boot từ Legacy sang UEFI (Tắt CSM)\n"+
					"  5. Vào Windows và chạy lại trình cài đặt này\n\n"+
					"Lưu ý: Quá trình chuyển đổi không thể đảo ngược; yêu cầu Windows 10 1703+ / Win 11 và bo mạch chủ hỗ trợ UEFI.\n"+
					"Trình cài đặt sẽ tiếp tục đăng ký phần tự mở khoá Gen2.",
				mbIconWarn)
		} else {
			fmt.Println("[!] Không thể gắn kết phân vùng EFI (mountvol /S thất bại)")
			fmt.Println("    Hệ thống là UEFI, nguyên nhân phổ biến: BitLocker đang bật hoặc phân vùng ESP có bất thường.")
			fmt.Println("    Có thể cài thủ công: mountvol S: /S, chép 40HXUNLK.EFI vào S:\\EFI\\40HX\\, mountvol S: /D")
			msgbox("Trình Cài Đặt 40HX / 30HX (Gắn kết phân vùng EFI thất bại)",
				"Không thể gắn kết phân vùng EFI (mountvol /S thất bại), EFI mở khoá chưa được triển khai lần này.\n"+
					"Khởi động hệ thống không bị ảnh hưởng.\n\n"+
					"Nguyên nhân phổ biến: BitLocker/mã hóa bên thứ ba đang bật, phân vùng ESP bất thường.\n"+
					"Bạn có thể sao chép thủ công (xem nhật ký và tài liệu Hướng Dẫn Sửa Lỗi EFI).\n\n"+
					"Trình cài đặt sẽ tiếp tục đăng ký phần tự mở khoá Gen2.",
				mbIconWarn)
		}
		return false
	}
	fmt.Printf("    ESP gắn kết tại %s: \\\n", esp)
	fb, err := deployEspEfi(esp)
	hxcore.UnmountESP(esp)
	if err != nil {
		fmt.Println("[!] Sao chép EFI thất bại:", err)
		msgbox("Trình Cài Đặt 40HX / 30HX (Ghi EFI thất bại)",
			"Sao chép EFI mở khoá vào ESP thất bại:\n"+err.Error()+
				"\n\nKhởi động hệ thống không bị ảnh hưởng, máy vẫn có thể khởi động vào Windows bình thường.\n\n"+
				"Nếu muốn triển khai thủ công, xem mục Cài đặt thủ công trong Hướng Dẫn Cứu Hộ EFI.\n\n"+
				"Trình cài đặt sẽ tiếp tục hoàn thành phần Gen2.", mbIconWarn)
		return false
	}
	if fb {
		fmt.Println("    [!] Phát hiện file bootx64.efi gốc, đã sao lưu thành bootx64.efi.40hx.bak")
	}
	efiOK = true

	// BootOrder (v2.4: 写回验证 + BIOS 指引弹框); 仅 EFI 部署成功才执行
	// BootOrder: Thiết lập mục khởi động ưu tiên số 1
	fmt.Println("    · Thiết lập mục khởi động firmware ('40HX Unlock' ưu tiên hàng đầu)...")
	bootOK := false
	if err := setupBootEntry(); err != nil {
		fmt.Println("[!] Tự động thiết lập mục khởi động thất bại:", err)
	} else {
		if ex, first, ord := verifyBootEntry(); ex {
			bootOK = first
			if first {
				fmt.Println("    Mục khởi động đã được đặt đầu tiên và xác minh thành công (displayorder hàng đầu)")
			} else {
				fmt.Println("    [!] Mục khởi động đã được tạo, nhưng chưa nằm đầu tiên trong displayorder:")
				fmt.Println("        Thứ tự khởi động hiện tại: " + ord)
				fmt.Println("        Vui lòng vào BIOS đặt '40HX Unlock' làm mục khởi động đầu tiên (xem hướng dẫn)")
			}
		} else {
			fmt.Println("    [!] Không tìm thấy mục '40HX Unlock' trong danh sách khởi động firmware")
			fmt.Println("        (Một số bo mạch chủ bỏ qua lệnh ghi BCD, vui lòng vào BIOS để thêm/đặt lên đầu)")
		}
	}
	if !bootOK {
		// Hướng dẫn BIOS
		msgbox("Trình Cài Đặt 40HX / 30HX (Lưu ý quan trọng: Vui lòng làm theo hướng dẫn)",
			"Mục khởi động tự động chưa được firmware bo mạch chủ chấp nhận hoàn toàn.\n"+
				"Vui lòng khởi động lại máy, bấm Del/F2 vào BIOS và thực hiện các thiết lập sau:\n\n"+
				"1. Tắt Secure Boot (nếu bật, file EFI chưa ký số sẽ bị chặn)\n"+
				"2. Tắt Fast Boot trong BIOS (nếu có)\n"+
				"3. Trong mục [Thứ tự khởi động / Boot Priority], đặt '40HX Unlock' lên vị trí đầu tiên\n"+
				"   hoặc chọn khởi động thủ công từ file \\EFI\\40HX\\40HXUNLK.EFI\n"+
				"4. Nếu danh sách chỉ có Windows Boot Manager:\n"+
				"   - Một số bo mạch chủ cần tắt CSM (chuyển sang thuần UEFI) mới hiện mục này\n"+
				"   - Hoặc chọn khởi động trực tiếp từ phân vùng UEFI (chạy qua bản dự phòng bootx64)\n\n"+
				"Trình cài đặt đã triển khai payload mở khoá vào cả 2 vị trí:\n"+
				"  \\EFI\\40HX\\40HXUNLK.EFI  (Đường dẫn BCD chính)\n"+
				"  \\EFI\\Boot\\bootx64.efi    (Đường dẫn dự phòng chuẩn)\n\n"+
				"Nhật ký chi tiết: "+filepath.Join(os.TempDir(), "40HX_installer.log"),
			mbIconError)
	}
	return efiOK
}

func install() {
	fmt.Println("==============================================")
	fmt.Printf("  Trình Cài Đặt Mở Khoá CMP 40HX / 30HX Windows %s\n", hxcore.AppVersion)
	fmt.Println("  Mở khoá Tensor (EFI V70 + Bật GSP) + PCIe Gen2 + Tự khởi động")
	fmt.Println("==============================================")

	if !isAdmin() {
		fmt.Println("[!] Cần quyền Quản trị viên (Administrator).")
		msgbox("Trình Cài Đặt 40HX / 30HX", "Cần quyền Quản trị viên.\nVui lòng nhấp chuột phải -> Chọn Run as administrator.", mbIconError)
		return
	}
	if lockOnce(`Local\40HXInstaller_v1`) == nil {
		msgbox("Trình Cài Đặt 40HX / 30HX", "Trình cài đặt đang chạy, vui lòng không nhấp trùng lặp.", mbIconInfo)
		return
	}

	// 0. Kiểm tra cài đặt trước đó
	if alreadyInstalled() {
		fmt.Println("[!] Phát hiện mở khoá 40HX đã được cài đặt trước đó (mục khởi động/khoá GSP đã tồn tại).")
		if !msgboxYesNo("Trình Cài Đặt 40HX / 30HX",
			"Phát hiện mở khoá 40HX đã được cài đặt trên hệ thống này.\n\n"+
				"Cài đặt lại sẽ ghi đè thiết lập hiện có (driver và mục khởi động sẽ được cập nhật, không ảnh hưởng khởi động Windows).\n"+
				"Nếu bạn muốn sửa lỗi hoặc nâng cấp, chọn \"Yes\" để tiếp tục;\n"+
				"Nếu chỉ vô tình mở, chọn \"No\" để giữ nguyên trạng thái.\n\n"+
				"Bạn có muốn tiếp tục cài đặt lại?") {
			fmt.Println("Đã huỷ — Giữ nguyên trạng thái cài đặt hiện tại.")
			return
		}
		fmt.Println("    Người dùng xác nhận, tiếp tục cài đặt ghi đè.")
	}

	// 1. Kiểm tra GPU
	fmt.Print("[1/8] Kiểm tra GPU ... ")
	profile, gpuFound := findInstallationGPU()
	if !gpuFound {
		fmt.Println("Không tìm thấy " + gpuVenDev)
		fmt.Println("[!] Không phát hiện card CMP 40HX / 30HX. Dừng quá trình.")
		msgbox("Trình Cài Đặt 40HX / 30HX", "Không tìm thấy card màn hình CMP 40HX / 30HX tương thích.\nQuá trình cài đặt đã dừng lại.", mbIconError)
		return
	}
	fmt.Println("Đã tìm thấy GPU tương thích!")

	// 2. Secure Boot
	fmt.Print("[2/8] Kiểm tra Secure Boot ... ")
	if hxcore.SecureBootOn() && requiresFirmwareSecureBootDisabled(profile, gpuFound) {
		fmt.Println("Đang BẬT!")
		fmt.Println("[!] Secure Boot đang bật, file EFI mở khoá chưa ký sẽ bị BIOS từ chối nạp.")
		msgbox("Trình Cài Đặt 40HX / 30HX (Cần tắt Secure Boot)",
			"Phát hiện Secure Boot đang BẬT, file EFI mở khoá sẽ bị BIOS từ chối nạp.\n\n"+
				"Vui lòng vào BIOS tắt Secure Boot trước khi chạy bộ cài:\n"+
				"  1. Khởi động lại máy, bấm Del / F2 (hoặc F1/F10/F12 tuỳ bo mạch chủ)\n"+
				"  2. Tìm mục Security / Boot\n"+
				"  3. Chuyển Secure Boot sang Disabled\n"+
				"  4. Bấm F10 lưu và khởi động lại vào Windows\n\n"+
				"Đây là bước bắt buộc vì EFI mở khoá không có chữ ký số của Microsoft.",
			mbIconError)
		return
	}
	if !requiresFirmwareSecureBootDisabled(profile, gpuFound) && hxcore.SecureBootOn() {
		fmt.Println("Đang bật; CMP 30HX không dùng EFI 40HX. Khả năng tải driver vẫn cần kiểm tra.")
	} else {
		fmt.Println("Đã tắt / Không khả dụng (OK)")
	}

	// 3. Test Signing
	fmt.Print("[3/8] Kiểm tra Test Signing ... ")
	if hxcore.TestSigningOn() {
		fmt.Println("Đang bật — v2.5+ không cần, có thể tắt bằng: bcdedit /set testsigning off")
	} else {
		fmt.Println("Đã tắt (OK) — v2.5+ hoàn toàn không cần Test Signing")
	}

	// 3.5 GSP
	fmt.Print("[3.5/8] Bật GSP (EnableGpuFirmware) ... ")
	if !firmwareAllowed(profile, gpuFound) {
		fmt.Println("Không áp dụng cho CMP 30HX.")
	} else if hxcore.GspEnabled() {
		if sub, _, fw := hxcore.GspDiag(); sub != "" {
			fmt.Printf("Đã bật (OK) — Class\\%s EnableGpuFirmware=%d\n", sub, fw)
		} else {
			fmt.Println("Đã bật (OK)")
		}
	} else {
		if err := enableGsp(); err != nil {
			_, adapterDiag, _ := hxcore.GspDiag()
			fmt.Println("Cài đặt thất bại:", err)
			if adapterDiag != "" && !strings.Contains(adapterDiag, "Không khớp") {
				fmt.Println("    [!] AdapterString thực tế:", adapterDiag)
			}
			fmt.Println("Không thể đặt EnableGpuFirmware=1:", err)
			recordInstallerFailure("", "install_gsp", string(hxcore.StatusDrvFail), "GSP_ENABLE_FAILED", err.Error(), !isInstallerSilent())
			msgbox("Trình Cài Đặt 40HX / 30HX", "Thiết lập EnableGpuFirmware=1 thất bại (cần quyền Admin).\nSau khi mở khoá có thể bị lỗi Code 43.\nLỗi: "+err.Error(), mbIconError)
			return
		}
		fmt.Println("Đã đặt EnableGpuFirmware=1 (Có hiệu lực sau khi khởi động lại)")
		fmt.Println("    [!] GSP bắt buộc: Nếu không driver sẽ không nhận trạng thái mở khoá -> Lỗi Code 43")
	}

	// 3.6 Nguồn
	fmt.Print("[3.6/8] Thiết lập nguồn (Khởi động nhanh + Tiết kiệm điện PCIe) ... ")
	pwrNotes := applyPowerSettings()
	fmt.Println("Hoàn thành")
	for _, n := range pwrNotes {
		fmt.Println("    - " + n)
	}

	// 4. Driver
	fmt.Println("[4/8] Chuẩn bị driver Gen2 BYOVD (ThrottleStop + WinRing0)...")
	if err := installDrivers(); err != nil {
		fmt.Println("Không thể chuẩn bị driver Gen2:", err)
		recordInstallerFailure("", "install_driver", string(hxcore.StatusDrvFail), hxcore.ClassifyDriverErrorCode(err.Error()), err.Error(), !isInstallerSilent())
		return
	}

	// 4.5 Defender
	fmt.Println("[4.5/8] Defender: không tự thay đổi chính sách loại trừ")
	fmt.Println("      Nếu driver bị chặn, kiểm tra nhật ký bảo mật trước khi tự thêm đúng hai file .sys")
	fmt.Println("      C:\\Windows\\System32\\drivers\\ThrottleStop.sys")
	fmt.Println("      C:\\Windows\\System32\\drivers\\WinRing0x64.sys")

	// 5+6. EFI & Boot Order
	fmt.Println("[5/8]+[6/8] Triển khai EFI mở khoá và mục khởi động firmware...")
	efiOK := installEFI()

	// 7. Gen2 Startup
	fmt.Println("[7/8] Đăng ký tự mở khoá Gen2 khi đăng nhập (Tác vụ SYSTEM + Khoá Run)...")
	setRunKey()
	if err := setupGen2Task(); err != nil {
		fmt.Println("[!]", err)
		msgbox("Trình Cài Đặt 40HX / 30HX (Đăng ký tự chạy thất bại)",
			"Đăng ký tác vụ tự mở khoá Gen2 khi đăng nhập thất bại.\n\n"+
				"Vui lòng chạy lại với quyền Admin bằng lệnh:\n"+
				"  40HXInstaller.exe -task\n\n"+
				"Các bước cài đặt khác đã hoàn thành.", mbIconWarn)
	}

	fmt.Println()
	fmt.Println("Cài đặt hoàn tất!")
	if !firmwareAllowed(profile, gpuFound) {
		fmt.Println("  CMP 30HX không sử dụng EFI/GSP 40HX. Kiểm tra tốc độ PCIe bằng 40HXCheck.exe sau khi khởi động lại.")
		msgbox("Trình Cài Đặt CMP 30HX", "Đã kết thúc quá trình cài đặt. CMP 30HX không sử dụng EFI/GSP 40HX.\nKiểm tra nhật ký và tốc độ PCIe sau khi khởi động lại.", mbIconInfo)
		return
	}
	if efiOK {
		fmt.Println("  Lần khởi động tiếp theo: Firmware sẽ tự chạy '40HX Unlock' (Mở khoá Tensor) -> Vào Windows")
	} else {
		fmt.Println("  [!] Chưa triển khai EFI mở khoá hiệu năng — Hiệu năng tạm thời chưa mở khoá,")
		fmt.Println("      Làm theo hướng dẫn (mbr2gpt/cài thủ công) rồi chạy lại bộ cài.")
	}
	fmt.Println("  GSP đã bật: Driver hoạt động ở chế độ GSP-RM, sau mở khoá không lo lỗi Code 43")
	fmt.Println("  Sau khi đăng nhập: Gen2 tự động mở khoá (chạy ẩn, không hiện cửa sổ)")
	fmt.Println("  [!] Quá trình cài đặt không ép xung PCIe ngay, chỉ kích hoạt khi đăng nhập sau reboot (tránh xung đột driver)")
	fmt.Println("  Kiểm tra sau reboot: Chạy 40HXCheck.exe kiểm tra trạng thái mở khoá (SS0=0x88888888 là thành công)")

	efiNote := ""
	if efiOK {
		efiNote = "Lưu ý khi khởi động lại máy:\n" +
			"  · Nếu màn hình đen / hiển thị log chữ 40HX khoảng 10~30 giây là bình thường (đang mở khoá)\n" +
			"  · Sau khi mở khoá xong sẽ tự động vào Windows bình thường\n\n" +
			"Nếu khởi động lại vào thẳng Windows mà không qua màn hình mở khoá, hãy vào BIOS (Del/F2):\n" +
			"  1. Tắt Secure Boot\n" +
			"  2. Tắt Fast Boot\n" +
			"  3. Đặt '40HX Unlock' làm mục khởi động đầu tiên\n" +
			"     (Nếu danh sách chỉ có Windows Boot Manager, hãy tắt CSM)\n"
	} else {
		efiNote = "[!] Lần này chưa triển khai EFI mở khoá hiệu năng:\n" +
			"  · Hiệu năng tạm thời giữ nguyên\n" +
			"  · Tác vụ tự mở khoá Gen2 đã đăng ký thành công, không bị ảnh hưởng\n"
	}
	msgbox("Trình Cài Đặt 40HX / 30HX (Cài đặt hoàn tất)",
		"✅ Cài đặt hoàn tất! "+map[bool]string{true: "Sau khi khởi động lại sẽ tự động mở khoá.", false: "Phần Gen2 đã sẵn sàng."}[efiOK]+"\n\n"+
			efiNote+
			"\nSau khi vào lại Windows:\n"+
			"  · Chạy file 40HXCheck.exe để kiểm tra — Nếu báo\n"+
			"    'Mở khoá thành công: Tensor tối đa (SS0=0x88888888)' là hoàn tất\n"+
			"  · Nếu báo chưa mở khoá, công cụ sẽ hướng dẫn bước xử lý (bật Above 4G, v.v.)\n\n"+
			"· GSP đã bật (EnableGpuFirmware=1)\n"+
			"· Đã tắt Khởi động nhanh và Tiết kiệm điện PCIe (ASPM)\n"+
			"· Gen2 sẽ tự động mở khoá khi đăng nhập\n\n"+
			"Nhật ký chi tiết: "+filepath.Join(os.TempDir(), "40HX_installer.log"),
		mbIconInfo)
}

func installDrivers() error {
	directory := hxcore.PdDrvDir()
	if err := os.MkdirAll(directory, 0o755); err != nil {
		return err
	}
	for _, path := range []string{filepath.Dir(directory), directory} {
		info, err := os.Lstat(path)
		if err != nil || !info.IsDir() {
			return fmt.Errorf("thư mục driver không hợp lệ: %s: %w", path, err)
		}
	}
	for _, name := range []string{"ThrottleStop.sys", "WinRing0x64.sys"} {
		data, err := embedded.ReadFile("embed/" + name)
		if err != nil {
			return err
		}
		path := filepath.Join(directory, name)
		file, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o644)
		if errors.Is(err, os.ErrExist) {
			info, statErr := os.Lstat(path)
			existing, readErr := os.ReadFile(path)
			if statErr != nil || readErr != nil || !info.Mode().IsRegular() || !bytes.Equal(existing, data) {
				return fmt.Errorf("bản sao driver đã tồn tại và khác nội dung: %s", path)
			}
			continue
		}
		if err != nil {
			return err
		}
		_, writeErr := file.Write(data)
		closeErr := file.Close()
		if err := errors.Join(writeErr, closeErr); err != nil {
			_ = os.Remove(path)
			return err
		}
	}
	fmt.Println("Driver Gen2 đã được lưu trong ProgramData. Phiên unlock sẽ nạp driver khi cần.")
	return nil
}

func setupBootEntry() error {
	// Bỏ qua nếu mục "40HX Unlock" đã tồn tại
	if out, _ := hxcore.RunOut("bcdedit.exe", "/enum", "firmware"); strings.Contains(out, bootDesc) {
		fmt.Println("    Mục khởi động đã tồn tại, bỏ qua")
		return nil
	}
	// 1. copy {bootmgr} làm mẫu
	out, err := hxcore.RunOut("bcdedit.exe", "/copy", "{bootmgr}", "/d", bootDesc)
	if err != nil {
		return fmt.Errorf("bcdedit copy: %v", err)
	}
	re := regexp.MustCompile(`\{([0-9a-fA-F-]{36})\}`)
	m := re.FindStringSubmatch(out)
	if len(m) < 2 {
		return errors.New("Không thể phân tích đầu ra bcdedit: " + out)
	}
	guid := m[1]
	cleanup := func() { hxcore.RunOut("bcdedit.exe", "/delete", "{"+guid+"}", "/f") }

	// 2. Tìm ký tự ổ đĩa ESP (mountvol)
	esp := hxcore.MountESP()
	if esp == "" {
		cleanup()
		return errors.New("Không thể gắn kết phân vùng ESP")
	}
	defer hxcore.UnmountESP(esp)

	// 3. set device + path
	if _, err := hxcore.RunOut("bcdedit.exe", "/set", "{"+guid+"}", "device", "partition="+esp+":"); err != nil {
		cleanup()
		return err
	}
	path := efiDir + "\\" + efiFile // \EFI\40HX\40HXUNLK.EFI
	if _, err := hxcore.RunOut("bcdedit.exe", "/set", "{"+guid+"}", "path", path); err != nil {
		cleanup()
		return err
	}
	// 4. displayorder addfirst
	if _, err := hxcore.RunOut("bcdedit.exe", "/set", "{fwbootmgr}", "displayorder", "{"+guid+"}", "/addfirst"); err != nil {
		cleanup()
		return err
	}
	fmt.Printf("    Mục khởi động %s đã được đặt ưu tiên đầu tiên\n", guid)
	return nil
}

func setRunKey() {
	exe, err := os.Executable()
	if err != nil {
		fmt.Println("  [!] Không thể lấy đường dẫn file exe:", err)
		return
	}
	abs, _ := filepath.Abs(exe)
	val := fmt.Sprintf("\"%s\" -gen2 -silent", abs)
	k, err := registry.OpenKey(registry.CURRENT_USER,
		`Software\Microsoft\Windows\CurrentVersion\Run`, registry.SET_VALUE)
	if err != nil {
		k, _, err = registry.CreateKey(registry.CURRENT_USER,
			`Software\Microsoft\Windows\CurrentVersion\Run`, registry.SET_VALUE)
	}
	if err != nil {
		fmt.Println("  [!] Ghi khóa Run thất bại:", err)
		return
	}
	defer k.Close()
	if err := k.SetStringValue("40HXGen2", val); err != nil {
		fmt.Println("  [!] Thiết lập khóa Run thất bại:", err)
		return
	}
	fmt.Println("  Đã ghi khóa Run Gen2 (HKCU, nạp tạm thời khi đăng nhập; tác vụ SYSTEM là kênh chính thức): " + abs)
}

func setupGen2Task() error {
	exe, err := os.Executable()
	if err != nil {
		return fmt.Errorf("Không thể lấy đường dẫn file exe: %v", err)
	}
	abs, _ := filepath.Abs(exe)
	tn := gen2TaskName
	var lastErr string
	for attempt := 1; attempt <= 3; attempt++ {
		out, cerr := hxcore.RunOut("schtasks.exe", "/create", "/tn", tn,
			"/tr", fmt.Sprintf("\"%s\" -gen2 -silent -guard", abs),
			"/sc", "onlogon", "/ru", "SYSTEM", "/delay", "0000:10", "/f")
		if cerr == nil {
			fmt.Println("  Tác vụ Gen2 đã đăng ký (SYSTEM, độ trễ đăng nhập 30s, chạy ngầm): " + abs)
			return nil
		}
		lastErr = strings.TrimSpace(out)
		if attempt < 3 {
			fmt.Printf("  [!] Đăng ký tác vụ thất bại (lần %d), đang thử lại... (%s)\n", attempt, lastErr)
			time.Sleep(800 * time.Millisecond)
		}
	}
	return fmt.Errorf("Tạo tác vụ tự động Gen2 thất bại (đã thử lại): %s\n      Có thể thủ công: Chạy 40HXInstaller.exe -task với quyền Administrator", lastErr)
}

// ===================== Gen2 解锁 (原生, 无 python) =====================

const expXP3G30HXRiskWarning = "[CẢNH BÁO RỦI RO 30HX] Cờ thử nghiệm -exp-xp3g-30hx đang được bật: chương trình sẽ kiểm tra XP3G_PLM (0x0008E1B0) và có thể ghi bảng XP3G slots 0 & 3 trước XVE_OVR trên CMP 30HX (tắt mặc định, giữ kẹp Gen2 và tắt Stage 2/PnP reset). Nếu hệ thống treo hoặc mất hình, hãy tắt nguồn hoàn toàn (cold boot) và chạy lại không có cờ này."

var lastGen2CanRetryXP3G atomic.Bool

func buildGen2StartupInputFromCheck(hasFlag func(string) bool, userIsAdmin, autoHard bool, retry int) hxcore.Gen2StartupInput {
	input := hxcore.Gen2StartupInput{
		TargetGen:        2,
		ForceRoot:        hasFlag("-force-root-gen2") || hasFlag("-force-root-gen3") || hasFlag("-gen2-30hx") || hasFlag("-gen3-30hx") || hasFlag("-exp-xp3g-30hx"),
		AllowStage2:      hasFlag("-hard") || autoHard,
		UserIsAdmin:      userIsAdmin,
		PrepareGSP:       true,
		RetryDepth:       retry,
		ExperimentalXP3G: hasFlag("-exp-xp3g-30hx"),
	}
	if hasFlag("-gen3") || hasFlag("-gen3-30hx") || hasFlag("-force-root-gen3") {
		input.TargetGen = 3
	}
	return input
}

func buildNegotiationOptionsForProfile(input hxcore.Gen2StartupInput, profile hxcore.GPUProfile) hxcore.NegotiationOptions {
	targetGen := input.TargetGen
	if profile.MaxSupportedGen > 0 && targetGen > profile.MaxSupportedGen {
		targetGen = profile.MaxSupportedGen
	}
	if (profile.DeviceID == 0x2189 || profile.Family == "TU116") && targetGen > 2 {
		targetGen = 2
	}
	forceRoot := input.ForceRoot || profile.DeviceID == 0x2189 || profile.DeviceID == 0x1F0B || profile.RequiresMMIO
	allowStage2 := input.AllowStage2 && profile.DeviceID != 0x2189 && profile.Family != "TU116"
	return hxcore.NegotiationOptions{
		TargetGen:        targetGen,
		ForceRoot:        forceRoot,
		AllowStage2:      allowStage2,
		UserIsAdmin:      input.UserIsAdmin,
		ExperimentalXP3G: input.ExperimentalXP3G,
	}
}

func gen2Main() {
	gen2MainWithOptions(false)
}

func gen2MainWithOptions(forceXP3G bool) {
	lastGen2CanRetryXP3G.Store(false)
	input := buildGen2StartupInputFromCheck(hasArg, isAdmin(), gen2AutoHardEnabled(), retryDepth())
	if forceXP3G {
		input.ForceRoot = true
		input.ExperimentalXP3G = true
	}
	if input.ExperimentalXP3G {
		fmt.Println(expXP3G30HXRiskWarning)
	}
	result := hxcore.RunGen2Startup(input, hxcore.Gen2StartupHooks{
		AcquireSingleInstance: gen2AcquireSingleInstance,
		WaitForDriver:         func() { waitForNvDriver(60 * time.Second) },
		RunScoped:             func(fn func(hxcore.HardwareBus) error) error { return hxcore.RunScopedBus(true, fn) },
		Negotiate: func(bus hxcore.HardwareBus, input hxcore.Gen2StartupInput) (*hxcore.NegotiationVerdict, error) {
			var gpuBDF uint32
			var profile hxcore.GPUProfile
			found := false
			for attempt := 1; attempt <= 3; attempt++ {
				gpuBDF, profile, found = hxcore.FindGPUPCIWithBus(bus)
				if found {
					break
				}
				if attempt < 3 {
					fmt.Printf("[Gen2] Chưa định vị được GPU được hỗ trợ, thử lại sau 2s (%d/3)...\n", attempt)
					time.Sleep(2 * time.Second)
				}
			}
			if !found {
				fmt.Println("[Gen2] Không thể định vị GPU được hỗ trợ (40HX/30HX). Vui lòng gửi file log.")
				gen2StatusFail("Không tìm thấy GPU được hỗ trợ trên bus PCI")
				gen2Notify("Không tìm thấy GPU được hỗ trợ trên bus PCI.\nVui lòng kiểm tra lại card và driver.")
				return nil, nil
			}
			if input.PrepareGSP && profile.HasSafePL0 {
				ensureGspSilent()
			}
			opts := buildNegotiationOptionsForProfile(input, profile)
			targetGen := opts.TargetGen
			if input.TargetGen > targetGen {
				fmt.Printf("[Gen] Mục tiêu được hỗ trợ cho %s tối đa là Gen%d. Chuyển về Gen%d.\n", profile.Name, targetGen, targetGen)
			}
			gpuBus := (gpuBDF >> 8) & 0xFF
			fmt.Printf("[Gen%d] %s tại %02x:%02x.%x\n", targetGen, profile.Name, gpuBus, (gpuBDF>>3)&0x1F, gpuBDF&7)
			fmt.Printf("[Gen%d] Khởi chạy LinkNegotiator cho %s (DEV_%04X)...\n", targetGen, profile.Name, profile.DeviceID)
			verdict, err := hxcore.NewLinkNegotiator(bus).ExecuteNegotiation(gpuBDF, profile, opts)
			if verdict != nil && verdict.DiagnosticReport != "" {
				fmt.Printf("[Gen%d] Chẩn đoán: %s\n", targetGen, verdict.DiagnosticReport)
			}
			if err != nil {
				fmt.Printf("[Gen%d][!] Lỗi thương lượng link: %v\n", targetGen, err)
				gen2StatusFail(fmt.Sprintf("Lỗi thương lượng link: %v", err))
				return verdict, err
			}
			return verdict, nil
		},
		WriteStatus: hxcore.WriteStructuredGen2Status,
		RetryDisposition: func(verdict *hxcore.NegotiationVerdict) hxcore.Gen2RetryDisposition {
			if verdict.Success {
				return hxcore.Gen2RetryClear
			}
			if verdict.NeedsRetry && hxcore.DriverStrategy() != hxcore.DriverStrategyResident {
				return hxcore.Gen2RetrySchedule
			}
			return hxcore.Gen2RetryNone
		},
		ApplyRetry: func(disposition hxcore.Gen2RetryDisposition, depth int) {
			if disposition == hxcore.Gen2RetryClear {
				deleteGen2Retry()
			}
			if disposition == hxcore.Gen2RetrySchedule {
				scheduleGen2Retry(depth)
			}
		},
	})
	gen2Succeeded = result.Err == nil && result.StatusWriteError == nil &&
		(result.Skipped || (result.Verdict != nil && result.Verdict.Success))
	if result.StatusWriteError != nil {
		fmt.Printf("[Gen2] Ghi file trạng thái thất bại: %v\n", result.StatusWriteError)
		recordInstallerFailure("", "gen2_status_write", string(hxcore.StatusDrvFail), "STATUS_WRITE_FAILED", result.StatusWriteError.Error(), !isInstallerSilent())
		gen2Notify("Không thể lưu kết quả Gen2: " + result.StatusWriteError.Error())
	}
	if result.Skipped {
		fmt.Println("[Gen2] Một tiến trình Gen2 khác đang chạy, bỏ qua (bảo vệ đơn phiên)")
		return
	}
	if result.Err != nil {
		if result.NegotiationError == nil {
			fmt.Println("[Gen2] Lỗi phiên driver:", result.Err)
			recordInstallerFailure("", "gen2_driver", string(hxcore.StatusDrvFail), hxcore.ClassifyDriverErrorCode(result.Err.Error()), result.Err.Error(), !isInstallerSilent())
			gen2Notify("Lỗi phiên driver: " + result.Err.Error())
		}
		return
	}
	if result.StatusWriteError != nil || result.Verdict == nil {
		return
	}
	verdict := result.Verdict
	lastGen2CanRetryXP3G.Store(verdict.CanRetryXP3G)
	fmt.Printf("[Gen%d] %s\n", verdict.TargetGen, verdict.Verdict)
	if !verdict.Success {
		recordInstallerFailure("", "gen2_negotiate", string(verdict.StatusContract.StatusCode), verdict.StatusContract.ErrorCode, verdict.Verdict, !isInstallerSilent())
	}
	icon := uint(mbIconInfo)
	if !verdict.Success {
		icon = mbIconError
	}
	txt := fmt.Sprintf("Băng thông PCIe: Hiện tại Gen%d x%d (Mục tiêu Gen%d)\n%s\n", verdict.CurrentSpeed, verdict.CurrentWidth, verdict.TargetGen, verdict.Verdict)
	if verdict.StatusContract.StatusCode == hxcore.StatusHwLimit {
		txt += "Kiểm tra thiết lập BIOS khe cắm, riser/dây nối hoặc giới hạn VBIOS/Strap."
	}
	msgbox(fmt.Sprintf("%s Gen%d", verdict.Profile.Name, verdict.TargetGen), txt, icon)
}

// probe30HX: Chẩn đoán chỉ đọc PCIe và BAR0 cho GPU NVIDIA được hỗ trợ.
func formatPlatformProbe(snapshot hxcore.PlatformDiagnostics) string {
	var out strings.Builder
	fmt.Fprintf(&out, "[Probe] GPU: %s DEV_%04X tại %02x:%02x.%x\n", snapshot.GPUName, snapshot.DeviceID.Value, snapshot.GPUBDF>>8, (snapshot.GPUBDF>>3)&31, snapshot.GPUBDF&7)
	field := func(name string, value hxcore.DiagnosticField) {
		if value.Error != "" {
			fmt.Fprintf(&out, "[Probe] %s: lỗi đọc (%s)\n", name, value.Error)
		} else {
			fmt.Fprintf(&out, "[Probe] %s=0x%08X\n", name, value.Value)
		}
	}
	field("Root BDF", snapshot.RootBDF)
	field("Root Vendor ID", snapshot.RootVendorID)
	field("Root Device ID", snapshot.RootDeviceID)
	field("GPU LNKCAP", snapshot.LNKCAP)
	field("GPU LNKCAP2", snapshot.LNKCAP2)
	field("GPU LNKSTA", snapshot.LNKSTA)
	field("GPU LNKCTL2 TLS", snapshot.TLS)
	field("Root LNKCAP", snapshot.RootLNKCAP)
	field("Root LNKCAP2", snapshot.RootLNKCAP2)
	field("Root LNKSTA", snapshot.RootLNKSTA)
	field("Root LNKCTL2 TLS", snapshot.RootTLS)
	field("BAR0 raw", snapshot.BAR0)
	if snapshot.BAR0.Error == "" {
		fmt.Fprintf(&out, "[Probe] BAR0=0x%016X\n", snapshot.BAR0Address)
	}
	if snapshot.BOOT0.Error == hxcore.ErrFamilyMismatch.Error() {
		fmt.Fprintf(&out, "[Probe] NV_PMC_BOOT_0=0x%08X: không đọc MMIO mở rộng (%s)", snapshot.BOOT0.Value, snapshot.BOOT0.Error)
		if snapshot.BOOT0.Value&0xFFFF0000 == 0xBADF0000 {
			out.WriteString(" [PLM/PRIV_MASKED: chưa xác minh nguyên nhân]")
		}
		out.WriteByte('\n')
	} else {
		field("NV_PMC_BOOT_0", snapshot.BOOT0)
	}
	field("PCIe Link Speed", snapshot.LinkSpeed)
	field("PCIe Link Width", snapshot.LinkWidth)
	if len(snapshot.MMIORegisters) > 0 {
		out.WriteString("[Probe] Thanh ghi raw; ý nghĩa XP3G/Fuse và trạng thái PHY trên TU116 chưa được xác minh.\n")
		out.WriteString(hxcore.FormatMMIOSnapshots(snapshot.MMIORegisters))
	}
	return out.String()
}

func probe30HX() {
	fmt.Println("=== Chẩn đoán chỉ đọc PCIe/BAR0 ===")
	err := hxcore.RunScopedBus(true, func(bus hxcore.HardwareBus) error {
		snapshot, err := hxcore.CollectPlatformDiagnostics(bus)
		if err != nil {
			fmt.Printf("[!] Không thu thập được chẩn đoán GPU: %v\n", err)
			return nil
		}
		fmt.Print(formatPlatformProbe(snapshot))
		return nil
	})
	if err != nil {
		fmt.Printf("[!] Lỗi khởi tạo phiên driver chẩn đoán: %v\n", err)
	}
}

// ---------- v3.0.1: Daemon thường trú (khi chính sách driver=resident, khởi chạy từ tác vụ đăng nhập -guard) ----------
const gen2GuardInterval = 1 * time.Minute

func residentGuard() {
	fmt.Println("[Giám sát] Khởi động daemon thường trú: Mỗi 1 phút kiểm tra mục tiêu Gen2 (TLS), tự động huấn luyện lại nếu mất cấu hình (TLS<2); dừng khi đăng xuất hoặc tác vụ kết thúc.")
	for {
		time.Sleep(gen2GuardInterval)
		st := hxcore.ReadUnlockStateV2(0, 0)
		if st.Speed >= 2 || st.TLS >= 2 {
			continue // Mục tiêu vẫn duy trì: Hiện tại Gen2 hoặc hạ tốc khi rảnh là bình thường
		}
		fmt.Println("[Giám sát] Phát hiện Speed<2 && TLS<2 — Mất cấu hình mở khoá Gen2, tự động mở khoá lại...")
		gen2Main()
	}
}

// ---------- v2.6.0: Gen2 自动重试 + Stage2 自动回退开关 + 策略配置 ----------

// retryDepth: 当前自动重试深度(-retrydepth=N, 0=登录任务首次执行)
func retryDepth() int {
	for _, a := range os.Args {
		if strings.HasPrefix(a, "-retrydepth=") {
			if n, err := strconv.Atoi(strings.TrimPrefix(a, "-retrydepth=")); err == nil && n > 0 {
				return n
			}
		}
	}
	return 0
}

// gen2AutoHardEnabled: Stage2(Link Disable + PnP 恢复)自动执行开关, 默认开。
// 关闭: reg add HKLM\SOFTWARE\40HXUnlock /v Gen2AutoHard /t REG_DWORD /d 0 /f
// (40HX 是唯一显示卡、不希望登录后链路瞬断数秒黑屏的用户可关)
func gen2AutoHardEnabled() bool {
	return hxcore.ConfigInt("Gen2AutoHard", 1) != 0
}

// scheduleGen2Retry: 失败后安排一次性自动重试(SYSTEM, 静默, 默认 15 分钟后)。
// 覆盖"开机后驱动/GSP 就绪慢""链路状态恰好卡住"等时序类失败(社区 #12);
// depth 为已重试次数, 超出策略预算(Gen2RetryCount)即不再排; 成功路径 deleteGen2Retry。
func scheduleGen2Retry(depth int) {
	count, interval := hxcore.Gen2RetryPolicy()
	if depth >= count {
		fmt.Printf("[Gen2] 自动重试预算已用完(%d/%d), 等下次登录再试\n", depth, count)
		return
	}
	t := time.Now().Add(time.Duration(interval) * time.Minute)
	if t.Day() != time.Now().Day() {
		fmt.Println("[Gen2] Gần nửa đêm, bỏ qua lịch trình thử lại lần này (tác vụ once qua ngày không đáng tin cậy)")
		return
	}
	exe, err := os.Executable()
	if err != nil {
		return
	}
	abs, _ := filepath.Abs(exe)
	out, err := hxcore.RunOut("schtasks.exe", "/create", "/tn", gen2RetryTask,
		"/tr", fmt.Sprintf("\"%s\" -gen2 -silent -retrydepth=%d", abs, depth+1),
		"/sc", "once", "/st", t.Format("15:04"), "/ru", "SYSTEM", "/f")
	if err != nil {
		fmt.Printf("[Gen2] Tạo tác vụ thử lại thất bại (không ảnh hưởng mở khoá): %s\n", strings.TrimSpace(out))
		return
	}
	fmt.Printf("[Gen2] Đã lên lịch tự động thử lại sau %d phút (%d/%d, tác vụ %s)\n", interval, depth+1, count, gen2RetryTask)
}

// deleteGen2Retry: Xoá tác vụ thử lại nếu có sau khi đạt Gen2 thành công
func deleteGen2Retry() {
	hxcore.RunOut("schtasks.exe", "/delete", "/tn", gen2RetryTask, "/f")
}

// gen2AcquireSingleInstance: v2.6.0 Bảo vệ đơn phiên bản
func gen2AcquireSingleInstance() (bool, func()) {
	name, _ := windows.UTF16PtrFromString("Global\\40HXGen2SingleInstance")
	h, err := windows.CreateMutex(nil, true, name)
	if err != nil {
		fmt.Println("[Gen2] Tạo mutex đơn phiên bản thất bại, bỏ qua:", err)
		return true, func() {}
	}
	if windows.GetLastError() == windows.ERROR_ALREADY_EXISTS {
		_ = windows.CloseHandle(windows.Handle(h))
		return false, nil
	}
	return true, func() {
		_ = windows.ReleaseMutex(windows.Handle(h))
		_ = windows.CloseHandle(windows.Handle(h))
	}
}

// waitForNvDriver: Đợi driver nvlddmkm chuyển sang trạng thái RUNNING
func waitForNvDriver(timeout time.Duration) bool {
	deadline := time.Now().Add(timeout)
	for {
		out, _ := hxcore.RunOut("sc.exe", "query", "nvlddmkm")
		if strings.Contains(out, "does not exist") || strings.Contains(out, "chưa cài đặt") ||
			strings.Contains(out, "1060") {
			fmt.Println("[Gen2] Không phát hiện dịch vụ nvlddmkm, bỏ qua chờ đợi và tiếp tục mở khoá")
			return true
		}
		if strings.Contains(out, "RUNNING") {
			// Thêm độ trễ 3 giây sau khi service khởi động để GPU phụ trên hệ thống APU kịp nạp ngữ cảnh PnP
			time.Sleep(3 * time.Second)
			return true
		}
		if time.Now().After(deadline) {
			fmt.Printf("[Gen2] nvlddmkm không chuyển sang RUNNING trong vòng %s (xem log), tiếp tục mở khoá\n", timeout)
			return false
		}
		fmt.Println("[Gen2] Đang chờ nvlddmkm sẵn sàng...")
		time.Sleep(2 * time.Second)
	}
}

// gen2Notify: Thông báo lỗi; chế độ im lặng không hiện hộp thoại
func gen2Notify(txt string) {
	if !hasArg("-silent") && !hasArg("-y") {
		msgbox("40HX Gen2", txt, mbIconError)
	}
}

// gen2StatusFail: Ghi lý do Gen2 không thực thi/thất bại vào file trạng thái
func gen2StatusFail(reason string) {
	ident := map[bool]string{true: "Quản trị viên/SYSTEM", false: "Người dùng thường (Bị hạn chế)"}[isAdmin()]
	code := hxcore.StatusDrvFail
	errCode := "DRV_BLOCKED"
	low := strings.ToLower(reason)
	if strings.Contains(low, "pci") || strings.Contains(low, "không tìm thấy") || strings.Contains(low, "chưa định vị") {
		code = hxcore.StatusNoGPU
		errCode = "GPU_NOT_FOUND"
	}
	_ = hxcore.WriteStructuredGen2Status(hxcore.StatusContract{
		StatusCode: code,
		ErrorCode:  errCode,
		Details: []string{
			"❌ Gen2 Chưa thực thi: " + reason,
			"Quyền thực thi: " + ident,
		},
	})
}

// ===================== Gỡ cài đặt / Trạng thái =====================

func uninstall() bool {
	if !isAdmin() {
		fmt.Println("[!] Cần quyền quản trị viên.")
		msgbox("Bộ cài đặt 40HX", "Cần quyền quản trị viên.\nVui lòng nhấp chuột phải vào chương trình -> Chọn Run as administrator.", mbIconError)
		return false
	}
	if lockOnce(`Local\40HXUninstaller_v1`) == nil {
		msgbox("Bộ cài đặt 40HX", "Chương trình gỡ cài đặt đang chạy, vui lòng không nhấp trùng lặp.", mbIconInfo)
		return false
	}
	fmt.Printf("=== Gỡ cài đặt mở khoá 40HX (%s Cấp thành phần) ===\n", hxcore.AppVersion)
	fmt.Print("[1/8] Xoá tác vụ lịch trình ... ")
	if rem := hxcore.UninstallTasks(); len(rem) > 0 {
		fmt.Println("Hoàn thành")
	} else {
		fmt.Println("Không tìm thấy (bỏ qua)")
	}
	fmt.Print("[2/8] Xoá khoá Run tự khởi động Gen2 ... ")
	hxcore.UninstallRunKey()
	fmt.Println("Hoàn thành")
	fmt.Print("[3/8] Xoá EFI mở khoá trong ESP ... ")
	removedEFI, espErr := hxcore.UninstallEspEfiChecked()
	switch {
	case espErr != nil:
		fmt.Println("Khôi phục EFI thất bại:", espErr)
	case removedEFI:
		fmt.Println("Hoàn thành")
	default:
		fmt.Println("Không tìm thấy/bỏ qua")
	}
	fmt.Print("[4/8] Xoá mục khởi động firmware '40HX Unlock' ... ")
	switch {
	case espErr != nil:
		fmt.Println("Bỏ qua vì khôi phục EFI chưa hoàn tất")
	case hxcore.UninstallBootEntry():
		fmt.Println("Hoàn thành")
	default:
		fmt.Println("Không tìm thấy (có thể đã được gỡ bỏ)")
	}
	fmt.Println("[5/8] Dừng và xoá dịch vụ driver...")
	hxcore.UninstallDriverServices()
	fmt.Println("[6/8] Xoá file driver...")
	hxcore.UninstallDriverFiles()
	fmt.Print("[6.5/8] Xoá EnableGpuFirmware (khôi phục GSP về tắt mặc định) ... ")
	switch {
	case espErr != nil:
		fmt.Println("Bỏ qua vì khôi phục EFI chưa hoàn tất")
	case hxcore.UninstallGspKey():
		fmt.Println("Hoàn thành")
	default:
		fmt.Println("Không tìm thấy (bỏ qua)")
	}
	fmt.Print("[6.6/8] Dọn dẹp ProgramData + khoá chính sách ... ")
	hxcore.UninstallProgramData()
	fmt.Println("Hoàn thành")
	fmt.Println("[6.7/8] Giữ nguyên Defender exclusions — không xoá mù policy do bản cũ hoặc người dùng tạo")
	fmt.Println("[7/8] Kiểm tra tàn dư...")
	left := hxcore.CheckLeftover()
	fmt.Println()
	icon := uint(mbIconInfo)
	completed := espErr == nil && len(left) == 0
	message := "Gỡ cài đặt hoàn tất."
	if !completed {
		icon = mbIconError
		message = "Gỡ cài đặt chưa hoàn tất. Xem nhật ký để biết các mục cần xử lý."
	}
	fmt.Println(message, "Khuyến nghị khởi động lại máy tính.")
	fmt.Println("  Lưu ý: Thiết lập nguồn khi cài đặt (Fast Startup/ASPM) được giữ nguyên, cách khôi phục xem README §2.4.")
	txt := message + "\nKhuyến nghị khởi động lại máy tính.\n\nThiết lập nguồn khi cài đặt (Fast Startup/ASPM) được giữ nguyên. Xem README §2.4.\n"
	if espErr != nil {
		txt += "\nKhôi phục EFI thất bại: " + espErr.Error()
	}
	if len(left) > 0 {
		details := "\nVẫn còn tàn dư:\n" + strings.Join(left, "\n")
		fmt.Println(details)
		txt += details
	}
	txt += "\nNhật ký chi tiết: " + filepath.Join(os.TempDir(), "40HX_installer.log")
	msgbox("Bộ cài đặt 40HX", txt, icon)
	return completed
}

func status() {
	prof, gpuOK := hxcore.FindGPUWithProfile()
	cardName := "40HX"
	if gpuOK {
		cardName = prof.Name
	}
	fmt.Printf("=== Trạng thái mở khoá %s ===\n", cardName)
	sb := hxcore.SecureBootOn()
	ts := hxcore.TestSigningOn()
	fmt.Printf("Phát hiện GPU %s: %v\n", cardName, gpuOK)
	fmt.Printf("Secure Boot: %v\n", sb)
	fmt.Printf("Testsigning: %v\n", ts)

	gs := false
	if gpuOK && !prof.FirmwareUnlock {
		fmt.Printf("Phần cứng GPU: %s (%s, DEV_%04X)\n", prof.Name, prof.Family, prof.DeviceID)
		fmt.Println("Firmware GSP: Không cần (Kiến trúc TU116 không phụ thuộc GSP-RM)")
	} else {
		gs = hxcore.GspEnabled()
		fmt.Printf("Bật GSP (EnableGpuFirmware=1): %v\n", gs)
		if sub, adapter, fw := hxcore.GspDiag(); sub != "" {
			fmt.Printf("  Khoá GSP: Class\\%s (fw=%d)\n", sub, fw)
			fmt.Printf("  AdapterString: %s\n", adapter)
		} else {
			fmt.Println("  [!] " + adapter)
		}
	}
	dep := hxcore.InspectGen2Drivers()
	if !hxcore.Gen2DriversDeployedOnce() {
		fmt.Println("Driver Gen2: Chưa từng triển khai — chạy bộ cài đặt và khởi động lại để có hiệu lực")
	} else {
		for _, d := range dep {
			svcS := "Chưa đăng ký"
			if d.SvcReg {
				svcS = d.SvcStart
				if d.SvcRunning {
					svcS += "/Đang chạy"
				}
			}
			fmt.Printf("Driver Gen2 %-16s Nguồn sao lưu=%v  System32=%s  Dịch vụ=%s\n",
				d.File, map[bool]string{true: "OK", false: "Không"}[d.BackupOK], d.SysState.String(), svcS)
		}
	}
	if ex, err := hxcore.DefenderExclusionsPresent(); err != nil {
		fmt.Println("Loại trừ Defender: Truy vấn thất bại (" + err.Error() + ")")
	} else if ex {
		fmt.Println("Loại trừ Defender: Đã thêm danh sách trắng (OK)")
	} else {
		fmt.Println("Loại trừ Defender: Còn thiếu — phần mềm diệt virus có thể xoá nhầm driver")
	}
	st := hxcore.ReadUnlockStateV2(5, 800)
	tsRun := st.TSOK
	winringRun := st.WinRingOK
	speed := st.Speed
	ss0 := st.SS0
	ss0ok := st.SS0OK

	if gpuOK && !prof.FirmwareUnlock {
		fmt.Printf("WinRing0 (Truy cập PCI Config): %v\n", winringRun)
		fmt.Printf("ThrottleStop: %v (30HX không cần driver này)\n", tsRun)
		if winringRun {
			fmt.Printf("Băng thông PCIe: Gen%d\n", speed)
		} else {
			fmt.Println("Driver chưa chạy (cần WinRing0 để kiểm tra và huấn luyện lại PCIe)")
		}
	} else {
		fmt.Printf("ThrottleStop: %v\n", tsRun)
		fmt.Printf("WinRing0: %v\n", winringRun)
		if tsRun && winringRun {
			fmt.Printf("Băng thông PCIe: Gen%d\n", speed)
			if ss0ok {
				fmt.Printf("SS0 (Hashrate): 0x%08x %s\n", ss0, map[bool]string{true: "(Đã mở khoá)", false: "(Khoá)"}[st.Unlocked])
			}
		} else {
			fmt.Println("Driver chưa chạy (sẵn sàng kiểm tra Gen2/trạng thái sau khi cài đặt)")
		}
	}

	diag := []string{}
	if !gpuOK {
		diag = append(diag, fmt.Sprintf("· Không phát hiện %s —— Vui lòng kiểm tra cắm card và cài driver", cardName))
	}
	if gpuOK && !prof.FirmwareUnlock {
		if !winringRun {
			diag = append(diag, "· Driver WinRing0 chưa chạy: Chạy thủ công 40HXInstaller.exe -gen2 hoặc khởi động lại hệ thống")
		} else {
			diag = append(diag, fmt.Sprintf("· Băng thông PCIe hiện tại: Gen%d", speed))
			if speed < 2 {
				diag = append(diag, "· Link vẫn là Gen1: Cần kiểm tra tốc độ khe cắm BIOS mainboard, dây cáp riser hoặc giới hạn VBIOS/Strap")
			}
		}
	} else {
		if sb {
			diag = append(diag, "· Secure Boot đang bật: Cần vào BIOS tắt đi, nếu không EFI mở khoá sẽ bị từ chối")
		}
		if ts {
			diag = append(diag, "· Testsigning đang bật — v2.5 không cần thiết, có thể chạy bcdedit /set testsigning off để tắt")
		}
		if !gs {
			diag = append(diag, "· GSP chưa bật: Có thể đen màn hình sau khi mở khoá. Chạy bộ cài đặt (tự động bật EnableGpuFirmware=1)")
		}
		if !tsRun || !winringRun {
			diag = append(diag, "· Driver chưa chạy: Sẽ tự khởi động sau khi đăng nhập; hoặc chạy thủ công 40HXInstaller.exe -gen2")
		}
		if tsRun && winringRun {
			if !ss0ok {
				diag = append(diag, "· Driver đã chạy nhưng không đọc được thanh ghi hashrate (bất thường)")
			} else if ss0 == 0x88888888 {
				diag = append(diag, fmt.Sprintf("· SS0=0x%08x: Hashrate đã mở khoá! PCIe Gen%d", ss0, speed))
			} else {
				diag = append(diag, fmt.Sprintf("· SS0=0x%08x: Hashrate vẫn khoá —— Khi khởi động lại 40HX Unlock EFI chưa thực thi thành công", ss0))
				efiDiag := hxcore.AnalyzeEfiLog()
				if efiDiag != "" {
					diag = append(diag, efiDiag)
				}
			}
		}
	}

	msg := fmt.Sprintf("Trạng thái mở khoá %s\n========================\n", cardName)
	msg += fmt.Sprintf("GPU %s: %v    Secure Boot: %v\n", cardName, map[bool]string{true: "✓", false: "✗"}[gpuOK], map[bool]string{true: "Bật!", false: "Tắt (OK)"}[sb])
	if gpuOK && !prof.FirmwareUnlock {
		msg += fmt.Sprintf("WinRing0: %v    PCIe: Gen%d\n", map[bool]string{true: "✓", false: "✗"}[winringRun], speed)
	} else {
		msg += fmt.Sprintf("Testsigning: %v    GSP: %v\n", map[bool]string{true: "✓", false: "✗"}[ts], map[bool]string{true: "✓", false: "✗"}[gs])
		msg += fmt.Sprintf("ThrottleStop: %v  WinRing0: %v\n", map[bool]string{true: "✓", false: "✗"}[tsRun], map[bool]string{true: "✓", false: "✗"}[winringRun])
		if tsRun && winringRun {
			msg += fmt.Sprintf("PCIe: Gen%d    SS0: 0x%08x\n", speed, ss0)
		}
	}
	msg += "\nChẩn đoán:\n" + strings.Join(diag, "\n")
	if len(diag) == 0 {
		msg += "· Mọi thứ hoạt động bình thường"
	}
	msg += "\n\nNhật ký chi tiết: " + filepath.Join(os.TempDir(), "40HX_installer.log")
	msgbox(fmt.Sprintf("Trạng thái %s", cardName), msg, mbIconInfo)
	fmt.Println("=== Kết thúc trạng thái ===")
}

func pause() {
	// GUI 版: 无需按 Enter; 输出已入日志, 交互收尾用消息框
}

// startLogSync định kỳ flush buffer tệp nhật ký để bảo toàn log trước BSOD.
// Trả về hàm hủy closure để kiểm soát vòng đời goroutine sạch sẽ, tránh rò rỉ.
func startLogSync(f *os.File, interval time.Duration) func() {
	if f == nil {
		return func() {}
	}
	stop := make(chan struct{})
	done := make(chan struct{})
	go func() {
		defer close(done)
		ticker := time.NewTicker(interval)
		defer ticker.Stop()
		for {
			select {
			case <-ticker.C:
				_ = f.Sync()
			case <-stop:
				_ = f.Sync()
				return
			}
		}
	}()
	return func() {
		select {
		case <-stop:
		default:
			close(stop)
			<-done
		}
	}
}
