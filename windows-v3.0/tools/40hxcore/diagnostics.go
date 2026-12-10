package hxcore

import (
	"fmt"
	"strings"
)

// DiagnosticField records a read result without hiding partial failures.
type DiagnosticField struct {
	Value uint32 `json:"value"`
	Error string `json:"error,omitempty"`
}

// MMIORegDefinition describes a raw read candidate, not a write permission.
type MMIORegDefinition struct {
	Name   string
	Offset uint64
}

type MMIORegSnapshot struct {
	Name       string `json:"name"`
	Offset     uint64 `json:"offset"`
	Value      uint32 `json:"value"`
	Error      string `json:"error,omitempty"`
	PrivMasked bool   `json:"priv_masked,omitempty"`
}

// ponytail: fixed raw candidates; TU116 meanings for XP3G/Fuse require hardware
// evidence before adding decoders or writes. No register in this table is written.
var TuringProbeRegisters = []MMIORegDefinition{
	{"XVE_LNKCAP", 0x88084}, {"XVE_LNKCTL_LNKSTA", 0x88088}, {"XVE_LNKCAP2", 0x880A4}, {"XVE_LNKCTL2", 0x880A8}, {"XVE_F0", 0x880F0},
	{"PRIV_MISC_1", 0x8841C}, {"VSEC_DEVICE", 0x8860C}, {"VSEC_HIERARCHY", 0x88610},
	{"XVE_700", 0x88700}, {"XVE_704", 0x88704}, {"XVE_708", 0x88708}, {"XVE_70C", 0x8870C}, {"XVE_710", 0x88710}, {"XVE_714", 0x88714}, {"XVE_718", 0x88718}, {"XVE_71C", 0x8871C}, {"XVE_720", 0x88720}, {"XVE_724", 0x88724}, {"XVE_728", 0x88728}, {"XVE_OVR", 0x8872C},
	{"XVE_D0_PLM", 0x88FE8}, {"XVE_D4_PLM", 0x88FEC}, {"XVE_D8_PLM", 0x88FF0}, {"XVE_DC_PLM", 0x88FF4},
	{"XP3G_100", 0x8E100}, {"XP3G_104", 0x8E104}, {"XP3G_108", 0x8E108}, {"XP3G_10C", 0x8E10C},
	{"XP3G_OVR0", 0x8E110}, {"XP3G_OVR1", 0x8E114}, {"XP3G_OVR2", 0x8E118}, {"XP3G_OVR3", 0x8E11C},
	{"XP3G_VAL0", 0x8E120}, {"XP3G_VAL1", 0x8E124}, {"XP3G_VAL2", 0x8E128}, {"XP3G_VAL3", 0x8E12C}, {"XP3G_PLM", 0x8E1B0},
	{"FEAT_OVR_RAW", 0x823800}, {"FEAT_OVR_PLM_RAW", 0x823804}, {"FUSE_OVERRIDE_RAW", 0x823810},
	{"OPT_MAGIC_RAW", 0x820520}, {"OPT_GEN23_RAW", 0x82057C}, {"OPT_GEN3_RAW", 0x820580},
	{"LINK_CONFIG_0", 0x8C040}, {"PL_LINK_RATE", 0x8C1C0}, {"CYA_0", 0x8C2C0},
	{"PHY_LANE0", 0x8C4B0}, {"PHY_LANE1", 0x8C4B4}, {"PHY_LANE2", 0x8C4B8}, {"PHY_LANE3", 0x8C4BC},
}

func readMMIOSnapshot(read func(uint64) (uint32, error), bar0 uint64, regs []MMIORegDefinition) []MMIORegSnapshot {
	result := make([]MMIORegSnapshot, 0, len(regs))
	for _, reg := range regs {
		item := MMIORegSnapshot{Name: reg.Name, Offset: reg.Offset}
		if bar0 > ^uint64(0)-reg.Offset {
			item.Error = "địa chỉ MMIO vượt miền"
		} else {
			value, err := read(bar0 + reg.Offset)
			item.Value = value
			if err != nil {
				item.Error = err.Error()
			} else {
				item.PrivMasked = value&0xFFFF0000 == 0xBADF0000
			}
		}
		result = append(result, item)
	}
	return result
}

// FormatMMIOSnapshots preserves failed reads and raw masked values.
func FormatMMIOSnapshots(regs []MMIORegSnapshot) string {
	var out strings.Builder
	for _, reg := range regs {
		if reg.Error != "" {
			fmt.Fprintf(&out, "  MMIO %s(0x%06X): lỗi đọc (%s)\n", reg.Name, reg.Offset, reg.Error)
			continue
		}
		fmt.Fprintf(&out, "  MMIO %s(0x%06X)=0x%08X", reg.Name, reg.Offset, reg.Value)
		if reg.PrivMasked {
			out.WriteString(" [PLM/PRIV_MASKED: chưa xác minh nguyên nhân]")
		}
		if reg.Name == "CYA_0" && !reg.PrivMasked {
			fmt.Fprintf(&out, " [DIS_G2=%d]", (reg.Value>>2)&1)
		}
		out.WriteByte('\n')
	}
	return out.String()
}

// ReadTuringMMIOSnapshot reads fixed raw candidates after the caller validates BOOT_0.
func ReadTuringMMIOSnapshot(bar0 uint64, read func(uint64) (uint32, error)) []MMIORegSnapshot {
	return readMMIOSnapshot(read, bar0, TuringProbeRegisters)
}

// PlatformDiagnostics is a read-only PCI/MMIO snapshot. A field error does not
// prevent the remaining independent reads from being collected.
type PlatformDiagnostics struct {
	BAR0Address   uint64            `json:"bar0_address"`
	LNKCAP        DiagnosticField   `json:"lnkcap"`
	LNKCAP2       DiagnosticField   `json:"lnkcap2"`
	LNKSTA        DiagnosticField   `json:"lnksta"`
	RootLNKCAP    DiagnosticField   `json:"root_lnkcap"`
	RootLNKCAP2   DiagnosticField   `json:"root_lnkcap2"`
	RootLNKSTA    DiagnosticField   `json:"root_lnksta"`
	MMIORegisters []MMIORegSnapshot `json:"mmio_registers,omitempty"`
	GPUBDF        uint32            `json:"gpu_bdf"`
	GPUName       string            `json:"gpu_name"`
	VendorID      DiagnosticField   `json:"vendor_id"`
	DeviceID      DiagnosticField   `json:"device_id"`
	RootBDF       DiagnosticField   `json:"root_bdf"`
	RootVendorID  DiagnosticField   `json:"root_vendor_id"`
	RootDeviceID  DiagnosticField   `json:"root_device_id"`
	RootTLS       DiagnosticField   `json:"root_tls"`
	BAR0          DiagnosticField   `json:"bar0"`
	BOOT0         DiagnosticField   `json:"boot0"`
	TLS           DiagnosticField   `json:"tls"`
	LinkSpeed     DiagnosticField   `json:"link_speed"`
	LinkWidth     DiagnosticField   `json:"link_width"`
}

// CollectPlatformDiagnostics reads GPU/root PCI state and BAR0 registers only.
func CollectPlatformDiagnostics(bus HardwareBus) (PlatformDiagnostics, error) {
	var snapshot PlatformDiagnostics
	gpuBDF, profile, found := FindGPUPCIWithBus(bus)
	if !found {
		return snapshot, fmt.Errorf("supported GPU not found")
	}
	snapshot.GPUBDF, snapshot.GPUName = gpuBDF, profile.Name
	readPCI := func(bdf, reg uint32) DiagnosticField {
		value, err := bus.ReadPCIConfig(bdf, reg)
		if err != nil {
			return DiagnosticField{Error: err.Error()}
		}
		return DiagnosticField{Value: value}
	}
	gpuID := readPCI(gpuBDF, 0x00)
	snapshot.VendorID = DiagnosticField{Value: gpuID.Value & 0xffff, Error: gpuID.Error}
	snapshot.DeviceID = DiagnosticField{Value: gpuID.Value >> 16, Error: gpuID.Error}

	root := NewLinkNegotiator(bus).findRootPort((gpuBDF >> 8) & 0xff)
	if root != 0xffffffff {
		snapshot.RootBDF = DiagnosticField{Value: root}
		rootID := readPCI(root, 0x00)
		snapshot.RootVendorID = DiagnosticField{Value: rootID.Value & 0xffff, Error: rootID.Error}
		snapshot.RootDeviceID = DiagnosticField{Value: rootID.Value >> 16, Error: rootID.Error}
		rootCap := NewLinkNegotiator(bus).findPcieCap(root)
		if rootCap == 0 {
			snapshot.RootTLS = DiagnosticField{Error: ErrPCIeCapMissing.Error()}
			snapshot.RootLNKCAP, snapshot.RootLNKCAP2, snapshot.RootLNKSTA = snapshot.RootTLS, snapshot.RootTLS, snapshot.RootTLS
		} else {
			snapshot.RootLNKCAP = readPCI(root, rootCap+0x0c)
			snapshot.RootLNKCAP2 = readPCI(root, rootCap+0x2c)
			snapshot.RootLNKSTA = readPCI(root, rootCap+0x10)
			snapshot.RootLNKSTA.Value >>= 16
			snapshot.RootTLS = readPCI(root, rootCap+0x30)
			snapshot.RootTLS.Value &= 0xf
		}
	} else {
		snapshot.RootBDF.Error = "không tìm thấy Root Port"
		snapshot.RootTLS, snapshot.RootLNKCAP, snapshot.RootLNKCAP2, snapshot.RootLNKSTA = snapshot.RootBDF, snapshot.RootBDF, snapshot.RootBDF, snapshot.RootBDF
	}
	cap := NewLinkNegotiator(bus).findPcieCap(gpuBDF)
	if cap == 0 {
		snapshot.TLS = DiagnosticField{Error: ErrPCIeCapMissing.Error()}
		snapshot.LNKCAP, snapshot.LNKCAP2, snapshot.LNKSTA = snapshot.TLS, snapshot.TLS, snapshot.TLS
	} else {
		snapshot.LNKCAP = readPCI(gpuBDF, cap+0x0c)
		snapshot.LNKCAP2 = readPCI(gpuBDF, cap+0x2c)
		snapshot.LNKSTA = readPCI(gpuBDF, cap+0x10)
		snapshot.LNKSTA.Value >>= 16
		snapshot.TLS = readPCI(gpuBDF, cap+0x30)
		snapshot.TLS.Value &= 0xf
	}
	if value := bus.LinkSpeed(gpuBDF); value != 0 {
		snapshot.LinkSpeed = DiagnosticField{Value: value}
	} else {
		snapshot.LinkSpeed = DiagnosticField{Error: "link speed unavailable"}
	}
	if value := bus.LinkWidth(gpuBDF); value != 0 {
		snapshot.LinkWidth = DiagnosticField{Value: value}
	} else {
		snapshot.LinkWidth = DiagnosticField{Error: "link width unavailable"}
	}

	snapshot.BAR0 = readPCI(gpuBDF, 0x10)
	if snapshot.BAR0.Error != "" {
		return snapshot, nil
	}
	bar0, err := NewLinkNegotiator(bus).resolveBAR0(gpuBDF)
	if err != nil {
		snapshot.BAR0.Error = err.Error()
		return snapshot, nil
	}
	snapshot.BAR0Address = bar0
	boot0, err := bus.ReadMMIO(bar0)
	if err != nil {
		snapshot.BOOT0.Error = err.Error()
		return snapshot, nil
	}
	snapshot.BOOT0.Value = boot0
	fam := boot0 >> 24
	if fam != 0x16 && fam != 0x17 && fam != 0x21 {
		snapshot.BOOT0.Error = ErrFamilyMismatch.Error()
		return snapshot, nil
	}
	if profile.Family == "TU106" && fam != 0x16 {
		snapshot.BOOT0.Error = ErrFamilyMismatch.Error()
		return snapshot, nil
	}
	snapshot.MMIORegisters = ReadTuringMMIOSnapshot(bar0, bus.ReadMMIO)
	return snapshot, nil
}
