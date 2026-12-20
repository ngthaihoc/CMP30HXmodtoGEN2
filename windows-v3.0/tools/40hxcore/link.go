package hxcore

import (
	"errors"
	"fmt"
	"strings"
	"syscall"
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
	"golang.org/x/sys/windows/svc"
	"golang.org/x/sys/windows/svc/mgr"
)

var (
	errXP3GGate          = errors.New("XP3G_PLM không cho phép thử Pass 2")
	ErrFamilyMismatch    = errors.New("BAR0 BOOT_0 family mismatch")
	ErrPCIeCapMissing    = errors.New("PCIe capability missing")
	ErrInvalidBAR0       = errors.New("invalid BAR0 physical address")
	ErrRootPortIncapable = errors.New("root port does not support target speed")
)

// HardwareBus: Điểm phân tách (seam) giao tiếp I/O phần cứng vật lý cấp thấp (6 phương thức cốt lõi)
type HardwareBus interface {
	ReadPCIConfig(bdf uint32, reg uint32) (uint32, error)
	WritePCIConfig(bdf uint32, reg uint32, data []byte) error
	ReadMMIO(physAddr uint64) (uint32, error)
	WriteMMIO(physAddr uint64, val uint32) error
	PnpResetDevice(gpuBDF uint32) bool
	RestartNVDisplay() error
	LinkSpeed(bdf uint32) uint32
	LinkWidth(bdf uint32) uint32
}

// MMIORegWrite: Bản ghi thiết lập thanh ghi MMIO chuẩn hoá
type MMIORegWrite struct {
	Offset        uint64
	Value         uint32
	Name          string
	RMW           bool
	Mask          uint32
	FallbackValue uint32
}

// ComputeValue tính toán giá trị cuối cùng cần ghi vào thanh ghi MMIO.
// Nếu RMW=true, đọc giá trị hiện tại qua readFn rồi áp dụng bitmask.
// Nếu đọc thất bại, sử dụng FallbackValue (hoặc Value nếu không có fallback).
func (r MMIORegWrite) ComputeValue(readFn func(offset uint64) (uint32, error)) uint32 {
	if !r.RMW {
		return r.Value
	}
	old, err := readFn(r.Offset)
	if err != nil {
		if r.FallbackValue != 0 {
			return r.FallbackValue
		}
		return r.Value
	}
	return (old &^ r.Mask) | r.Value
}

// TU116ShadowSequence: Đơn vị duy nhất định nghĩa chuỗi thanh ghi mở khoá shadow cho TU116
var TU116ShadowSequence = []MMIORegWrite{
	{Offset: 0x0008841C, Value: 0x00002800, Name: "PRIV_MISC_1", RMW: true, Mask: 0x00007800, FallbackValue: 0xE0B42D00},
	{Offset: 0x0008C2C0, Value: 0, Name: "CYA_0", RMW: true, Mask: 0x00000004, FallbackValue: 0x068731B3},
	{Offset: 0x0008C040, Value: 0x00080000, Name: "LINK_CONFIG_0", RMW: true, Mask: 0x000C0000, FallbackValue: 0x80085800},
	{Offset: 0x0008C1C0, Value: 0x00040000, Name: "PL_LINK_RATE", RMW: true, Mask: 0x00060000, FallbackValue: 0x00240036},
	{Offset: 0x0008872C, Value: 6, Name: "XVE_OVR"},
}

// TU106PL0Sequence: Chuỗi thanh ghi mở khoá cho TU106 (CMP 40HX)
var TU106PL0Sequence = []MMIORegWrite{
	{Offset: 0x8872C, Value: 0x6, Name: "XVE_OVR=6"},
	{Offset: 0x8C040, Value: 0x00080000, Name: "LINK_CONFIG_0", RMW: true, Mask: 0x000C0000, FallbackValue: 0x80085800},
	{Offset: 0x8841C, Value: 0xE0B42D00, Name: "PRIV_MISC_1"},
	{Offset: 0x8C1C0, Value: 0x00040000, Name: "PL_LINK_RATE", RMW: true, Mask: 0x00060000, FallbackValue: 0x00240036},
	{Offset: 0x8C2C0, Value: 0x068731B3, Name: "CYA_0"},
}

// NegotiationResult: Kết quả thương lượng và huấn luyện lại PCIe
type NegotiationResult struct {
	CurrentSpeed     uint32
	CurrentWidth     uint32
	TargetGen        uint32
	TargetTLS        uint32
	RootTLS          uint32
	Success          bool
	Stage2Triggered  bool
	Verdict          string
	DiagnosticCode   string
	DiagnosticReport string
	CanRetryXP3G     bool
}

// NegotiationOptions thiết lập tham số cho quy trình đàm phán hoàn chỉnh
type NegotiationOptions struct {
	TargetGen          uint32
	DeviceID           uint16 // Zero selects any supported GPU.
	AllowGen3          bool
	ForceRoot          bool
	AllowStage2        bool
	UserIsAdmin        bool
	SkipDisplayRestart bool
	ExperimentalXP3G   bool
	// Prepare chạy với GPU Profile đã dò được, trước mọi bước đàm phán.
	Prepare func(GPUProfile)
}

// NegotiationVerdict trả về kết quả đàm phán hoàn chỉnh kèm StatusContract và chỉ dẫn Retry
type NegotiationVerdict struct {
	Profile          GPUProfile
	GPUBDF           uint32
	Success          bool
	CurrentSpeed     uint32
	CurrentWidth     uint32
	TargetGen        uint32
	Verdict          string
	StatusContract   StatusContract
	NeedsRetry       bool
	RetryAdvice      string
	DiagnosticReport string
	CanRetryXP3G     bool
}

// LinkNegotiator: Deep Module điều khiển huấn luyện lại PCIe và tối ưu DMA
type LinkNegotiator struct {
	bus     HardwareBus
	sleepFn func(time.Duration)
}

// NewLinkNegotiator khởi tạo LinkNegotiator với HardwareBus adapter
func NewLinkNegotiator(bus HardwareBus) *LinkNegotiator {
	return newLinkNegotiator(bus, time.Sleep)
}

func newLinkNegotiator(bus HardwareBus, wait func(time.Duration)) *LinkNegotiator {
	return &LinkNegotiator{bus: bus, sleepFn: wait}
}

func (n *LinkNegotiator) sleep(d time.Duration) {
	if n.sleepFn != nil {
		n.sleepFn(d)
	}
}

// Negotiate thực thi quy trình huấn luyện PCIe sâu và tối ưu MRRS 512B
func (n *LinkNegotiator) Negotiate(gpuBDF uint32, prof GPUProfile, rootBDF uint32, targetGen uint32, allowStage2 bool) (*NegotiationResult, error) {
	return n.negotiate(gpuBDF, prof, rootBDF, targetGen, allowStage2, false, false)
}

func (n *LinkNegotiator) negotiate(gpuBDF uint32, prof GPUProfile, rootBDF uint32, targetGen uint32, allowStage2, skipDisplayRestart, expXP3G bool) (*NegotiationResult, error) {
	// Enforce the project's link targets for each supported GPU.
	if (prof.DeviceID == 0x2189 || prof.Family == "TU116") && targetGen > 2 {
		targetGen = 2
	}
	if prof.MaxSupportedGen > 0 && targetGen > prof.MaxSupportedGen {
		targetGen = prof.MaxSupportedGen
	}
	// CMP 30HX uses retraining only. Keep link disable and PnP resets out of its fallback.
	if prof.DeviceID == 0x2189 || prof.Family == "TU116" {
		allowStage2 = false
	}

	res := &NegotiationResult{
		TargetGen: targetGen,
	}
	var diagNotes []string
	recordDiag := func(code, note string) {
		if note != "" {
			diagNotes = append(diagNotes, note)
		}
		if res.DiagnosticCode == "" && code != "" {
			res.DiagnosticCode = code
		}
	}

	cap := n.findPcieCap(gpuBDF)
	if cap == 0 {
		return res, ErrPCIeCapMissing
	}

	// 2. Tối ưu Device Control MRRS -> đúng 512B (cap+0x08).
	mrrsChanged, err := n.ensureMRRS512(gpuBDF, cap)
	if err != nil {
		return res, err
	}

	// 2.5. Đảm bảo PCI Command Register bật Memory Space Enable (bit 1) & Bus Master Enable (bit 2)
	// Tránh trường hợp GPU phụ đang ở D3/ngủ sâu làm vô hiệu hóa bộ giải mã BAR0 MMIO
	if cmd, err := n.bus.ReadPCIConfig(gpuBDF, 0x04); err == nil {
		if (cmd & 0x06) != 0x06 {
			newCmd := uint16(cmd | 0x06)
			_ = n.bus.WritePCIConfig(gpuBDF, 0x04, []byte{byte(newCmd), byte(newCmd >> 8)})
		}
	}

	// 3. BAR0 MMIO Injection (Shadow Registers)
	bar0Phys, err := n.resolveBAR0(gpuBDF)
	var eligibleXP3G, tryXP3G bool
	if err == nil && bar0Phys != 0 {
		var before []MMIORegSnapshot
		if prof.DeviceID == 0x2189 || prof.Family == "TU116" {
			boot, readErr := n.bus.ReadMMIO(bar0Phys)
			fam := boot >> 24
			if readErr == nil && (fam == 0x16 || fam == 0x17 || fam == 0x21) {
				before = readMMIOSnapshot(n.bus.ReadMMIO, bar0Phys, tu116EvidenceRegisters)
			}
		}
		if err := n.injectMMIOShadowRegisters(bar0Phys, prof, targetGen); err != nil {
			if errors.Is(err, ErrFamilyMismatch) {
				return res, err
			}
			recordDiag("MMIO_UNAVAILABLE", fmt.Sprintf("Không thể truy cập MMIO: %v", err))
		}
		if before != nil {
			after := readMMIOSnapshot(n.bus.ReadMMIO, bar0Phys, tu116EvidenceRegisters)
			code := tu116EvidenceCode(after, targetGen, expXP3G)
			eligibleXP3G = targetGen == 2 && (prof.DeviceID == 0x2189 || prof.Family == "TU116") &&
				res.DiagnosticCode == "" &&
				(code == "XVE_PLM_LOCKED" || code == "XVE_CAP_LOCKED_GEN1") &&
				xp3gPLMSnapshotValid(after)
			tryXP3G = expXP3G && eligibleXP3G
			recordDiag(code, "pre-write:\n"+FormatMMIOSnapshots(before)+"post-write:\n"+FormatMMIOSnapshots(after))
		}
	} else if err != nil {
		recordDiag("MMIO_UNAVAILABLE", fmt.Sprintf("Không thể xác định BAR0 cho MMIO: %v", err))
	}

	var cur uint32
	var retrainCode, retrainNote string
	retrain := func() {
		// 4. Thiết lập LNKCTL2 TLS mục tiêu trên GPU và Root
		if err := n.setTLS(gpuBDF, cap, uint16(targetGen)); err != nil {
			eligibleXP3G = false
			tryXP3G = false
			recordDiag("LNKCTL2_WRITE_FAILED", fmt.Sprintf("Không thể đặt LNKCTL2 GPU: %v", err))
		}
		if rootBDF != 0xFFFFFFFF {
			if rcap := n.findPcieCap(rootBDF); rcap != 0 {
				if err := n.setTLS(rootBDF, rcap, uint16(targetGen)); err != nil {
					eligibleXP3G = false
					tryXP3G = false
					recordDiag("LNKCTL2_WRITE_FAILED", fmt.Sprintf("Không thể đặt LNKCTL2 Root Port: %v", err))
				}
			}
		}

		// 5. Khôi phục Common Clock Configuration & Vô hiệu hoá ASPM
		n.restoreLnkctl(gpuBDF, cap)
		if rootBDF != 0xFFFFFFFF {
			if rcap := n.findPcieCap(rootBDF); rcap != 0 {
				n.disableRootASPM(rootBDF, rcap)
			}
		}

		// 6. Stage 1: Retrain Pulses với Fast Polling 75ms
		cur, retrainCode, retrainNote = n.pollRetrainDetailed(gpuBDF, rootBDF, cap, targetGen)
		if retrainNote != "" {
			recordDiag(retrainCode, retrainNote)
		}
	}
	retrain()

	// Pass 2 chỉ dành cho phiên thử nghiệm đã xác nhận Gen1, không phải Stage 2.
	if tryXP3G && cur == 1 && retrainCode == "" {
		if _, err := n.readOpenXP3GPLM(bar0Phys); err != nil {
			recordDiag("", err.Error())
		} else if err := n.injectMMIOShadowRegistersWithOptions(bar0Phys, prof, targetGen, true); err != nil {
			if errors.Is(err, ErrFamilyMismatch) {
				return res, err
			}
			if !errors.Is(err, errXP3GGate) {
				res.DiagnosticCode = "MMIO_UNAVAILABLE"
			}
			recordDiag("", fmt.Sprintf("Dừng Pass 2 XP3G: %v", err))
		} else {
			after := readMMIOSnapshot(n.bus.ReadMMIO, bar0Phys, tu116EvidenceRegisters)
			res.DiagnosticCode = tu116EvidenceCode(after, targetGen, true)
			recordDiag("", "post-write-xp3g:\n"+FormatMMIOSnapshots(after))
			retrain()
			if cur >= targetGen {
				res.DiagnosticCode = ""
			}
		}
	}

	// 7. Stage 2: Root Link Disable + PnP Soft Reset nếu Stage 1 chưa đạt và được phép
	if cur < targetGen && allowStage2 {
		res.Stage2Triggered = true

		// Đối với các profile không phải TU116 (như CMP 40HX TU106), thực hiện Root Link Disable trước
		if prof.DeviceID != 0x2189 && prof.Family != "TU116" && rootBDF != 0xFFFFFFFF {
			n.rootLinkDisable(rootBDF, gpuBDF, bar0Phys, prof, targetGen)
			cur, retrainCode, retrainNote = n.pollRetrainDetailed(gpuBDF, rootBDF, cap, targetGen)
			if retrainNote != "" {
				recordDiag(retrainCode, retrainNote)
			}
		}

		if cur < targetGen && n.bus.PnpResetDevice(gpuBDF) {
			n.sleep(2 * time.Second)
			if bar0Phys != 0 {
				_ = n.injectMMIOShadowRegisters(bar0Phys, prof, targetGen)
			}
			if err := n.setTLS(gpuBDF, cap, uint16(targetGen)); err != nil {
				recordDiag("LNKCTL2_WRITE_FAILED", fmt.Sprintf("Không thể đặt lại LNKCTL2 GPU: %v", err))
			}
			if rootBDF != 0xFFFFFFFF {
				if rcap := n.findPcieCap(rootBDF); rcap != 0 {
					if err := n.setTLS(rootBDF, rcap, uint16(targetGen)); err != nil {
						recordDiag("LNKCTL2_WRITE_FAILED", fmt.Sprintf("Không thể đặt lại LNKCTL2 Root Port: %v", err))
					}
				}
			}
			n.restoreLnkctl(gpuBDF, cap)
			cur, retrainCode, retrainNote = n.pollRetrainDetailed(gpuBDF, rootBDF, cap, targetGen)
			if retrainNote != "" {
				recordDiag(retrainCode, retrainNote)
			}
		}
	}
	res.DiagnosticReport = strings.Join(diagNotes, "; ")

	// 8. Đọc lại trạng thái cuối cùng
	res.CurrentSpeed = cur
	res.CurrentWidth = n.linkWidth(gpuBDF, cap)
	if v, err := n.bus.ReadPCIConfig(gpuBDF, cap+0x30); err == nil {
		res.TargetTLS = v & 0xF
	}
	if rootBDF != 0xFFFFFFFF {
		if rcap := n.findPcieCap(rootBDF); rcap != 0 {
			if v, err := n.bus.ReadPCIConfig(rootBDF, rcap+0x30); err == nil {
				res.RootTLS = v & 0xF
			}
		}
	}

	if res.CurrentSpeed >= targetGen {
		res.Success = true
		res.Verdict = fmt.Sprintf("✅ Mở khoá Gen%d thành công: Băng thông hiện tại Gen%d x%d", targetGen, res.CurrentSpeed, res.CurrentWidth)
		if !skipDisplayRestart {
			_ = n.bus.RestartNVDisplay()
		}
	} else if res.TargetTLS >= targetGen && prof.DeviceID != 0x2189 && prof.Family != "TU116" {
		res.Success = true
		res.Verdict = fmt.Sprintf("🟢 Gen%d đã cấu hình (TLS=Gen%d): Hiện đang Gen%d x%d do trạng thái tiết kiệm điện PCIe rảnh", targetGen, res.TargetTLS, res.CurrentSpeed, res.CurrentWidth)
		if mrrsChanged && !skipDisplayRestart {
			_ = n.bus.RestartNVDisplay()
		}
	} else if res.TargetTLS >= targetGen {
		res.Verdict = fmt.Sprintf("⚠️ Đã đặt TLS Gen%d nhưng liên kết đang ở Gen%d x%d; kiểm tra lại dưới tải", res.TargetTLS, res.CurrentSpeed, res.CurrentWidth)
		if mrrsChanged && !skipDisplayRestart {
			_ = n.bus.RestartNVDisplay()
		}
	} else {
		res.Success = false
		res.Verdict = fmt.Sprintf("❌ Gen%d chưa đạt: Vẫn đang ở Gen%d x%d (GPU TLS=Gen%d, Root TLS=Gen%d)", targetGen, res.CurrentSpeed, res.CurrentWidth, res.TargetTLS, res.RootTLS)
	}
	if !res.Success {
		res.CanRetryXP3G = !expXP3G && eligibleXP3G && res.CurrentSpeed == 1 && retrainCode == ""
	}

	return res, nil
}

// Raw evidence only: these observations do not establish permanent firmware locks.
var tu116EvidenceRegisters = []MMIORegDefinition{
	{"PRIV_MISC_1", 0x8841C}, {"XVE_OVR", 0x8872C}, {"LINK_CONFIG_0", 0x8C040}, {"PL_LINK_RATE", 0x8C1C0}, {"CYA_0", 0x8C2C0},
	{"VSEC_HIERARCHY", 0x88610}, {"XVE_D0_PLM", 0x88FE8}, {"XP3G_PLM", 0x8E1B0}, {"LNKCAP", 0x88084}, {"LNKCAP2", 0x880A4},
}

func tu116EvidenceCode(after []MMIORegSnapshot, targetGen uint32, expXP3G bool) string {
	if targetGen != 2 {
		return ""
	}
	values := make(map[uint64]MMIORegSnapshot, len(after))
	for _, reg := range after {
		values[reg.Offset] = reg
	}
	for _, reg := range TU116ShadowSequence {
		snap := values[reg.Offset]
		if snap.Error != "" || snap.PrivMasked {
			return "MMIO_UNAVAILABLE"
		}
		if reg.RMW {
			if (snap.Value & reg.Mask) != (reg.Value & reg.Mask) {
				return "MMIO_SHADOW_MISMATCH"
			}
		} else if snap.Value != reg.Value {
			return "MMIO_SHADOW_MISMATCH"
		}
	}
	for _, off := range []uint64{0x88084, 0x880A4} {
		if values[off].Error != "" || values[off].PrivMasked {
			return "MMIO_UNAVAILABLE"
		}
	}
	cap, cap2 := values[0x88084].Value, values[0x880A4].Value
	if cap == 0 || cap == 0xFFFFFFFF || cap&15 == 0 || cap&15 > 6 || cap2 == 0 || cap2 == 0xFFFFFFFF {
		return "MMIO_UNAVAILABLE"
	}
	if cap&15 < targetGen || cap2&(1<<targetGen) == 0 {
		if values[0x88610].PrivMasked || values[0x88FE8].PrivMasked || (expXP3G && values[0x8E1B0].PrivMasked) {
			return "XVE_PLM_LOCKED"
		}
		return "XVE_CAP_LOCKED_GEN1"
	}
	return ""
}

func (n *LinkNegotiator) rootLinkDisable(rootBDF uint32, gpuBDF uint32, bar0Phys uint64, prof GPUProfile, targetGen uint32) {
	rcap := n.findPcieCap(rootBDF)
	if rcap == 0 {
		return
	}
	ctl, err := n.bus.ReadPCIConfig(rootBDF, rcap+0x10)
	if err != nil {
		return
	}
	lo := uint16(ctl & 0xFFFF)
	set := lo | 0x10 // bit 4 = Link Disable
	_ = n.bus.WritePCIConfig(rootBDF, rcap+0x10, []byte{byte(set), byte(set >> 8)})
	n.sleep(500 * time.Millisecond)

	// Cấu hình TLS phía Root Port trong khi link đang tạm ngắt
	_ = n.setTLS(rootBDF, rcap, uint16(targetGen))

	// Bật lại link phía Root Port
	ctl2, err := n.bus.ReadPCIConfig(rootBDF, rcap+0x10)
	if err == nil {
		clr := uint16(ctl2&0xFFFF) &^ 0x10
		_ = n.bus.WritePCIConfig(rootBDF, rcap+0x10, []byte{byte(clr), byte(clr >> 8)})
	}
	n.sleep(2 * time.Second)

	// Sau khi link đã hoạt động trở lại, tiến hành nạp lại thanh ghi MMIO shadow và TLS cho GPU endpoint
	if bar0Phys != 0 {
		_ = n.injectMMIOShadowRegisters(bar0Phys, prof, targetGen)
	}
	if gcap := n.findPcieCap(gpuBDF); gcap != 0 {
		_ = n.setTLS(gpuBDF, gcap, uint16(targetGen))
		n.restoreLnkctl(gpuBDF, gcap)
	}
	n.disableRootASPM(rootBDF, rcap)
}

func (n *LinkNegotiator) resolveBAR0(gpuBDF uint32) (uint64, error) {
	bar0raw, err := n.bus.ReadPCIConfig(gpuBDF, 0x10)
	if err != nil || bar0raw == 0xFFFFFFFF || bar0raw&1 != 0 || (bar0raw&0x6 != 0 && bar0raw&0x6 != 0x4) {
		return 0, ErrInvalidBAR0
	}
	bar0 := uint64(bar0raw & 0xFFFFFFF0)
	if (bar0raw & 0x6) == 0x4 {
		bar0Hi, err := n.bus.ReadPCIConfig(gpuBDF, 0x14)
		if err != nil || bar0Hi == 0xFFFFFFFF {
			return 0, ErrInvalidBAR0
		}
		bar0 |= uint64(bar0Hi) << 32
	}
	if bar0 == 0 {
		return 0, ErrInvalidBAR0
	}
	return bar0, nil
}

func xp3gPLMSnapshotValid(after []MMIORegSnapshot) bool {
	for _, snap := range after {
		if snap.Offset == 0x0008E1B0 {
			return snap.Error == "" && !snap.PrivMasked && snap.Value != 0xFFFFFFFF
		}
	}
	return false
}

func (n *LinkNegotiator) readOpenXP3GPLM(bar0Phys uint64) (uint32, error) {
	plm, err := n.bus.ReadMMIO(bar0Phys + 0x0008E1B0)
	if err != nil {
		return 0, fmt.Errorf("đọc XP3G_PLM (0x0008E1B0) thất bại: %w", err)
	}
	if (plm&0xFFFF0000) == 0xBADF0000 || plm == 0xFFFFFFFF {
		return plm, fmt.Errorf("XP3G_PLM=0x%08X không hợp lệ hoặc bị khóa (PrivMasked/0xFFFFFFFF)", plm)
	}
	return plm, nil
}

func (n *LinkNegotiator) injectMMIOShadowRegisters(bar0Phys uint64, prof GPUProfile, targetGen uint32) error {
	return n.injectMMIOShadowRegistersWithOptions(bar0Phys, prof, targetGen, false)
}

func (n *LinkNegotiator) injectMMIOShadowRegistersWithOptions(bar0Phys uint64, prof GPUProfile, targetGen uint32, expXP3G bool) error {
	boot0, err := n.bus.ReadMMIO(bar0Phys + 0x00)
	if err != nil {
		return err
	}
	fam := (boot0 >> 24) & 0xFF
	if prof.Family == "TU106" && fam != 0x16 {
		return ErrFamilyMismatch
	}
	if prof.Family == "TU116" && fam != 0x16 && fam != 0x17 && fam != 0x21 {
		return ErrFamilyMismatch
	}
	if fam != 0x16 && fam != 0x17 && fam != 0x21 {
		return ErrFamilyMismatch
	}

	seq := TU116ShadowSequence
	isTU106 := prof.DeviceID == 0x1F0B || prof.Family == "TU106"
	if isTU106 {
		seq = TU106PL0Sequence
	} else {
		// Mở gate VSEC_HIERARCHY (0x00088610) trước PRIV_MISC_1 nếu không bị PrivMasked (0xBADFxxxx)
		if vsec, err := n.bus.ReadMMIO(bar0Phys + 0x00088610); err == nil && (vsec&0xFFFF0000) != 0xBADF0000 && vsec != 0xFFFFFFFF {
			if (vsec&(1<<12)) != 0 || (vsec&1) == 0 {
				_ = n.bus.WriteMMIO(bar0Phys+0x00088610, (vsec&^(1<<12))|1)
			}
		}
	}
	for _, reg := range seq {
		if !isTU106 && reg.Offset == 0x0008872C && expXP3G {
			plm, err := n.readOpenXP3GPLM(bar0Phys)
			if err != nil {
				return fmt.Errorf("%w: %w", errXP3GGate, err)
			}
			fmt.Printf("[XP3G-30HX] XP3G_PLM=0x%08X; Pass 2 thử ghi XP3G 0 và 3 trước XVE_OVR\n", plm)
			xp3gWrites := []MMIORegWrite{
				{Offset: 0x0008E120, Value: 0, Name: "XP3G_VAL0"},
				{Offset: 0x0008E110, Value: 1, Name: "XP3G_CTL0"},
				{Offset: 0x0008E12C, Value: 0x00200000, Name: "XP3G_VAL3"},
				{Offset: 0x0008E11C, Value: 4, Name: "XP3G_CTL3"},
			}
			for _, xreg := range xp3gWrites {
				if err := n.bus.WriteMMIO(bar0Phys+xreg.Offset, xreg.Value); err != nil {
					return fmt.Errorf("ghi MMIO %s (0x%X): %w", xreg.Name, xreg.Offset, err)
				}
			}
		}
		val := reg.ComputeValue(func(off uint64) (uint32, error) {
			return n.bus.ReadMMIO(bar0Phys + off)
		})
		if err := n.bus.WriteMMIO(bar0Phys+reg.Offset, val); err != nil {
			return fmt.Errorf("ghi MMIO %s (0x%X): %w", reg.Name, reg.Offset, err)
		}
		if !isTU106 && reg.Offset == 0x0008872C {
			n.sleep(50 * time.Millisecond)
		}
	}

	if prof.DeviceID == 0x2189 { // TU116
		for _, reg := range []struct {
			offset   uint64
			name     string
			value    uint32
			preserve bool
		}{
			{0x00088084, "LNKCAP", targetGen, true},
			{0x000880A4, "LNKCAP2", 0x6, false},
			{0x000880F0, "XVE_F0", 0x6, false},
			{0x000880A8, "LNKCTL2", targetGen, true},
		} {
			val := reg.value
			if reg.preserve {
				old, err := n.bus.ReadMMIO(bar0Phys + reg.offset)
				if err != nil {
					return fmt.Errorf("đọc MMIO %s (0x%X): %w", reg.name, reg.offset, err)
				}
				val |= old &^ 0xF
			}
			if err := n.bus.WriteMMIO(bar0Phys+reg.offset, val); err != nil {
				return fmt.Errorf("ghi MMIO %s (0x%X): %w", reg.name, reg.offset, err)
			}
		}
	}
	return nil
}

func (n *LinkNegotiator) pollRetrain(gpuBDF, rootBDF, cap, targetGen uint32) uint32 {
	cur, _, _ := n.pollRetrainDetailed(gpuBDF, rootBDF, cap, targetGen)
	return cur
}

func (n *LinkNegotiator) pollRetrainDetailed(gpuBDF, rootBDF, cap, targetGen uint32) (uint32, string, string) {
	cur := n.linkSpeed(gpuBDF, cap)
	if rootBDF == 0xFFFFFFFF {
		return cur, "ROOT_PORT_NOT_FOUND", fmt.Sprintf("Không tìm thấy cầu PCIe / Root Port cho bus %02x; bỏ qua xung retrain", (gpuBDF>>8)&0xFF)
	}
	rcap := n.findPcieCap(rootBDF)
	if rcap == 0 {
		return cur, "ROOT_PORT_CAP_MISSING", fmt.Sprintf("Root Port 0x%05X không có PCIe Capability; không thể retrain", rootBDF)
	}
	for attempt := 0; attempt < 6; attempt++ {
		if err := n.waitLinkTrainingClearErr(rootBDF, rcap); err != nil {
			return cur, "RETRAIN_FAILED", fmt.Sprintf("Không thể retrain: %v", err)
		}
		if err := n.retrainPulse(rootBDF); err != nil {
			return cur, "RETRAIN_FAILED", fmt.Sprintf("Phát xung retrain tại Root Port 0x%05X thất bại: %v", rootBDF, err)
		}
		for poll := 0; poll < 25; poll++ {
			n.sleep(75 * time.Millisecond)
			cur = n.linkSpeed(gpuBDF, cap)
			if cur >= targetGen {
				return cur, "", ""
			}
		}
	}
	return cur, "", ""
}

func (n *LinkNegotiator) waitLinkTrainingClear(bdf, cap uint32) bool {
	return n.waitLinkTrainingClearErr(bdf, cap) == nil
}

func (n *LinkNegotiator) waitLinkTrainingClearErr(bdf, cap uint32) error {
	for i := 0; i < 25; i++ {
		status, err := n.bus.ReadPCIConfig(bdf, cap+0x10)
		if err != nil {
			return fmt.Errorf("đọc trạng thái Link Training tại 0x%05X: %w", bdf, err)
		}
		if status&0x08000000 == 0 {
			return nil
		}
		n.sleep(75 * time.Millisecond)
	}
	return fmt.Errorf("bit Link Training của Root Port 0x%05X không tự xóa sau 25 lần chờ", bdf)
}

func (n *LinkNegotiator) findPcieCap(bdf uint32) uint32 {
	hdr, err := n.bus.ReadPCIConfig(bdf, 0x34)
	if err != nil {
		return 0
	}
	cur := hdr & 0xFF
	for i := 0; i < 20; i++ {
		if cur < 0x40 || cur > 0xFF {
			return 0
		}
		c, err := n.bus.ReadPCIConfig(bdf, cur)
		if err != nil {
			return 0
		}
		if (c & 0xFF) == 0x10 {
			return cur
		}
		cur = (c >> 8) & 0xFF
	}
	return 0
}

func (n *LinkNegotiator) linkSpeed(bdf uint32, cap uint32) uint32 {
	if cap == 0 {
		cap = n.findPcieCap(bdf)
	}
	if cap == 0 {
		return 0
	}
	v, err := n.bus.ReadPCIConfig(bdf, cap+0x12)
	if err != nil {
		return 0
	}
	return v & 0xF
}

func (n *LinkNegotiator) linkWidth(bdf uint32, cap uint32) uint32 {
	if cap == 0 {
		cap = n.findPcieCap(bdf)
	}
	if cap == 0 {
		return 0
	}
	v, err := n.bus.ReadPCIConfig(bdf, cap+0x12)
	if err != nil {
		return 0
	}
	return (v >> 4) & 0x3F
}

func (n *LinkNegotiator) setTLS(bdf uint32, cap uint32, tls uint16) error {
	curRaw, err := n.bus.ReadPCIConfig(bdf, cap+0x30)
	if err != nil {
		return fmt.Errorf("đọc LNKCTL2 tại 0x%05X: %w", bdf, err)
	}
	nv := uint16(curRaw&0xFFF0) | (tls & 0xF)
	if err := n.bus.WritePCIConfig(bdf, cap+0x30, []byte{byte(nv), byte(nv >> 8)}); err != nil {
		return fmt.Errorf("ghi LNKCTL2=0x%04X tại 0x%05X: %w", nv, bdf, err)
	}
	return nil
}

func (n *LinkNegotiator) restoreLnkctl(gpuBDF uint32, cap uint32) {
	if cur, err := n.bus.ReadPCIConfig(gpuBDF, cap+0x10); err == nil {
		w := uint16(cur & 0xFFFF)
		w &^= 0x0003 // Tắt ASPM
		w |= 0x0140  // Common Clock + Extended Synch
		_ = n.bus.WritePCIConfig(gpuBDF, cap+0x10, []byte{byte(w), byte(w >> 8)})
	}
}

func (n *LinkNegotiator) disableRootASPM(rootBDF uint32, rcap uint32) {
	if rctl, err := n.bus.ReadPCIConfig(rootBDF, rcap+0x10); err == nil {
		curRootCtl := uint16(rctl & 0xFFFF)
		if (curRootCtl&0x0140) != 0x0140 || (curRootCtl&0x3) != 0 {
			wantRoot := (curRootCtl &^ 0x3) | 0x0140
			_ = n.bus.WritePCIConfig(rootBDF, rcap+0x10, []byte{byte(wantRoot), byte(wantRoot >> 8)})
		}
	}
}

func (n *LinkNegotiator) retrainPulse(bdf uint32) error {
	cap := n.findPcieCap(bdf)
	if cap == 0 {
		return ErrPCIeCapMissing
	}
	ctl, err := n.bus.ReadPCIConfig(bdf, cap+0x10)
	if err != nil {
		return err
	}
	lo := uint16(ctl & 0xFFFF)
	clear := []byte{byte(lo &^ 0x20), byte(lo >> 8)}
	if err := n.bus.WritePCIConfig(bdf, cap+0x10, clear); err != nil {
		return err
	}
	n.sleep(50 * time.Millisecond)
	ctl2, err := n.bus.ReadPCIConfig(bdf, cap+0x10)
	if err != nil {
		return err
	}
	set := uint16(ctl2&0xFFFF) | 0x20
	return n.bus.WritePCIConfig(bdf, cap+0x10, []byte{byte(set), byte(set >> 8)})
}

func (n *LinkNegotiator) pcieMaxSpeed(bdf uint32) uint32 {
	cap := n.findPcieCap(bdf)
	if cap == 0 {
		return 0
	}
	v, err := n.bus.ReadPCIConfig(bdf, cap+0x0C)
	if err != nil {
		return 0
	}
	return v & 0xF
}

// FindRootPortWithBus tìm cầu PCIe / Root Port cấp trên có secondary bus == gpuBus,
// hỗ trợ topology nhiều tầng (PCIe switch) và hệ thống đa root-bus.
func FindRootPortWithBus(bus HardwareBus, gpuBus uint32) uint32 {
	if bus == nil || gpuBus == 0 || gpuBus > 0xFF {
		return 0xFFFFFFFF
	}
	var visited [256]bool
	visited[0] = true
	queue := []uint32{0}

	scanBusForBridge := func(b uint32, followSub bool) (uint32, []uint32) {
		var nextBuses []uint32
		for d := uint32(0); d < 32; d++ {
			id0, err0 := bus.ReadPCIConfig((b<<8)|(d<<3), 0x00)
			fStart := uint32(0)
			if err0 != nil || id0 == 0xFFFFFFFF || (id0&0xFFFF) == 0 {
				// Khi b != 0, bỏ qua nhanh các slot trống để tránh quét toàn bộ 255*32*8.
				if b != 0 {
					continue
				}
				fStart = 1
			}
			for f := fStart; f < 8; f++ {
				bdf := (b << 8) | (d << 3) | f
				if f > 0 {
					id, err := bus.ReadPCIConfig(bdf, 0x00)
					if err != nil || id == 0xFFFFFFFF || (id&0xFFFF) == 0 {
						continue
					}
				}
				cls, err := bus.ReadPCIConfig(bdf, 0x08)
				if err != nil || ((cls>>16)&0xFFFF) != 0x0604 {
					continue
				}
				busRegs, err := bus.ReadPCIConfig(bdf, 0x18)
				if err != nil {
					continue
				}
				sec := (busRegs >> 8) & 0xFF
				sub := (busRegs >> 16) & 0xFF
				if sec == gpuBus {
					return bdf, nil
				}
				if followSub && sec != 0 && sec <= gpuBus && gpuBus <= sub && !visited[sec] {
					visited[sec] = true
					nextBuses = append(nextBuses, sec)
				}
			}
		}
		return 0xFFFFFFFF, nextBuses
	}

	for len(queue) > 0 {
		b := queue[0]
		queue = queue[1:]
		if found, next := scanBusForBridge(b, true); found != 0xFFFFFFFF {
			return found
		} else if len(next) > 0 {
			queue = append(queue, next...)
		}
	}

	// Fallback cho hệ thống đa root-bus (ví dụ bus 0x80 trên dual-socket Xeon)
	for b := uint32(1); b < 256; b++ {
		if visited[b] || b == gpuBus {
			continue
		}
		if found, _ := scanBusForBridge(b, false); found != 0xFFFFFFFF {
			return found
		}
	}
	return 0xFFFFFFFF
}

func (n *LinkNegotiator) findRootPort(gpuBus uint32) uint32 {
	return FindRootPortWithBus(n.bus, gpuBus)
}

func (n *LinkNegotiator) ensureMRRS512(bdf, cap uint32) (bool, error) {
	dctl, err := n.bus.ReadPCIConfig(bdf, cap+0x08)
	if err != nil {
		return false, fmt.Errorf("đọc DEVCTL MRRS: %w", err)
	}
	if (dctl>>12)&7 == 2 {
		return false, nil
	}
	value := uint16((dctl &^ 0x7000) | 0x2000)
	if err := n.bus.WritePCIConfig(bdf, cap+0x08, []byte{byte(value), byte(value >> 8)}); err != nil {
		return false, fmt.Errorf("ghi DEVCTL MRRS 512B: %w", err)
	}
	readback, err := n.bus.ReadPCIConfig(bdf, cap+0x08)
	if err != nil {
		return false, fmt.Errorf("đọc lại DEVCTL MRRS: %w", err)
	}
	if (readback>>12)&7 != 2 {
		return false, fmt.Errorf("DEVCTL MRRS không đạt 512B (readback=0x%04X)", readback&0xffff)
	}
	return true, nil
}

// Unlock dò GPU và thực hiện chính sách mở khóa chung cho các caller.
func (n *LinkNegotiator) Unlock(opts NegotiationOptions) (*NegotiationVerdict, error) {
	for attempt := 0; attempt < 3; attempt++ {
		bdf, prof, found := findGPUPCIWithBus(n.bus, opts.DeviceID)
		if found {
			if opts.TargetGen == 0 {
				opts.TargetGen = 2
			}
			if prof.MaxSupportedGen != 0 && opts.TargetGen > prof.MaxSupportedGen {
				opts.TargetGen = prof.MaxSupportedGen
			}
			opts.ForceRoot = opts.ForceRoot || prof.RequiresMMIO || prof.HasSafePL0 || prof.DeviceID == 0x2189
			return n.ExecuteNegotiation(bdf, prof, opts)
		}
		if attempt < 2 {
			n.sleep(2 * time.Second)
		}
	}
	msg := "Không tìm thấy GPU CMP được hỗ trợ trên bus PCI."
	return &NegotiationVerdict{
		Verdict:        msg,
		StatusContract: StatusContract{StatusCode: StatusNoGPU, ErrorCode: "GPU_NOT_FOUND", Details: []string{msg}},
	}, nil
}

// ExecuteNegotiation thực hiện toàn bộ quy trình từ kiểm tra năng lực,
// đàm phán link, khôi phục Stage 2, đến xuất bản StatusContract hoàn chỉnh và tư vấn retry.
func (n *LinkNegotiator) ExecuteNegotiation(gpuBDF uint32, prof GPUProfile, opts NegotiationOptions) (verdict *NegotiationVerdict, err error) {
	defer func() {
		if verdict == nil {
			return
		}
		verdict.Profile, verdict.GPUBDF = prof, gpuBDF
		verdict.StatusContract.DeviceID = prof.DeviceID
		verdict.StatusContract.ObservedAt = time.Now().UTC()
		if cap := n.findPcieCap(gpuBDF); cap != 0 {
			if dctl, readErr := n.bus.ReadPCIConfig(gpuBDF, cap+0x08); readErr == nil {
				verdict.StatusContract.MRRS = 128 << ((dctl >> 12) & 7)
			}
		}
	}()
	if opts.Prepare != nil {
		opts.Prepare(prof)
	}
	targetGen := opts.TargetGen
	if targetGen == 0 {
		targetGen = 2
	}
	if (prof.DeviceID == 0x2189 || prof.Family == "TU116") && targetGen > 2 {
		targetGen = 2
	}

	gpuBus := (gpuBDF >> 8) & 0xFF
	cap := n.findPcieCap(gpuBDF)
	if cap == 0 {
		st := StatusContract{
			StatusCode: StatusDrvFail,
			ErrorCode:  "PCIE_CAP_MISSING",
			Details:    []string{"Không tìm thấy PCIe Capability trên GPU"},
		}
		return &NegotiationVerdict{
			Success:        false,
			TargetGen:      targetGen,
			Verdict:        "Không tìm thấy PCIe Capability",
			StatusContract: st,
			NeedsRetry:     false,
		}, ErrPCIeCapMissing
	}

	cur := n.linkSpeed(gpuBDF, cap)
	curWidth := n.linkWidth(gpuBDF, cap)

	// 1. Kiểm tra trạng thái đã đạt sẵn (Fast-path)
	if cur >= targetGen {
		changed, err := n.ensureMRRS512(gpuBDF, cap)
		if err != nil {
			return &NegotiationVerdict{TargetGen: targetGen, CurrentSpeed: cur, CurrentWidth: curWidth, Verdict: err.Error(),
				StatusContract: StatusContract{StatusCode: StatusDrvFail, ErrorCode: "MRRS_OPTIMIZATION_FAILED", SpeedCurrent: cur, WidthCurrent: curWidth, TLSTarget: targetGen, Details: []string{err.Error()}}}, err
		}
		if changed && !opts.SkipDisplayRestart {
			_ = n.bus.RestartNVDisplay()
		}
		st := StatusContract{
			StatusCode:   StatusGen2Success,
			SpeedCurrent: cur,
			WidthCurrent: curWidth,
			TLSTarget:    targetGen,
			ErrorCode:    "NONE",
			Details: []string{
				fmt.Sprintf("Kết luận: ✅ Gen%d không cần thao tác: Băng thông hiện tại đã là Gen%d", targetGen, cur),
				fmt.Sprintf("Vị trí %s: %02x:%02x.%x", prof.Name, gpuBus, (gpuBDF>>3)&0x1F, gpuBDF&7),
				fmt.Sprintf("đã đạt mục tiêu Gen%d thành công", targetGen),
			},
		}
		return &NegotiationVerdict{
			Success:        true,
			CurrentSpeed:   cur,
			CurrentWidth:   curWidth,
			TargetGen:      targetGen,
			Verdict:        fmt.Sprintf("PCIe đã đạt Gen%d, không cần thao tác thêm", cur),
			StatusContract: st,
			NeedsRetry:     false,
		}, nil
	}

	// 2. Tra cứu Root Port và giới hạn tốc độ phần cứng
	rootBDF := n.findRootPort(gpuBus)
	gpuMax := n.pcieMaxSpeed(gpuBDF)
	rootMax := gpuMax
	if rootBDF != 0xFFFFFFFF {
		rootMax = n.pcieMaxSpeed(rootBDF)
	}

	allowTarget := LinkTargetAllowed(gpuMax, rootMax, prof.MaxSupportedGen, targetGen)
	// Đối với card CMP (RequiresMMIO / HasSafePL0 như CMP 40HX & 30HX), LNKCAP ban đầu bị khoá ở Gen1 khi chưa nạp thanh ghi Shadow.
	// Miễn là Root Port và Profile hỗ trợ targetGen, cho phép nạp MMIO Shadow và đàm phán link thay vì dừng lại.
	canUnlockViaMMIO := (prof.RequiresMMIO || prof.HasSafePL0) && rootMax >= targetGen && prof.MaxSupportedGen >= targetGen
	if !allowTarget && !opts.ForceRoot && !canUnlockViaMMIO {
		diagMsg := fmt.Sprintf("Phần cứng hoặc Profile không hỗ trợ Gen%d (GPU Max=%d, Root Max=%d, Cap=%d)", targetGen, gpuMax, rootMax, prof.MaxSupportedGen)
		st := StatusContract{
			StatusCode:   StatusHwLimit,
			SpeedCurrent: cur,
			WidthCurrent: curWidth,
			TLSTarget:    targetGen,
			ErrorCode:    "GEN2_HARDWARE_LIMIT",
			Details: []string{
				diagMsg,
				fmt.Sprintf("GPU Max: Gen%d | Root Port Max: Gen%d", gpuMax, rootMax),
			},
		}
		return &NegotiationVerdict{
			Success:          false,
			CurrentSpeed:     cur,
			CurrentWidth:     curWidth,
			TargetGen:        targetGen,
			Verdict:          diagMsg,
			StatusContract:   st,
			NeedsRetry:       false,
			DiagnosticReport: diagMsg,
		}, nil
	}

	// 3. Thực hiện chuỗi đàm phán & huấn luyện lại link
	allowStage2 := opts.AllowStage2
	if prof.DeviceID == 0x2189 || prof.Family == "TU116" {
		allowStage2 = false
	}
	res, err := n.negotiate(gpuBDF, prof, rootBDF, targetGen, allowStage2, opts.SkipDisplayRestart, opts.ExperimentalXP3G)
	if err != nil {
		st := StatusContract{
			StatusCode:   StatusDrvFail,
			SpeedCurrent: cur,
			WidthCurrent: curWidth,
			TLSTarget:    targetGen,
			ErrorCode:    "NEGOTIATION_ERROR",
			Details:      []string{fmt.Sprintf("Lỗi thương lượng link: %v", err)},
		}
		return &NegotiationVerdict{
			Success:        false,
			CurrentSpeed:   cur,
			CurrentWidth:   curWidth,
			TargetGen:      targetGen,
			Verdict:        fmt.Sprintf("Lỗi thương lượng link: %v", err),
			StatusContract: st,
			NeedsRetry:     true,
		}, err
	}

	statusCode := StatusGen1Stuck
	if res.Success {
		statusCode = StatusGen2Success
	}
	st := StatusContract{
		StatusCode:   statusCode,
		SpeedCurrent: res.CurrentSpeed,
		WidthCurrent: res.CurrentWidth,
		TLSTarget:    res.TargetTLS,
		ErrorCode:    "NONE",
		Details: []string{
			fmt.Sprintf("Kết luận: %s", res.Verdict),
			fmt.Sprintf("Vị trí: %02x:%02x.%x | TLS: Gen%d", gpuBus, (gpuBDF>>3)&0x1F, gpuBDF&7, res.TargetTLS),
		},
	}
	if !res.Success {
		st.ErrorCode = "GEN1_STUCK"
	}
	if res.DiagnosticReport != "" {
		if !res.Success {
			if res.DiagnosticCode != "" {
				st.ErrorCode = res.DiagnosticCode
			}
		}
		st.Details = append(st.Details, res.DiagnosticReport)
	}
	return &NegotiationVerdict{
		Success:          res.Success,
		CurrentSpeed:     res.CurrentSpeed,
		CurrentWidth:     res.CurrentWidth,
		TargetGen:        res.TargetGen,
		Verdict:          res.Verdict,
		StatusContract:   st,
		NeedsRetry:       !res.Success,
		DiagnosticReport: res.DiagnosticReport,
		CanRetryXP3G:     res.CanRetryXP3G,
	}, nil
}

// -------------------------------------------------------------
// MockHardwareBus: Adapter phục vụ unit-test không cần GPU thật
// -------------------------------------------------------------

type MockHardwareBus struct {
	pciConfig              map[uint64]uint32
	mmio                   map[uint64]uint32
	PnpResetCalled         bool
	OnPnpReset             func(gpuBDF uint32) bool
	RestartNVDisplayCalled bool
	OnRestartNVDisplay     func() error
	OnWriteMMIO            func(physAddr uint64, val uint32)
	OnWritePCIConfig       func(bdf uint32, reg uint32, data []byte)
}

func NewMockHardwareBus() *MockHardwareBus {
	return &MockHardwareBus{
		pciConfig: make(map[uint64]uint32),
		mmio:      make(map[uint64]uint32),
	}
}

func (m *MockHardwareBus) SetPCIConfig(bdf uint32, reg uint32, val uint32) {
	key := (uint64(bdf) << 32) | uint64(reg&^3)
	shift := (reg & 3) * 8
	if shift > 0 {
		mask := uint32(0xFFFF) << shift
		m.pciConfig[key] = (m.pciConfig[key] &^ mask) | ((val & 0xFFFF) << shift)
	} else {
		m.pciConfig[key] = val
	}
}

func (m *MockHardwareBus) SetPCICap(bdf uint32, capOffset uint32) {
	// Set Cap pointer at 0x34
	m.SetPCIConfig(bdf, 0x34, capOffset)
	// Set PCIe Cap header (ID=0x10)
	m.SetPCIConfig(bdf, capOffset, 0x00000010)
}

func (m *MockHardwareBus) SetMMIO(physAddr uint64, val uint32) {
	m.mmio[physAddr] = val
}

func (m *MockHardwareBus) ReadPCIConfig(bdf uint32, reg uint32) (uint32, error) {
	key := (uint64(bdf) << 32) | uint64(reg&^3)
	v, ok := m.pciConfig[key]
	if !ok {
		return 0, nil
	}
	shift := (reg & 3) * 8
	return v >> shift, nil
}

func (m *MockHardwareBus) WritePCIConfig(bdf uint32, reg uint32, data []byte) error {
	key := (uint64(bdf) << 32) | uint64(reg&^3)
	cur := m.pciConfig[key]
	shift := (reg & 3) * 8
	mask := uint32(0)
	val := uint32(0)
	for i, b := range data {
		bitShift := shift + uint32(i*8)
		if bitShift < 32 {
			mask |= 0xFF << bitShift
			val |= uint32(b) << bitShift
		}
	}
	m.pciConfig[key] = (cur &^ mask) | val
	if m.OnWritePCIConfig != nil {
		m.OnWritePCIConfig(bdf, reg, data)
	}
	return nil
}

func (m *MockHardwareBus) ReadMMIO(physAddr uint64) (uint32, error) {
	v, ok := m.mmio[physAddr]
	if !ok {
		return 0, nil
	}
	return v, nil
}

func (m *MockHardwareBus) WriteMMIO(physAddr uint64, val uint32) error {
	m.mmio[physAddr] = val
	if m.OnWriteMMIO != nil {
		m.OnWriteMMIO(physAddr, val)
	}
	return nil
}

func (m *MockHardwareBus) PnpResetDevice(gpuBDF uint32) bool {
	m.PnpResetCalled = true
	if m.OnPnpReset != nil {
		return m.OnPnpReset(gpuBDF)
	}
	return true
}

func (m *MockHardwareBus) RestartNVDisplay() error {
	m.RestartNVDisplayCalled = true
	if m.OnRestartNVDisplay != nil {
		return m.OnRestartNVDisplay()
	}
	return nil
}

func (m *MockHardwareBus) Sleep(d time.Duration) {
	// Fast simulation: No actual sleep during unit tests
}

func (m *MockHardwareBus) LinkSpeed(bdf uint32) uint32 {
	cap := m.PcieCap(bdf)
	if cap == 0 {
		return 0
	}
	v, err := m.ReadPCIConfig(bdf, cap+0x12)
	if err != nil {
		return 0
	}
	return v & 0xF
}

func (m *MockHardwareBus) LinkWidth(bdf uint32) uint32 {
	cap := m.PcieCap(bdf)
	if cap == 0 {
		return 0
	}
	v, err := m.ReadPCIConfig(bdf, cap+0x12)
	if err != nil {
		return 0
	}
	return (v >> 4) & 0x3F
}

func (m *MockHardwareBus) PcieCap(bdf uint32) uint32 {
	hdr, err := m.ReadPCIConfig(bdf, 0x34)
	if err != nil {
		return 0
	}
	cur := hdr & 0xFF
	for i := 0; i < 20; i++ {
		if cur < 0x40 || cur > 0xFF {
			return 0
		}
		c, err := m.ReadPCIConfig(bdf, cur)
		if err != nil {
			return 0
		}
		if (c & 0xFF) == 0x10 {
			return cur
		}
		cur = (c >> 8) & 0xFF
	}
	return 0
}

func (m *MockHardwareBus) PcieMaxSpeed(bdf uint32) uint32 {
	cap := m.PcieCap(bdf)
	if cap == 0 {
		return 0
	}
	v, err := m.ReadPCIConfig(bdf, cap+0x0C)
	if err != nil {
		return 0
	}
	return v & 0xF
}

func (m *MockHardwareBus) FindRootPort(gpuBus uint32) uint32 {
	return FindRootPortWithBus(m, gpuBus)
}

// -------------------------------------------------------------
// ProductionBus: Adapter thực tế qua WinRing0 và ThrottleStop
// -------------------------------------------------------------

type ProductionBus struct {
	wh        syscall.Handle
	th        syscall.Handle
	tsInitErr error
}

var (
	pciRd                            = PciRd
	setupDiGetClassDevsEx            = windows.SetupDiGetClassDevsEx
	setupDiDestroyDeviceInfoList     = windows.SetupDiDestroyDeviceInfoList
	setupDiEnumDeviceInfo            = windows.SetupDiEnumDeviceInfo
	setupDiGetDeviceInstanceId       = windows.SetupDiGetDeviceInstanceId
	setupDiGetDeviceRegistryProperty = windows.SetupDiGetDeviceRegistryProperty
	setupDiSetClassInstallParams     = windows.SetupDiSetClassInstallParams
	setupDiCallClassInstaller        = windows.SetupDiCallClassInstaller
	setupDiGetDevNodeStatus          = windows.CM_Get_DevNode_Status
	pnpResetSleep                    = time.Sleep
)

func NewProductionBus(wh, th syscall.Handle) *ProductionBus {
	return &ProductionBus{wh: wh, th: th}
}

func (p *ProductionBus) ReadPCIConfig(bdf uint32, reg uint32) (uint32, error) {
	return pciRd(p.wh, bdf, reg)
}

func (p *ProductionBus) WritePCIConfig(bdf uint32, reg uint32, data []byte) error {
	return PciWr(p.wh, bdf, reg, data)
}

const mmioFallbackDetail = "; truy cập MMIO dự phòng qua WinRing0 thất bại: "

func (p *ProductionBus) mmioFallbackError(err error) error {
	if err == nil || p.tsInitErr == nil {
		return err
	}
	hint := ""
	if errors.Is(err, windows.ERROR_INVALID_PARAMETER) {
		hint = " (lỗi 87: phiên bản WinRing0 đang dùng có thể không hỗ trợ MMIO vật lý)"
	}
	return fmt.Errorf("ThrottleStop không khả dụng: %w%s%w%s", p.tsInitErr, mmioFallbackDetail, err, hint)
}

func (p *ProductionBus) ReadMMIO(physAddr uint64) (uint32, error) {
	if p.th != 0 {
		return TSRead(p.th, physAddr)
	}
	if p.wh != 0 {
		val, err := WRReadMem(p.wh, physAddr)
		return val, p.mmioFallbackError(err)
	}
	if p.tsInitErr != nil {
		return 0, fmt.Errorf("ThrottleStop không khả dụng: %w", p.tsInitErr)
	}
	return 0, errors.New("ThrottleStop handle is zero")
}

func (p *ProductionBus) WriteMMIO(physAddr uint64, val uint32) error {
	if p.th != 0 {
		return TSWrite(p.th, physAddr, val)
	}
	if p.wh != 0 {
		return p.mmioFallbackError(WRWriteMem(p.wh, physAddr, val))
	}
	if p.tsInitErr != nil {
		return fmt.Errorf("ThrottleStop không khả dụng: %w", p.tsInitErr)
	}
	return errors.New("ThrottleStop handle is zero")
}

func (p *ProductionBus) PnpResetDevice(gpuBDF uint32) (success bool) {
	if gpuBDF > 0xFFFF {
		return false
	}
	pciID, err := p.ReadPCIConfig(gpuBDF, 0x00)
	// PnP recovery is supported only for CMP 40HX; guard every caller here.
	if err != nil || pciID != 0x1F0B10DE {
		return false
	}
	targetDev := fmt.Sprintf("VEN_%04X&DEV_%04X", uint16(pciID), uint16(pciID>>16))

	devInfo, err := setupDiGetClassDevsEx(nil, "", 0, windows.DIGCF_ALLCLASSES|windows.DIGCF_PRESENT, 0, "")
	if err != nil {
		return false
	}
	defer func() {
		if setupDiDestroyDeviceInfoList(devInfo) != nil {
			success = false
		}
	}()

	var target *windows.DevInfoData
	for i := 0; ; i++ {
		devInfoData, err := setupDiEnumDeviceInfo(devInfo, i)
		if errors.Is(err, windows.ERROR_NO_MORE_ITEMS) {
			break
		}
		if err != nil {
			return false
		}
		id, err := setupDiGetDeviceInstanceId(devInfo, devInfoData)
		if err != nil {
			return false
		}
		if !strings.Contains(strings.ToUpper(id), targetDev) {
			continue
		}
		enumerator, err := setupDiGetDeviceRegistryProperty(devInfo, devInfoData, windows.SPDRP_ENUMERATOR_NAME)
		if err != nil {
			return false
		}
		enumName, ok := enumerator.(string)
		if !ok {
			return false
		}
		busNo, busErr := setupDiGetDeviceRegistryProperty(devInfo, devInfoData, windows.SPDRP_BUSNUMBER)
		address, addressErr := setupDiGetDeviceRegistryProperty(devInfo, devInfoData, windows.SPDRP_ADDRESS)
		busNumber, busIsDWORD := busNo.(uint32)
		deviceAddress, addressIsDWORD := address.(uint32)
		if busErr != nil || addressErr != nil || !busIsDWORD || !addressIsDWORD {
			return false
		}
		if !strings.EqualFold(strings.TrimSpace(enumName), "PCI") || busNumber > 0xFF || deviceAddress>>16 > 31 || deviceAddress&0xFFFF > 7 {
			return false
		}
		if !pnpDeviceMatchesBDF(enumName, busNumber, deviceAddress, gpuBDF) {
			continue
		}

		if target != nil {
			return false // Ambiguous BDF: do not change either devnode.
		}
		target = devInfoData
	}
	if target == nil {
		return false
	}

	var devStatus, problemCode uint32
	if err := setupDiGetDevNodeStatus(&devStatus, &problemCode, target.DevInst, 0); err != nil || devStatus&windows.DN_STARTED == 0 {
		return false
	}

	propChange := windows.PropChangeParams{
		ClassInstallHeader: *windows.MakeClassInstallHeader(windows.DIF_PROPERTYCHANGE),
		StateChange:        windows.DICS_PROPCHANGE,
		Scope:              windows.DICS_FLAG_GLOBAL,
		HwProfile:          0,
	}
	if err := setupDiSetClassInstallParams(devInfo, target, &propChange.ClassInstallHeader, uint32(unsafe.Sizeof(propChange))); err != nil {
		return false
	}
	if err := setupDiCallClassInstaller(windows.DIF_PROPERTYCHANGE, devInfo, target); err == nil {
		return true
	}

	// Fallback to Disable then Enable; never reuse stale install parameters.
	propChange.StateChange = windows.DICS_DISABLE
	if err := setupDiSetClassInstallParams(devInfo, target, &propChange.ClassInstallHeader, uint32(unsafe.Sizeof(propChange))); err != nil {
		return false
	}
	enabled := false
	defer func() {
		if enabled {
			return
		}
		propChange.StateChange = windows.DICS_ENABLE
		if setupDiSetClassInstallParams(devInfo, target, &propChange.ClassInstallHeader, uint32(unsafe.Sizeof(propChange))) == nil {
			enabled = setupDiCallClassInstaller(windows.DIF_PROPERTYCHANGE, devInfo, target) == nil
		}
	}()
	disableErr := setupDiCallClassInstaller(windows.DIF_PROPERTYCHANGE, devInfo, target)
	pnpResetSleep(800 * time.Millisecond)
	propChange.StateChange = windows.DICS_ENABLE
	if err := setupDiSetClassInstallParams(devInfo, target, &propChange.ClassInstallHeader, uint32(unsafe.Sizeof(propChange))); err != nil {
		return false
	}
	if err := setupDiCallClassInstaller(windows.DIF_PROPERTYCHANGE, devInfo, target); err != nil {
		return false
	}
	enabled = true
	return disableErr == nil
}

func pnpDeviceMatchesBDF(enumerator string, busNumber, address, targetBDF uint32) bool {
	if !strings.EqualFold(strings.TrimSpace(enumerator), "PCI") || busNumber > 0xFF || targetBDF > 0xFFFF {
		return false
	}
	device, function := address>>16, address&0xFFFF
	if device > 31 || function > 7 {
		return false
	}
	return busNumber<<8|device<<3|function == targetBDF
}

func (p *ProductionBus) LinkSpeed(bdf uint32) uint32 {
	cap := PcieCap(p.wh, bdf)
	if cap == 0 {
		return 0
	}
	v, err := p.ReadPCIConfig(bdf, cap+0x12)
	if err != nil {
		return 0
	}
	return v & 0xF
}

func (p *ProductionBus) LinkWidth(bdf uint32) uint32 {
	cap := PcieCap(p.wh, bdf)
	if cap == 0 {
		return 0
	}
	v, err := p.ReadPCIConfig(bdf, cap+0x12)
	if err != nil {
		return 0
	}
	return (v >> 4) & 0x3F
}

func (p *ProductionBus) RestartNVDisplay() error {
	err := withService("NVDisplay.ContainerLocalSystem", func(s *mgr.Service) error {
		// 1. Đảm bảo cấu hình service là auto để không bị vô hiệu hoá
		conf, err := s.Config()
		if err == nil && conf.StartType != mgr.StartAutomatic {
			conf.StartType = mgr.StartAutomatic
			s.UpdateConfig(conf)
		}

		// 2. Yêu cầu dừng service
		st, _ := s.Query()
		if st.State != svc.Stopped {
			s.Control(svc.Stop)
		}

		// 3. Đợi service dừng hoàn toàn
		for i := 0; i < 25; i++ { // tối đa 5 giây
			time.Sleep(200 * time.Millisecond)
			st, err := s.Query()
			if err != nil || st.State == svc.Stopped {
				break
			}
		}

		// 4. Khởi động lại service
		s.Start()

		// 5. Xác nhận service đã ở trạng thái 4 RUNNING
		for i := 0; i < 25; i++ { // tối đa 5 giây
			time.Sleep(200 * time.Millisecond)
			st, err := s.Query()
			if err == nil && st.State == svc.Running {
				_ = registerNvCplContextMenu()
				return nil
			}
			if st.State == svc.Stopped {
				s.Start()
			}
		}
		_ = registerNvCplContextMenu()
		return nil
	})
	if err != nil {
		// Service không tồn tại trên hệ thống
		return nil
	}
	return nil
}
