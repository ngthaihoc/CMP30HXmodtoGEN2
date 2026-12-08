// 40HX 一键卸载工具 v3.0.0 (CMP 40HX Windows Unlock Uninstaller)
// GUI 无窗口版: 双击不弹黑框, 输出入 %TEMP%\40HX_uninstaller.log, 结束弹消息框
// 移除: 计划任务(含 Gen2 重试任务) / Gen2 Run 键 / 固件启动项 "40HX Unlock"
//
//	/ ESP 解锁 EFI(含 \EFI\Boot\bootx64.efi 回退副本并还原 .bak)
//	/ 驱动服务与文件 / EnableGpuFirmware(GSP 恢复默认关)
//
// v2.6.0: 全部清理实现上提 40hxcore/uninstall_ops.go — 与安装器 GUI 的
// 组件级卸载共用同一实现, 消除两份漂移副本。本文件仅保留编排与交互。
// 电源设置(快速启动/ASPM)不回滚 — 属用户电源偏好, 恢复方法见 README。
package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"time"
	"unsafe"

	"40hxcore"
	"40hxcore/i18n"
)

type uninstallOpts struct {
	silent bool
	lang   string
}

func parseUninstallOpts(args []string) uninstallOpts {
	explicit := ""
	sil := false
	for i := 1; i < len(args); i++ {
		a := args[i]
		lower := strings.ToLower(strings.TrimSpace(a))
		switch {
		case lower == "-y" || lower == "-silent":
			sil = true
		case (lower == "-lang" || lower == "--lang") && i+1 < len(args):
			if code, ok := i18n.ParseLang(args[i+1]); ok {
				explicit = code
			}
			i++
		case strings.HasPrefix(lower, "-lang=") || strings.HasPrefix(lower, "--lang="):
			parts := strings.SplitN(a, "=", 2)
			if len(parts) == 2 {
				if code, ok := i18n.ParseLang(parts[1]); ok {
					explicit = code
				}
			}
		}
	}
	return uninstallOpts{silent: sil, lang: i18n.ResolveForEntry(explicit, "CMP_UI_LANG")}
}

func formatUninstallEspFail(lang, errStr string) string {
	return i18n.T(lang, "uninstall.esp_fail_msg", map[string]any{"error": errStr})
}

func formatUninstallSummaryMsg(lang, leftover, logPath string) string {
	txt := i18n.T(lang, "uninstall.done_msg")
	if leftover != "" {
		txt += i18n.T(lang, "uninstall.leftover_msg", map[string]any{"leftover": leftover})
	}
	txt += i18n.T(lang, "uninstall.log_footer", map[string]any{"log_path": logPath})
	return txt
}

var silent bool

// ---- GUI helpers (无 console, 消息框 + 日志) ----

const (
	mbIconInfo  = hxcore.MbIconInfo
	mbIconError = hxcore.MbIconError
)

var (
	procCreateMutex = syscall.NewLazyDLL("kernel32.dll").NewProc("CreateMutexW")
)

func msgbox(title, text string, icon uint) {
	// -y / -silent(自动化) 时不弹框
	if silent {
		return
	}
	hxcore.MsgBox(title, text, icon)
}

func setupLog(defName string) {
	p := filepath.Join(os.TempDir(), defName)
	if i := argIndex("-log"); i >= 0 && i+1 < len(os.Args) {
		p = os.Args[i+1]
	}
	if f, err := os.Create(p); err == nil {
		os.Stdout = f
		os.Stderr = f
		fmt.Fprintf(f, "==== 40HX tool %s ====\n", time.Now().Format("2006-01-02 15:04:05"))
	}
}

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

// selfElevate: 非管理员时 ShellExecute "runas" 重启自身(触发 UAC), 父进程退出
func selfElevate(lang string) {
	hxcore.SelfElevate(i18n.T(lang, "uninstall.app_title"), "-lang", lang)
}

func main() {
	opts := parseUninstallOpts(os.Args)
	silent = opts.silent
	lang := opts.lang
	appTitle := i18n.T(lang, "uninstall.app_title")
	// GUI 版: 输出镜像到日志
	setupLog("40HX_uninstaller.log")
	fmt.Println("==============================================")
	fmt.Println(i18n.T(lang, "uninstall.banner.title"))
	fmt.Println(i18n.T(lang, "uninstall.banner.sub"))
	fmt.Println("==============================================")
	if !isAdmin() {
		if hasArg("-elevated") {
			// 已提权过一次仍失败(静默提权策略/受限token) -> 禁止再循环, 直接报错
			msgbox(appTitle, i18n.T(lang, "uninstall.elevate_fail"), mbIconError)
			return
		}
		selfElevate(lang)
		return
	}
	if lockOnce(`Local\40HXUninstaller_v1`) == nil {
		msgbox(appTitle, i18n.T(lang, "uninstall.already_running"), mbIconInfo)
		return
	}

	// 1. 计划任务(旧版开机任务/Gen2 登录任务/重试任务/GSP 修正任务)
	fmt.Print(i18n.T(lang, "uninstall.step.1"))
	if delTasks() {
		fmt.Println(i18n.T(lang, "uninstall.step.done"))
	} else {
		fmt.Println(i18n.T(lang, "uninstall.step.skipped"))
	}

	// 2. Gen2 Run 键
	fmt.Print(i18n.T(lang, "uninstall.step.2"))
	delRunKey()
	fmt.Println(i18n.T(lang, "uninstall.step.done"))

	// Restore the fallback bootloader before deleting the firmware entry.
	fmt.Print(i18n.T(lang, "uninstall.step.3"))
	_, espErr := hxcore.UninstallEspEfiChecked()
	if espErr != nil {
		fmt.Println(i18n.T(lang, "uninstall.step.3_fail", map[string]any{"error": espErr.Error()}))
		msgbox(appTitle, formatUninstallEspFail(lang, espErr.Error()), mbIconError)
		if silent {
			os.Exit(1)
		}
		return
	}
	fmt.Println(i18n.T(lang, "uninstall.step.3_done"))
	fmt.Print(i18n.T(lang, "uninstall.step.4"))
	if delBootEntry() {
		fmt.Println(i18n.T(lang, "uninstall.step.done"))
	} else {
		fmt.Println(i18n.T(lang, "uninstall.step.4_missing"))
	}

	// 5. 驱动服务
	fmt.Println(i18n.T(lang, "uninstall.step.5"))
	hxcore.UninstallDriverServices()

	// 6. 驱动文件
	fmt.Println(i18n.T(lang, "uninstall.step.6"))
	hxcore.UninstallDriverFiles()

	// 6.5 GSP 注册表 (恢复默认关)
	fmt.Print(i18n.T(lang, "uninstall.step.6_5"))
	if delGspKey() {
		fmt.Println(i18n.T(lang, "uninstall.step.done"))
	} else {
		fmt.Println(i18n.T(lang, "uninstall.step.skipped"))
	}

	// 6.6 ProgramData 残留: gen2_status.txt(诊断会当"结果"显示!) + drivers 备份源 + 策略键
	fmt.Print(i18n.T(lang, "uninstall.step.6_6"))
	delProgramData()
	fmt.Println(i18n.T(lang, "uninstall.step.done"))

	// 6.7 Defender 排除清理(安装时加的白名单, 卸载需移除不留残留)
	fmt.Print(i18n.T(lang, "uninstall.step.6_7"))
	if err := removeDefenderExclusions(); err != nil {
		fmt.Println(i18n.T(lang, "uninstall.step.6_7_skip", map[string]any{"error": err.Error()}))
	} else {
		fmt.Println(i18n.T(lang, "uninstall.step.done"))
	}

	// 7. 状态确认
	fmt.Println(i18n.T(lang, "uninstall.step.7"))
	leftover := checkLeftover()

	fmt.Println()
	fmt.Println(i18n.T(lang, "uninstall.done_cli"))
	// v2.6.0: 安装时关掉的快速启动/ASPM 属电源偏好, 卸载不回滚
	fmt.Println(i18n.T(lang, "uninstall.power_note_cli"))
	if silent {
		if leftover != "" {
			os.Exit(1)
		}
		return
	}
	icon := uint(mbIconInfo)
	if leftover != "" {
		icon = mbIconError
	}
	txt := formatUninstallSummaryMsg(lang, leftover, filepath.Join(os.TempDir(), "40HX_uninstaller.log"))
	msgbox(appTitle, txt, icon)
}

func argIndex(name string) int {
	for i, a := range os.Args {
		if a == name {
			return i
		}
	}
	return -1
}

func hasArg(name string) bool {
	for _, a := range os.Args {
		if a == name {
			return true
		}
	}
	return false
}

func isAdmin() bool {
	return hxcore.IsAdmin()
}

// ---- v2.6.0: 清理步骤实现已上提 40hxcore/uninstall_ops.go, 以下为编排薄包装 ----

func delTasks() bool        { return len(hxcore.UninstallTasks()) > 0 }
func delRunKey()            { hxcore.UninstallRunKey() }
func delBootEntry() bool    { return hxcore.UninstallBootEntry() }
func delEspEfi() bool       { return hxcore.UninstallEspEfi() }
func delGspKey() bool       { return hxcore.UninstallGspKey() }
func delProgramData()       { hxcore.UninstallProgramData() }
func checkLeftover() string { rem := hxcore.CheckLeftover(); return strings.Join(rem, "\n") }

func removeDefenderExclusions() error { return hxcore.RemoveDefenderExclusions() }
