package hxcore

import (
	"errors"
	"testing"
)

type diagnosticsBus struct {
	HardwareBus
	pciErrReg uint32
	mmioErr   bool
	mmioErrAt uint64
	reads     []uint64
	writes    int
}

func (b *diagnosticsBus) ReadPCIConfig(bdf, reg uint32) (uint32, error) {
	if reg == b.pciErrReg && b.pciErrReg != 0 {
		return 0, errors.New("injected PCI read failure")
	}
	return b.HardwareBus.ReadPCIConfig(bdf, reg)
}

func (b *diagnosticsBus) ReadMMIO(addr uint64) (uint32, error) {
	b.reads = append(b.reads, addr)
	if b.mmioErr || (b.mmioErrAt != 0 && addr == b.mmioErrAt) {
		return 0, errors.New("injected MMIO read failure")
	}
	return b.HardwareBus.ReadMMIO(addr)
}

func (b *diagnosticsBus) WritePCIConfig(bdf, reg uint32, data []byte) error {
	b.writes++
	return b.HardwareBus.WritePCIConfig(bdf, reg, data)
}

func (b *diagnosticsBus) WriteMMIO(addr uint64, value uint32) error {
	b.writes++
	return b.HardwareBus.WriteMMIO(addr, value)
}

func (b *diagnosticsBus) PnpResetDevice(uint32) bool {
	b.writes++
	return false
}

func (b *diagnosticsBus) RestartNVDisplay() error {
	b.writes++
	return nil
}

func TestCollectPlatformDiagnosticsReadOnlySnapshot(t *testing.T) {
	mock := NewMockHardwareBus()
	gpu, root := uint32(0x0100), uint32(0x0008)
	mock.SetPCIConfig(gpu, 0, 0x218910DE)
	mock.SetPCICap(gpu, 0x40)
	mock.SetPCIConfig(gpu, 0x52, 0x22)
	mock.SetPCIConfig(gpu, 0x70, 2)
	mock.SetPCIConfig(gpu, 0x10, 0xF6000000)
	mock.SetMMIO(0xF6000000, 0x17000000)
	mock.SetPCICap(root, 0x50)
	mock.SetPCIConfig(root, 0x50+0x30, 2)
	mock.SetPCIConfig(root, 0, 0x123410DE)
	mock.SetPCIConfig(root, 0x08, 0x06040000)
	mock.SetPCIConfig(root, 0x18, 0x00010100)
	bus := &diagnosticsBus{HardwareBus: mock}

	got, err := CollectPlatformDiagnostics(bus)
	if err != nil {
		t.Fatal(err)
	}
	if got.GPUBDF != gpu || got.VendorID.Value != 0x10de || got.DeviceID.Value != 0x2189 ||
		got.RootBDF.Value != root || got.RootVendorID.Value != 0x10de || got.RootDeviceID.Value != 0x1234 || got.RootTLS.Value != 2 ||
		got.RootTLS.Error != "" ||
		got.BAR0.Value != 0xf6000000 || got.BOOT0.Value != 0x17000000 || got.TLS.Value != 2 ||
		got.LinkSpeed.Value != 2 || got.LinkWidth.Value != 2 {
		t.Fatalf("unexpected diagnostics snapshot: %+v", got)
	}
	if bus.writes != 0 || mock.PnpResetCalled || mock.RestartNVDisplayCalled {
		t.Fatalf("diagnostics caused side effects: writes=%d reset=%v restart=%v", bus.writes, mock.PnpResetCalled, mock.RestartNVDisplayCalled)
	}
}

func TestCollectPlatformDiagnosticsPreservesFieldReadErrors(t *testing.T) {
	mock := NewMockHardwareBus()
	gpu := uint32(0x0100)
	mock.SetPCIConfig(gpu, 0, 0x218910DE)
	mock.SetPCICap(gpu, 0x40)
	mock.SetPCIConfig(gpu, 0x52, 0x22)
	mock.SetPCIConfig(gpu, 0x70, 2)
	mock.SetPCIConfig(gpu, 0x10, 0xF6000000)
	bus := &diagnosticsBus{HardwareBus: mock, mmioErr: true}

	got, err := CollectPlatformDiagnostics(bus)
	if err != nil {
		t.Fatal(err)
	}
	if got.BOOT0.Error != "injected MMIO read failure" || got.GPUBDF != gpu || got.TLS.Value != 2 {
		t.Fatalf("partial read error was not preserved: %+v", got)
	}
	if bus.writes != 0 || mock.PnpResetCalled || mock.RestartNVDisplayCalled {
		t.Fatalf("diagnostics caused side effects: writes=%d", bus.writes)
	}
}

func TestCollectPlatformDiagnosticsPreservesPCIFieldReadErrors(t *testing.T) {
	mock := NewMockHardwareBus()
	gpu := uint32(0x0100)
	mock.SetPCIConfig(gpu, 0, 0x218910DE)
	mock.SetPCICap(gpu, 0x40)
	mock.SetPCIConfig(gpu, 0x52, 0x22)
	mock.SetPCIConfig(gpu, 0x70, 2)
	bus := &diagnosticsBus{HardwareBus: mock, pciErrReg: 0x10}

	got, err := CollectPlatformDiagnostics(bus)
	if err != nil {
		t.Fatal(err)
	}
	if got.BAR0.Error != "injected PCI read failure" || got.BOOT0.Error != "" || got.TLS.Value != 2 {
		t.Fatalf("PCI field failure was hidden or unrelated fields were lost: %+v", got)
	}
	if bus.writes != 0 || mock.PnpResetCalled || mock.RestartNVDisplayCalled {
		t.Fatalf("diagnostics caused side effects: writes=%d", bus.writes)
	}
}

func TestCollectPlatformDiagnosticsPreservesTLSReadError(t *testing.T) {
	mock := NewMockHardwareBus()
	gpu := uint32(0x0100)
	mock.SetPCIConfig(gpu, 0, 0x218910DE)
	mock.SetPCICap(gpu, 0x40)
	mock.SetPCIConfig(gpu, 0x70, 2)
	mock.SetPCIConfig(gpu, 0x10, 0xF6000000)
	mock.SetMMIO(0xF6000000, 0x17000000)
	bus := &diagnosticsBus{HardwareBus: mock, pciErrReg: 0x70}

	got, err := CollectPlatformDiagnostics(bus)
	if err != nil {
		t.Fatal(err)
	}
	if got.TLS.Error != "injected PCI read failure" || got.BOOT0.Value != 0x17000000 {
		t.Fatalf("TLS failure was hidden or unrelated reads were lost: %+v", got)
	}
	if bus.writes != 0 || mock.PnpResetCalled || mock.RestartNVDisplayCalled {
		t.Fatalf("diagnostics caused side effects: writes=%d", bus.writes)
	}
}

func TestCollectPlatformDiagnosticsPreservesRootLinkReadError(t *testing.T) {
	mock := NewMockHardwareBus()
	gpu, root := uint32(0x0100), uint32(0x0008)
	mock.SetPCIConfig(gpu, 0, 0x218910DE)
	mock.SetPCICap(gpu, 0x40)
	mock.SetPCIConfig(gpu, 0x70, 2)
	mock.SetPCIConfig(gpu, 0x10, 0xF6000000)
	mock.SetMMIO(0xF6000000, 0x17000000)
	mock.SetPCICap(root, 0x50)
	mock.SetPCIConfig(root, 0, 0x123410DE)
	mock.SetPCIConfig(root, 0x08, 0x06040000)
	mock.SetPCIConfig(root, 0x18, 0x00010100)
	bus := &diagnosticsBus{HardwareBus: mock, pciErrReg: 0x50 + 0x30}

	got, err := CollectPlatformDiagnostics(bus)
	if err != nil {
		t.Fatal(err)
	}
	if got.RootTLS.Error != "injected PCI read failure" || got.RootBDF.Value != root || got.TLS.Value != 2 {
		t.Fatalf("root TLS failure was hidden or unrelated reads were lost: %+v", got)
	}
	if bus.writes != 0 || mock.PnpResetCalled || mock.RestartNVDisplayCalled {
		t.Fatalf("diagnostics caused side effects: writes=%d", bus.writes)
	}
}

func TestCollectPlatformDiagnosticsTuringMMIOProbe(t *testing.T) {
	mock := NewMockHardwareBus()
	const gpu, root = uint32(0x100), uint32(8)
	const bar = uint64(0x1F5000000)
	mock.SetPCIConfig(gpu, 0, 0x218910DE)
	mock.SetPCICap(gpu, 0x40)
	mock.SetPCIConfig(gpu, 0x10, 0xF5000004)
	mock.SetPCIConfig(gpu, 0x14, 1)
	mock.SetPCIConfig(gpu, 0x4c, 0x00453D01)
	mock.SetPCIConfig(gpu, 0x6c, 2)
	mock.SetPCIConfig(gpu, 0x50, 0x11010000)
	mock.SetPCIConfig(root, 0, 0x123410DE)
	mock.SetPCIConfig(root, 8, 0x06040000)
	mock.SetPCIConfig(root, 0x18, 0x00010100)
	mock.SetPCICap(root, 0x50)
	mock.SetPCIConfig(root, 0x5c, 3)
	mock.SetPCIConfig(root, 0x7c, 0x0e)
	mock.SetPCIConfig(root, 0x60, 0x11010000)
	mock.SetMMIO(bar, 0x168000A1)
	for _, reg := range TuringProbeRegisters {
		mock.SetMMIO(bar+reg.Offset, uint32(reg.Offset))
	}
	mock.SetMMIO(bar+0x88610, 0xBADF5040)
	bus := &diagnosticsBus{HardwareBus: mock, mmioErrAt: bar + 0x8E110}
	got, err := CollectPlatformDiagnostics(bus)
	if err != nil {
		t.Fatal(err)
	}
	if got.BAR0.Value != 0xF5000004 || got.BAR0Address != bar || got.BOOT0.Value != 0x168000A1 {
		t.Fatalf("64-bit BAR0 lost: %+v", got)
	}
	if got.LNKCAP.Value != 0x00453D01 || got.LNKCAP2.Value != 2 || got.LNKSTA.Value != 0x1101 || got.RootLNKCAP.Value != 3 || got.RootLNKCAP2.Value != 0x0e || got.RootLNKSTA.Value != 0x1101 {
		t.Fatalf("raw PCI link state lost: %+v", got)
	}
	byOffset := map[uint64]MMIORegSnapshot{}
	for _, reg := range got.MMIORegisters {
		byOffset[reg.Offset] = reg
	}
	if len(byOffset) != len(TuringProbeRegisters) {
		t.Fatalf("MMIO count = %d", len(byOffset))
	}
	for _, off := range []uint64{0x88084, 0x88088, 0x880A4, 0x880A8, 0x880F0, 0x8841C, 0x8860C, 0x88610, 0x88700, 0x8872C, 0x88FE8, 0x88FEC, 0x88FF0, 0x88FF4, 0x8E100, 0x8E110, 0x8E11C, 0x8E120, 0x8E12C, 0x8E1B0, 0x823800, 0x823804, 0x823810, 0x820520, 0x82057C, 0x820580, 0x8C040, 0x8C1C0, 0x8C2C0, 0x8C4B0, 0x8C4BC} {
		if _, ok := byOffset[off]; !ok {
			t.Errorf("missing %#x", off)
		}
	}
	if !byOffset[0x88610].PrivMasked || byOffset[0x8E110].Error == "" || byOffset[0x8E120].Value != 0x8E120 {
		t.Fatal("sentinel or partial failure lost")
	}
	if bus.writes != 0 || mock.PnpResetCalled || mock.RestartNVDisplayCalled {
		t.Fatalf("probe caused writes/reset/restart: %d", bus.writes)
	}
}

func TestCollectPlatformDiagnosticsRejectsInvalidMMIO(t *testing.T) {
	for _, tc := range []struct {
		name          string
		bar, hi, boot uint32
		maxReads      int
	}{
		{"io BAR", 0xF5000001, 0, 0x168000A1, 0}, {"reserved BAR", 0xF5000006, 0, 0x168000A1, 0},
		{"wrong family", 0xF5000000, 0, 0x12000001, 1}, {"masked BOOT0", 0xF5000000, 0, 0xBADF5040, 1},
		{"all ones BOOT0", 0xF5000000, 0, 0xFFFFFFFF, 1},
	} {
		t.Run(tc.name, func(t *testing.T) {
			mock := NewMockHardwareBus()
			mock.SetPCIConfig(0x100, 0, 0x218910DE)
			mock.SetPCIConfig(0x100, 0x10, tc.bar)
			mock.SetPCIConfig(0x100, 0x14, tc.hi)
			mock.SetMMIO(uint64(tc.bar&0xFFFFFFF0), tc.boot)
			bus := &diagnosticsBus{HardwareBus: mock}
			got, err := CollectPlatformDiagnostics(bus)
			if err != nil {
				t.Fatal(err)
			}
			if len(bus.reads) > tc.maxReads || len(got.MMIORegisters) != 0 || bus.writes != 0 {
				t.Fatalf("unsafe reads=%v writes=%d", bus.reads, bus.writes)
			}
		})
	}
}
