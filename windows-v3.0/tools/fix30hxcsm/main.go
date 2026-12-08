package main

import (
	"flag"
	"fmt"
	"io"
	"os"
	"strings"
	"syscall"

	hxcore "40hxcore"
	"40hxcore/i18n"

	"github.com/lxn/walk"
	. "github.com/lxn/walk/declarative"
)

type guiLog struct {
	mw *walk.MainWindow
	te *walk.TextEdit
}

func (g *guiLog) Write(p []byte) (int, error) {
	s := string(p)
	if g.mw != nil && g.te != nil {
		s = strings.ReplaceAll(s, "\r\n", "\n")
		s = strings.ReplaceAll(s, "\r", "\n")
		s = strings.ReplaceAll(s, "\n", "\r\n")
		g.mw.Synchronize(func() { g.te.AppendText(s) })
	}
	return len(p), nil
}

func resolveFixLang(explicit string) string {
	return i18n.ResolveForEntry(explicit, "CMP_UI_LANG")
}

func buildSelfElevateArgs(lang string, rawArgs []string) []string {
	if _, ok := i18n.ParseLang(lang); !ok {
		return nil
	}
	for _, a := range rawArgs {
		if a == "-lang" || a == "--lang" || strings.HasPrefix(a, "-lang=") || strings.HasPrefix(a, "--lang=") {
			return nil
		}
	}
	return []string{"-lang", lang}
}

func fixT(lang, key string, args ...map[string]any) string {
	return i18n.T(lang, key, args...)
}

func formatFirmwareMode(lang string, fw FirmwareInfo) string {
	if fw.IsCSM && fw.IsMBR {
		return fixT(lang, "fixcsm.fw.csm_mbr")
	}
	if fw.IsCSM {
		return fixT(lang, "fixcsm.fw.csm")
	}
	if fw.RawValue == 2 {
		return fixT(lang, "fixcsm.fw.uefi_pure")
	}
	if strings.TrimSpace(fw.ModeName) != "" && fw.ModeName != "UEFI" {
		return fw.ModeName
	}
	return fixT(lang, "fixcsm.fw.uefi")
}

func formatDiskDetails(lang string, fw FirmwareInfo) string {
	if fw.IsMBR {
		return fixT(lang, "fixcsm.disk.mbr")
	}
	if strings.Contains(strings.ToUpper(fw.DiskDetails), "GPT") || (!fw.IsMBR && strings.TrimSpace(fw.DiskDetails) != "") {
		return fixT(lang, "fixcsm.disk.gpt")
	}
	return ""
}

func logFixStart(w io.Writer, lang string) {
	if w == nil {
		w = io.Discard
	}
	fmt.Fprintln(w, "================================================================")
	fmt.Fprintln(w, fixT(lang, "fixcsm.log.fix_start_banner"))
	fmt.Fprintln(w, "================================================================")
}

func formatStatusReport(lang string, diag SystemDiagnostic) string {
	var sb strings.Builder
	fw := diag.Firmware
	gpu := diag.GPU
	sb.WriteString("================================================================\n")
	sb.WriteString(fixT(lang, "fixcsm.cli.header") + "\n")
	sb.WriteString("================================================================\n")
	sb.WriteString(fixT(lang, "fixcsm.cli.fw_mode", map[string]any{
		"mode": formatFirmwareMode(lang, fw),
		"raw":  fw.RawValue,
	}) + "\n")
	if disk := formatDiskDetails(lang, fw); disk != "" {
		sb.WriteString(fixT(lang, "fixcsm.cli.disk_layout", map[string]any{"disk": disk}) + "\n")
	}
	sb.WriteString(fixT(lang, "fixcsm.cli.secure_boot", map[string]any{"val": fw.SecureBoot}) + "\n")
	sb.WriteString("----------------------------------------------------------------\n")
	sb.WriteString(fixT(lang, "fixcsm.cli.detected", map[string]any{"val": gpu.Detected}) + "\n")
	sb.WriteString(fixT(lang, "fixcsm.cli.present", map[string]any{
		"present": gpu.IsPresent,
		"hidden":  gpu.IsHiddenOrGhost,
	}) + "\n")
	if gpu.DeviceInstanceID != "" {
		sb.WriteString(fmt.Sprintf("Device Instance ID: %s\n", gpu.DeviceInstanceID))
	}
	if gpu.DriverClassIndex != "" {
		sb.WriteString(fmt.Sprintf("Driver Class Index: %s\n", gpu.DriverClassIndex))
	}
	if gpu.IsBasicDisplay {
		sb.WriteString(fixT(lang, "fixcsm.cli.basic_display_warn") + "\n")
	} else if gpu.DriverDesc != "" {
		sb.WriteString(fixT(lang, "fixcsm.cli.current_driver", map[string]any{
			"desc": gpu.DriverDesc,
			"ver":  gpu.DriverVersion,
		}) + "\n")
	}
	if gpu.ProblemCode != 0 {
		sb.WriteString(fixT(lang, "fixcsm.cli.problem_code", map[string]any{
			"code": gpu.ProblemCode,
			"desc": gpu.ProblemDesc,
		}) + "\n")
	} else if gpu.Detected && gpu.IsPresent && !gpu.IsBasicDisplay {
		sb.WriteString(fixT(lang, "fixcsm.cli.problem_ok") + "\n")
	}
	sb.WriteString(fixT(lang, "fixcsm.cli.d3cold", map[string]any{"val": gpu.HasD3ColdBlocked}) + "\n")
	sb.WriteString(fixT(lang, "fixcsm.cli.caso", map[string]any{"val": gpu.HasCASOEnabled}) + "\n")
	sb.WriteString(fixT(lang, "fixcsm.cli.watchdog", map[string]any{"val": diag.Watchdog}) + "\n")
	sb.WriteString("================================================================\n")
	return sb.String()
}

func formatStatusBanner(lang string, fw FirmwareInfo, gpu CMP30HXStatus, watchdog bool) string {
	var sb strings.Builder
	mode := formatFirmwareMode(lang, fw)
	sb.WriteString("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n")
	if fw.IsCSM {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_fw_csm", map[string]any{"mode": mode}))
	} else {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_fw_uefi", map[string]any{"mode": mode}))
	}

	if !gpu.Detected || !gpu.IsPresent {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_gpu_missing"))
	} else if gpu.IsBasicDisplay {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_gpu_basic"))
	} else if gpu.ProblemCode == 43 {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_gpu_code43"))
	} else if gpu.ProblemCode != 0 {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_gpu_problem", map[string]any{
			"code": gpu.ProblemCode,
			"desc": gpu.ProblemDesc,
		}))
	} else {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_gpu_ok"))
	}

	if watchdog {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_watch_on"))
	} else {
		sb.WriteString(fixT(lang, "fixcsm.gui.banner_watch_off"))
	}
	sb.WriteString("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━")
	return sb.String()
}

func formatFixCompleteDialog(lang string) (string, string) {
	return fixT(lang, "fixcsm.dlg.fix_done_title"), fixT(lang, "fixcsm.dlg.fix_done_body")
}

func formatWatchdogDialog(lang string, enabled bool) (string, string) {
	title := fixT(lang, "fixcsm.dlg.watch_title")
	if enabled {
		return title, fixT(lang, "fixcsm.dlg.watch_enabled")
	}
	return title, fixT(lang, "fixcsm.dlg.watch_removed")
}

func formatMBR2GPTDialog(lang string, can bool, rawReport string) (string, string) {
	if can {
		return fixT(lang, "fixcsm.dlg.mbr2gpt_ok_title"), fixT(lang, "fixcsm.dlg.mbr2gpt_ok_body")
	}
	return fixT(lang, "fixcsm.dlg.mbr2gpt_fail_title"), fixT(lang, "fixcsm.dlg.mbr2gpt_fail_body", map[string]any{"raw": rawReport})
}

func formatBiosGuide(lang string) (string, string) {
	return fixT(lang, "fixcsm.dlg.guide_title"), fixT(lang, "fixcsm.dlg.guide_body")
}

func main() {
	preLang := resolveFixLang("")
	flagLang := flag.String("lang", "", fixT(preLang, "fixcsm.flag.lang"))
	flagFix := flag.Bool("fix", false, fixT(preLang, "fixcsm.flag.fix"))
	flagScan := flag.Bool("scan", false, fixT(preLang, "fixcsm.flag.scan"))
	flagWatchdog := flag.Bool("watchdog", false, fixT(preLang, "fixcsm.flag.watchdog"))
	flagUnwatchdog := flag.Bool("unwatchdog", false, fixT(preLang, "fixcsm.flag.unwatchdog"))
	flagStatus := flag.Bool("status", false, fixT(preLang, "fixcsm.flag.status"))
	flagNoAdmin := flag.Bool("noadmin", false, fixT(preLang, "fixcsm.flag.noadmin"))
	_ = flag.Bool("elevated", false, "")
	flag.Parse()

	lang := resolveFixLang(*flagLang)

	// Check Administrator privilege (unless -noadmin or read-only -status).
	if !*flagNoAdmin && !*flagStatus && !hxcore.IsAdmin() {
		hxcore.SelfElevate("FixCMP30HX_CSM", buildSelfElevateArgs(lang, os.Args[1:])...)
		return
	}

	if *flagFix || *flagScan || *flagWatchdog || *flagUnwatchdog || *flagStatus {
		attachConsoleIfCLI()
		runCLI(lang, *flagFix, *flagScan, *flagWatchdog, *flagUnwatchdog, *flagStatus)
		return
	}

	runGUI(lang)
}

func attachConsoleIfCLI() {
	modkernel32 := syscall.NewLazyDLL("kernel32.dll")
	procGetStdHandle := modkernel32.NewProc("GetStdHandle")
	procGetFileType := modkernel32.NewProc("GetFileType")
	const STD_OUTPUT_HANDLE = ^uint32(10) // -11
	const STD_ERROR_HANDLE = ^uint32(11)  // -12
	const FILE_TYPE_CHAR = 2

	hStdOut, _, _ := procGetStdHandle.Call(uintptr(STD_OUTPUT_HANDLE))
	ft, _, _ := procGetFileType.Call(hStdOut)

	if hStdOut != 0 && hStdOut != uintptr(syscall.InvalidHandle) && ft != 0 && ft != FILE_TYPE_CHAR {
		os.Stdout = os.NewFile(hStdOut, "/dev/stdout")
		hStdErr, _, _ := procGetStdHandle.Call(uintptr(STD_ERROR_HANDLE))
		if hStdErr != 0 && hStdErr != uintptr(syscall.InvalidHandle) {
			os.Stderr = os.NewFile(hStdErr, "/dev/stderr")
		}
		return
	}

	procAttachConsole := modkernel32.NewProc("AttachConsole")
	const ATTACH_PARENT_PROCESS = ^uint32(0) // -1
	r, _, _ := procAttachConsole.Call(uintptr(ATTACH_PARENT_PROCESS))
	if r != 0 {
		h, err := syscall.CreateFile(
			syscall.StringToUTF16Ptr("CONOUT$"),
			syscall.GENERIC_READ|syscall.GENERIC_WRITE,
			syscall.FILE_SHARE_READ|syscall.FILE_SHARE_WRITE,
			nil,
			syscall.OPEN_EXISTING,
			0,
			0,
		)
		if err == nil {
			f := os.NewFile(uintptr(h), "/dev/stdout")
			os.Stdout = f
			os.Stderr = f
		}
	} else if hStdOut != 0 && hStdOut != uintptr(syscall.InvalidHandle) {
		os.Stdout = os.NewFile(hStdOut, "/dev/stdout")
	}
}

func runCLI(lang string, doFix, doScan, doWatchdog, doUnwatchdog, doStatus bool) {
	fw := DetectFirmwareMode()
	gpu := ScanCMP30HXDevice()
	watchdog := IsWatchdogInstalled()

	if doStatus {
		fmt.Print(formatStatusReport(lang, SystemDiagnostic{
			Firmware: fw,
			GPU:      gpu,
			Watchdog: watchdog,
		}))
	}

	if doScan {
		_ = RescanPCIBus(os.Stdout)
		gpu = ScanCMP30HXDevice()
	}

	if doFix {
		fmt.Println(fixT(lang, "fixcsm.cli.fix_start"))
		if !gpu.IsPresent {
			_ = RescanPCIBus(os.Stdout)
			gpu = ScanCMP30HXDevice()
		}
		_ = FixCSMPowerSettings(os.Stdout, &gpu)
		_ = FixError43AndCASO(os.Stdout, &gpu)
		fmt.Println(fixT(lang, "fixcsm.cli.fix_done"))
	}

	if doWatchdog {
		_ = InstallWatchdogTask(os.Stdout)
	}

	if doUnwatchdog {
		_ = RemoveWatchdogTask(os.Stdout)
	}
}

func runGUI(lang string) {
	moduser32 := syscall.NewLazyDLL("user32.dll")
	modkernel32 := syscall.NewLazyDLL("kernel32.dll")
	procGetConsoleWindow := modkernel32.NewProc("GetConsoleWindow")
	procShowWindow := moduser32.NewProc("ShowWindow")
	if hwnd, _, _ := procGetConsoleWindow.Call(); hwnd != 0 {
		procShowWindow.Call(hwnd, 0) // SW_HIDE
	}

	fw := DetectFirmwareMode()
	gpu := ScanCMP30HXDevice()
	watchdog := IsWatchdogInstalled()

	var mw *walk.MainWindow
	var teLog *walk.TextEdit
	var lblStatus *walk.Label
	var pbFix *walk.PushButton
	var pbScan *walk.PushButton
	var pbWatchdog *walk.PushButton
	var pbMBR2GPT *walk.PushButton
	var pbGuide *walk.PushButton

	logSink := &guiLog{}

	getStatusBanner := func() string {
		return formatStatusBanner(lang, fw, gpu, watchdog)
	}

	err := MainWindow{
		AssignTo: &mw,
		Title:    fixT(lang, "fixcsm.gui.title"),
		MinSize:  Size{Width: 720, Height: 680},
		Size:     Size{Width: 750, Height: 720},
		Layout:   VBox{},
		Children: []Widget{
			Label{
				AssignTo: &lblStatus,
				Text:     getStatusBanner(),
				Font:     Font{Bold: true, PointSize: 9},
			},
			Composite{
				Layout: HBox{MarginsZero: true},
				Children: []Widget{
					PushButton{
						AssignTo: &pbFix,
						Text:     fixT(lang, "fixcsm.gui.btn_fix"),
						OnClicked: func() {
							pbFix.SetEnabled(false)
							pbScan.SetEnabled(false)
							teLog.SetText("")
							go func() {
								logFixStart(logSink, lang)
								if !gpu.IsPresent {
									_ = RescanPCIBus(logSink)
									gpu = ScanCMP30HXDevice()
								}
								_ = FixCSMPowerSettings(logSink, &gpu)
								_ = FixError43AndCASO(logSink, &gpu)
								_ = InstallWatchdogTask(logSink)
								watchdog = true

								gpu = ScanCMP30HXDevice()
								fw = DetectFirmwareMode()

								mw.Synchronize(func() {
									pbFix.SetEnabled(true)
									pbScan.SetEnabled(true)
									lblStatus.SetText(getStatusBanner())
									title, body := formatFixCompleteDialog(lang)
									walk.MsgBox(mw, title, body, walk.MsgBoxIconInformation)
								})
							}()
						},
					},
					PushButton{
						AssignTo: &pbScan,
						Text:     fixT(lang, "fixcsm.gui.btn_scan"),
						OnClicked: func() {
							pbScan.SetEnabled(false)
							go func() {
								_ = RescanPCIBus(logSink)
								gpu = ScanCMP30HXDevice()
								mw.Synchronize(func() {
									pbScan.SetEnabled(true)
									lblStatus.SetText(getStatusBanner())
								})
							}()
						},
					},
				},
			},
			Composite{
				Layout: HBox{MarginsZero: true},
				Children: []Widget{
					PushButton{
						AssignTo: &pbWatchdog,
						Text:     fixT(lang, "fixcsm.gui.btn_watchdog"),
						OnClicked: func() {
							if watchdog {
								_ = RemoveWatchdogTask(logSink)
								watchdog = false
							} else {
								_ = InstallWatchdogTask(logSink)
								watchdog = true
							}
							title, body := formatWatchdogDialog(lang, watchdog)
							walk.MsgBox(mw, title, body, walk.MsgBoxIconInformation)
							lblStatus.SetText(getStatusBanner())
						},
					},
					PushButton{
						AssignTo: &pbMBR2GPT,
						Text:     fixT(lang, "fixcsm.gui.btn_mbr2gpt"),
						OnClicked: func() {
							go func() {
								fmt.Fprintln(logSink, fixT(lang, "fixcsm.log.mbr2gpt_checking"))
								can, rawOut := CheckMBR2GPTRaw()
								mw.Synchronize(func() {
									title, body := formatMBR2GPTDialog(lang, can, rawOut)
									icon := walk.MsgBoxIconWarning
									if can {
										icon = walk.MsgBoxIconInformation
									}
									walk.MsgBox(mw, title, body, icon)
								})
							}()
						},
					},
					PushButton{
						AssignTo: &pbGuide,
						Text:     fixT(lang, "fixcsm.gui.btn_guide"),
						OnClicked: func() {
							showBiosGuide(mw, lang)
						},
					},
				},
			},
			Label{
				Text: fixT(lang, "fixcsm.gui.log_label"),
			},
			TextEdit{
				AssignTo: &teLog,
				ReadOnly: true,
				VScroll:  true,
			},
		},
	}.Create()

	if err != nil {
		return
	}

	logSink.mw = mw
	logSink.te = teLog

	fmt.Fprintln(logSink, fixT(lang, "fixcsm.gui.welcome_1"))
	fmt.Fprintln(logSink, fixT(lang, "fixcsm.gui.welcome_2"))

	mw.Run()
}

func showBiosGuide(owner walk.Form, lang string) {
	title, guide := formatBiosGuide(lang)
	walk.MsgBox(owner, title, guide, walk.MsgBoxIconInformation)
}
