// 40HXCheck — CMP 40HX 解锁独立诊断工具 v3.0.0
//
// 双击即诊, 只读为主; v2.5 起若发现"算力/Gen2 无法实测(驱动未运行)"且驱动文件
// 在包内, 会临时拉起 ThrottleStop + WinRing0 实测后自清理(用完即卸, 保持无痕):
//
//	① 最优先显示: 算力解锁状态 + PCIe Gen2 状态
//	② 其次: GPU/Secure Boot/GSP/测试签名
//	③ 明细与建议
//
// 安装器(40HXInstaller)负责"装", 本工具负责"查"。
//
// 实现共享 tools/40hxcore (与安装器同一份探测/诊断代码, 不会漂移)。
package main

import (
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

func resolveCheckLang(args []string) string {
	explicit := ""
	for i := 1; i < len(args); i++ {
		a := args[i]
		lower := strings.ToLower(strings.TrimSpace(a))
		switch {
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
	return i18n.ResolveForEntry(explicit, "CMP_UI_LANG")
}

func checkLang() string {
	return resolveCheckLang(os.Args)
}

const (
	appTitle            = "CMP 40HX / 30HX Chẩn Đoán Mở Khoá"
	logsDirName         = "40HXUnlock"              // %LOCALAPPDATA%\40HXUnlock\logs
	gen2TaskName        = "40HX PCIe Gen2 Bring-up" // 与安装器 setupGen2Task 同名
	cmp30HXTaskName     = "CMP30HX_Gen2_Unlock"
	cmp30HXUserTaskName = "CMP30HX_Gen2_Unlock_User"
)

// ---- v2.5: 临时驱动管理 (ThrottleStop + WinRing0, 用完即卸) ----
const (
	fileTS = "ThrottleStop.sys"
	fileWR = "WinRing0x64.sys"
	svcTS  = "ThrottleStop"
	svcWR  = "WinRing0_1_2_0"
)

var (
	findCheckGPU            = hxcore.FindGPUWithProfile
	checkSecureBootOn       = hxcore.SecureBootOn
	ensureDiagnosticDrivers = hxcore.EnsureDiagnosticDrivers
	readCheckUnlockState    = hxcore.ReadUnlockStateV2
	mountCheckESP           = hxcore.MountESP
	unmountCheckESP         = hxcore.UnmountESP
	checkExecutable         = os.Executable
)

func sysDrvDir() string {
	root := os.Getenv("SystemRoot")
	if root == "" {
		root = `C:\Windows`
	}
	return filepath.Join(root, "System32", "drivers")
}

// driverSrcDir: 在包结构中定位 drivers/ (v2.5: exe 旁 gen2/drivers / ProgramData 备份)。
func driverSrcDir() string {
	exe, err := checkExecutable()
	if err != nil {
		return ""
	}
	dir := filepath.Dir(exe)
	for _, c := range []string{
		filepath.Join(dir, "gen2", "drivers"),
		filepath.Join(dir, "drivers"),
		hxcore.PdDrvDir(),
	} {
		if _, e1 := os.Stat(filepath.Join(c, fileTS)); e1 == nil {
			if _, e2 := os.Stat(filepath.Join(c, fileWR)); e2 == nil {
				return c
			}
		}
	}
	return ""
}

func svcState(name string) string {
	_, _, st := hxcore.ServiceInfo(name)
	return st
}

// throttleStopAppRunning kiểm tra xem ThrottleStop.exe có đang chạy không
func throttleStopAppRunning() bool {
	return hxcore.ThrottleStopAppRunning()
}

// ensureDrivers đảm bảo ThrottleStop và WinRing0 sẵn sàng thông qua DriverSession sâu của hxcore.
func ensureDrivers() (deployed bool, ok bool, fail string) {
	previousProvider := hxcore.DriverFileProvider
	if src := driverSrcDir(); src != "" {
		// Chỉ chấp nhận đúng byte của hai tệp trong release/gen2/drivers.
		digests := map[string]string{
			fileTS: "16f83f056177c4ec24c7e99d01ca9d9d6713bd0497eeedb777a3ffefa99c97f0",
			fileWR: "11bd2c9f9e2397c9a16e0990e4ed2cf0679498fe0fd418a3dfdac60b5c160ee5",
		}
		hxcore.DriverFileProvider = func(filename string) ([]byte, error) {
			want, ok := digests[filename]
			if !ok {
				return nil, fmt.Errorf("driver ngoài danh sách cho phép: %s", filename)
			}
			data, err := os.ReadFile(filepath.Join(src, filename))
			if err != nil {
				return nil, err
			}
			if fmt.Sprintf("%x", sha256.Sum256(data)) != want {
				return nil, fmt.Errorf("từ chối %s: SHA-256 không khớp bản phát hành", filename)
			}
			return data, nil
		}
	} else if hxcore.DriverFileProvider == nil {
		hxcore.DriverFileProvider = func(filename string) ([]byte, error) {
			return nil, fmt.Errorf("không tìm thấy nguồn driver hợp lệ cho %s", filename)
		}
	}
	defer func() { hxcore.DriverFileProvider = previousProvider }()
	return ensureDiagnosticDrivers()
}

// classifyLoadErr chuyển đổi mã lỗi nạp driver thô sang nguyên nhân và cách xử lý qua hxcore
func classifyLoadErr(raw string) string {
	return hxcore.ClassifyDriverLoadError(raw)
}

// cleanupDrivers: Tự dọn dẹp — Dừng dịch vụ, xoá dịch vụ, xoá tệp driver (giữ sạch sẽ hệ thống).
func cleanupDrivers() {
	hxcore.CleanupByovd()
}

func msgbox(text string, icon uint) {
	hxcore.MsgBox(i18n.T(checkLang(), "check.app_title"), text, icon)
}

// isAdmin: 与安装器同款实现
func isAdmin() bool {
	return hxcore.IsAdmin()
}

// selfElevate: 非管理员时 ShellExecute runas 提权重启(诊断要挂 ESP 读 40hx_log)
func selfElevate() {
	lang := checkLang()
	hxcore.SelfElevate(i18n.T(lang, "check.app_title"), "-lang", lang)
}

// logsDir: %LOCALAPPDATA%\40HXUnlock\logs (统一日志收集目录, 用户好找)
func logsDir() string {
	base, err := os.UserCacheDir()
	if err != nil {
		base = os.TempDir()
	}
	d := filepath.Join(base, logsDirName, "logs")
	os.MkdirAll(d, 0o755)
	return d
}

// collectLogs: 把相关日志汇集到固定目录, 返回目录路径
func collectLogs(diagSnapshot string, includeEFI bool) string {
	dir := logsDir()
	// 1. 安装器/Gen2 日志 (%TEMP%\40HX_installer.log)
	if b, err := os.ReadFile(filepath.Join(os.TempDir(), "40HX_installer.log")); err == nil {
		os.WriteFile(filepath.Join(dir, "installer.log"), b, 0o644)
	}
	// 2. EFI 解锁链日志 (ESP 根 40hx_log.txt) — 管理员下可读;
	//    v3.0.0: 仅当解锁 EFI 本体还在时才收集 — 卸载 EFI 后该文件是历史残留,
	//    拷进 logs 会在回溯时被误当"本次 EFI 运行日志"。
	if includeEFI {
		if esp := mountCheckESP(); esp != "" {
			if _, efiErr := os.Stat(esp + `:\EFI\40HX\40HXUNLK.EFI`); efiErr == nil {
				if b, err := os.ReadFile(esp + ":\\40hx_log.txt"); err == nil {
					os.WriteFile(filepath.Join(dir, "40hx_log.txt"), b, 0o644)
				}
			}
			unmountCheckESP(esp)
		}
	}
	// 3. 本次诊断快照(最新) + 时间戳归档(保留历史便于对比)
	os.WriteFile(filepath.Join(dir, "diagnose.txt"), []byte(diagSnapshot), 0o644)
	ts := time.Now().Format("20060102_150405")
	os.WriteFile(filepath.Join(dir, "diagnose_"+ts+".txt"), []byte(diagSnapshot), 0o644)
	return dir
}

// indentLines: 多行文本统一加 4 空格缩进(状态文件内容展示用)
func indentLines(s string) string {
	lines := strings.Split(strings.TrimRight(s, "\n"), "\n")
	for i, ln := range lines {
		lines[i] = "    " + ln
	}
	return strings.Join(lines, "\n")
}

// copyToClipboard: PowerShell Set-Clipboard(失败静默 — 仅增强, 不阻塞)
func copyToClipboard(s string) bool {
	f, err := os.CreateTemp("", "40hx_clip_*.txt")
	if err != nil {
		return false
	}
	p := f.Name()
	f.WriteString(s)
	f.Close()
	defer os.Remove(p)
	out, err := hxcore.RunOut("powershell.exe", "-NoProfile", "-Command",
		"Get-Content -LiteralPath '"+p+"' -Raw -Encoding UTF8 | Set-Clipboard")
	return err == nil && !strings.Contains(out, "denied")
}

// ---- v2.6.0: 加强诊断快照, 便于社区反馈定位 ----
// 环境/驱动/原始 PCIe 寄存器/已知限制 四段富文本, 写入 diagnose.txt 与剪贴板。

// osVersion: Phiên bản/bản dựng Windows (cmd /c ver)
func osVersion() string {
	out, _ := hxcore.RunOut("cmd.exe", "/c", "ver")
	out = strings.TrimSpace(out)
	if out == "" {
		out = "Không rõ"
	}
	arch := os.Getenv("PROCESSOR_ARCHITECTURE")
	if arch == "" {
		arch = "?"
	}
	return fmt.Sprintf("%s [%s]", out, arch)
}

// driverDetail: Chi tiết triển khai từng driver — Nguồn dữ liệu = hxcore.InspectGen2Drivers()
func driverDetail(svc, file string) string {
	for _, d := range hxcore.InspectGen2Drivers() {
		if d.Service != svc || d.File != file {
			continue
		}
		sysS := "System32 thiếu"
		switch d.SysState {
		case hxcore.DrvZero:
			sysS = "System32 0 byte ⚠ Bị phần mềm diệt virus cách ly"
		case hxcore.DrvSizeMismatch:
			sysS = fmt.Sprintf("Kích thước System32=%d byte ⚠ Không khớp bản sao lưu (bị thay thế?)", d.SysSize)
		case hxcore.DrvOk:
			sysS = fmt.Sprintf("Kích thước System32=%d byte", d.SysSize)
		}
		svcS := "Dịch vụ chưa đăng ký"
		if d.SvcReg {
			svcS = "Dịch vụ " + d.SvcStart
			if d.SvcStart == "DISABLED" {
				svcS += " ⚠ Bị vô hiệu hóa (Gen2 không thể khởi động, chạy lại bộ cài để sửa)"
			} else if d.SvcRunning {
				svcS += "/Đang chạy"
			} else {
				svcS += "(demand, chờ tác vụ đăng nhập khởi động)"
			}
		}
		backS := "Không có nguồn sao lưu (chưa từng cài đặt)"
		if d.BackupOK {
			backS = "Nguồn sao lưu OK (đã từng triển khai)"
			if d.SysState == hxcore.DrvAbsent && !d.SvcReg {
				backS += "; Dùng xong gỡ bỏ tự dọn dẹp là bình thường, lần đăng nhập sau sẽ tự triển khai lại"
			}
		}
		return fmt.Sprintf("  %-16s %s | %s | %s\n", d.File, sysS, svcS, backS)
	}
	return fmt.Sprintf("  %-16s (Trạng thái chưa được kiểm tra)\n", file)
}

// spdName: PCIe 链路速率编码 → 名称
func spdName(s uint32) string {
	names := []string{"?", "Gen1(2.5GT/s)", "Gen2(5GT/s)", "Gen3(8GT/s)", "Gen4(16GT/s)", "Gen5"}
	if s >= uint32(len(names)) {
		return "?"
	}
	return names[s]
}

func decodeBoot0ChipTag(boot uint32) string {
	switch (boot >> 20) & 0xFFF {
	case 0x166:
		return "TU106"
	case 0x168:
		return "TU116"
	default:
		return "Không rõ"
	}
}

func shouldWarnMissingSS0(cmp30HX, drvOK, ss0OK bool) bool { return !cmp30HX && drvOK && !ss0OK }

func candidateTaskNames(cmp30HX bool) []string {
	if cmp30HX {
		return []string{cmp30HXTaskName, cmp30HXUserTaskName, "CMP30HX_Batch_Gen2_Unlock"}
	}
	return []string{gen2TaskName}
}

func isDiagnosticSuccess(cmp30HX, unlocked bool, speed, tls uint32) bool {
	if cmp30HX {
		return speed >= 2
	}
	return unlocked && (speed >= 2 || tls >= 2)
}

func pciePortRoleLabel(cap uint32, read func(uint32) (uint32, error)) string {
	v, err := read(cap)
	if err != nil {
		return "PCIe Bridge"
	}
	// PCIe Capabilities Register nằm ở cap+0x02; Device/Port Type là bits [7:4] (tức [23:20] của DWORD tại cap).
	switch (v >> 20) & 0xF {
	case 4:
		return "Root Port"
	case 5:
		return "Upstream Switch Port"
	case 6:
		return "Downstream Switch Port"
	default:
		return "PCIe Bridge"
	}
}

func formatLinkRegisters(cap uint32, read func(uint32) (uint32, error)) string {
	var sb strings.Builder
	if v, err := read(cap + 0x08); err == nil {
		devctl := v & 0xFFFF
		mrrs := uint32(128) << ((devctl >> 12) & 7)
		fmt.Fprintf(&sb, "  DEVCTL =0x%04X (MRRS=%dB)\n", devctl, mrrs)
	} else {
		fmt.Fprintf(&sb, "  DEVCTL: không đọc được: %v\n", err)
	}
	if v, err := read(cap + 0x0C); err == nil {
		fmt.Fprintf(&sb, "  LNKCAP =0x%08X  Tốc độ tối đa=%s\n", v, spdName(v&0xF))
	} else {
		fmt.Fprintf(&sb, "  LNKCAP: không đọc được: %v\n", err)
	}
	if v, err := read(cap + 0x10); err == nil {
		ctl, sta := v&0xFFFF, v>>16
		fmt.Fprintf(&sb, "  LNKCTL =0x%04X (ASPM=%d RetrainLink=%d)\n", ctl, ctl&3, (ctl>>5)&1)
		fmt.Fprintf(&sb, "  LNKSTA =0x%04X Hiện tại=%s Độ rộng=x%d\n", sta, spdName(sta&0xF), (sta>>4)&0x3F)
	} else {
		fmt.Fprintf(&sb, "  LNKCTL/LNKSTA: không đọc được: %v\n", err)
	}
	if v, err := read(cap + 0x2C); err == nil {
		fmt.Fprintf(&sb, "  LNKCAP2=0x%08X\n", v)
	} else {
		fmt.Fprintf(&sb, "  LNKCAP2: không đọc được: %v\n", err)
	}
	if v, err := read(cap + 0x30); err == nil {
		fmt.Fprintf(&sb, "  LNKCTL2=0x%04X Mục tiêu=%s\n", v&0xFFFF, spdName(v&0xF))
		fmt.Fprintf(&sb, "  LNKSTA2=0x%04X\n", v>>16)
	} else {
		fmt.Fprintf(&sb, "  LNKCTL2/LNKSTA2: không đọc được: %v\n", err)
	}
	return sb.String()
}

func formatMMIOShadowDump(bar0 uint64, read func(uint64) (uint32, error)) string {
	for _, reg := range hxcore.TuringProbeRegisters {
		if bar0 == 0 || bar0 > ^uint64(0)-reg.Offset {
			return "  Bỏ qua MMIO: địa chỉ BAR0 không hợp lệ hoặc vượt miền.\n"
		}
	}
	boot0, err := read(bar0)
	family := boot0 >> 24
	if err != nil || (family != 0x16 && family != 0x17 && family != 0x21) {
		return fmt.Sprintf("  Bỏ qua MMIO: BOOT_0=0x%08X, lỗi=%v; chưa xác minh họ chip.\n", boot0, err)
	}
	return hxcore.FormatMMIOSnapshots(hxcore.ReadTuringMMIOSnapshot(bar0, read))
}

// rawPcieDump: Thanh ghi liên kết PCIe gốc + BAR0 BOOT_0 (Bằng chứng chẩn đoán cốt lõi)
func rawPcieDump() string {
	wh, err := hxcore.OpenDevice(`\\.\WinRing0_1_2_0`)
	if err != nil {
		return "  (WinRing0 không khả dụng, bỏ qua đọc thanh ghi gốc)\n"
	}
	defer hxcore.CloseHandle(wh)
	bdf, ok := hxcore.FindGPUPCI(wh)
	if !ok {
		return "  (FindGPUPCI không tìm thấy GPU, bỏ qua)\n"
	}
	var sb strings.Builder
	gpuBus := (bdf >> 8) & 0xFF
	sb.WriteString(fmt.Sprintf("  BDF=0x%05X (bus=%d dev=%d fn=%d)\n", bdf,
		gpuBus, (bdf>>3)&0x1F, bdf&0x7))
	if id, err := hxcore.PciRd(wh, bdf, 0x00); err == nil {
		fmt.Fprintf(&sb, "  VID:DID=%04X:%04X\n", id&0xFFFF, (id>>16)&0xFFFF)
	}
	if cmd, err := hxcore.PciRd(wh, bdf, 0x04); err == nil {
		fmt.Fprintf(&sb, "  CMD    =0x%04X (MSE=%d BME=%d)\n", cmd&0xFFFF, (cmd>>1)&1, (cmd>>2)&1)
	}
	cap := hxcore.PcieCap(wh, bdf)
	if cap == 0 {
		return sb.String() + "  (Không có PCIe Capability)\n"
	}
	sb.WriteString(formatLinkRegisters(cap, func(off uint32) (uint32, error) { return hxcore.PciRd(wh, bdf, off) }))
	root := hxcore.FindRootPort(wh, gpuBus)
	if root == 0xFFFFFFFF {
		fmt.Fprintf(&sb, "  (Không tìm thấy cầu PCIe / Root Port cấp trên cho bus %d)\n", gpuBus)
	} else {
		rootCap := hxcore.PcieCap(wh, root)
		role := "PCIe Bridge"
		if rootCap != 0 {
			role = pciePortRoleLabel(rootCap, func(off uint32) (uint32, error) { return hxcore.PciRd(wh, root, off) })
		}
		fmt.Fprintf(&sb, "  %s BDF=0x%05X (bus=%d dev=%d fn=%d)\n", role, root, (root>>8)&0xFF, (root>>3)&0x1F, root&7)
		if rid, err := hxcore.PciRd(wh, root, 0x00); err == nil {
			fmt.Fprintf(&sb, "  %s VID:DID=%04X:%04X\n", role, rid&0xFFFF, (rid>>16)&0xFFFF)
		}
		if rbus, err := hxcore.PciRd(wh, root, 0x18); err == nil {
			fmt.Fprintf(&sb, "  %s BUS    =Pri:%d Sec:%d Sub:%d\n", role, rbus&0xFF, (rbus>>8)&0xFF, (rbus>>16)&0xFF)
		}
		if rootCap != 0 {
			sb.WriteString(formatLinkRegisters(rootCap, func(off uint32) (uint32, error) { return hxcore.PciRd(wh, root, off) }))
		} else {
			fmt.Fprintf(&sb, "  (%s không có PCIe Capability)\n", role)
		}
	}
	// BAR0 BOOT_0 — Xác nhận BAR0 thực sự trỏ tới MMIO GPU
	if bar0raw, e := hxcore.PciRd(wh, bdf, 0x10); e == nil {
		bar0 := uint64(bar0raw & 0xFFFFFFF0)
		bar0Valid := bar0raw != 0xFFFFFFFF && bar0raw&1 == 0 && (bar0raw&0x6 == 0 || bar0raw&0x6 == 0x4)
		if (bar0raw & 0x6) == 0x4 {
			if bar0Hi, eHi := hxcore.PciRd(wh, bdf, 0x14); eHi == nil && bar0Hi != 0xFFFFFFFF {
				bar0 |= uint64(bar0Hi) << 32
			} else {
				bar0Valid = false
			}
		}
		fmt.Fprintf(&sb, "  BAR0   =0x%016X (raw0=0x%08X)\n", bar0, bar0raw)
		if !bar0Valid || bar0 == 0 {
			sb.WriteString("  (BAR0 không hợp lệ, bỏ qua đọc BOOT_0)\n")
			return sb.String()
		}
		th, e2 := hxcore.OpenThrottleStop()
		if e2 == nil {
			defer hxcore.CloseHandle(th)
			if v, e3 := hxcore.TSRead(th, bar0+0x0); e3 == nil {
				fam := (v >> 24) & 0xFF
				sb.WriteString(fmt.Sprintf("  BAR0+0x00 BOOT_0=0x%08X (Họ chip=0x%02X %s)\n", v, fam, decodeBoot0ChipTag(v)))
				if fam == 0x16 || fam == 0x17 || fam == 0x21 {
					sb.WriteString(formatMMIOShadowDump(bar0, func(addr uint64) (uint32, error) {
						return hxcore.TSRead(th, addr)
					}))
				}
			} else {
				sb.WriteString(fmt.Sprintf("  BAR0+0x00 Đọc BOOT_0 thất bại: %v\n", e3))
			}
		} else {
			sb.WriteString(fmt.Sprintf("  (ThrottleStop không khả dụng: %v, bỏ qua BOOT_0)\n", e2))
		}
	}
	return sb.String()
}

func missingTaskAdvice(cmp30HX, highSpeed bool, speed, tls uint32) string {
	return missingTaskAdviceForLang("vi", cmp30HX, highSpeed, speed, tls)
}

func missingTaskAdviceForLang(lang string, cmp30HX, highSpeed bool, speed, tls uint32) string {
	if cmp30HX {
		return i18n.T(lang, "check.task_adv.30hx")
	}
	if highSpeed && (speed >= 2 || tls >= 2) {
		return i18n.T(lang, "check.task_adv.40hx_hist")
	}
	return i18n.T(lang, "check.task_adv.40hx_missing")
}

func linkAdvice(cmp30HX, ss0OK, unlocked bool, speed, tls uint32) string {
	return linkAdviceForLang("vi", cmp30HX, ss0OK, unlocked, speed, tls)
}

func linkAdviceForLang(lang string, cmp30HX, ss0OK, unlocked bool, speed, tls uint32) string {
	if cmp30HX {
		if speed < 2 && tls >= 1 && tls < 2 {
			return i18n.T(lang, "check.link_adv.30hx_gen1")
		}
		if speed < 2 && tls >= 2 {
			return i18n.T(lang, "check.link_adv.30hx_gen2")
		}
		return ""
	}
	if !ss0OK || !unlocked {
		return ""
	}
	if tls >= 1 && tls < 2 {
		return i18n.T(lang, "check.link_adv.40hx_gen1")
	}
	if speed < 2 && tls >= 2 {
		return i18n.T(lang, "check.link_adv.40hx_gen2")
	}
	return ""
}

// knownIssuesBlock: Giới hạn đã biết / sự cố tiềm ẩn
func knownIssuesBlock(cmp30HX bool) string {
	return knownIssuesBlockForLang("vi", cmp30HX)
}

func knownIssuesBlockForLang(lang string, cmp30HX bool) string {
	var sb strings.Builder
	sb.WriteString("\n" + i18n.T(lang, "check.known.header") + "\n")
	if cmp30HX {
		sb.WriteString(i18n.T(lang, "check.known.30hx_tls") + "\n")
	} else {
		sb.WriteString(i18n.T(lang, "check.known.40hx_gsp") + "\n")
		sb.WriteString(i18n.T(lang, "check.known.40hx_oem") + "\n")
	}
	if !cmp30HX {
		sb.WriteString(i18n.T(lang, "check.known.40hx_efi") + "\n")
		sb.WriteString(i18n.T(lang, "check.known.40hx_idle") + "\n")
	} else {
		sb.WriteString(i18n.T(lang, "check.known.30hx_load") + "\n")
	}
	sb.WriteString(i18n.T(lang, "check.known.ts_coexist") + "\n")
	sb.WriteString(i18n.T(lang, "check.known.av") + "\n")
	sb.WriteString(i18n.T(lang, "check.known.issue") + "\n")
	return sb.String()
}

// drvLogEvidence: Kiểm tra lịch sử khi driver chưa tải
func drvLogEvidence() (bool, string) {
	var parts []string
	// 1. gen2_status.txt
	if gs := hxcore.ReadGen2Status(); gs != "" {
		status := hxcore.ParseStatus(gs)
		if status.StatusCode == hxcore.StatusGen2Success && status.SpeedCurrent != 1 {
			// TLS legacy chỉ là mục tiêu; cần mã thành công hoặc xác nhận đã đạt.
			for _, ln := range strings.Split(gs, "\n") {
				t := strings.TrimSpace(ln)
				low := strings.ToLower(t)
				if t == "STATUS_CODE=GEN2_SUCCESS" || strings.Contains(low, "da dat muc tieu gen2 thanh cong") || strings.Contains(low, "đã đạt mục tiêu gen2 thành công") {
					parts = append(parts, "Lịch sử tác vụ: "+t)
					break
				}
			}
		}
	}
	// 2. installer.log
	logPath := filepath.Join(os.TempDir(), "40HX_installer.log")
	if b, err := os.ReadFile(logPath); err == nil {
		for _, ln := range strings.Split(string(b), "\n") {
			t := strings.TrimSpace(ln)
			if t == "GEN2 ACHIEVED" || t == "GEN3 ACHIEVED" {
				parts = append(parts, "installer.log: Driver từng nạp thành công và đạt tốc độ cao")
				break
			}
		}
	}
	if len(parts) == 0 {
		return false, ""
	}
	return true, strings.Join(parts, "; ")
}

func check() {
	lang := checkLang()
	var sb strings.Builder
	w := func(format string, a ...interface{}) { sb.WriteString(fmt.Sprintf(format, a...)) }
	var tips []string
	// v2.6.0: 版本标题写入 sb → 弹窗/diagnose.txt 都可见 (此前 fmt.Println 只进 log)
	w("==============================================\n")
	w("%s\n", i18n.T(lang, "check.report_title", map[string]any{"timestamp": time.Now().Format("2006-01-02 15:04:05")}))
	w("==============================================\n")
	prof, gpuOK := findCheckGPU()
	if !gpuOK {
		out := i18n.T(lang, "check.tip.no_gpu") + "\nSTATUS_CODE=NO_GPU\nERROR_CODE=GPU_NOT_FOUND\n"
		fmt.Println(out)
		dir := collectLogs(out, false)
		msgbox(out+"\n"+filepath.Join(dir, "diagnose.txt"), 0x30)
		recordCheckFailure(filepath.Join(dir, "diagnose.txt"), activeCheckLogPath, "", string(hxcore.StatusNoGPU), "GPU_NOT_FOUND", out, shouldPromptCheckFailure())
		return
	}
	sbOn := checkSecureBootOn()
	tsOn := hxcore.TestSigningOn()
	gsOn := hxcore.GspEnabled()
	sub, _, _ := hxcore.GspDiag()

	// --- A. Phán đoán chính: Hiệu năng + Gen2/Gen3 ưu tiên cao nhất ---
	selfM, drvOK, drvFail := ensureDrivers()
	st := readCheckUnlockState(6, 800)
	cmp30HX := prof.DeviceID == 0x2189
	bar := strings.Repeat("=", 46)
	w("\n%s\n", bar)
	state := i18n.T(lang, "check.state.unavailable")
	switch {
	case cmp30HX && st.Speed >= 2:
		state = i18n.T(lang, "check.state.30hx_ok", map[string]any{"speed": st.Speed})
	case cmp30HX && st.TLS >= 2:
		state = i18n.T(lang, "check.state.30hx_tls", map[string]any{"tls": st.TLS, "speed": st.Speed})
	case cmp30HX && st.Speed >= 1:
		state = i18n.T(lang, "check.state.30hx_fail", map[string]any{"speed": st.Speed, "tls": st.TLS})
	case st.SS0OK && st.Unlocked && st.Speed >= 2:
		state = i18n.T(lang, "check.state.40hx_ok", map[string]any{"speed": st.Speed})
	case st.SS0OK && st.Unlocked && st.TLS >= 2:
		state = i18n.T(lang, "check.state.40hx_tls", map[string]any{"tls": st.TLS})
	case st.SS0OK && st.Unlocked:
		state = i18n.T(lang, "check.state.40hx_perf_only")
	case st.SS0OK:
		state = i18n.T(lang, "check.state.locked")
	}
	w("%s\n", i18n.T(lang, "check.lbl.unlock_state", map[string]any{"state": state}))
	comp := i18n.T(lang, "check.val.unreadable")
	if st.ComputeReport != nil {
		comp = st.ComputeReport.Verdict
	} else if st.SS0OK {
		perfLbl := i18n.T(lang, "check.val.perf_locked")
		if st.Unlocked {
			perfLbl = i18n.T(lang, "check.val.perf_max")
		}
		comp = fmt.Sprintf("%s (SS0=0x%08X SS1=0x%08X)", perfLbl, st.SS0, st.SS1)
	}
	spd := i18n.T(lang, "check.val.unreadable")
	if st.Speed >= 1 {
		names := map[uint32]string{1: "Gen1 (2.5 GT/s)", 2: "Gen2 (5.0 GT/s)", 3: "Gen3 (8.0 GT/s)", 4: "Gen4 (16 GT/s)"}
		spd = names[st.Speed]
		if spd == "" {
			spd = fmt.Sprintf("Gen%d", st.Speed)
		}
		if st.Width >= 1 {
			spd += fmt.Sprintf(" ×%d", st.Width)
		}
		if st.Speed < 2 && st.TLS >= 2 {
			spd += i18n.T(lang, "check.spd.tls_note", map[string]any{"tls": st.TLS})
		}
	}
	w("%s\n", i18n.T(lang, "check.lbl.perf", map[string]any{"comp": comp}))
	w("%s\n", i18n.T(lang, "check.lbl.pcie", map[string]any{"speed": spd}))
	w("%s\n", bar)

	// --- B. Trạng thái cơ bản ---
	gspTxt := i18n.T(lang, "check.gsp.off")
	if cmp30HX {
		gspTxt = i18n.T(lang, "check.gsp.na_30hx")
	} else if gsOn {
		gspTxt = i18n.T(lang, "check.gsp.on")
	} else if sub == "" {
		gspTxt = i18n.T(lang, "check.gsp.no_key")
	}
	sbTxt := map[bool]string{true: i18n.T(lang, "check.sb.on_warn"), false: i18n.T(lang, "check.sb.off_ok")}[sbOn]
	if cmp30HX {
		sbTxt = map[bool]string{true: i18n.T(lang, "check.sb.on_30hx"), false: i18n.T(lang, "check.sb.off_ok")}[sbOn]
	}
	w("%s\n", i18n.T(lang, "check.summary_line1", map[string]any{
		"gpu": map[bool]string{true: "✓", false: "✗"}[gpuOK],
		"sb":  sbTxt,
		"gsp": gspTxt,
	}))
	w("%s\n", i18n.T(lang, "check.testsigning_line", map[string]any{
		"state": map[bool]string{true: i18n.T(lang, "check.state.on"), false: i18n.T(lang, "check.state.off")}[tsOn],
	}))

	bootMode := i18n.T(lang, "check.boot.uefi")
	if hxcore.FirmwareIsLegacy() {
		bootMode = i18n.T(lang, "check.boot.legacy")
	}
	fsOn := hxcore.FastStartupOn()
	ac, dc, aspmOK := hxcore.ASPMSavings()
	aspmStr := i18n.T(lang, "check.aspm.unknown")
	if aspmOK {
		if ac == 0 && dc == 0 {
			aspmStr = i18n.T(lang, "check.aspm.off")
		} else {
			aspmStr = i18n.T(lang, "check.aspm.on", map[string]any{"ac": ac, "dc": dc})
		}
	}
	w("%s\n", i18n.T(lang, "check.boot_line", map[string]any{"mode": bootMode}))
	w("%s\n", i18n.T(lang, "check.fast_aspm_line", map[string]any{
		"fast": map[bool]string{true: i18n.T(lang, "check.fast.on"), false: i18n.T(lang, "check.aspm.off")}[fsOn],
		"aspm": aspmStr,
	}))

	// --- C. Chi tiết driver & tác vụ ---
	tsTxt := i18n.T(lang, "check.drv.not_running")
	if st.TSOK {
		tsTxt = i18n.T(lang, "check.drv.ok")
	} else if svcState(svcTS) == "RUNNING" {
		tsTxt = i18n.T(lang, "check.drv.open_fail")
	}
	wrTxt := i18n.T(lang, "check.drv.not_running")
	if st.WinRingOK {
		wrTxt = i18n.T(lang, "check.drv.ok")
	} else if svcState(svcWR) == "RUNNING" {
		wrTxt = i18n.T(lang, "check.drv.open_fail")
	}
	w("%s\n", i18n.T(lang, "check.drv_line", map[string]any{"ts": tsTxt, "wr": wrTxt}))
	if selfM {
		w("%s\n", i18n.T(lang, "check.drv.temp_note"))
	} else if st.TSOK || st.WinRingOK {
		w("%s\n", i18n.T(lang, "check.drv.external_note"))
	}
	if !drvOK && drvFail != "" {
		w("%s\n", i18n.T(lang, "check.drv.start_fail", map[string]any{"reason": classifyLoadErr(drvFail)}))
	}
	w("\n")
	var taskOK bool
	var taskStatus, taskResult string
	for _, taskName := range candidateTaskNames(cmp30HX) {
		taskOK, taskStatus, taskResult = hxcore.TaskInfo(taskName)
		if taskOK {
			break
		}
	}
	taskDetail := i18n.T(lang, "check.task.missing")
	if taskOK {
		taskDetail = i18n.T(lang, "check.task.ok", map[string]any{"status": taskStatus, "result": taskResult})
	}
	w("%s\n", i18n.T(lang, "check.task_line", map[string]any{"detail": taskDetail}))
	existsNVD, _, stateNVD := hxcore.ServiceInfo("NVDisplay.ContainerLocalSystem")
	if existsNVD {
		nvdDetail := i18n.T(lang, "check.nvd.stopped", map[string]any{"state": stateNVD})
		if stateNVD == "RUNNING" {
			nvdDetail = i18n.T(lang, "check.nvd.running")
		}
		w("%s\n", i18n.T(lang, "check.nvd_line", map[string]any{"detail": nvdDetail}))
	}

	if !st.SS0OK || st.Speed < 2 {
		if gs := hxcore.ReadGen2Status(); gs != "" {
			w("%s\n%s\n", i18n.T(lang, "check.history_note"), indentLines(gs))
			if !drvOK {
				w("%s\n", i18n.T(lang, "check.history_stale"))
			}
		}
	}
	if shouldWarnMissingSS0(cmp30HX, drvOK, st.SS0OK) {
		w("%s\n", i18n.T(lang, "check.ss0_warn"))
	}

	// --- D. Kết luận & Đề xuất ---
	verdict := ""
	switch {
	case cmp30HX && st.Speed >= 2:
		wStr := i18n.T(lang, "check.verdict.width_unknown")
		if st.Width >= 1 {
			wStr = fmt.Sprintf(" ×%d", st.Width)
		}
		verdict = i18n.T(lang, "check.verdict.30hx_ok", map[string]any{"speed": st.Speed, "width": wStr})
	case cmp30HX && st.TLS >= 2:
		if st.Speed == 1 {
			verdict = i18n.T(lang, "check.verdict.30hx_tls_gen1", map[string]any{"tls": st.TLS})
		} else {
			verdict = i18n.T(lang, "check.verdict.30hx_tls_unknown", map[string]any{"tls": st.TLS})
		}
	case cmp30HX && st.Speed == 1 && st.TLS < 2:
		verdict = i18n.T(lang, "check.verdict.30hx_fail")
	case st.Unlocked && st.Speed >= 2:
		wStr := i18n.T(lang, "check.verdict.width_unknown")
		if st.Width >= 1 {
			wStr = fmt.Sprintf(" ×%d", st.Width)
		}
		verdict = i18n.T(lang, "check.verdict.40hx_ok", map[string]any{"speed": st.Speed, "width": wStr})
	case st.Unlocked && st.TLS >= 2:
		if st.Speed == 1 {
			verdict = i18n.T(lang, "check.verdict.40hx_tls_gen1", map[string]any{"tls": st.TLS})
		} else {
			verdict = i18n.T(lang, "check.verdict.40hx_tls_unknown", map[string]any{"tls": st.TLS})
		}
	case st.Unlocked:
		verdict = i18n.T(lang, "check.verdict.40hx_perf_only")
	case st.SS0OK:
		verdict = i18n.T(lang, "check.verdict.locked")
	default:
		if !drvOK {
			if !isAdmin() {
				verdict = i18n.T(lang, "check.verdict.need_admin")
			} else if gpuOK && gsOn {
				if ever, ev := drvLogEvidence(); ever {
					verdict = i18n.T(lang, "check.verdict.drv_history", map[string]any{"evidence": ev})
				} else {
					verdict = i18n.T(lang, "check.verdict.drv_missing")
				}
			} else {
				verdict = i18n.T(lang, "check.verdict.indeterminate")
			}
		} else {
			verdict = i18n.T(lang, "check.verdict.indeterminate")
		}
	}
	w("\n%s\n", verdict)
	if !cmp30HX && st.SS0OK && !st.Unlocked {
		if reason := hxcore.AnalyzeEfiLog(); reason != "" {
			w("%s\n", reason)
		}
	}

	guiHead := sb.String()

	if !gpuOK {
		tips = append(tips, i18n.T(lang, "check.tip.no_gpu"))
	}
	if !cmp30HX && sbOn {
		tips = append(tips, i18n.T(lang, "check.tip.sb_on"))
	}
	if tsOn {
		tips = append(tips, i18n.T(lang, "check.tip.ts_on"))
	}
	if !cmp30HX && !gsOn {
		tips = append(tips, i18n.T(lang, "check.tip.gsp_off"))
	}
	if gpuOK && !cmp30HX && st.SS0OK && !st.Unlocked {
		tips = append(tips, i18n.T(lang, "check.tip.efi_locked"))
	}
	if !cmp30HX && hxcore.FirmwareIsLegacy() {
		tips = append(tips, i18n.T(lang, "check.tip.legacy"))
	}
	if fsOn {
		tips = append(tips, i18n.T(lang, "check.tip.fast_on"))
	}
	if aspmOK && (ac > 0 || dc > 0) {
		tips = append(tips, i18n.T(lang, "check.tip.aspm_on"))
	}
	if !taskOK {
		tips = append(tips, missingTaskAdviceForLang(lang, cmp30HX, false, st.Speed, st.TLS))
	}
	if linkTip := linkAdviceForLang(lang, cmp30HX, st.SS0OK, st.Unlocked, st.Speed, st.TLS); linkTip != "" {
		tips = append(tips, linkTip)
	}
	if !taskOK && !cmp30HX && st.SS0OK && st.Unlocked && (st.Speed >= 2 || st.TLS >= 2) {
		tips = append(tips, missingTaskAdviceForLang(lang, false, true, st.Speed, st.TLS))
	}
	if existsNVD && stateNVD != "RUNNING" {
		tips = append(tips, i18n.T(lang, "check.tip.nvd_stopped"))
	}
	if throttleStopAppRunning() && !drvOK {
		tips = append(tips, i18n.T(lang, "check.tip.ts_app_conflict"))
	}
	if !drvOK {
		if drvFail != "" {
			tips = append(tips, i18n.T(lang, "check.tip.drv_start_fail", map[string]any{"reason": classifyLoadErr(drvFail)}))
		}
		if ever, ev := drvLogEvidence(); ever {
			tips = append(tips, i18n.T(lang, "check.tip.drv_hist_tip", map[string]any{"evidence": ev}))
		} else if cmp30HX {
			tips = append(tips, i18n.T(lang, "check.tip.drv_never_30hx"))
		} else {
			tips = append(tips, i18n.T(lang, "check.tip.drv_never_40hx"))
		}
	}
	if len(tips) > 0 {
		w("\n%s\n%s\n", i18n.T(lang, "check.tips_header"), strings.Join(tips, "\n"))
	}
	popupTip := ""
	if len(tips) > 0 {
		popupTip = "\n\n" + i18n.T(lang, "check.popup_next", map[string]any{"tip": strings.SplitN(tips[0], "\n", 2)[0]})
	}

	w("\n%s\n", i18n.T(lang, "check.env.header"))
	w("%s\n", i18n.T(lang, "check.env.os", map[string]any{"os": osVersion()}))
	w("%s\n", i18n.T(lang, "check.env.admin", map[string]any{"admin": map[bool]string{true: i18n.T(lang, "check.yes"), false: i18n.T(lang, "check.no")}[isAdmin()]}))
	w("\n========== DRIVER ==========\n")
	w("%s", driverDetail(svcTS, fileTS))
	w("%s", driverDetail(svcWR, fileWR))
	if selfM {
		w("%s\n", i18n.T(lang, "check.drv.temp_note"))
	} else if st.TSOK || st.WinRingOK {
		w("%s\n", i18n.T(lang, "check.drv.external_note"))
	}
	tsRunTxt := i18n.T(lang, "check.no")
	if throttleStopAppRunning() {
		tsRunTxt = i18n.T(lang, "check.ts_running_yes")
	}
	w("%s\n", i18n.T(lang, "check.ts_running", map[string]any{"state": tsRunTxt}))
	w("\n========== THANH GHI PCIE GỐC ==========\n")
	w("%s", rawPcieDump())
	w("%s", knownIssuesBlockForLang(lang, cmp30HX))

	out := sb.String()
	fmt.Println(out)

	if selfM {
		cleanupDrivers()
	}

	dir := collectLogs(out, true)
	copied := copyToClipboard(out)
	note := ""
	if copied {
		note = i18n.T(lang, "check.popup_clipboard")
	}
	ok := isDiagnosticSuccess(cmp30HX, st.Unlocked, st.Speed, st.TLS)
	msgbox(guiHead+popupTip+"\n\n"+i18n.T(lang, "check.popup_footer", map[string]any{
		"path":      dir + "\\diagnose.txt",
		"clipboard": note,
	}), map[bool]uint{true: 0x40, false: 0x30}[ok])
	if !ok {
		devID := ""
		if cmp30HX {
			devID = "10DE:2189"
		} else if gpuOK {
			devID = "10DE:1F0B"
		}
		statusCode := string(hxcore.StatusGen1Stuck)
		errorCode := "GEN1_STUCK"
		if !drvOK {
			statusCode = string(hxcore.StatusDrvFail)
			errorCode = hxcore.ClassifyDriverErrorCode(drvFail)
		} else if !gpuOK {
			statusCode = string(hxcore.StatusNoGPU)
			errorCode = "GPU_NOT_FOUND"
		}
		recordCheckFailure(filepath.Join(dir, "diagnose.txt"), activeCheckLogPath, devID, statusCode, errorCode, verdict, shouldPromptCheckFailure())
	}
}

var activeCheckLogPath string

func hasCheckArg(flag string) bool {
	for _, a := range os.Args[1:] {
		if strings.EqualFold(strings.TrimSpace(a), flag) {
			return true
		}
	}
	return false
}

func isCheckSilent() bool {
	if hasCheckArg("-silent") || hasCheckArg("-y") || hasCheckArg("-json") {
		return true
	}
	user := strings.ToUpper(strings.TrimSpace(os.Getenv("USERNAME")))
	sessName := strings.ToUpper(strings.TrimSpace(os.Getenv("SESSIONNAME")))
	return user == "SYSTEM" || sessName == "SERVICES"
}

func shouldPromptCheckFailure() bool {
	if hasCheckArg("-prompt-on-error") {
		return true
	}
	return !isCheckSilent() && os.Getenv("CMP_CHECK_SUPPRESS_PROMPT") != "1"
}

func openCheckLog(dir string) (*os.File, string) {
	if strings.TrimSpace(dir) == "" {
		dir = hxcore.LogsRootDir()
	}
	p := filepath.Join(dir, "40HXCheck.log")
	f, prev, err := hxcore.RotateAndOpenLog(p)
	if err != nil {
		return nil, p
	}
	fmt.Fprintf(f, "==== 40HXCheck %s ====\n", time.Now().Format("2006-01-02 15:04:05"))
	if prev != "" {
		fmt.Fprintf(f, "[Log] Đã lưu bản log phiên trước tại: %s\n", prev)
	}
	return f, p
}

func recordCheckFailure(diagPath, checkLogPath, deviceID, statusCode, errorCode, rawErr string, interactive bool) *hxcore.DiagSession {
	runMode := "gui"
	if isCheckSilent() {
		runMode = "cli"
	}
	sess := hxcore.NewDiagSession("40HXCheck", hxcore.AppVersion, runMode)
	sess.DeviceID = deviceID
	sess.RecordStep("diagnose_check")
	if diagPath != "" {
		sess.AddLogPath("diagnose_txt", diagPath)
	}
	if checkLogPath != "" {
		sess.AddLogPath("check_log", checkLogPath)
	}
	if _, err := sess.SaveOutcome(1, statusCode, errorCode, rawErr); err != nil {
		fmt.Printf("[CHẨN ĐOÁN] Lưu phiên lỗi thất bại: %v\n", err)
	}
	if !interactive {
		_ = hxcore.SavePendingFailurePrompt(sess)
		return sess
	}
	_ = hxcore.PromptFailureAndHandleMsgBox(sess, checkLang())
	return sess
}

func main() {
	if len(os.Args) < 2 || os.Args[1] != "-elevated" {
		if !isAdmin() {
			selfElevate()
			return
		}
	}
	// 输出镜像到统一日志目录
	dir := logsDir()
	if f, p := openCheckLog(dir); f != nil {
		activeCheckLogPath = p
		os.Stdout = f
		os.Stderr = f
	}
	check()
}
