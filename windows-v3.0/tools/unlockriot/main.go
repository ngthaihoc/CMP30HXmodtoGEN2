package main

import (
	"context"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"

	hxcore "40hxcore"
	"riotcore"

	"github.com/lxn/walk"
	. "github.com/lxn/walk/declarative"
	"golang.org/x/sys/windows/registry"
)

const (
	DeviceIDCMP40HX = 0x1F0B // NVIDIA TU106 (CMP 40HX)
	DeviceIDCMP30HX = 0x2189 // NVIDIA TU116 (CMP 30HX)
)

func isAdmin() bool {
	return hxcore.IsAdmin()
}

func selfElevate(lang string) {
	hxcore.SelfElevate("UnlockRiotGame", buildRiotSelfElevateArgs(lang, os.Args[1:])...)
}

func msgbox(title, msg string, flags uint32) {
	hxcore.MsgBox(title, msg, uint(flags))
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

func showBiosRebootDialog(owner walk.Form, lang string, res *SigningResult, uefiMgr UEFIManager) {
	var dlg *walk.Dialog
	var cbAgree *walk.CheckBox
	var pbReboot *walk.PushButton
	var accepted bool

	guideText := GetBiosRebootGuideForLang(lang, res)

	err := Dialog{
		AssignTo: &dlg,
		Title:    riotT(lang, "riot.gui.dlg_bios_title"),
		MinSize:  Size{Width: 650, Height: 550},
		Size:     Size{Width: 700, Height: 600},
		Layout:   VBox{},
		Children: []Widget{
			TextEdit{
				Text:     guideText,
				ReadOnly: true,
				VScroll:  true,
			},
			CheckBox{
				AssignTo: &cbAgree,
				Text:     riotT(lang, "riot.gui.dlg_bios_agree"),
				OnCheckedChanged: func() {
					pbReboot.SetEnabled(cbAgree.Checked())
				},
			},
			Composite{
				Layout: HBox{MarginsZero: true},
				Children: []Widget{
					PushButton{
						AssignTo: &pbReboot,
						Text:     riotT(lang, "riot.gui.dlg_bios_reboot"),
						Enabled:  false,
						OnClicked: func() {
							accepted = true
							dlg.Accept()
						},
					},
					PushButton{
						Text: riotT(lang, "riot.gui.dlg_bios_later"),
						OnClicked: func() {
							dlg.Cancel()
						},
					},
				},
			},
		},
	}.Create(owner)

	if err != nil {
		walk.MsgBox(owner, riotT(lang, "riot.gui.dlg_err_title"), riotT(lang, "riot.gui.dlg_err_body", map[string]any{"err": err.Error()}), walk.MsgBoxIconError)
		return
	}

	dlg.Run()

	if accepted {
		if err := uefiMgr.RebootToFirmware(context.Background()); err != nil {
			walk.MsgBox(owner, riotT(lang, "riot.gui.dlg_reboot_title"), riotT(lang, "riot.gui.dlg_reboot_fallback"), walk.MsgBoxIconWarning)
		}
	}
}

func showTensorGuide(owner walk.Form, lang string, isWin11, is40HX bool) {
	title := riotT(lang, "riot.gui.dlg_tensor_title")
	msg := GetTensorGuideForLang(lang, isWin11, is40HX)
	walk.MsgBox(owner, title, msg, walk.MsgBoxIconInformation)
}

func showDriverSignatureCheck(owner walk.Form, lang string, log io.Writer) {
	fmt.Fprintln(log, "\n"+riotT(lang, "riot.cli.sig_check_start"))
	valid, info, cat, err := CheckDriverSignatureEx("")
	if err != nil {
		fmt.Fprintln(log, riotT(lang, "riot.cli.sig_warn", map[string]any{"err": err.Error()}))
		walk.MsgBox(owner, riotT(lang, "riot.gui.dlg_sig_title"), riotT(lang, "riot.gui.dlg_sig_err", map[string]any{"err": err.Error()}), walk.MsgBoxIconWarning)
		return
	}
	if valid {
		fmt.Fprintln(log, riotT(lang, "riot.cli.sig_valid", map[string]any{"cat": cat, "info": info}))
		walk.MsgBox(owner, riotT(lang, "riot.gui.dlg_sig_valid_title"),
			riotT(lang, "riot.gui.dlg_sig_valid_body", map[string]any{"cat": cat, "info": info}),
			walk.MsgBoxIconInformation)
	} else {
		fmt.Fprintln(log, riotT(lang, "riot.cli.sig_invalid", map[string]any{"cat": cat, "info": info}))
		walk.MsgBox(owner, riotT(lang, "riot.gui.dlg_sig_warn_title"),
			riotT(lang, "riot.gui.dlg_sig_warn_body", map[string]any{"cat": cat, "info": info}),
			walk.MsgBoxIconWarning)
	}
}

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

func confirmRiotChange(owner walk.Form, title, warning string) bool {
	style := walk.MsgBoxYesNo | walk.MsgBoxIconWarning | walk.MsgBoxDefButton2
	return walk.MsgBox(owner, title, warning, style) == walk.DlgCmdYes
}

func main() {
	opts, flagErr := ParseFlags(os.Args[1:])
	lang := resolveRiotLang(opts.Lang)
	if flagErr == nil {
		if err := opts.validateConfirmation(); err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
	}

	if !isAdmin() {
		selfElevate(lang)
		return
	}

	if flagErr == nil && (opts.Silent || opts.Optimize || opts.AutoSign || opts.CheckSig || opts.Gen2Warning || opts.JSONStatus) {
		if err := RunCLI(opts, os.Stdout, &DefaultUEFIManager{}); err != nil {
			os.Exit(1)
		}
		return
	}

	prof, _ := hxcore.FindGPUWithProfile()
	sbOn := hxcore.SecureBootOn()
	isWin11 := isWindows11()

	status := EvaluateRiotStatusForLang(lang, prof.DeviceID, prof.Name, sbOn, isWin11)
	is40HX := (status.Model == GPUModelCMP40HX)
	is30HX := (status.Model == GPUModelCMP30HX)

	var mw *walk.MainWindow
	var teLog *walk.TextEdit
	var pbRun *walk.PushButton
	var pbSign *walk.PushButton

	var lblGpuDesc *walk.Label
	var lblOsDesc *walk.Label
	var lblSbDesc *walk.Label
	var lblLoLDesc *walk.Label
	var lblValorantDesc *walk.Label
	var lblRecommendation *walk.Label
	var lblLogStatus *walk.Label

	logSink := &guiLog{}

	refreshStatus := func() {
		p, _ := hxcore.FindGPUWithProfile()
		curSbOn := hxcore.SecureBootOn()
		curWin11 := isWindows11()
		st := EvaluateRiotStatusForLang(lang, p.DeviceID, p.Name, curSbOn, curWin11)
		cur40HX := (st.Model == GPUModelCMP40HX)

		if lblGpuDesc != nil {
			lblGpuDesc.SetText(st.GpuDesc)
		}
		if lblOsDesc != nil {
			lblOsDesc.SetText(st.OsDesc)
		}
		if lblSbDesc != nil {
			lblSbDesc.SetText(st.SecureBootDesc)
		}
		if lblLoLDesc != nil {
			lblLoLDesc.SetText(st.LoLDesc)
		}
		if lblValorantDesc != nil {
			lblValorantDesc.SetText(st.ValorantDesc)
		}
		if lblRecommendation != nil {
			lblRecommendation.SetText(st.Recommendation)
		}
		if pbSign != nil {
			pbSign.SetEnabled(cur40HX)
		}
		fmt.Fprintln(logSink, riotT(lang, "riot.gui.rescan_log"))
	}

	err := MainWindow{
		AssignTo: &mw,
		Title:    riotT(lang, "riot.gui.title"),
		MinSize:  Size{Width: 780, Height: 700},
		Size:     Size{Width: 840, Height: 760},
		Layout:   VBox{Margins: Margins{Left: 10, Top: 10, Right: 10, Bottom: 10}, Spacing: 6},
		Children: []Widget{
			GroupBox{
				Title:  riotT(lang, "riot.gui.grp_diag"),
				Layout: VBox{Spacing: 5},
				Children: []Widget{
					Composite{
						Layout: Grid{Columns: 3},
						Children: []Widget{
							Composite{
								Layout: VBox{MarginsZero: true, Spacing: 2},
								Children: []Widget{
									Label{Text: riotT(lang, "riot.gui.lbl_gpu"), Font: Font{Bold: true}},
									Label{AssignTo: &lblGpuDesc, Text: status.GpuDesc},
								},
							},
							Composite{
								Layout: VBox{MarginsZero: true, Spacing: 2},
								Children: []Widget{
									Label{Text: riotT(lang, "riot.gui.lbl_os"), Font: Font{Bold: true}},
									Label{AssignTo: &lblOsDesc, Text: status.OsDesc},
								},
							},
							Composite{
								Layout: VBox{MarginsZero: true, Spacing: 2},
								Children: []Widget{
									Label{Text: riotT(lang, "riot.gui.lbl_sb"), Font: Font{Bold: true}},
									Label{AssignTo: &lblSbDesc, Text: status.SecureBootDesc},
								},
							},
						},
					},
					Composite{
						Layout: Grid{Columns: 2},
						Children: []Widget{
							Composite{
								Layout: VBox{MarginsZero: true, Spacing: 2},
								Children: []Widget{
									Label{Text: riotT(lang, "riot.gui.lbl_lol"), Font: Font{Bold: true}},
									Label{AssignTo: &lblLoLDesc, Text: status.LoLDesc},
								},
							},
							Composite{
								Layout: VBox{MarginsZero: true, Spacing: 2},
								Children: []Widget{
									Label{Text: riotT(lang, "riot.gui.lbl_val"), Font: Font{Bold: true}},
									Label{AssignTo: &lblValorantDesc, Text: status.ValorantDesc},
								},
							},
						},
					},
					Composite{
						Layout: HBox{MarginsZero: true},
						Children: []Widget{
							Label{
								AssignTo: &lblRecommendation,
								Text:     status.Recommendation,
								Font:     Font{Bold: true},
							},
						},
					},
				},
			},

			GroupBox{
				Title:  riotT(lang, "riot.gui.grp_actions"),
				Layout: VBox{Spacing: 6},
				Children: []Widget{
					PushButton{
						AssignTo: &pbRun,
						MinSize:  Size{Height: 42},
						Text:     riotT(lang, "riot.gui.btn_opt"),
						OnClicked: func() {
							cTitle, cBody := getRiotConfirmOptimize(lang)
							if !confirmRiotChange(mw, cTitle, cBody) {
								return
							}
							pbRun.SetEnabled(false)
							mw.Synchronize(func() {
								teLog.SetText("")
								if lblLogStatus != nil {
									lblLogStatus.SetText(riotT(lang, "riot.gui.status_running_opt"))
								}
							})
							go func() {
								if err := runOptimization(logSink, is40HX, is30HX, sbOn, isWin11); err != nil {
									fmt.Fprintf(logSink, "[!] %v\n", err)
									mw.Synchronize(func() {
										pbRun.SetEnabled(true)
										if lblLogStatus != nil {
											lblLogStatus.SetText(riotT(lang, "riot.gui.status_opt_incomplete"))
										}
									})
									return
								}
								mw.Synchronize(func() {
									pbRun.SetEnabled(true)
									if lblLogStatus != nil {
										lblLogStatus.SetText(riotT(lang, "riot.gui.status_opt_done"))
									}
									icon := walk.MsgBoxIconInformation
									if is40HX && isWin11 {
										icon = walk.MsgBoxIconWarning
									}
									walk.MsgBox(mw, status.CompletionTitle, status.CompletionDetail, icon)
								})
							}()
						},
					},
					Label{
						Text: riotT(lang, "riot.gui.opt_hint"),
					},

					PushButton{
						AssignTo: &pbSign,
						MinSize:  Size{Height: 34},
						Text:     riotT(lang, "riot.gui.btn_sign"),
						Enabled:  is40HX,
						OnClicked: func() {
							eTitle, eBody := getRiotConfirmEFISign(lang)
							if !confirmRiotChange(mw, eTitle, eBody) {
								return
							}
							pbSign.SetEnabled(false)
							mw.Synchronize(func() {
								if lblLogStatus != nil {
									lblLogStatus.SetText(riotT(lang, "riot.gui.status_signing"))
								}
							})
							go func() {
								ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
								defer cancel()
								uefiMgr := &DefaultUEFIManager{}
								res, err := uefiMgr.PrepareAndSignEFI(ctx, logSink)
								mw.Synchronize(func() {
									pbSign.SetEnabled(true)
									if lblLogStatus != nil {
										lblLogStatus.SetText(riotT(lang, "riot.gui.status_ready"))
									}
									if err != nil {
										walk.MsgBox(mw, riotT(lang, "riot.gui.dlg_sign_err_title"), riotT(lang, "riot.gui.dlg_sign_err_body", map[string]any{"err": err.Error()}), walk.MsgBoxIconError)
										return
									}
									showBiosRebootDialog(mw, lang, res, uefiMgr)
								})
							}()
						},
					},
					Label{
						Text: riotT(lang, "riot.gui.sign_hint"),
					},

					Composite{
						Layout: HBox{MarginsZero: true, Spacing: 6},
						Children: []Widget{
							PushButton{
								Text: riotT(lang, "riot.gui.btn_guide_tensor"),
								OnClicked: func() {
									showTensorGuide(mw, lang, isWin11, is40HX)
								},
							},
							PushButton{
								Text: riotT(lang, "riot.gui.btn_check_sig"),
								OnClicked: func() {
									showDriverSignatureCheck(mw, lang, logSink)
								},
							},
							PushButton{
								Text: riotT(lang, "riot.gui.btn_aspm"),
								OnClicked: func() {
									walk.MsgBox(mw, riotT(lang, "riot.gui.aspm_title"), GetGen2AspmExplanationForLang(lang), walk.MsgBoxIconInformation)
								},
							},
							HSpacer{},
							PushButton{
								Text: riotT(lang, "riot.gui.btn_rescan"),
								OnClicked: func() {
									refreshStatus()
								},
							},
						},
					},
				},
			},

			GroupBox{
				Title:  riotT(lang, "riot.gui.grp_log"),
				Layout: VBox{Spacing: 4},
				Children: []Widget{
					TextEdit{
						AssignTo: &teLog,
						ReadOnly: true,
						VScroll:  true,
						MinSize:  Size{Height: 180},
					},
					Composite{
						Layout: HBox{MarginsZero: true},
						Children: []Widget{
							Label{
								AssignTo: &lblLogStatus,
								Text:     riotT(lang, "riot.gui.status_ready"),
							},
							HSpacer{},
							PushButton{
								Text: riotT(lang, "riot.gui.btn_copy_log"),
								OnClicked: func() {
									if teLog != nil {
										walk.Clipboard().SetText(teLog.Text())
									}
								},
							},
							PushButton{
								Text: riotT(lang, "riot.gui.btn_clear_log"),
								OnClicked: func() {
									if teLog != nil {
										teLog.SetText("")
									}
								},
							},
						},
					},
				},
			},
		},
	}.Create()

	if err != nil {
		return
	}

	logSink.mw = mw
	logSink.te = teLog

	mw.Run()
}

func getLogicalDrives() []string {
	var drives []string
	for _, l := range "CDEFGHIJKLMNOPQRSTUVWXYZ" {
		d := string(l) + `:\`
		if _, err := os.Stat(d); err == nil {
			drives = append(drives, d)
		}
	}
	return drives
}

func runOptimization(log io.Writer, is40HX, is30HX, sbOn, isWin11 bool) error {
	fmt.Fprintln(log, "==============================================")
	fmt.Fprintln(log, "  UnlockRiotGame: Tối Ưu Riot")
	fmt.Fprintln(log, "==============================================")

	osName := "Windows 10"
	if isWin11 {
		osName = "Windows 11"
	}
	fmt.Fprintf(log, "[*] Môi trường hệ điều hành: %s\n", osName)

	if is40HX {
		fmt.Fprintln(log, "[*] Nhận diện phần cứng: NVIDIA CMP 40HX [TU106]")
		if sbOn {
			fmt.Fprintln(log, "[!] CẢNH BÁO: Secure Boot hiện ĐANG BẬT!")
			if isWin11 {
				fmt.Fprintln(log, "    => Windows 11: Đủ điều kiện chơi Valorant, nhưng file 40HXUNLK.EFI sẽ bị BIOS chặn (mất Tensor Core)")
				fmt.Fprintln(log, "       trừ khi bạn tự ký chứng chỉ cá nhân và nạp vào BIOS db (Key Management)!")
			} else {
				fmt.Fprintln(log, "    => Windows 10: Nên vào BIOS TẮT Secure Boot để nạp EFI Tensor Core mà vẫn chơi được Valorant.")
			}
		} else {
			fmt.Fprintln(log, "[V] Trạng thái Secure Boot: ĐÃ TẮT.")
			fmt.Fprintln(log, "    => 40HXUNLK.EFI sẽ nạp trọn vẹn Tensor Core (SS0=0x88888888) & PCIe Gen 2.")
			if isWin11 {
				fmt.Fprintln(log, "    => Chơi tốt LMHT/TFT. Riêng Valorant trên Win 11 cần Secure Boot (xem hướng dẫn Custom Key hoặc Win 10 Dual Boot).")
			} else {
				fmt.Fprintln(log, "    => Trên Windows 10, hãy kiểm tra khả năng chạy từng game Riot trên hệ thống của bạn.")
			}
		}
	} else if is30HX {
		fmt.Fprintln(log, "[*] Nhận diện phần cứng: NVIDIA CMP 30HX [TU116]")
		fmt.Fprintln(log, "[V] CMP 30HX không dùng EFI Tensor Core. Có thể giữ Secure Boot BẬT bình thường.")
	} else {
		fmt.Fprintln(log, "[*] Kiểm tra phần cứng: Không phát hiện GPU cụ thể hoặc dùng card khác.")
	}

	// The unlock session removes only the driver resources it created.
	// Generic WinRing0 and ThrottleStop drivers may be shared with other software.
	sysRoot := os.Getenv("SystemRoot")
	if sysRoot == "" {
		sysRoot = `C:\Windows`
	}
	fmt.Fprintln(log, "\n[*] BƯỚC 1: Tắt chế độ Windows Testsigning (Code Integrity)...")
	if out, err := exec.Command("bcdedit", "/set", "testsigning", "off").CombinedOutput(); err != nil {
		fmt.Fprintf(log, "[!] Cảnh báo bcdedit (%v): %s\n", err, strings.TrimSpace(string(out)))
	} else {
		fmt.Fprintln(log, "[V] Đã đặt Testsigning = OFF.")
	}

	fmt.Fprintln(log, "\n[*] BƯỚC 2: Cấu hình Registry Driver Class MSHybrid & CASO...")
	var deviceID uint16
	if is40HX {
		deviceID = 0x1F0B
	} else if is30HX {
		deviceID = 0x2189
	}
	if _, err := riotcore.ConfigureDriverClassRegistry(log, deviceID); err != nil {
		return fmt.Errorf("cấu hình đồ họa chưa hoàn tất: %w", err)
	}

	fmt.Fprintln(log, "\n[*] BƯỚC 3: Cấu hình Registry DirectX ưu tiên GPU hiệu năng cao cho Riot Games...")
	k, _, err := registry.CreateKey(registry.CURRENT_USER, `Software\Microsoft\DirectX\UserGpuPreferences`, registry.SET_VALUE)
	if err != nil {
		fmt.Fprintf(log, "[!] Không thể mở Registry: %v\n", err)
	} else {
		defer k.Close()

		drives := getLogicalDrives()
		games := riotcore.FindAllRiotGameTargets(drives)
		found := 0

		var allExes []string
		allExes = append(allExes, games.ValorantExes...)
		allExes = append(allExes, games.LeagueExes...)
		allExes = append(allExes, games.RiotClientExes...)
		for _, drive := range drives {
			allExes = append(allExes, filepath.Join(drive, `Riot Games\League of Legends\LeagueClient.exe`))
			allExes = append(allExes, filepath.Join(drive, `VNGGames\League of Legends\LeagueClient.exe`))
			allExes = append(allExes, filepath.Join(drive, `Garena\Games\32787\Game\League of Legends.exe`))
		}
		allExes = riotcore.UniquePaths(allExes)

		for _, fullPath := range allExes {
			if fi, err := os.Stat(fullPath); err == nil && !fi.IsDir() {
				_ = k.SetStringValue(fullPath, "GpuPreference=2;")
				fmt.Fprintf(log, "  -> Đã gán GpuPreference=2 (High Performance) cho: %s\n", fullPath)
				found++
			}
		}

		if found == 0 {
			fmt.Fprintln(log, "  -> Không tìm thấy thư mục cài game tự động, gán giá trị mặc định cho ổ C:...")
			k.SetStringValue(filepath.Join(sysRoot[:3], `Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe`), "GpuPreference=2;")
			k.SetStringValue(filepath.Join(sysRoot[:3], `Riot Games\League of Legends\Game\League of Legends.exe`), "GpuPreference=2;")
		}

		fmt.Fprintln(log, "[V] Hoàn tất cấu hình Registry DirectX.")
	}

	fmt.Fprintln(log, "\n[*] BƯỚC 4: Cấu hình Borderless Windowed cho League of Legends...")
	modifiedCfgs, err := riotcore.FindAndConfigureLeagueConfigs(getLogicalDrives())
	if err != nil {
		return fmt.Errorf("cấu hình game.cfg chưa hoàn tất: %w", err)
	}
	if len(modifiedCfgs) == 0 {
		fmt.Fprintln(log, "  -> Không tìm thấy file game.cfg nào trên các ổ đĩa để sửa tự động.")
	} else {
		for _, cfg := range modifiedCfgs {
			fmt.Fprintf(log, "  -> Đã thiết lập WindowMode=2 (Borderless) cho: %s\n", cfg)
		}
		fmt.Fprintln(log, "  [V] Đã tối ưu swapchain DWM/CASO cho League of Legends không cổng xuất hình.")
	}

	fmt.Fprintln(log, "\n==============================================")
	fmt.Fprintln(log, "HOÀN TẤT TỐI ƯU HÓA!")
	if is40HX {
		if !isWin11 {
			fmt.Fprintln(log, "👉 Windows 10: Giữ Secure Boot TẮT -> Thưởng thức game và Tensor Core trọn vẹn!")
		} else {
			fmt.Fprintln(log, "👉 Windows 11: Nhấn nút [📖 Hướng Dẫn Giữ Cả Gen 2 & Tensor Core] để xem cách chơi Valorant.")
		}
	}
	fmt.Fprintln(log, "==============================================")
	return nil
}
