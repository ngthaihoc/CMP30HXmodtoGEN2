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
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"

	hxcore "40hxcore"
)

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

func sysDrvDir() string {
	root := os.Getenv("SystemRoot")
	if root == "" {
		root = `C:\Windows`
	}
	return filepath.Join(root, "System32", "drivers")
}

// driverSrcDir: 在包结构中定位 drivers/ (v2.5: exe 旁 gen2/drivers / ProgramData 备份)。
func driverSrcDir() string {
	exe, err := os.Executable()
	if err != nil {
		return ""
	}
	dir := filepath.Dir(exe)
	pd := filepath.Join(os.Getenv("ProgramData"), "40HXUnlock", "drivers") // 安装器留下的备份源
	for _, c := range []string{
		pd,
		filepath.Join(dir, "gen2", "drivers"),
		filepath.Join(dir, "drivers"),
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

// ensureDrivers đảm bảo ThrottleStop và WinRing0 sẵn sàng thông qua DriverSession sâu của hxcore
func ensureDrivers() (deployed bool, ok bool, fail string) {
	return hxcore.EnsureDiagnosticDrivers()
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
	hxcore.MsgBox(appTitle, text, icon)
}

// isAdmin: 与安装器同款实现
func isAdmin() bool {
	return hxcore.IsAdmin()
}

// selfElevate: 非管理员时 ShellExecute runas 提权重启(诊断要挂 ESP 读 40hx_log)
func selfElevate() {
	hxcore.SelfElevate(appTitle)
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
func collectLogs(diagSnapshot string) string {
	dir := logsDir()
	// 1. 安装器/Gen2 日志 (%TEMP%\40HX_installer.log)
	if b, err := os.ReadFile(filepath.Join(os.TempDir(), "40HX_installer.log")); err == nil {
		os.WriteFile(filepath.Join(dir, "installer.log"), b, 0o644)
	}
	// 2. EFI 解锁链日志 (ESP 根 40hx_log.txt) — 管理员下可读;
	//    v3.0.0: 仅当解锁 EFI 本体还在时才收集 — 卸载 EFI 后该文件是历史残留,
	//    拷进 logs 会在回溯时被误当"本次 EFI 运行日志"。
	if esp := hxcore.MountESP(); esp != "" {
		if _, efiErr := os.Stat(esp + `:\EFI\40HX\40HXUNLK.EFI`); efiErr == nil {
			if b, err := os.ReadFile(esp + ":\\40hx_log.txt"); err == nil {
				os.WriteFile(filepath.Join(dir, "40hx_log.txt"), b, 0o644)
			}
		}
		hxcore.UnmountESP(esp)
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
	regs := []struct {
		off  uint64
		name string
	}{
		{0x0008841C, "PRIV_MISC_1"},
		{0x0008872C, "XVE_OVR"},
		{0x0008C040, "LINK_CONFIG_0"},
		{0x0008C1C0, "PL_LINK_RATE"},
		{0x0008C2C0, "CYA_0"},
		{0x00088084, "XVE_LNKCAP"},
		{0x000880A4, "XVE_LNKCAP2"},
		{0x000880A8, "XVE_LNKCTL2"},
	}
	var sb strings.Builder
	for _, r := range regs {
		if v, err := read(bar0 + r.off); err == nil {
			fmt.Fprintf(&sb, "  MMIO %s(0x%06X)=0x%08X\n", r.name, r.off, v)
		} else {
			fmt.Fprintf(&sb, "  MMIO %s(0x%06X): lỗi đọc (%v)\n", r.name, r.off, err)
		}
	}
	return sb.String()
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
		fmt.Fprintf(&sb, "  Root Port BDF=0x%05X (bus=%d dev=%d fn=%d)\n", root, (root>>8)&0xFF, (root>>3)&0x1F, root&7)
		if rid, err := hxcore.PciRd(wh, root, 0x00); err == nil {
			fmt.Fprintf(&sb, "  Root VID:DID=%04X:%04X\n", rid&0xFFFF, (rid>>16)&0xFFFF)
		}
		if rbus, err := hxcore.PciRd(wh, root, 0x18); err == nil {
			fmt.Fprintf(&sb, "  Root BUS    =Pri:%d Sec:%d Sub:%d\n", rbus&0xFF, (rbus>>8)&0xFF, (rbus>>16)&0xFF)
		}
		if rootCap := hxcore.PcieCap(wh, root); rootCap != 0 {
			sb.WriteString(formatLinkRegisters(rootCap, func(off uint32) (uint32, error) { return hxcore.PciRd(wh, root, off) }))
		} else {
			sb.WriteString("  (Root Port không có PCIe Capability)\n")
		}
	}
	// BAR0 BOOT_0 — Xác nhận BAR0 thực sự trỏ tới MMIO GPU
	if bar0raw, e := hxcore.PciRd(wh, bdf, 0x10); e == nil {
		bar0 := uint64(bar0raw & 0xFFFFFFF0)
		bar0Valid := bar0raw != 0xFFFFFFFF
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
	if cmp30HX {
		return "· Tác vụ CMP 30HX chưa đăng ký: Mở 40HXInstaller.exe với quyền Admin, chọn thực thi Gen2 và cài đặt tự khởi động. Không reset thiết bị."
	}
	if highSpeed && (speed >= 2 || tls >= 2) {
		return "· Lưu ý: Trạng thái tốc độ cao hiện tại đến từ đo đạc thanh ghi mục tiêu (TLS); Nếu lần khởi động này chưa có tác vụ tự động nào chạy, giá trị này có thể là tàn dư lần trước: tắt máy hẳn hoặc reset card sẽ bị khoá lại. Vui lòng dùng GUI ② [Thực thi Gen2 và cài đặt tự khởi động] để hoàn tất một bước"
	}
	return "· Tác vụ lịch trình Gen2 chưa đăng ký: Sau khi đăng nhập sẽ không tự động mở khoá:\n  Mở 40HXInstaller.exe -> ② Bấm [Thực thi Gen2 và cài đặt tự khởi động]; hoặc ① Chọn [Tự khởi động Gen2 khi đăng nhập] bấm [Cài đặt các mục đã chọn]"
}

func linkAdvice(cmp30HX, ss0OK, unlocked bool, speed, tls uint32) string {
	if cmp30HX {
		if speed < 2 && tls >= 1 && tls < 2 {
			return "· CMP 30HX: GPU TLS vẫn Gen1. Không reset thiết bị; kiểm tra nhật ký ghi MMIO/LNKCTL2, driver và gửi installer.log cho tác giả."
		}
		if speed < 2 && tls >= 2 {
			return "· CMP 30HX: GPU TLS đã Gen2 nhưng liên kết Gen1. Kiểm tra dưới tải 3D/CUDA; nếu vẫn Gen1, gửi nhật ký cho tác giả. Không reset thiết bị."
		}
		return ""
	}
	if !ss0OK || !unlocked {
		return ""
	}
	if tls >= 1 && tls < 2 {
		return "· Tốc độ mục tiêu (TLS) vẫn là Gen1: Ghi mở khoá chưa có hiệu lực. Nếu nhật ký cho thấy thanh ghi PL0 đều OK nhưng đọc lại LNKCTL2 vẫn Gen1,\n  thường do driver ghi đè lại trong tích tắc; Tác vụ đăng nhập sẽ tự động chạy Stage2; nếu vẫn thất bại hãy bấm [Thực thi Gen2 ngay] trong GUI ②. Đã xác nhận không phải bảo vệ ghi firmware, **KHÔNG CẦN FLASH VBIOS**, nếu vẫn lỗi gửi chẩn đoán và installer.log phản hồi tác giả"
	}
	if speed < 2 && tls >= 2 {
		return "· Tốc độ mục tiêu đã cấu hình (TLS=Gen2/Gen3) nhưng liên kết hiện tại Gen1: Thường do nghỉ tiết kiệm điện (bình thường, có tải tự tăng); nếu liên tục tải vẫn Gen1: Bấm [Thực thi Gen2 ngay] trong GUI ② để huấn luyện lại; hoặc dùng dòng lệnh `40HXInstaller.exe -gen2 -hard`"
	}
	return ""
}

// knownIssuesBlock: Giới hạn đã biết / sự cố tiềm ẩn
func knownIssuesBlock(cmp30HX bool) string {
	var sb strings.Builder
	sb.WriteString("\n--- Giới hạn đã biết / Sự cố tiềm ẩn (v3.0.0) ---\n")
	if cmp30HX {
		sb.WriteString("· CMP 30HX (TU116): Công cụ đặt mục tiêu Gen2 và chỉ huấn luyện lại liên kết. Nếu GPU TLS=Gen1 nhưng Root TLS=Gen2, hãy đối chiếu nhật ký MMIO/LNKCTL2 và driver.\n")
	} else {
		sb.WriteString("· Trình điều khiển/GSP quản lý liên kết (GSP-RM): Khi nghỉ/tải thấp nvlddmkm ghi đè TLS phía GPU về Gen1; Stage2 tự động hoặc LD(-hard) có thể giải quyết. Đã xác nhận **không phải bảo vệ ghi firmware**, **KHÔNG CẦN FLASH VBIOS** — Nếu vẫn lỗi hãy gửi chẩn đoán và nhật ký cho tác giả.\n")
		sb.WriteString("· Mainboard OEM/Đa card: retrain-only trên một số bo mạch chủ không huấn luyện được Gen2, cần Root Link Disable (ngắt liên kết chớp nhoáng). Tác vụ đăng nhập v2.6+ mặc định tự thử Stage2 (Gen2AutoHard); nếu vẫn lỗi có thể chạy thủ công `40HXInstaller.exe -gen2 -hard`.\n")
	}
	if !cmp30HX {
		sb.WriteString("· EFI không tìm thấy card: v3.0 đã mở rộng quét bus 0-16 + CF8 0-255 bao quát toàn bộ; nếu sau khi cài EFI vẫn không tìm thấy, thường do firmware mainboard chưa khởi tạo khe không cổng xuất hình — chỉnh BIOS: Above 4G + Re-Size BAR / Init Display First=PEG / cắm khe PCIe trên cùng nối CPU.\n")
		sb.WriteString("· Nghỉ tiết kiệm điện: Khi tải thấp liên kết hạ về Gen1 là bình thường, có tải sẽ tự về Gen2/Gen3; Chẩn đoán TLS=Gen2/Gen3 nghĩa là cấu hình đã thành công.\n")
	} else {
		sb.WriteString("· Nếu GPU TLS=Gen2 nhưng tốc độ Gen1 khi rảnh, kiểm tra lại dưới tải 3D/CUDA. Nếu GPU TLS vẫn Gen1, chưa thể coi là đã mở khoá.\n")
	}
	sb.WriteString("· Chung sống với ThrottleStop: Driver của công cụ cùng tên với ThrottleStop, tự động tái sử dụng driver của nhau mà không xoá; nếu xung đột hãy tắt ThrottleStop rồi chạy lại.\n")
	sb.WriteString("· Phần mềm diệt virus cách ly: Có thể chặn các tệp driver .sys; vui lòng thêm tệp dự án vào danh sách loại trừ trong Windows Security.\n")
	sb.WriteString("· Báo cáo sự cố (issue) vui lòng đính kèm: diagnose.txt + %TEMP%\\40HX_installer.log + Cấu hình Mainboard/CPU/GPU/Hệ điều hành.\n")
	return sb.String()
}

// drvLogEvidence: Kiểm tra lịch sử khi driver chưa tải
func drvLogEvidence() (bool, string) {
	var parts []string
	// 1. gen2_status.txt
	if gs := hxcore.ReadGen2Status(); gs != "" {
		for _, ln := range strings.Split(gs, "\n") {
			t := strings.TrimSpace(ln)
			if strings.Contains(t, "Gen2") || strings.Contains(t, "Gen3") || strings.Contains(t, "无需操作") || strings.Contains(t, "ACHIEVED") {
				parts = append(parts, "Lịch sử tác vụ: "+t)
				break
			}
		}
	}
	// 2. installer.log
	logPath := filepath.Join(os.TempDir(), "40HX_installer.log")
	if b, err := os.ReadFile(logPath); err == nil {
		s := string(b)
		if strings.Contains(s, "GEN2 ACHIEVED") || strings.Contains(s, "GEN3 ACHIEVED") || strings.Contains(s, "BAR0 校验通过") {
			parts = append(parts, "installer.log: Driver từng nạp thành công và đạt tốc độ cao")
		}
		if strings.Contains(s, "启动服务") && strings.Contains(s, "失败") {
			parts = append(parts, "installer.log: Từng xuất hiện lỗi khởi động driver (có thể do diệt virus/tồn đọng 1072)")
		}
	}
	if len(parts) == 0 {
		return false, ""
	}
	return true, strings.Join(parts, "; ")
}

func check() {
	var sb strings.Builder
	w := func(format string, a ...interface{}) { sb.WriteString(fmt.Sprintf(format, a...)) }
	var tips []string
	// v2.6.0: 版本标题写入 sb → 弹窗/diagnose.txt 都可见 (此前 fmt.Println 只进 log)
	w("==============================================\n")
	w("  Chẩn đoán mở khoá CMP 40HX / 30HX  v3.0.0   %s\n", time.Now().Format("2006-01-02 15:04:05"))
	w("==============================================\n")
	gpuOK := hxcore.FindGPU()
	sbOn := hxcore.SecureBootOn()
	tsOn := hxcore.TestSigningOn()
	gsOn := hxcore.GspEnabled()
	sub, _, _ := hxcore.GspDiag()

	// --- A. Phán đoán chính: Hiệu năng + Gen2/Gen3 ưu tiên cao nhất ---
	selfM, drvOK, drvFail := ensureDrivers()
	st := hxcore.ReadUnlockStateV2(6, 800)
	prof, profOK := hxcore.FindGPUWithProfile()
	cmp30HX := profOK && prof.DeviceID == 0x2189
	bar := strings.Repeat("=", 46)
	w("\n%s\n", bar)
	state := "Không thể kiểm tra thực tế (Driver chưa sẵn sàng)"
	switch {
	case cmp30HX && st.Speed >= 2:
		state = fmt.Sprintf("CMP 30HX Gen2 thành công (Liên kết hiện tại Gen%d)", st.Speed)
	case cmp30HX && st.TLS >= 2:
		state = fmt.Sprintf("CMP 30HX đã đặt mục tiêu Gen%d (Liên kết hiện tại Gen%d; cần kiểm tra dưới tải)", st.TLS, st.Speed)
	case cmp30HX && st.Speed >= 1:
		state = fmt.Sprintf("CMP 30HX chưa đạt Gen2 (hiện tại Gen%d, TLS=Gen%d)", st.Speed, st.TLS)
	case st.SS0OK && st.Unlocked && st.Speed >= 2:
		state = fmt.Sprintf("Hiệu năng tối đa + Đã đạt Gen%d", st.Speed)
	case st.SS0OK && st.Unlocked && st.TLS >= 2:
		state = fmt.Sprintf("Hiệu năng tối đa + Mục tiêu Gen%d đã cấu hình (Liên kết hiện tại chưa đạt)", st.TLS)
	case st.SS0OK && st.Unlocked:
		state = "Hiệu năng tối đa, Gen2/Gen3 chưa đạt"
	case st.SS0OK:
		state = "Chưa mở khoá (SS0 bị khoá)"
	}
	w("  Trạng thái mở khoá : %s\n", state)
	comp := "Không thể đọc"
	if st.ComputeReport != nil {
		comp = st.ComputeReport.Verdict
	} else if st.SS0OK {
		comp = fmt.Sprintf("%s (SS0=0x%08X SS1=0x%08X)",
			map[bool]string{true: "✓ Tối đa", false: "✗ Bị khoá"}[st.Unlocked], st.SS0, st.SS1)
	}
	spd := "Không thể đọc"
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
			spd += fmt.Sprintf(" (Mục tiêu Gen%d — kiểm tra lại dưới tải để xác định tốc độ thực tế)", st.TLS)
		}
	}
	w("  Hiệu năng: %s\n", comp)
	w("  PCIe     : %s\n", spd)
	w("%s\n", bar)

	// --- B. Trạng thái cơ bản ---
	gspTxt := "✗ Chưa bật (Sau khi cài driver NVIDIA sẽ do bộ cài tự thiết lập)"
	if cmp30HX {
		gspTxt = "Không hỗ trợ (TU116 không có phần cứng GSP - Bỏ qua)"
	} else if gsOn {
		gspTxt = "✓ Đã bật"
	} else if sub == "" {
		gspTxt = "— Không tìm thấy khoá GSP (Cần cài driver NVIDIA trước mới có thể bật GSP)"
	}
	sbTxt := map[bool]string{true: "Bật (Cần tắt!)", false: "Tắt (OK)"}[sbOn]
	if cmp30HX {
		sbTxt = map[bool]string{true: "Bật (OK - Tương thích Riot Vanguard)", false: "Tắt (OK)"}[sbOn]
	}
	w("GPU CMP : %s   Secure Boot: %s   GSP: %s\n",
		map[bool]string{true: "✓", false: "✗"}[gpuOK],
		sbTxt, gspTxt)
	w("Ký thử nghiệm: %s  (v2.5 trở lên không cần, khuyến nghị tắt)\n",
		map[bool]string{true: "Đã bật", false: "Tắt"}[tsOn])

	bootMode := "UEFI (OK)"
	if hxcore.FirmwareIsLegacy() {
		bootMode = "Legacy BIOS+MBR (Không có phân vùng EFI, không thể mở khoá hiệu năng!)"
	}
	fsOn := hxcore.FastStartupOn()
	ac, dc, aspmOK := hxcore.ASPMSavings()
	aspmStr := "Không thể kiểm tra (bỏ qua)"
	if aspmOK {
		if ac == 0 && dc == 0 {
			aspmStr = "Tắt (OK)"
		} else {
			aspmStr = fmt.Sprintf("Bật (AC=%d DC=%d) — Lúc nghỉ có thể hạ về Gen1, khuyến nghị tắt", ac, dc)
		}
	}
	w("Chế độ khởi động: %s\n", bootMode)
	w("Khởi động nhanh : %s   PCIe ASPM: %s\n",
		map[bool]string{true: "Bật (Khuyến nghị tắt)", false: "Tắt (OK)"}[fsOn],
		aspmStr)

	// --- C. Chi tiết driver & tác vụ ---
	tsTxt := "✗ Không chạy"
	if st.TSOK {
		tsTxt = "✓ Khả dụng"
	} else if svcState(svcTS) == "RUNNING" {
		tsTxt = "⚠ Dịch vụ tồn tại nhưng không mở được thiết bị"
	}
	wrTxt := "✗ Không chạy"
	if st.WinRingOK {
		wrTxt = "✓ Khả dụng"
	} else if svcState(svcWR) == "RUNNING" {
		wrTxt = "⚠ Dịch vụ tồn tại nhưng không mở được thiết bị"
	}
	w("Driver PCIe : ThrottleStop %s   WinRing0 %s\n", tsTxt, wrTxt)
	if selfM {
		w("  ↑ Do chẩn đoán tạm thời kích hoạt để kiểm tra, đo xong tự gỡ — Không có nghĩa là đã cài đặt\n")
	} else if st.TSOK || st.WinRingOK {
		w("  ↑ Driver đã được triển khai / nạp sẵn từ bên ngoài\n")
	}
	if !drvOK && drvFail != "" {
		w("  └ Khởi động thất bại: %s\n", classifyLoadErr(drvFail))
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
	w("Tác vụ Gen2 : %s\n",
		map[bool]string{true: "Đã đăng ký (" + taskStatus + ", Kết quả lần trước: " + taskResult + ")",
			false: "Chưa đăng ký (Cách sửa: Nhấp chuột phải Run as administrator Setup_CMP30HX_WindowsAIO.bat)"}[taskOK])
	existsNVD, _, stateNVD := hxcore.ServiceInfo("NVDisplay.ContainerLocalSystem")
	if existsNVD {
		w("NVIDIA Container: %s\n", map[bool]string{true: "✓ Đang chạy (Auto)", false: "⚠ Không chạy (" + stateNVD + ")"}[stateNVD == "RUNNING"])
	}

	if !st.SS0OK || st.Speed < 2 {
		if gs := hxcore.ReadGen2Status(); gs != "" {
			w("  Lưu ý: Tồn tại bản ghi lịch sử tác vụ lần trước (không phải kiểm tra thực tế lần này):\n%s\n", indentLines(gs))
			if !drvOK {
				w("       ↑ Driver hiện không chạy — Đây là dữ liệu cũ còn sót lại, không đại diện cho trạng thái hiện tại\n")
			}
		}
	}
	if shouldWarnMissingSS0(cmp30HX, drvOK, st.SS0OK) {
		w("(Driver đã chạy nhưng không đọc được thanh ghi hiệu năng — Bất thường)\n")
	}

	// --- D. Kết luận & Đề xuất ---
	verdict := ""
	switch {
	case cmp30HX && st.Speed >= 2:
		verdict = fmt.Sprintf(">>> CMP 30HX mở khoá thành công: PCIe Gen%d", st.Speed)
		if st.Width >= 1 {
			verdict += fmt.Sprintf(" ×%d", st.Width)
		} else {
			verdict += " (Độ rộng liên kết chưa đo được)"
		}
	case cmp30HX && st.TLS >= 2:
		if st.Speed == 1 {
			verdict = fmt.Sprintf(">>> CMP 30HX: Mục tiêu Gen%d đã cấu hình nhưng liên kết hiện tại Gen1; kiểm tra lại dưới tải 3D/CUDA/AIDA64", st.TLS)
		} else {
			verdict = fmt.Sprintf(">>> CMP 30HX: Mục tiêu Gen%d đã cấu hình (Tốc độ liên kết hiện tại chưa đo được)", st.TLS)
		}
	case cmp30HX && st.Speed == 1 && st.TLS < 2:
		verdict = ">>> CMP 30HX chưa đạt Gen2: Cả liên kết và mục tiêu đều ở Gen1. Chạy lại Setup_CMP30HX_WindowsAIO.bat với quyền Admin, kiểm tra riser/khe PCIe và khởi động lại"
	case st.Unlocked && st.Speed >= 2:
		verdict = fmt.Sprintf(">>> Mở khoá thành công: Tensor hiệu năng tối đa + Gen%d", st.Speed)
		if st.Width >= 1 {
			verdict += fmt.Sprintf(" ×%d", st.Width)
		} else {
			verdict += " (Độ rộng liên kết chưa đo được)"
		}
	case st.Unlocked && st.TLS >= 2:
		if st.Speed == 1 {
			verdict = fmt.Sprintf(">>> Hiệu năng tối đa + Mục tiêu Gen%d đã cấu hình (Hiện tại Gen1: Tiết kiệm điện hoặc chưa huấn luyện xong; tải nặng/huấn luyện lại sẽ lên Gen%d)", st.TLS, st.TLS)
		} else {
			verdict = fmt.Sprintf(">>> Hiệu năng tối đa + Mục tiêu Gen%d đã cấu hình (Tốc độ liên kết hiện tại chưa đo được)", st.TLS)
		}
	case st.Unlocked:
		verdict = ">>> Hiệu năng tối đa; Gen2/Gen3 chưa đạt — Tác vụ đăng nhập đã tự động thực thi mỗi lần đăng nhập; có thể bấm [Thực thi Gen2 ngay] trong GUI ② để thử lại"
	case st.SS0OK:
		verdict = ">>> Lần khởi động này chưa mở khoá (SS0 bị khoá)"
	default:
		if !drvOK {
			if !isAdmin() {
				verdict = ">>> Driver chưa nạp: Công cụ cần quyền Quản trị viên để nạp driver kernel đo đạc trạng thái. Vui lòng nhấp chuột phải -> Chọn Run as administrator"
			} else if gpuOK && gsOn {
				if ever, ev := drvLogEvidence(); ever {
					verdict = ">>> Driver hiện không chạy, nhưng nhật ký cho thấy trước đó đã đạt tốc độ cao thành công (" + ev + "). Mở khoá đã có hiệu lực, nhấp chuột phải Run as administrator công cụ này để đọc trạng thái thời gian thực"
				} else {
					verdict = ">>> Driver không khả dụng — Vui lòng chạy từ thư mục phát hành 40HXUnlock (chứa gen2\\drivers), hoặc chạy 40HXInstaller.exe với quyền Quản trị viên để cài đặt driver"
				}
			} else {
				verdict = ">>> Không thể hoàn thành phán đoán mở khoá (xem chi tiết bên trên)"
			}
		} else {
			verdict = ">>> Không thể hoàn thành phán đoán mở khoá (xem chi tiết bên trên)"
		}
	}
	w("\n%s\n", verdict)
	if !cmp30HX && st.SS0OK && !st.Unlocked {
		if reason := hxcore.AnalyzeEfiLog(); reason != "" {
			w("%s\n", reason)
		}
	}

	// v2.6.0: 弹窗只显示"简洁结论 + 基础状态"; 下方详细建议/原始寄存器只进 diagnose.txt(日志)与剪贴板,
	// 不放 GUI —— 用户要求提示放 txt 不放弹窗, 社区看完整诊断去 logs 目录即可。
	guiHead := sb.String()

	if !gpuOK {
		tips = append(tips, "· Không phát hiện card CMP: Xác nhận card đã cắm và driver đã cài đặt")
	}
	if !cmp30HX && sbOn {
		tips = append(tips, "· Secure Boot đang bật: Vào BIOS để tắt (nếu không EFI mở khoá sẽ bị từ chối)")
	}
	if tsOn {
		tips = append(tips, "· Chế độ Test Signing đang bật (v2.5 trở lên không cần): bcdedit /set testsigning off để tắt")
	}
	if !cmp30HX && !gsOn {
		tips = append(tips, "· GSP chưa bật: Mở 40HXInstaller.exe -> ① Chọn [Bật GSP] -> Bấm [Cài đặt các mục đã chọn]")
	}
	if gpuOK && !cmp30HX && st.SS0OK && !st.Unlocked {
		tips = append(tips, "· EFI mở khoá hiệu năng chưa có hiệu lực (SS0 bị khoá): Nếu máy chưa triển khai / đã gỡ bỏ '40HX Unlock' EFI, hiệu năng sẽ giữ khoá — Muốn khôi phục hãy chạy 40HXInstaller.exe chọn [Cài đặt EFI hiệu năng + Mục khởi động firmware]; Nếu EFI đã cài, hãy kiểm tra máy đã khởi động qua mục '40HX Unlock' chưa / Above 4G đã bật / Secure Boot đã tắt")
	}
	if !cmp30HX && hxcore.FirmwareIsLegacy() {
		tips = append(tips, "· Chế độ khởi động là Legacy BIOS+MBR: Không có phân vùng EFI, không thể cài mở khoá hiệu năng —\n  Theo dõi README §2.4 dùng mbr2gpt chuyển sang GPT rồi chạy lại bộ cài (Gen2 không bị ảnh hưởng)")
	}
	if fsOn {
		tips = append(tips, "· Khởi động nhanh (Fast Startup) đang bật: Tắt máy mở lại có thể không qua trình khởi động UEFI đầy đủ -> EFI không thực thi;\n  Bộ cài sẽ tự động tắt; thủ công: Vào Control Panel -> Power Options bỏ chọn 'Turn on fast startup'")
	}
	if aspmOK && (ac > 0 || dc > 0) {
		tips = append(tips, "· Tính năng tiết kiệm điện PCIe (ASPM) đang bật: Lúc nghỉ hạ về Gen1 là bình thường, có tải sẽ tự tăng lại;\n  Nếu muốn cố định tốc độ cao có thể tắt: powercfg -setacvalueindex SCHEME_CURRENT SUB_PCIEXPRESS ASPM 0\n  (thêm -setdcvalueindex cùng tham số, sau đó -setactive SCHEME_CURRENT để áp dụng)")
	}
	if !taskOK {
		tips = append(tips, missingTaskAdvice(cmp30HX, false, st.Speed, st.TLS))
	}
	if linkTip := linkAdvice(cmp30HX, st.SS0OK, st.Unlocked, st.Speed, st.TLS); linkTip != "" {
		tips = append(tips, linkTip)
	}
	if !taskOK && !cmp30HX && st.SS0OK && st.Unlocked && (st.Speed >= 2 || st.TLS >= 2) {
		tips = append(tips, missingTaskAdvice(false, true, st.Speed, st.TLS))
	}
	if existsNVD && stateNVD != "RUNNING" {
		tips = append(tips, "· Dịch vụ NVDisplay.ContainerLocalSystem không chạy (NVIDIA Control Panel có thể bị ẩn): Chạy Setup_CMP30HX_WindowsAIO.bat chọn [3] Khôi phục NVIDIA Control Panel")
	}
	if throttleStopAppRunning() && !drvOK {
		tips = append(tips, "· Phát hiện phần mềm ThrottleStop đang chạy và driver công cụ chưa sẵn sàng: Công cụ tự động tái sử dụng driver của ThrottleStop; nếu vẫn lỗi, hãy đóng ThrottleStop rồi chạy lại bộ cài")
	}
	if !drvOK {
		if drvFail != "" {
			tips = append(tips, "· Driver PCIe không thể khởi động: "+classifyLoadErr(drvFail))
		}
		if ever, ev := drvLogEvidence(); ever {
			tips = append(tips, "· Driver hiện không chạy, nhưng nhật ký cho thấy trước đó đã đạt tốc độ cao thành công ("+ev+") — Mở khoá đã có hiệu lực, nhấp chuột phải chọn Run as administrator công cụ này để đọc trạng thái thời gian thực")
		} else if cmp30HX {
			tips = append(tips, "· Driver chưa từng được triển khai thành công: Kiểm tra WinRing0 và ThrottleStop, gửi installer.log cho tác giả. Không reset thiết bị CMP 30HX.")
		} else {
			tips = append(tips, "· Driver chưa từng được triển khai thành công (không có ghi nhận thành công): Mở 40HXInstaller.exe -> ① Bấm [Cài đặt toàn bộ một nhấp] để hoàn tất triển khai và đăng ký tự khởi động")
		}
	}
	if len(tips) > 0 {
		w("\nKhuyến nghị:\n%s\n", strings.Join(tips, "\n"))
	}
	popupTip := ""
	if len(tips) > 0 {
		popupTip = "\n\n▶ Bước tiếp theo: " + strings.SplitN(tips[0], "\n", 2)[0]
	}

	w("\n========== MÔI TRƯỜNG ==========\n")
	w("  Hệ điều hành : %s\n", osVersion())
	w("  Quản trị viên: %s   Phiên bản: v3.0.0\n", map[bool]string{true: "Có", false: "Không"}[isAdmin()])
	w("\n========== DRIVER ==========\n")
	w("%s", driverDetail(svcTS, fileTS))
	w("%s", driverDetail(svcWR, fileWR))
	if selfM {
		w("  ↑ Chẩn đoán 【tạm thời nạp】 để đọc phần cứng, đo xong tự dọn — Không đại diện đã cài đặt\n")
	} else if st.TSOK || st.WinRingOK {
		w("  ↑ Driver đã được triển khai / nạp sẵn, công cụ không dọn dẹp\n")
	}
	w("  ThrottleStop đang chạy: %s\n", map[bool]string{true: "Có (chung sống, không xoá driver)", false: "Không"}[throttleStopAppRunning()])
	w("\n========== THANH GHI PCIE GỐC ==========\n")
	w("%s", rawPcieDump())
	w("%s", knownIssuesBlock(cmp30HX))

	out := sb.String()
	fmt.Println(out)

	if selfM {
		cleanupDrivers()
	}

	dir := collectLogs(out)
	copied := copyToClipboard(out)
	note := ""
	if copied {
		note = "\n\nChẩn đoán đầy đủ (kèm khuyến nghị và thanh ghi gốc) đã sao chép vào bộ nhớ tạm (Clipboard) — Bạn có thể dán trực tiếp khi báo lỗi."
	}
	ok := isDiagnosticSuccess(cmp30HX, st.Unlocked, st.Speed, st.TLS)
	msgbox(guiHead+popupTip+"\n\nChẩn đoán đầy đủ (kèm khuyến nghị & thanh ghi PCIe gốc) đã ghi vào:\n"+dir+"\\diagnose.txt"+note,
		map[bool]uint{true: 0x40, false: 0x30}[ok])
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
	sess := hxcore.NewDiagSession("40HXCheck", "v3.0.0", runMode)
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
	_ = hxcore.PromptFailureAndHandleMsgBox(sess, hxcore.DetectSystemLanguage())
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
