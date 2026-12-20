package hxcore

import (
	"errors"
	"slices"
	"strings"
	"testing"
	"time"
)

func TestNewLinkNegotiatorDefaultsToProductionWait(t *testing.T) {
	if NewLinkNegotiator(NewMockHardwareBus()).sleepFn == nil {
		t.Fatal("expected production wait function")
	}
}

func TestLinkNegotiatorUsesInjectedWait(t *testing.T) {
	var waits []time.Duration
	n := newLinkNegotiator(NewMockHardwareBus(), func(d time.Duration) {
		waits = append(waits, d)
	})

	n.sleep(75 * time.Millisecond)
	n.sleep(2 * time.Second)

	if len(waits) != 2 || waits[0] != 75*time.Millisecond || waits[1] != 2*time.Second {
		t.Fatalf("unexpected wait sequence: %v", waits)
	}
}

func TestLinkNegotiator_TU116_EFuseClamp(t *testing.T) {
	// Arrange: TU116 (CMP 30HX) has silicon eFuse bit 3 blown; must clamp target to Gen2
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE) // Ven/Dev
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x40+0x0C, 0x00000001) // LNKCAP: Gen1
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000011) // LNKSTA: Gen1 x1
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)      // BAR0

	bar0 := uint64(0xF6000000)
	bus.SetMMIO(bar0+0x00, 0x17000000) // BOOT_0: TU116

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act: request Gen3 on CMP 30HX
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 3, false)

	// Assert
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if res.TargetGen != 2 {
		t.Fatalf("expected TargetGen clamped to 2, got %d", res.TargetGen)
	}
}

func TestLinkNegotiator_DEVCTL_MRRS_512B_Optimization(t *testing.T) {
	// Arrange: DEVCTL MRRS at 128B (mrrs=0) must be upgraded to 512B (mrrs=2)
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x40+0x08, 0x00000000) // DEVCTL: MRRS=128B
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000022) // LNKSTA: Gen2 x2
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x17000000)

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	_, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	// Assert: DEVCTL bits [14:12] must be 2 (512B) -> 0x2000
	devctl, _ := bus.ReadPCIConfig(bdf, 0x40+0x08)
	mrrs := (devctl >> 12) & 0x7
	if mrrs != 2 {
		t.Fatalf("expected DEVCTL MRRS=2 (512B), got %d (raw=0x%04X)", mrrs, devctl)
	}
}

func TestLinkNegotiator_MMIO_ShadowRegisterSequence(t *testing.T) {
	// Arrange: verify single source of truth MMIO shadow sequence is executed
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bar0 := uint64(0xF6000000)
	bus.SetMMIO(bar0+0x00, 0x17000000)           // BOOT_0 TU116
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000022) // Gen2 attained

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !res.Success {
		t.Fatalf("expected success, got %+v", res)
	}

	// Assert MMIO writes (RMW over zero baseline)
	privMisc, _ := bus.ReadMMIO(bar0 + 0x0008841C)
	if privMisc != 0x00002800 {
		t.Errorf("PRIV_MISC_1 mismatch: got 0x%08X, want 0x00002800", privMisc)
	}
	xveOvr, _ := bus.ReadMMIO(bar0 + 0x0008872C)
	if xveOvr != 6 {
		t.Errorf("XVE_OVR mismatch: got 0x%08X", xveOvr)
	}
	linkCfg, _ := bus.ReadMMIO(bar0 + 0x0008C040)
	if linkCfg != 0x00080000 {
		t.Errorf("LINK_CONFIG_0 mismatch: got 0x%08X, want 0x00080000", linkCfg)
	}
	plLinkRate, _ := bus.ReadMMIO(bar0 + 0x0008C1C0)
	if plLinkRate != 0x00040000 {
		t.Errorf("PL_LINK_RATE mismatch: got 0x%08X, want 0x00040000", plLinkRate)
	}
	cya0, _ := bus.ReadMMIO(bar0 + 0x0008C2C0)
	if cya0 != 0x00000000 {
		t.Errorf("CYA_0 mismatch: got 0x%08X, want 0x00000000", cya0)
	}
}

func TestLinkNegotiator_Stage2_PnPRecovery(t *testing.T) {
	// Arrange: Link starts at Gen1 and fails Stage 1 retrains;
	// On CMP 40HX (TU106), when allowStage2=true, PnpResetDevice is called and link recovers to Gen2
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x1F0B,
		Name:            "CMP 40HX",
		Family:          "TU106",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x1F0B10DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x16000000)     // BOOT_0: TU106 (0x16)
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000011) // Stuck at Gen1

	// Hook PnP reset to flip link speed to Gen2
	bus.OnPnpReset = func(gpuBDF uint32) bool {
		if gpuBDF != bdf {
			t.Errorf("PnpResetDevice received BDF 0x%04X, want 0x%04X", gpuBDF, bdf)
		}
		bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000022) // Gen2 recovered
		return true
	}

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, true)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	// Assert
	if !res.Success || res.CurrentSpeed < 2 {
		t.Fatalf("expected Stage 2 recovery to Gen2, got %+v", res)
	}
	if !bus.PnpResetCalled {
		t.Fatalf("expected PnpResetDevice to be invoked")
	}
}

func TestLinkNegotiator_Stage2_40HX_RootLinkDisableAndPnP(t *testing.T) {
	// Arrange: CMP 40HX (TU106) with Root Port present.
	// When Stage 1 fails and allowStage2=true, rootLinkDisable must be executed on Root Port,
	// followed by PnpResetDevice and retrain.
	bus := NewMockHardwareBus()
	gpuBDF := uint32(0x0100)
	rootBDF := uint32(0x0008) // Root port at 00:01.0
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x1F0B,
		Name:            "CMP 40HX",
		Family:          "TU106",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(gpuBDF, 0x00, 0x1F0B10DE)
	bus.SetPCICap(gpuBDF, 0x40)
	bus.SetPCIConfig(gpuBDF, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x16000000)        // BOOT_0: TU106
	bus.SetPCIConfig(gpuBDF, 0x40+0x12, 0x00000011) // Stuck at Gen1

	// Root Port config
	bus.SetPCICap(rootBDF, 0x50)
	bus.SetPCIConfig(rootBDF, 0x50+0x10, 0x00000000) // LNKCTL

	// After Root Link Disable and PnP reset, simulate recovery
	bus.OnPnpReset = func(resetBDF uint32) bool {
		if resetBDF != gpuBDF {
			t.Errorf("PnpResetDevice received BDF 0x%04X, want 0x%04X", resetBDF, gpuBDF)
		}
		bus.SetPCIConfig(resetBDF, 0x40+0x12, 0x00000022) // Gen2 recovered
		return true
	}

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	res, err := negotiator.Negotiate(gpuBDF, prof, rootBDF, 2, true)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	// Assert
	if !res.Success || res.CurrentSpeed < 2 {
		t.Fatalf("expected Stage 2 recovery to Gen2, got %+v", res)
	}
	if !res.Stage2Triggered {
		t.Fatalf("expected Stage2Triggered to be true")
	}
	if !bus.PnpResetCalled {
		t.Fatalf("expected PnpResetDevice to be invoked")
	}
}

func TestLinkNegotiator_TU116_DisallowsStage2(t *testing.T) {
	// Arrange: TU116 (CMP 30HX) must never trigger Stage 2 PnP reset even if allowStage2 is true
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x17000000)
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000011) // Stuck at Gen1

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act: pass allowStage2 = true
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, true)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	// Assert: Stage 2 must NOT be triggered, PnpResetDevice must NOT be called
	if res.Stage2Triggered {
		t.Fatalf("expected Stage2Triggered to be false on TU116, got true")
	}
	if bus.PnpResetCalled {
		t.Fatalf("PnpResetDevice was called on TU116, violates Hardware Rule 3")
	}
}

func TestLinkNegotiator_BOOT0_FamilyMismatch_Guarded(t *testing.T) {
	// Arrange: If BAR0 BOOT_0 does not match expected NVIDIA family, refuse MMIO write
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x99000000) // Foreign family byte 0x99

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	_, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)

	// Assert
	if err == nil {
		t.Fatalf("expected error on BOOT_0 family mismatch, got nil")
	}
	if !errors.Is(err, ErrFamilyMismatch) {
		t.Fatalf("expected ErrFamilyMismatch, got %v", err)
	}
}

func TestLinkNegotiator_BOOT0_TU106_Mismatch_Guarded(t *testing.T) {
	// Arrange: TU106 (CMP 40HX) must strictly match family 0x16.
	// If BAR0 remaps to a TU116 (0x21), it must safely abort MMIO writes.
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x1F0B,
		Name:            "CMP 40HX",
		Family:          "TU106",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x1F0B10DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x21000000) // TU116 family byte 0x21, mismatch for TU106

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	_, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)

	// Assert
	if err == nil {
		t.Fatalf("expected error on BOOT_0 TU106 mismatch, got nil")
	}
	if !errors.Is(err, ErrFamilyMismatch) {
		t.Fatalf("expected ErrFamilyMismatch, got %v", err)
	}
}

func TestLinkNegotiator_RestartNVDisplay_InvokedOnSuccess(t *testing.T) {
	// Arrange: When targetGen is achieved, RestartNVDisplay must be invoked to refresh driver container
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x17000000)
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000022) // Gen2 already negotiated

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	// Assert
	if !res.Success {
		t.Fatalf("expected success, got %+v", res)
	}
	if !bus.RestartNVDisplayCalled {
		t.Fatalf("expected RestartNVDisplay to be called on Gen2 success")
	}
}

func TestLinkNegotiator_RootLinkDisable_Sequencing(t *testing.T) {
	// Arrange
	bus := NewMockHardwareBus()
	gpuBDF := uint32(0x0100)
	rootBDF := uint32(0x0008)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x1F0B,
		Name:            "CMP 40HX",
		Family:          "TU106",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}
	bus.SetPCIConfig(gpuBDF, 0x00, 0x1F0B10DE)
	bus.SetPCICap(gpuBDF, 0x40)
	bus.SetPCIConfig(gpuBDF, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x16000000)        // BOOT_0
	bus.SetPCIConfig(gpuBDF, 0x40+0x12, 0x00000011) // Gen1

	bus.SetPCICap(rootBDF, 0x50)
	bus.SetPCIConfig(rootBDF, 0x50+0x10, 0x00000000)

	rootLinkDisabled := false
	mmioWrittenWhileDisabled := false
	mmioWrittenAfterEnabled := false

	bus.OnWritePCIConfig = func(bdf uint32, reg uint32, data []byte) {
		if bdf == rootBDF && reg == 0x50+0x10 && len(data) >= 1 {
			if data[0]&0x10 != 0 {
				rootLinkDisabled = true
			} else {
				rootLinkDisabled = false
			}
		}
	}

	bus.OnWriteMMIO = func(physAddr uint64, val uint32) {
		if rootLinkDisabled {
			mmioWrittenWhileDisabled = true
		} else {
			mmioWrittenAfterEnabled = true
		}
	}

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})

	// Act
	negotiator.rootLinkDisable(rootBDF, gpuBDF, 0xF6000000, prof, 2)

	// Assert
	if mmioWrittenWhileDisabled {
		t.Fatalf("violation: MMIO shadow registers written while root link was disabled (bit 4=1)")
	}
	if !mmioWrittenAfterEnabled {
		t.Fatalf("violation: MMIO shadow registers NOT re-injected after root link was re-enabled (bit 4=0)")
	}
}

func TestLinkNegotiator_EnsuresMemorySpaceEnable(t *testing.T) {
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		Name:            "CMP 30HX",
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Family:          "TU116",
		RequiresMMIO:    true,
		MaxSupportedGen: 2,
	}

	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	// Đặt Command register (0x04) = 0x0000 (MSE và BME đều tắt)
	bus.SetPCIConfig(bdf, 0x04, 0x00000000)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xDE000000)      // BAR0 = 0xDE000000
	bus.SetPCIConfig(bdf, 0x40+0x0C, 0x00000001) // LNKCAP Gen1
	bus.SetPCIConfig(bdf, 0x40+0x10, 0x00000000) // LNKCTL
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000011) // LNKSTA Gen1 x16
	bus.SetPCIConfig(bdf, 0x40+0x30, 0x00000001) // LNKCTL2 TLS=1

	bus.SetMMIO(0xDE000000, 0x16800000) // BOOT_0 TU116

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)
	if err != nil {
		t.Fatalf("Negotiate failed: %v", err)
	}

	// Xác nhận thanh ghi PCI Command 0x04 đã được bật bit 1 (MSE 0x02) và bit 2 (BME 0x04)
	cmdVal, _ := bus.ReadPCIConfig(bdf, 0x04)
	if (cmdVal & 0x06) != 0x06 {
		t.Errorf("expected PCI Command register (0x04) to have MSE and BME set (0x06), got 0x%04X", cmdVal)
	}

	if res.TargetTLS < 2 {
		t.Errorf("expected TargetTLS to be at least Gen2, got Gen%d", res.TargetTLS)
	}
}

func TestMMIORegWrite_ComputeValue(t *testing.T) {
	// Case 1: RMW is false -> returns Value directly without calling readFn
	regNonRMW := MMIORegWrite{Offset: 0x1000, Value: 0x12345678, RMW: false}
	val := regNonRMW.ComputeValue(func(offset uint64) (uint32, error) {
		t.Fatal("readFn should not be called when RMW is false")
		return 0, nil
	})
	if val != 0x12345678 {
		t.Errorf("expected 0x12345678, got 0x%08X", val)
	}

	// Case 2: RMW is true and read succeeds -> applies bitmask
	// old has 0x80005800, mask 0x000C0000, value 0x00080000 -> (0x80005800 &^ 0x000C0000) | 0x00080000 = 0x80085800
	regRMW := MMIORegWrite{
		Offset: 0x8C040, Value: 0x00080000, RMW: true, Mask: 0x000C0000, FallbackValue: 0x80085800,
	}
	val = regRMW.ComputeValue(func(offset uint64) (uint32, error) {
		return 0x80005800, nil
	})
	if val != 0x80085800 {
		t.Errorf("expected 0x80085800 after RMW bitmask, got 0x%08X", val)
	}

	// Case 3: RMW is true and read fails -> returns FallbackValue
	val = regRMW.ComputeValue(func(offset uint64) (uint32, error) {
		return 0, errors.New("read error")
	})
	if val != 0x80085800 {
		t.Errorf("expected fallback 0x80085800 on read error, got 0x%08X", val)
	}
}

func TestLinkNegotiator_TU106_MMIO_RMWSequence(t *testing.T) {
	// Arrange: CMP 40HX (TU106) with initial pre-existing MMIO register values
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x1F0B,
		Name:            "CMP 40HX",
		Family:          "TU106",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x1F0B10DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bar0 := uint64(0xF6000000)
	bus.SetMMIO(bar0+0x00, 0x16000000) // BOOT_0 TU106 (0x16)

	// Pre-seed LINK_CONFIG_0 with existing bits (e.g. 0x80005800, with rate bits 0)
	bus.SetMMIO(bar0+0x8C040, 0x80005800)
	// Pre-seed PL_LINK_RATE with existing bits (e.g. 0x00200036, with rate bits 0)
	bus.SetMMIO(bar0+0x8C1C0, 0x00200036)

	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000021) // Gen2 attained

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !res.Success {
		t.Fatalf("expected success, got %+v", res)
	}

	// Assert that RMW preserved unmasked bits and inserted the new rate bits
	linkCfg, _ := bus.ReadMMIO(bar0 + 0x8C040)
	if linkCfg != 0x80085800 {
		t.Errorf("LINK_CONFIG_0 RMW mismatch: expected 0x80085800, got 0x%08X", linkCfg)
	}
	plLinkRate, _ := bus.ReadMMIO(bar0 + 0x8C1C0)
	if plLinkRate != 0x00240036 {
		t.Errorf("PL_LINK_RATE RMW mismatch: expected 0x00240036, got 0x%08X", plLinkRate)
	}
}

func TestLinkNegotiator_ExecuteNegotiation_FastPathSuccess(t *testing.T) {
	// Arrange: Link is already at Gen2 -> ExecuteNegotiation should succeed immediately without retrain
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000022) // Gen2 attained

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	opts := NegotiationOptions{
		TargetGen: 2,
	}

	// Act
	verdict, err := negotiator.ExecuteNegotiation(bdf, prof, opts)

	// Assert
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !verdict.Success {
		t.Fatalf("expected verdict.Success=true")
	}
	if verdict.StatusContract.StatusCode != StatusGen2Success {
		t.Fatalf("expected StatusGen2Success, got %v", verdict.StatusContract.StatusCode)
	}
	if verdict.NeedsRetry {
		t.Fatalf("expected NeedsRetry=false")
	}
}

func TestLinkNegotiator_ExecuteNegotiation_Metadata(t *testing.T) {
	const gpu, root = uint32(0x0400), uint32(0x0018)
	prof, ok := LookupGPUProfile(0x10DE, 0x2189)
	if !ok {
		t.Fatal("Thiếu profile CMP 30HX")
	}
	for _, tc := range []struct {
		name        string
		speed       uint32
		missingCap  bool
		readFailure bool
		wantSuccess bool
		wantError   bool
		wantCode    string
		wantMRRS    uint32
	}{
		{name: "fast path success", speed: 2, wantSuccess: true, wantCode: "NONE", wantMRRS: 512},
		{name: "Gen1 stuck", speed: 1, wantCode: "GEN1_STUCK", wantMRRS: 512},
		{name: "missing capability", speed: 1, missingCap: true, wantError: true, wantCode: "PCIE_CAP_MISSING"},
		{name: "DEVCTL read failure", speed: 2, readFailure: true, wantError: true, wantCode: "MRRS_OPTIMIZATION_FAILED"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			mock := NewMockHardwareBus()
			setupCMP30HXWithRoot(mock, gpu, root)
			mock.SetPCIConfig(gpu, 0x78+0x12, 0x1100|tc.speed)
			mock.SetPCIConfig(gpu, 0x78+0x08, 0xABCD0000) // MRRS ban đầu 128B, phải đọc sau tối ưu.
			if tc.missingCap {
				mock.SetPCIConfig(gpu, 0x34, 0)
			}
			var bus HardwareBus = mock
			if tc.readFailure {
				bus = &pciErrInjectBus{MockHardwareBus: mock, readErrBDF: gpu, readErrReg: 0x78 + 0x08}
			}
			started := time.Now().UTC()
			verdict, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(gpu, prof, NegotiationOptions{
				TargetGen: 2, SkipDisplayRestart: true,
			})
			finished := time.Now().UTC()
			if (err != nil) != tc.wantError || verdict == nil {
				t.Fatalf("Kết quả hoặc lỗi không đúng: verdict=%+v, err=%v", verdict, err)
			}
			if tc.missingCap && !errors.Is(err, ErrPCIeCapMissing) {
				t.Errorf("Phải giữ nguyên lỗi capability: %v", err)
			}
			if verdict.Success != tc.wantSuccess || verdict.StatusContract.ErrorCode != tc.wantCode {
				t.Errorf("Không được đổi kết quả negotiation: %+v", verdict)
			}
			if verdict.Profile != prof || verdict.GPUBDF != gpu || verdict.StatusContract.DeviceID != prof.DeviceID {
				t.Errorf("Metadata phải thuộc GPU được truyền vào: %+v", verdict)
			}
			st := verdict.StatusContract
			if st.MRRS != tc.wantMRRS {
				t.Errorf("MRRS phải là giá trị đọc được cuối cùng: got=%d, want=%d", st.MRRS, tc.wantMRRS)
			}
			if st.ObservedAt.Before(started) || st.ObservedAt.After(finished) || st.ObservedAt.Location() != time.UTC {
				t.Errorf("ObservedAt phải là thời điểm UTC của lần chạy: %v", st.ObservedAt)
			}
		})
	}
}

func TestLinkNegotiator_ExecuteNegotiation_HardwareLimitGuarded(t *testing.T) {
	// Arrange: Generic GPU without MMIO shadow capability advertises Gen1 max, target is Gen2
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x1234,
		Name:            "Generic GPU",
		Family:          "Generic",
		MaxSupportedGen: 1, // Profile capped at Gen1
	}
	bus.SetPCIConfig(bdf, 0x00, 0x123410DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x40+0x0C, 0x00000001) // LNKCAP: Gen1 max
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000011) // LNKSTA: Gen1

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	opts := NegotiationOptions{
		TargetGen: 2,
		ForceRoot: false,
	}

	// Act
	verdict, err := negotiator.ExecuteNegotiation(bdf, prof, opts)

	// Assert
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if verdict.Success {
		t.Fatalf("expected Success=false when hardware limit exceeded")
	}
	if verdict.StatusContract.StatusCode != StatusHwLimit {
		t.Fatalf("expected StatusHwLimit, got %v", verdict.StatusContract.StatusCode)
	}
	if verdict.NeedsRetry {
		t.Fatalf("hardware limits should not trigger retry loops")
	}
}

func TestLinkNegotiator_ExecuteNegotiation_CMP40HX_UnlockedViaMMIOWhenEndpointLNKCAPIsGen1(t *testing.T) {
	// Arrange: CMP 40HX initially advertises Gen1 in LNKCAP before unlock,
	// but Root Port supports Gen3 and HasSafePL0/RequiresMMIO is true.
	// ExecuteNegotiation must NOT be blocked by LinkTargetAllowed and must succeed.
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x1F0B,
		Name:            "CMP 40HX",
		Family:          "TU106",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
		HasSafePL0:      true,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x1F0B10DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x40+0x0C, 0x00000001) // LNKCAP: Gen1 max initially
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000011) // Current Gen1
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)      // BAR0
	bus.SetMMIO(0xF6000000+0x00, 0x16000000)     // BOOT_0: TU106 (0x16)

	// Root Port supports Gen3
	rootBDF := uint32(0x0008) // 00:01.0
	bus.SetPCICap(rootBDF, 0x50)
	bus.SetPCIConfig(rootBDF, 0x50+0x0C, 0x00000003) // Root Max: Gen3
	bus.SetPCIConfig(rootBDF, 0x00, 0x19018086)      // PCI-to-PCI Bridge
	bus.SetPCIConfig(rootBDF, 0x08, 0x06040000)      // Bridge class
	bus.SetPCIConfig(rootBDF, 0x18, 0x00010100)      // Secondary bus = 1

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	opts := NegotiationOptions{
		TargetGen:   2,
		ForceRoot:   false, // Not manually forced; should auto-allow via canUnlockViaMMIO
		AllowStage2: false,
	}

	// Act
	verdict, err := negotiator.ExecuteNegotiation(bdf, prof, opts)

	// Assert
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !verdict.Success {
		t.Fatalf("expected CMP 40HX to unlock to Gen2 via MMIO shadow, got %+v", verdict)
	}
	if verdict.StatusContract.StatusCode != StatusGen2Success {
		t.Fatalf("expected StatusGen2Success, got %v", verdict.StatusContract.StatusCode)
	}
}

type mmioErrBus struct {
	*MockHardwareBus
	mmioErr error
}

func (b *mmioErrBus) ReadMMIO(physAddr uint64) (uint32, error) {
	if b.mmioErr != nil {
		return 0, b.mmioErr
	}
	return b.MockHardwareBus.ReadMMIO(physAddr)
}

func (b *mmioErrBus) WriteMMIO(physAddr uint64, val uint32) error {
	if b.mmioErr != nil {
		return b.mmioErr
	}
	return b.MockHardwareBus.WriteMMIO(physAddr, val)
}

func TestLinkNegotiator_TU116_MMIOSequence_RMWAndDeferredKick(t *testing.T) {
	bus := NewMockHardwareBus()
	bdf := uint32(0x0400)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x78)
	bus.SetPCIConfig(bdf, 0x78+0x0C, 0x00453D01)
	bus.SetPCIConfig(bdf, 0x78+0x12, 0x00001102) // Gen2 x16
	bus.SetPCIConfig(bdf, 0x10, 0xFA000000)

	bar0 := uint64(0xFA000000)
	bus.SetMMIO(bar0+0x00, 0x168000A1)
	bus.SetMMIO(bar0+0x00088610, 0x00001001) // VSEC_HIERARCHY locked at bit 12
	bus.SetMMIO(bar0+0x0008841C, 0xC0A05500)
	bus.SetMMIO(bar0+0x0008C2C0, 0x068731B7)
	bus.SetMMIO(bar0+0x0008C040, 0x00005810)
	bus.SetMMIO(bar0+0x0008C1C0, 0x00200036)
	bus.SetMMIO(bar0+0x000880A8, 0x00000021)

	var writeOrder []uint64
	bus.OnWriteMMIO = func(physAddr uint64, val uint32) {
		writeOrder = append(writeOrder, physAddr-bar0)
	}
	var sleeps []time.Duration
	negotiator := newLinkNegotiator(bus, func(d time.Duration) {
		sleeps = append(sleeps, d)
	})
	res, err := negotiator.Negotiate(bdf, prof, 0xFFFFFFFF, 2, false)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !res.Success {
		t.Fatalf("expected success, got %+v", res)
	}

	if got, _ := bus.ReadMMIO(bar0 + 0x00088610); got != 0x00000001 {
		t.Errorf("VSEC_HIERARCHY RMW mismatch: got 0x%08X, want 0x00000001", got)
	}
	if got, _ := bus.ReadMMIO(bar0 + 0x0008841C); got != 0xC0A02D00 {
		t.Errorf("PRIV_MISC_1 RMW mismatch: got 0x%08X, want 0xC0A02D00", got)
	}
	if got, _ := bus.ReadMMIO(bar0 + 0x0008C2C0); got != 0x068731B3 {
		t.Errorf("CYA_0 RMW mismatch: got 0x%08X, want 0x068731B3", got)
	}
	if got, _ := bus.ReadMMIO(bar0 + 0x0008C040); got != 0x00085810 {
		t.Errorf("LINK_CONFIG_0 RMW mismatch: got 0x%08X, want 0x00085810", got)
	}
	if got, _ := bus.ReadMMIO(bar0 + 0x0008C1C0); got != 0x00240036 {
		t.Errorf("PL_LINK_RATE RMW mismatch: got 0x%08X, want 0x00240036", got)
	}
	if got, _ := bus.ReadMMIO(bar0 + 0x000880A8); got != 0x00000022 {
		t.Errorf("MMIO LNKCTL2 mismatch: got 0x%08X, want 0x00000022 (TLS=2, HASD=1)", got)
	}

	// Verify 50ms sleep after XVE_OVR kick
	has50ms := false
	for _, d := range sleeps {
		if d == 50*time.Millisecond {
			has50ms = true
			break
		}
	}
	if !has50ms {
		t.Errorf("expected 50ms sleep after XVE_OVR kick, got sleeps=%v", sleeps)
	}

	// Verify XVE_OVR (0x0008872C) was NOT written before policy registers (0x8841C, 0x8C2C0, 0x8C040, 0x8C1C0)
	firstKickIdx := -1
	for i, off := range writeOrder {
		if off == 0x0008872C {
			firstKickIdx = i
			break
		}
	}
	if firstKickIdx == -1 {
		t.Fatalf("XVE_OVR (0x8872C) was never written; order=%v", writeOrder)
	}
	for _, requiredBefore := range []uint64{0x00088610, 0x0008841C, 0x0008C2C0, 0x0008C040, 0x0008C1C0} {
		foundIdx := -1
		for i, off := range writeOrder {
			if off == requiredBefore {
				foundIdx = i
				break
			}
		}
		if foundIdx == -1 || foundIdx > firstKickIdx {
			t.Errorf("register 0x%06X (idx=%d) must be written before XVE_OVR kick (idx=%d); order=%v", requiredBefore, foundIdx, firstKickIdx, writeOrder)
		}
	}

	t.Run("VSEC_HIERARCHY PrivMasked skips write and reports XVE_PLM_LOCKED", func(t *testing.T) {
		mbus := NewMockHardwareBus()
		setupCMP30HXWithRoot(mbus, bdf, 0x0018)
		mbus.SetMMIO(bar0+0x00088610, 0xBADF5040)
		mbus.SetMMIO(bar0+0x00088084, 0x00453D01)
		mbus.SetMMIO(bar0+0x000880A4, 0x00000002)
		mbus.SetMMIO(bar0+0x0008841C, 0xC0A05500)
		mbus.SetMMIO(bar0+0x0008C2C0, 0x068731B7)
		mbus.SetMMIO(bar0+0x0008C040, 0x00005810)
		mbus.SetMMIO(bar0+0x0008C1C0, 0x00200036)
		vsecWritten := false
		mbus.OnWriteMMIO = func(physAddr uint64, val uint32) {
			if physAddr-bar0 == 0x00088610 {
				vsecWritten = true
			}
			if physAddr-bar0 == 0x00088084 {
				mbus.SetMMIO(physAddr, 0x00453D01)
			}
			if physAddr-bar0 == 0x000880A4 {
				mbus.SetMMIO(physAddr, 0x00000002)
			}
		}
		v, err := newLinkNegotiator(mbus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if vsecWritten {
			t.Errorf("VSEC_HIERARCHY (0x88610) must not be written when PrivMasked")
		}
		if v.StatusContract.ErrorCode != "XVE_PLM_LOCKED" {
			t.Errorf("expected XVE_PLM_LOCKED, got %+v", v.StatusContract)
		}
	})

	t.Run("MSI VBIOS 90.16.58.00.25 RMW preserves non-mask bits and passes evidence check", func(t *testing.T) {
		mbus := NewMockHardwareBus()
		setupCMP30HXWithRoot(mbus, bdf, 0x0018)
		mbus.SetMMIO(bar0+0x00088610, 0x00001001)
		mbus.SetMMIO(bar0+0x0008841C, 0xC0A05511)
		mbus.SetMMIO(bar0+0x0008C2C0, 0x068731B7)
		mbus.SetMMIO(bar0+0x0008C040, 0x80045800)
		mbus.SetMMIO(bar0+0x0008C1C0, 0x00220036)
		mbus.SetMMIO(bar0+0x00088084, 0x00453D01)
		mbus.SetMMIO(bar0+0x000880A4, 0x00000002)
		mbus.OnWriteMMIO = func(physAddr uint64, val uint32) {
			if physAddr-bar0 == 0x00088084 {
				mbus.SetMMIO(physAddr, 0x00453D01)
			}
			if physAddr-bar0 == 0x000880A4 {
				mbus.SetMMIO(physAddr, 0x00000002)
			}
		}
		v, err := newLinkNegotiator(mbus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if v.StatusContract.ErrorCode != "XVE_CAP_LOCKED_GEN1" {
			t.Errorf("expected XVE_CAP_LOCKED_GEN1 (not MMIO_SHADOW_MISMATCH), got %s", v.StatusContract.ErrorCode)
		}
		if got, _ := mbus.ReadMMIO(bar0 + 0x0008841C); got != 0xC0A02D11 {
			t.Errorf("PRIV_MISC_1 MSI RMW mismatch: got 0x%08X, want 0xC0A02D11", got)
		}
		if got, _ := mbus.ReadMMIO(bar0 + 0x0008C040); got != 0x80085800 {
			t.Errorf("LINK_CONFIG_0 MSI RMW mismatch: got 0x%08X, want 0x80085800", got)
		}
	})
}

func TestLinkNegotiator_TU116_ExperimentalXP3G(t *testing.T) {
	xp3gOffsets := []uint64{0x0008E120, 0x0008E110, 0x0008E12C, 0x0008E11C}
	prof, _ := LookupGPUProfile(0x10DE, 0x2189)
	const bdf = uint32(0x0400)
	const bar0 = uint64(0xFA000000)

	setupBase := func(plm uint32) (*MockHardwareBus, *[]uint64) {
		mbus := NewMockHardwareBus()
		setupCMP30HXWithRoot(mbus, bdf, 0x0018)
		mbus.SetMMIO(bar0+0x00088610, 0x00000001)
		mbus.SetMMIO(bar0+0x0008841C, 0xC0A05500)
		mbus.SetMMIO(bar0+0x0008C2C0, 0x068731B7)
		mbus.SetMMIO(bar0+0x0008C040, 0x00005810)
		mbus.SetMMIO(bar0+0x0008C1C0, 0x00200036)
		mbus.SetMMIO(bar0+0x0008E1B0, plm)
		mbus.SetMMIO(bar0+0x00088084, 0x00453D01)
		mbus.SetMMIO(bar0+0x000880A4, 0x00000002)
		var order []uint64
		mbus.OnWriteMMIO = func(physAddr uint64, val uint32) {
			off := physAddr - bar0
			order = append(order, off)
			if off == 0x00088084 {
				mbus.SetMMIO(physAddr, 0x00453D01)
			}
			if off == 0x000880A4 {
				mbus.SetMMIO(physAddr, 0x00000002)
			}
		}
		return mbus, &order
	}

	t.Run("default off never writes XP3G slots even when XP3G_PLM is open", func(t *testing.T) {
		mbus, order := setupBase(0xFFFFFF8F)
		_, err := newLinkNegotiator(mbus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{
			TargetGen: 3, AllowStage2: true, ForceRoot: true, SkipDisplayRestart: true,
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		for _, off := range *order {
			for _, xoff := range xp3gOffsets {
				if off == xoff {
					t.Fatalf("XP3G register 0x%06X written when ExperimentalXP3G=false", xoff)
				}
			}
		}
		if mbus.PnpResetCalled {
			t.Error("30HX PnP reset must remain disabled")
		}
	})

	t.Run("enabled with open XP3G_PLM writes slots 0 and 3 before XVE_OVR", func(t *testing.T) {
		mbus, order := setupBase(0xFFFFFF8F)
		v, err := newLinkNegotiator(mbus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{
			TargetGen: 3, AllowStage2: true, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: true,
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if v.TargetGen != 2 {
			t.Errorf("30HX TargetGen must clamp to 2, got %d", v.TargetGen)
		}
		if mbus.PnpResetCalled {
			t.Error("30HX PnP reset must remain disabled")
		}
		wantVals := map[uint64]uint32{
			0x0008E120: 0,
			0x0008E110: 1,
			0x0008E12C: 0x00200000,
			0x0008E11C: 4,
		}
		for off, want := range wantVals {
			if got, _ := mbus.ReadMMIO(bar0 + off); got != want {
				t.Errorf("XP3G 0x%06X mismatch: got 0x%08X, want 0x%08X", off, got, want)
			}
		}
		var kicks, writes []int
		for i, off := range *order {
			if off == 0x0008872C {
				kicks = append(kicks, i)
			}
			if slices.Contains(xp3gOffsets, off) {
				writes = append(writes, i)
			}
		}
		if len(kicks) != 2 || len(writes) != 4 || writes[0] <= kicks[0] || writes[3] >= kicks[1] {
			t.Fatalf("XP3G must run only before the second XVE_OVR: %x", *order)
		}
		for i, idx := range writes {
			if (*order)[idx] != xp3gOffsets[i] {
				t.Fatalf("unexpected XP3G order: %x", *order)
			}
		}
		if !strings.Contains(v.DiagnosticReport, "XP3G_PLM") {
			t.Errorf("expected XP3G_PLM in DiagnosticReport, got %s", v.DiagnosticReport)
		}
	})

	t.Run("enabled with PrivMasked XP3G_PLM skips writes and returns XVE_PLM_LOCKED", func(t *testing.T) {
		mbus, order := setupBase(0xBADF5040)
		v, err := newLinkNegotiator(mbus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{
			TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: true,
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		for _, off := range *order {
			for _, xoff := range xp3gOffsets {
				if off == xoff {
					t.Fatalf("XP3G 0x%06X must not be written when XP3G_PLM is PrivMasked", xoff)
				}
			}
		}
		if v.StatusContract.ErrorCode != "XVE_PLM_LOCKED" {
			t.Errorf("expected XVE_PLM_LOCKED, got %+v", v.StatusContract)
		}
	})
	const plmAddr = bar0 + 0x8E1B0
	for _, tc := range []struct {
		name                             string
		d0                               uint32
		unlocked, speedGen2, alreadyFast bool
		wantCode                         string
	}{
		{"issue 30", 0xBADF5040, true, true, false, "NONE"},
		{"CAP only", 0, true, true, false, "NONE"},
		{"still locked", 0xBADF5040, false, false, false, "XVE_PLM_LOCKED"},
		{"cap changed but still Gen1", 0xBADF5040, true, false, false, "GEN1_STUCK"},
		{"pass 1 succeeded", 0xBADF5040, false, false, true, "NONE"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			bus, order := setupBase(0xFFFFFF8F)
			bus.SetMMIO(bar0+0x88FE8, tc.d0)
			original := bus.OnWriteMMIO
			writes, pulses := 0, 0
			bus.OnWriteMMIO = func(addr uint64, val uint32) {
				original(addr, val)
				if slices.Contains(xp3gOffsets, addr-bar0) {
					if pulses == 0 {
						t.Fatal("XP3G before first retrain")
					}
					writes++
				}
				if tc.unlocked && writes == 4 && (addr == bar0+0x88084 || addr == bar0+0x880A4) {
					bus.SetMMIO(addr, val)
				}
			}
			bus.OnWritePCIConfig = func(target, reg uint32, data []byte) {
				if target != 0x18 || reg != 0xA0 || len(data) < 2 {
					return
				}
				if data[0]&0x10 != 0 {
					t.Fatal("30HX link disable")
				}
				if data[0]&0x20 != 0 {
					pulses++
					if tc.alreadyFast || (tc.speedGen2 && writes == 4) {
						bus.SetPCIConfig(bdf, 0x8A, 0x1102)
					}
				}
			}
			v, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{
				TargetGen: 3, AllowStage2: true, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: true,
			})
			if err != nil {
				t.Fatal(err)
			}
			if v.Success != (tc.wantCode == "NONE") || v.StatusContract.ErrorCode != tc.wantCode || v.TargetGen != 2 || bus.PnpResetCalled {
				t.Fatalf("success=%v code=%s target=%d reset=%v", v.Success, v.StatusContract.ErrorCode, v.TargetGen, bus.PnpResetCalled)
			}
			if !strings.Contains(v.DiagnosticReport, "pre-write:") || !strings.Contains(v.DiagnosticReport, "post-write:") {
				t.Fatal("missing Pass 1 evidence")
			}
			want := 1
			if tc.alreadyFast {
				want = 0
			}
			if writes != 4*want || strings.Count(v.DiagnosticReport, "post-write-xp3g:") != want {
				t.Fatalf("Pass 2 count, order=%x", *order)
			}
		})
	}
	for _, tc := range []struct {
		name   string
		onRead int
		value  uint32
		err    error
	}{
		{"snapshot invalid", 2, 0xFFFFFFFF, nil},
		{"snapshot error", 2, 0, errors.New("read failed")},
		{"gate masked", 3, 0xBADF5040, nil},
		{"gate closes just before write", 4, 0xBADF5040, nil},
		{"gate invalid", 3, 0xFFFFFFFF, nil},
		{"gate error", 3, 0, errors.New("read failed")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			bus, order := setupBase(0xFFFFFF8F)
			bus.SetMMIO(bar0+0x88FE8, 0xBADF5040)
			reads := 0
			guard := &evidenceReadBus{MockHardwareBus: bus, read: func(addr uint64) error {
				if addr == plmAddr {
					reads++
					if reads >= tc.onRead {
						bus.SetMMIO(addr, tc.value)
						return tc.err
					}
				}
				return nil
			}}
			v, err := newLinkNegotiator(guard, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: true})
			if err != nil {
				t.Fatal(err)
			}
			kicks := 0
			for _, off := range *order {
				if slices.Contains(xp3gOffsets, off) {
					t.Fatalf("XP3G write with closed gate: %x", off)
				}
				if off == 0x8872C {
					kicks++
				}
			}
			if reads < tc.onRead || kicks != 1 || v.StatusContract.ErrorCode != "XVE_PLM_LOCKED" || strings.Contains(v.DiagnosticReport, "post-write-xp3g:") {
				t.Fatalf("reads=%d kicks=%d code=%s", reads, kicks, v.StatusContract.ErrorCode)
			}
		})
	}
	t.Run("XP3G write failed", func(t *testing.T) {
		bus, order := setupBase(0xFFFFFF8F)
		fail := &writeFailBus{MockHardwareBus: bus, failAt: bar0 + 0x8E110}
		v, err := newLinkNegotiator(fail, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: true})
		if err != nil {
			t.Fatal(err)
		}
		if v.Success || v.StatusContract.ErrorCode != "MMIO_UNAVAILABLE" || !strings.Contains(v.DiagnosticReport, "XP3G_CTL0") || slices.Contains(*order, 0x8E12C) {
			t.Fatalf("code=%s writes=%x", v.StatusContract.ErrorCode, *order)
		}
	})
	t.Run("Pass 1 MMIO_UNAVAILABLE skips XP3G", func(t *testing.T) {
		bus, order := setupBase(0xFFFFFF8F)
		fail := &writeFailBus{MockHardwareBus: bus, failAt: bar0 + 0x8841C}
		v, err := newLinkNegotiator(fail, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{
			TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: true,
		})
		if err != nil {
			t.Fatal(err)
		}
		for _, off := range *order {
			if slices.Contains(xp3gOffsets, off) {
				t.Fatalf("XP3G write 0x%06X must not run when Pass 1 fails with MMIO_UNAVAILABLE", off)
			}
		}
		if v.Success || v.TargetGen != 2 || bus.PnpResetCalled || v.StatusContract.ErrorCode != "MMIO_UNAVAILABLE" || strings.Contains(v.DiagnosticReport, "post-write-xp3g:") {
			t.Fatalf("unexpected result: success=%v target=%d reset=%v code=%s report=%s", v.Success, v.TargetGen, bus.PnpResetCalled, v.StatusContract.ErrorCode, v.DiagnosticReport)
		}
	})
	t.Run("Pass 1 retrain failure skips XP3G", func(t *testing.T) {
		bus, order := setupBase(0xFFFFFF8F)
		bus.SetMMIO(bar0+0x88FE8, 0xBADF5040)
		bus.SetPCIConfig(0x18, 0x34, 0) // Root Port thiếu PCIe Capability -> retrainCode = ROOT_PORT_CAP_MISSING
		v, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{
			TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: true,
		})
		if err != nil {
			t.Fatal(err)
		}
		for _, off := range *order {
			if slices.Contains(xp3gOffsets, off) {
				t.Fatalf("XP3G write 0x%06X must not run when Pass 1 retrain fails", off)
			}
		}
		if v.Success || v.TargetGen != 2 || bus.PnpResetCalled || v.StatusContract.ErrorCode != "XVE_PLM_LOCKED" ||
			!strings.Contains(v.DiagnosticReport, "không có PCIe Capability") || strings.Contains(v.DiagnosticReport, "post-write-xp3g:") {
			t.Fatalf("unexpected result: success=%v target=%d reset=%v code=%s report=%s", v.Success, v.TargetGen, bus.PnpResetCalled, v.StatusContract.ErrorCode, v.DiagnosticReport)
		}
	})
	t.Run("snapshot omitting XP3G_PLM is invalid", func(t *testing.T) {
		if xp3gPLMSnapshotValid(nil) {
			t.Error("nil snapshot must be invalid")
		}
		if xp3gPLMSnapshotValid([]MMIORegSnapshot{
			{Offset: 0x00088084, Value: 0x00453D01},
			{Offset: 0x00088FE8, Value: 0xFFFFFF8F},
		}) {
			t.Error("snapshot omitting XP3G_PLM must be invalid")
		}
		if !xp3gPLMSnapshotValid([]MMIORegSnapshot{{Offset: 0x0008E1B0, Value: 0xFFFFFF8F}}) {
			t.Error("valid XP3G_PLM snapshot must be accepted")
		}
		for _, snap := range []MMIORegSnapshot{
			{Offset: 0x0008E1B0, Value: 0xBADF5040, PrivMasked: true},
			{Offset: 0x0008E1B0, Error: "read failed"},
			{Offset: 0x0008E1B0, Value: 0xFFFFFFFF},
		} {
			if xp3gPLMSnapshotValid([]MMIORegSnapshot{snap}) {
				t.Errorf("invalid XP3G_PLM snapshot accepted: %+v", snap)
			}
		}
	})
}

func TestMMIORegWrite_ComputeValue_ZeroAndAllOnesUseFallback(t *testing.T) {
	t.Skip("Giá trị 0 có thể hợp lệ; chưa có bằng chứng để ghi fallback")
	regRMW := MMIORegWrite{
		Offset: 0x8C040, Value: 0x00080000, RMW: true, Mask: 0x000C0000, FallbackValue: 0x80085800,
	}
	for _, raw := range []uint32{0, 0xFFFFFFFF} {
		val := regRMW.ComputeValue(func(offset uint64) (uint32, error) {
			return raw, nil
		})
		if val != 0x80085800 {
			t.Errorf("expected fallback 0x80085800 for raw=0x%08X, got 0x%08X", raw, val)
		}
	}
}

func TestLinkNegotiator_PreservesHASDBitAndPulsesRootPort(t *testing.T) {
	bus := NewMockHardwareBus()
	gpuBDF := uint32(0x0400)  // 04:00.0
	rootBDF := uint32(0x0018) // 00:03.0
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}

	bus.SetPCIConfig(gpuBDF, 0x00, 0x218910DE)
	bus.SetPCICap(gpuBDF, 0x78)
	bus.SetPCIConfig(gpuBDF, 0x78+0x0C, 0x00453D01)
	bus.SetPCIConfig(gpuBDF, 0x78+0x12, 0x00001101) // Gen1 x16
	bus.SetPCIConfig(gpuBDF, 0x78+0x30, 0x00000021) // HASD=1, TLS=1
	bus.SetPCIConfig(gpuBDF, 0x10, 0xFA000000)
	bus.SetMMIO(0xFA000000, 0x168000A1)

	bus.SetPCIConfig(rootBDF, 0x00, 0x2F088086)
	bus.SetPCIConfig(rootBDF, 0x08, 0x06040000)
	bus.SetPCIConfig(rootBDF, 0x18, 0x00040400)
	bus.SetPCICap(rootBDF, 0x90)
	bus.SetPCIConfig(rootBDF, 0x90+0x0C, 0x00000003)
	bus.SetPCIConfig(rootBDF, 0x90+0x10, 0x00000040)
	bus.SetPCIConfig(rootBDF, 0x90+0x30, 0x00000062) // De-emphasis=0x40 + HASD=0x20 + TLS=2

	rootRetrainPulses := 0
	gpuRetrainPulses := 0
	bus.OnWritePCIConfig = func(bdf uint32, reg uint32, data []byte) {
		if len(data) < 1 {
			return
		}
		if bdf == gpuBDF && reg == 0x78+0x10 && (data[0]&0x20) != 0 {
			gpuRetrainPulses++
		}
		if bdf == rootBDF && reg == 0x90+0x10 && (data[0]&0x20) != 0 {
			rootRetrainPulses++
			if rootRetrainPulses == 2 {
				gCtl2, _ := bus.ReadPCIConfig(gpuBDF, 0x78+0x30)
				rCtl2, _ := bus.ReadPCIConfig(rootBDF, 0x90+0x30)
				if (gCtl2&0x3F) == 0x22 && (rCtl2&0x3F) == 0x22 {
					bus.SetPCIConfig(gpuBDF, 0x78+0x12, 0x00001102) // Gen2 x16
				}
			}
		}
	}

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	res, err := negotiator.Negotiate(gpuBDF, prof, rootBDF, 2, false)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !res.Success || res.CurrentSpeed != 2 || res.CurrentWidth != 16 {
		t.Fatalf("expected Gen2 x16 success, got %+v", res)
	}
	if gpuRetrainPulses != 0 {
		t.Errorf("expected 0 Retrain Link pulses on GPU endpoint when Root Port is present, got %d", gpuRetrainPulses)
	}
	if rootRetrainPulses < 2 {
		t.Errorf("expected at least 2 Root Port retrain pulses, got %d", rootRetrainPulses)
	}
	rCtl2, _ := bus.ReadPCIConfig(rootBDF, 0x90+0x30)
	if (rCtl2 & 0xFFFF) != 0x0062 {
		t.Errorf("expected Root LNKCTL2=0x0062 (De-emphasis and HASD preserved, TLS=2), got 0x%04X", rCtl2&0xFFFF)
	}
	gCtl2, _ := bus.ReadPCIConfig(gpuBDF, 0x78+0x30)
	if (gCtl2 & 0xFFFF) != 0x0022 {
		t.Errorf("expected GPU LNKCTL2=0x0022 (HASD preserved, TLS=2), got 0x%04X", gCtl2&0xFFFF)
	}
}

func TestLinkNegotiator_DiagnosticReport_RecordsMMIOFailureOnGen1Stuck(t *testing.T) {
	mock := NewMockHardwareBus()
	gpuBDF := uint32(0x0400)
	mock.SetPCIConfig(gpuBDF, 0x00, 0x218910DE)
	mock.SetPCICap(gpuBDF, 0x78)
	mock.SetPCIConfig(gpuBDF, 0x78+0x0C, 0x00453D01)
	mock.SetPCIConfig(gpuBDF, 0x78+0x12, 0x00001101)
	mock.SetPCIConfig(gpuBDF, 0x78+0x30, 0x00000001)
	mock.SetPCIConfig(gpuBDF, 0x10, 0xFA000000)

	bus := &mmioErrBus{MockHardwareBus: mock, mmioErr: errors.New("ThrottleStop unavailable")}
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}

	// Keep GPU LNKCTL2 stuck at Gen1 even when PCI config write happens
	mock.OnWritePCIConfig = func(bdf uint32, reg uint32, data []byte) {
		if bdf == gpuBDF && reg == 0x78+0x30 {
			mock.SetPCIConfig(gpuBDF, 0x78+0x30, 0x00000001)
		}
	}

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	verdict, err := negotiator.ExecuteNegotiation(gpuBDF, prof, NegotiationOptions{
		TargetGen: 2,
		ForceRoot: true,
	})
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if verdict.Success {
		t.Fatalf("expected failure when stuck at Gen1")
	}
	if verdict.StatusContract.StatusCode != StatusGen1Stuck {
		t.Fatalf("expected StatusGen1Stuck, got %s", verdict.StatusContract.StatusCode)
	}
	if verdict.StatusContract.ErrorCode != "MMIO_UNAVAILABLE" {
		t.Fatalf("expected ErrorCode=MMIO_UNAVAILABLE, got %q", verdict.StatusContract.ErrorCode)
	}
	if !strings.Contains(verdict.DiagnosticReport, "MMIO") || !strings.Contains(verdict.DiagnosticReport, "ThrottleStop unavailable") {
		t.Fatalf("expected DiagnosticReport to contain MMIO error, got %q", verdict.DiagnosticReport)
	}
}

func TestLinkNegotiator_ExecuteNegotiation_FullSuccess(t *testing.T) {
	// Arrange: Link starts at Gen1, negotiates to Gen2 successfully
	bus := NewMockHardwareBus()
	bdf := uint32(0x0100)
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
	}
	bus.SetPCIConfig(bdf, 0x00, 0x218910DE)
	bus.SetPCICap(bdf, 0x40)
	bus.SetPCIConfig(bdf, 0x40+0x0C, 0x00000002) // LNKCAP Gen2
	bus.SetPCIConfig(bdf, 0x40+0x12, 0x00000022) // LNKSTA Gen2 x2
	bus.SetPCIConfig(bdf, 0x10, 0xF6000000)
	bus.SetMMIO(0xF6000000+0x00, 0x17000000)

	negotiator := newLinkNegotiator(bus, func(time.Duration) {})
	opts := NegotiationOptions{
		TargetGen: 2,
	}

	// Act
	verdict, err := negotiator.ExecuteNegotiation(bdf, prof, opts)

	// Assert
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if !verdict.Success {
		t.Fatalf("expected success, got %+v", verdict)
	}
	if verdict.StatusContract.StatusCode != StatusGen2Success {
		t.Fatalf("expected StatusGen2Success, got %v", verdict.StatusContract.StatusCode)
	}
}

// Verify MMIO errors remain visible even after earlier writes have succeeded.
type writeFailBus struct {
	*MockHardwareBus
	failAt uint64
}

func (b *writeFailBus) WriteMMIO(addr uint64, value uint32) error {
	if addr == b.failAt {
		return errors.New("write failed")
	}
	return b.MockHardwareBus.WriteMMIO(addr, value)
}

func TestInjectMMIOReportsShadowWriteFailure(t *testing.T) {
	const bar = uint64(0xFA000000)
	mock := NewMockHardwareBus()
	mock.SetMMIO(bar, 0x168000A1)
	bus := &writeFailBus{MockHardwareBus: mock, failAt: bar + 0x000880A4}
	err := newLinkNegotiator(bus, func(time.Duration) {}).injectMMIOShadowRegisters(bar, GPUProfile{DeviceID: 0x2189, Family: "TU116"}, 2)
	if err == nil || !strings.Contains(err.Error(), "write failed") {
		t.Fatalf("expected MMIO write error, got %v", err)
	}
}

func TestPollRetrainWaitsForLinkTraining(t *testing.T) {
	bus := NewMockHardwareBus()
	const gpu, root, cap = uint32(0x400), uint32(0x18), uint32(0x90)
	bus.SetPCICap(gpu, 0x78)
	bus.SetPCICap(root, cap)
	bus.SetPCIConfig(root, cap+0x10, 0x08000000) // Link Status bit 11, in the upper half of the aligned DWORD
	pulses := 0
	bus.OnWritePCIConfig = func(bdf, reg uint32, data []byte) {
		if bdf == root && reg == cap+0x10 && len(data) > 0 && data[0]&0x20 != 0 {
			pulses++
		}
	}
	n := newLinkNegotiator(bus, func(time.Duration) {})
	n.pollRetrain(gpu, root, 0x78, 2)
	if pulses != 0 {
		t.Fatalf("retrained while link training was active: %d pulses", pulses)
	}
}

func TestCMP30HXTargetTLSAloneDoesNotProveGen2(t *testing.T) {
	bus := NewMockHardwareBus()
	const gpu = uint32(0x400)
	bus.SetPCICap(gpu, 0x78)
	bus.SetPCIConfig(gpu, 0x78+0x12, 0x1101)
	bus.SetPCIConfig(gpu, 0x78+0x30, 1)
	bus.SetPCIConfig(gpu, 0x10, 0xFA000000)
	bus.SetMMIO(0xFA000000, 0x168000A1)
	res, err := newLinkNegotiator(bus, func(time.Duration) {}).Negotiate(gpu, GPUProfile{DeviceID: 0x2189, Family: "TU116", MaxSupportedGen: 2}, 0xFFFFFFFF, 2, false)
	if err != nil {
		t.Fatal(err)
	}
	if res.Success || res.TargetTLS != 2 {
		t.Fatalf("TLS alone must not prove Gen2: %+v", res)
	}
}

type alignedPCIBus struct{ *MockHardwareBus }

func (b *alignedPCIBus) ReadPCIConfig(bdf, reg uint32) (uint32, error) {
	if reg&3 != 0 {
		return 0, errors.New("unaligned PCI DWORD")
	}
	return b.MockHardwareBus.ReadPCIConfig(bdf, reg)
}
func TestTrainingStatusUsesAlignedPCIRead(t *testing.T) {
	bus := &alignedPCIBus{NewMockHardwareBus()}
	n := newLinkNegotiator(bus, func(time.Duration) {})
	if !n.waitLinkTrainingClear(0x18, 0x90) {
		t.Fatal("should read aligned link status and detect training complete")
	}
}

func TestFindRootPortWithBus_NestedBridgeAndNonZeroRoot(t *testing.T) {
	t.Run("nested PCIe switch bridge", func(t *testing.T) {
		bus := NewMockHardwareBus()
		upstream := uint32(0x0018) // 00:03.0
		bus.SetPCIConfig(upstream, 0x00, 0x2F088086)
		bus.SetPCIConfig(upstream, 0x08, 0x06040000)
		bus.SetPCIConfig(upstream, 0x18, 0x00050200) // Pri=0, Sec=2, Sub=5

		downstream := uint32(0x0220) // 02:04.0
		bus.SetPCIConfig(downstream, 0x00, 0x872410B5)
		bus.SetPCIConfig(downstream, 0x08, 0x06040000)
		bus.SetPCIConfig(downstream, 0x18, 0x00040402) // Pri=2, Sec=4, Sub=4

		if got := FindRootPortWithBus(bus, 4); got != downstream {
			t.Fatalf("FindRootPortWithBus(4) = 0x%05X, want 0x%05X", got, downstream)
		}
	})

	t.Run("non-zero root bus (dual socket)", func(t *testing.T) {
		bus := NewMockHardwareBus()
		root := uint32(0x8018) // 80:03.0
		bus.SetPCIConfig(root, 0x00, 0x2F088086)
		bus.SetPCIConfig(root, 0x08, 0x06040000)
		bus.SetPCIConfig(root, 0x18, 0x00818180) // Pri=0x80, Sec=0x81, Sub=0x81

		if got := FindRootPortWithBus(bus, 0x81); got != root {
			t.Fatalf("FindRootPortWithBus(0x81) = 0x%05X, want 0x%05X", got, root)
		}
	})

	t.Run("bridge cycle terminates safely", func(t *testing.T) {
		bus := NewMockHardwareBus()
		b0 := uint32(0x0008) // 00:01.0: Pri=0, Sec=2, Sub=10
		bus.SetPCIConfig(b0, 0x00, 0x2F028086)
		bus.SetPCIConfig(b0, 0x08, 0x06040000)
		bus.SetPCIConfig(b0, 0x18, 0x000A0200)

		b2 := uint32(0x0200) // 02:00.0: Pri=2, Sec=3, Sub=10
		bus.SetPCIConfig(b2, 0x00, 0x872410B5)
		bus.SetPCIConfig(b2, 0x08, 0x06040000)
		bus.SetPCIConfig(b2, 0x18, 0x000A0302)

		b3 := uint32(0x0300) // 03:00.0: cycle back to Sec=2
		bus.SetPCIConfig(b3, 0x00, 0x872410B5)
		bus.SetPCIConfig(b3, 0x08, 0x06040000)
		bus.SetPCIConfig(b3, 0x18, 0x000A0203)

		if got := FindRootPortWithBus(bus, 9); got != 0xFFFFFFFF {
			t.Fatalf("FindRootPortWithBus(9) = 0x%05X, want 0xFFFFFFFF", got)
		}
	})
}

type pciErrInjectBus struct {
	*MockHardwareBus
	readErrBDF  uint32
	readErrReg  uint32
	writeErrBDF uint32
	writeErrReg uint32
}

func (b *pciErrInjectBus) ReadPCIConfig(bdf, reg uint32) (uint32, error) {
	if b.readErrReg != 0 && bdf == b.readErrBDF && reg == b.readErrReg {
		return 0, errors.New("injected PCI read error")
	}
	return b.MockHardwareBus.ReadPCIConfig(bdf, reg)
}

func (b *pciErrInjectBus) WritePCIConfig(bdf, reg uint32, data []byte) error {
	if b.writeErrReg != 0 && bdf == b.writeErrBDF && reg == b.writeErrReg {
		return errors.New("injected PCI write error")
	}
	return b.MockHardwareBus.WritePCIConfig(bdf, reg, data)
}

func setupCMP30HXWithRoot(mock *MockHardwareBus, gpuBDF, rootBDF uint32) {
	mock.SetPCIConfig(gpuBDF, 0x00, 0x218910DE)
	mock.SetPCICap(gpuBDF, 0x78)
	mock.SetPCIConfig(gpuBDF, 0x78+0x0C, 0x00453D01)
	mock.SetPCIConfig(gpuBDF, 0x78+0x12, 0x00001101) // Gen1 x16
	mock.SetPCIConfig(gpuBDF, 0x78+0x30, 0x00000021) // TLS=1
	mock.SetPCIConfig(gpuBDF, 0x10, 0xFA000000)
	mock.SetMMIO(0xFA000000, 0x168000A1)

	if rootBDF != 0xFFFFFFFF {
		gpuBus := (gpuBDF >> 8) & 0xFF
		mock.SetPCIConfig(rootBDF, 0x00, 0x2F088086)
		mock.SetPCIConfig(rootBDF, 0x08, 0x06040000)
		mock.SetPCIConfig(rootBDF, 0x18, (gpuBus<<16)|(gpuBus<<8))
		mock.SetPCICap(rootBDF, 0x90)
		mock.SetPCIConfig(rootBDF, 0x90+0x0C, 0x00000003)
		mock.SetPCIConfig(rootBDF, 0x90+0x30, 0x00000022)
	}
}

func TestLinkNegotiator_SetTLS_RecordsReadAndWriteErrors(t *testing.T) {
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}
	const gpuBDF = uint32(0x0400)
	const rootBDF = uint32(0x0018)

	t.Run("write error on GPU LNKCTL2", func(t *testing.T) {
		mock := NewMockHardwareBus()
		setupCMP30HXWithRoot(mock, gpuBDF, rootBDF)
		bus := &pciErrInjectBus{MockHardwareBus: mock, writeErrBDF: gpuBDF, writeErrReg: 0x78 + 0x30}

		verdict, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(gpuBDF, prof, NegotiationOptions{
			TargetGen: 2,
			ForceRoot: true,
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if verdict.Success {
			t.Fatal("expected failure when LNKCTL2 write fails")
		}
		if verdict.StatusContract.StatusCode != StatusGen1Stuck {
			t.Fatalf("expected StatusGen1Stuck, got %s", verdict.StatusContract.StatusCode)
		}
		if verdict.StatusContract.ErrorCode != "LNKCTL2_WRITE_FAILED" {
			t.Fatalf("expected ErrorCode=LNKCTL2_WRITE_FAILED, got %q", verdict.StatusContract.ErrorCode)
		}
		if !strings.Contains(verdict.DiagnosticReport, "LNKCTL2") || !strings.Contains(verdict.DiagnosticReport, "injected PCI write error") {
			t.Fatalf("expected DiagnosticReport to include LNKCTL2 write error, got %q", verdict.DiagnosticReport)
		}
	})

	t.Run("read error on GPU LNKCTL2", func(t *testing.T) {
		mock := NewMockHardwareBus()
		setupCMP30HXWithRoot(mock, gpuBDF, rootBDF)
		bus := &pciErrInjectBus{MockHardwareBus: mock, readErrBDF: gpuBDF, readErrReg: 0x78 + 0x30}

		verdict, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(gpuBDF, prof, NegotiationOptions{
			TargetGen: 2,
			ForceRoot: true,
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if verdict.Success {
			t.Fatal("expected failure when LNKCTL2 read fails")
		}
		if verdict.StatusContract.StatusCode != StatusGen1Stuck {
			t.Fatalf("expected StatusGen1Stuck, got %s", verdict.StatusContract.StatusCode)
		}
		if verdict.StatusContract.ErrorCode != "LNKCTL2_WRITE_FAILED" {
			t.Fatalf("expected ErrorCode=LNKCTL2_WRITE_FAILED, got %q", verdict.StatusContract.ErrorCode)
		}
		if !strings.Contains(verdict.DiagnosticReport, "LNKCTL2") || !strings.Contains(verdict.DiagnosticReport, "injected PCI read error") {
			t.Fatalf("expected DiagnosticReport to include LNKCTL2 read error, got %q", verdict.DiagnosticReport)
		}
	})
}

func TestLinkNegotiator_DiagnosticReport_RecordsMissingRootPort(t *testing.T) {
	mock := NewMockHardwareBus()
	const gpuBDF = uint32(0x0400)
	setupCMP30HXWithRoot(mock, gpuBDF, 0xFFFFFFFF)
	mock.OnWritePCIConfig = func(bdf uint32, reg uint32, data []byte) {
		if bdf == gpuBDF && reg == 0x78+0x30 {
			mock.SetPCIConfig(gpuBDF, 0x78+0x30, 0x00000001)
		}
	}
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}

	verdict, err := newLinkNegotiator(mock, func(time.Duration) {}).ExecuteNegotiation(gpuBDF, prof, NegotiationOptions{
		TargetGen: 2,
		ForceRoot: true,
	})
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if verdict.Success || verdict.StatusContract.StatusCode != StatusGen1Stuck {
		t.Fatalf("expected StatusGen1Stuck, got %+v", verdict)
	}
	if verdict.StatusContract.ErrorCode != "ROOT_PORT_NOT_FOUND" {
		t.Fatalf("expected ErrorCode=ROOT_PORT_NOT_FOUND, got %q", verdict.StatusContract.ErrorCode)
	}
	if !strings.Contains(verdict.DiagnosticReport, "Root Port") || !strings.Contains(verdict.DiagnosticReport, "04") {
		t.Fatalf("expected DiagnosticReport to describe missing Root Port for bus 04, got %q", verdict.DiagnosticReport)
	}
}

func TestLinkNegotiator_DiagnosticReport_RecordsRetrainFailure(t *testing.T) {
	prof := GPUProfile{
		VendorID:        0x10DE,
		DeviceID:        0x2189,
		Name:            "CMP 30HX",
		Family:          "TU116",
		MaxSupportedGen: 2,
		RequiresMMIO:    true,
	}
	const gpuBDF = uint32(0x0400)
	const rootBDF = uint32(0x0018)

	t.Run("root port link training stuck", func(t *testing.T) {
		mock := NewMockHardwareBus()
		setupCMP30HXWithRoot(mock, gpuBDF, rootBDF)
		mock.SetPCIConfig(rootBDF, 0x90+0x10, 0x08000000) // Link Training bit stuck

		verdict, err := newLinkNegotiator(mock, func(time.Duration) {}).ExecuteNegotiation(gpuBDF, prof, NegotiationOptions{
			TargetGen: 2,
			ForceRoot: true,
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if verdict.Success || verdict.StatusContract.ErrorCode != "RETRAIN_FAILED" {
			t.Fatalf("expected RETRAIN_FAILED, got success=%v code=%q diag=%q", verdict.Success, verdict.StatusContract.ErrorCode, verdict.DiagnosticReport)
		}
		if !strings.Contains(verdict.DiagnosticReport, "Link Training") {
			t.Fatalf("expected DiagnosticReport to mention Link Training stuck, got %q", verdict.DiagnosticReport)
		}
	})

	t.Run("root port retrain pulse write fails", func(t *testing.T) {
		mock := NewMockHardwareBus()
		setupCMP30HXWithRoot(mock, gpuBDF, rootBDF)
		bus := &pciErrInjectBus{MockHardwareBus: mock, writeErrBDF: rootBDF, writeErrReg: 0x90 + 0x10}

		verdict, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(gpuBDF, prof, NegotiationOptions{
			TargetGen: 2,
			ForceRoot: true,
		})
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if verdict.Success || verdict.StatusContract.ErrorCode != "RETRAIN_FAILED" {
			t.Fatalf("expected RETRAIN_FAILED, got success=%v code=%q diag=%q", verdict.Success, verdict.StatusContract.ErrorCode, verdict.DiagnosticReport)
		}
		if !strings.Contains(verdict.DiagnosticReport, "retrain") {
			t.Fatalf("expected DiagnosticReport to mention retrain pulse failure, got %q", verdict.DiagnosticReport)
		}
	})
}

func TestLinkNegotiator_ResolveBAR0_64BitAddress(t *testing.T) {
	mock := NewMockHardwareBus()
	const gpuBDF = uint32(0x0400)
	mock.SetPCIConfig(gpuBDF, 0x10, 0xFA000004) // 64-bit BAR0 (bits [2:1] == 10b)
	mock.SetPCIConfig(gpuBDF, 0x14, 0x00000001)

	got, err := newLinkNegotiator(mock, func(time.Duration) {}).resolveBAR0(gpuBDF)
	if err != nil {
		t.Fatalf("resolveBAR0 returned unexpected error: %v", err)
	}
	const want = uint64(0x00000001FA000000)
	if got != want {
		t.Fatalf("resolveBAR0() = 0x%016X, want 0x%016X", got, want)
	}
}

func TestLinkNegotiator_ResolveBAR0_Validation(t *testing.T) {
	for _, tc := range []struct {
		name      string
		low, high uint32
		want      uint64
	}{
		{"I/O BAR", 0xF5000001, 0, 0},
		{"obsolete memory type", 0xF5000002, 0, 0},
		{"reserved memory type", 0xF5000006, 0, 0},
		{"zero address", 0, 0, 0},
		{"all ones", 0xFFFFFFFF, 0, 0},
		{"64-bit all ones high", 0xF5000004, 0xFFFFFFFF, 0},
		{"64-bit zero low address", 4, 1, 0x100000000},
		{"32-bit prefetchable", 0xF5000008, 0, 0xF5000000},
	} {
		t.Run(tc.name, func(t *testing.T) {
			mock := NewMockHardwareBus()
			mock.SetPCIConfig(0x100, 0x10, tc.low)
			mock.SetPCIConfig(0x100, 0x14, tc.high)
			bus := &diagnosticsBus{HardwareBus: mock}
			got, err := NewLinkNegotiator(bus).resolveBAR0(0x100)
			if tc.want == 0 {
				if !errors.Is(err, ErrInvalidBAR0) || got != 0 {
					t.Fatalf("BAR0 không hợp lệ được chấp nhận: got=%#x err=%v", got, err)
				}
			} else if err != nil || got != tc.want {
				t.Fatalf("BAR0=%#x err=%v, want=%#x", got, err, tc.want)
			}
			if bus.writes != 0 {
				t.Fatal("resolveBAR0 có tác động ghi/reset/restart")
			}
		})
	}
}

func TestLinkNegotiator_DiagnosticReport_DetectsXVECapLockedGen1(t *testing.T) {
	for _, tc := range []struct {
		name      string
		cap2, plm uint32
		want      string
	}{
		{"capability Gen1", 2, 0, "XVE_CAP_LOCKED_GEN1"}, {"masked PLM", 2, 0xBADF5040, "XVE_PLM_LOCKED"}, {"invalid capability", 0xFFFFFFFF, 0, "MMIO_UNAVAILABLE"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			mock := NewMockHardwareBus()
			const gpu, root = uint32(0x100), uint32(8)
			const bar = uint64(0xFA000000)
			setupCMP30HXWithRoot(mock, gpu, root)
			mock.SetMMIO(bar+0x88084, 0x00453D01)
			mock.SetMMIO(bar+0x880A4, tc.cap2)
			mock.SetMMIO(bar+0x88610, 0x1001)
			mock.SetMMIO(bar+0x88FE8, tc.plm)
			mock.SetMMIO(bar+0x8841C, 0xC0A05500)
			mock.OnWriteMMIO = func(addr uint64, val uint32) {
				if addr == bar+0x88084 {
					mock.SetMMIO(addr, 0x00453D01)
				}
				if addr == bar+0x880A4 {
					mock.SetMMIO(addr, tc.cap2)
				}
			}
			mock.OnWritePCIConfig = func(bdf, reg uint32, data []byte) {
				if bdf == gpu && reg == 0x78+0x30 {
					mock.SetPCIConfig(gpu, reg, 1)
				}
				if bdf == root && reg == 0x90+0x10 && len(data) >= 2 && data[0]&0x10 != 0 {
					t.Error("30HX link-disable")
				}
			}
			prof, _ := LookupGPUProfile(0x10DE, 0x2189)
			verdict, err := newLinkNegotiator(mock, func(time.Duration) {}).ExecuteNegotiation(gpu, prof, NegotiationOptions{TargetGen: 3, AllowStage2: true, SkipDisplayRestart: true})
			if err != nil {
				t.Fatal(err)
			}
			if verdict.Success || verdict.TargetGen != 2 || verdict.StatusContract.StatusCode != StatusGen1Stuck || verdict.StatusContract.ErrorCode != tc.want {
				t.Fatalf("unexpected verdict %+v", verdict)
			}
			for _, want := range []string{"pre-write", "post-write", "LNKCAP", "0x00453D01", "LNKCAP2", "VSEC_HIERARCHY", "XVE_D0_PLM", "0xC0A05500"} {
				if !strings.Contains(verdict.DiagnosticReport, want) {
					t.Errorf("missing %q in %s", want, verdict.DiagnosticReport)
				}
			}
			if mock.PnpResetCalled {
				t.Error("30HX PnP reset")
			}
		})
	}
}

func TestTU116EvidenceDoesNotMisclassifyOrHideBaseline(t *testing.T) {
	for _, tc := range []struct {
		name                         string
		badCap                       uint32
		badShadow, readFail, success bool
		want                         string
	}{
		{"zero cap", 0, false, false, false, "MMIO_UNAVAILABLE"},
		{"masked cap", 0xBADF5040, false, false, false, "MMIO_UNAVAILABLE"},
		{"shadow mismatch", 2, true, false, false, "MMIO_SHADOW_MISMATCH"},
		{"read error", 2, false, true, false, "MMIO_UNAVAILABLE"},
		{"late success", 2, false, false, true, "NONE"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			mock := NewMockHardwareBus()
			const gpu, root = uint32(0x100), uint32(8)
			const bar = uint64(0xFA000000)
			setupCMP30HXWithRoot(mock, gpu, root)
			mock.SetMMIO(bar+0x88084, 0x00453D01)
			mock.SetMMIO(bar+0x880A4, tc.badCap)
			mock.SetMMIO(bar+0x8841C, 0xC0A05500)
			readsBefore := map[uint64]bool{}
			written := false
			mock.OnWriteMMIO = func(addr uint64, val uint32) {
				if !written {
					for _, reg := range tu116EvidenceRegisters {
						if !readsBefore[bar+reg.Offset] {
							t.Errorf("baseline missing before first write: %s", reg.Name)
						}
					}
				}
				written = true
				if addr == bar+0x88084 {
					mock.SetMMIO(addr, 0x00453D01)
				}
				if addr == bar+0x880A4 {
					mock.SetMMIO(addr, tc.badCap)
				}
				if tc.badShadow && addr == bar+0x8C040 {
					mock.SetMMIO(addr, 7)
				}
			}
			mock.OnWritePCIConfig = func(bdf, reg uint32, data []byte) {
				if tc.success && bdf == root && reg == 0x90+0x10 {
					mock.SetPCIConfig(gpu, 0x78+0x12, 0x1102)
				}
			}
			bus := &evidenceReadBus{MockHardwareBus: mock, read: func(addr uint64) error {
				if !written {
					readsBefore[addr] = true
				}
				if tc.readFail && written && addr == bar+0x8C040 {
					return errors.New("partial MMIO")
				}
				return nil
			}}
			prof, _ := LookupGPUProfile(0x10DE, 0x2189)
			v, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(gpu, prof, NegotiationOptions{TargetGen: 2, SkipDisplayRestart: true})
			if err != nil {
				t.Fatal(err)
			}
			if v.StatusContract.ErrorCode != tc.want || v.Success != tc.success {
				t.Fatalf("unexpected %+v", v)
			}
			if !strings.Contains(v.DiagnosticReport, "0xC0A05500") || !strings.Contains(v.DiagnosticReport, "post-write") {
				t.Fatal("baseline lost")
			}
		})
	}
}

type evidenceReadBus struct {
	*MockHardwareBus
	read func(uint64) error
}

func (b *evidenceReadBus) ReadMMIO(addr uint64) (uint32, error) {
	if err := b.read(addr); err != nil {
		return 0, err
	}
	return b.MockHardwareBus.ReadMMIO(addr)
}

func TestNegotiateTU116FamilyClampsDirectEntryPoint(t *testing.T) {
	mock := NewMockHardwareBus()
	const gpu, root = uint32(0x100), uint32(8)
	setupCMP30HXWithRoot(mock, gpu, root)
	profile := GPUProfile{VendorID: 0x10DE, DeviceID: 0x9999, Family: "TU116", MaxSupportedGen: 3}
	mock.OnWritePCIConfig = func(bdf, reg uint32, data []byte) {
		if bdf == root && reg == 0x90+0x10 && len(data) >= 2 && data[0]&0x10 != 0 {
			t.Error("TU116 link-disable")
		}
	}
	got, err := newLinkNegotiator(mock, func(time.Duration) {}).Negotiate(gpu, profile, root, 3, true)
	if err != nil {
		t.Fatal(err)
	}
	if got.TargetGen != 2 || got.Stage2Triggered || mock.PnpResetCalled {
		t.Fatalf("TU116 guard failed: %+v reset=%v", got, mock.PnpResetCalled)
	}
}

func TestTU116Gen1WithOpenCapabilitiesHasGenericError(t *testing.T) {
	mock := NewMockHardwareBus()
	const gpu, root = uint32(0x100), uint32(8)
	setupCMP30HXWithRoot(mock, gpu, root)
	profile, ok := LookupGPUProfile(0x10DE, 0x2189)
	if !ok {
		t.Fatal("thiếu profile CMP 30HX")
	}
	verdict, err := newLinkNegotiator(mock, func(time.Duration) {}).ExecuteNegotiation(gpu, profile, NegotiationOptions{TargetGen: 2, SkipDisplayRestart: true})
	if err != nil {
		t.Fatal(err)
	}
	if verdict.Success || verdict.StatusContract.StatusCode != StatusGen1Stuck || verdict.StatusContract.ErrorCode != "GEN1_STUCK" {
		t.Fatalf("thất bại chưa rõ nguyên nhân phải có mã GEN1_STUCK: %+v", verdict)
	}
	if !strings.Contains(verdict.DiagnosticReport, "post-write") || strings.Contains(verdict.DiagnosticReport, "MMIO_UNAVAILABLE") {
		t.Fatalf("bằng chứng quan sát bị mất hoặc quy nhầm lỗi: %s", verdict.DiagnosticReport)
	}
}

func TestLinkNegotiator_TU116_PrivMaskedPLM_DoesNotMaskLaterRootPortError(t *testing.T) {
	for _, tc := range []struct {
		name     string
		offset   uint64
		readFail bool
	}{
		{"PLM private mask", 0x88FE8, false},
		{"VSEC private mask", 0x88610, false},
		{"PLM read error", 0x88FE8, true},
		{"VSEC read error", 0x88610, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			mock := NewMockHardwareBus()
			const gpu = uint32(0x100)
			const bar = uint64(0xFA000000)
			setupCMP30HXWithRoot(mock, gpu, 0xFFFFFFFF)
			mock.SetMMIO(bar+0x88084, 0x00453D02)
			mock.SetMMIO(bar+0x880A4, 6)
			mock.SetMMIO(bar+tc.offset, 0xBADF5040)
			mock.OnWriteMMIO = func(addr uint64, val uint32) {
				if addr == bar+0x88084 {
					mock.SetMMIO(addr, 0x00453D02)
				}
				if addr == bar+0x880A4 {
					mock.SetMMIO(addr, 6)
				}
			}
			mock.OnWritePCIConfig = func(bdf, reg uint32, data []byte) {
				if bdf == gpu && reg == 0x78+0x30 {
					mock.SetPCIConfig(gpu, reg, 1)
				}
			}
			bus := &evidenceReadBus{MockHardwareBus: mock, read: func(addr uint64) error {
				if tc.readFail && addr == bar+tc.offset {
					return errors.New("partial MMIO")
				}
				return nil
			}}
			prof, _ := LookupGPUProfile(0x10DE, 0x2189)
			v, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(gpu, prof, NegotiationOptions{TargetGen: 2, ForceRoot: true})
			if err != nil {
				t.Fatal(err)
			}
			if v.Success || v.StatusContract.StatusCode != StatusGen1Stuck || v.StatusContract.ErrorCode != "ROOT_PORT_NOT_FOUND" {
				t.Errorf("unexpected verdict %+v", v)
			}
			evidence := "0xBADF5040"
			if tc.readFail {
				evidence = "partial MMIO"
			}
			for _, want := range []string{"pre-write:", "post-write:", evidence} {
				if !strings.Contains(v.DiagnosticReport, want) {
					t.Errorf("missing %q in %s", want, v.DiagnosticReport)
				}
			}
			if mock.PnpResetCalled {
				t.Error("30HX PnP reset")
			}
		})
	}
	t.Run("invalid caps precede private evidence", func(t *testing.T) {
		for _, offset := range []uint64{0x88084, 0x880A4} {
			for _, bad := range []MMIORegSnapshot{
				{Value: 0xFFFFFFFF}, {Value: 0}, {Value: 2, Error: "partial MMIO"}, {Value: 0xBADF5040, PrivMasked: true},
			} {
				after := []MMIORegSnapshot{{Offset: 0x88FE8, Value: 0xBADF5040, PrivMasked: true}, {Offset: 0x88084, Value: 0x00453D02}, {Offset: 0x880A4, Value: 2}}
				for _, reg := range TU116ShadowSequence {
					after = append(after, MMIORegSnapshot{Offset: reg.Offset, Value: reg.Value})
				}
				bad.Offset = offset
				after = append(after, bad)
				if got := tu116EvidenceCode(after, 2, false); got != "MMIO_UNAVAILABLE" {
					t.Errorf("offset %#x, %+v: got %s", offset, bad, got)
				}
			}
		}
	})
}

func TestLinkNegotiator_CanRetryXP3G_Eligibility(t *testing.T) {
	prof30, _ := LookupGPUProfile(0x10DE, 0x2189)
	prof40, _ := LookupGPUProfile(0x10DE, 0x1F0B)
	const bdf = uint32(0x0400)
	const bar0 = uint64(0xFA000000)

	setup := func(is30 bool, d0, plm uint32, gen2Speed bool, failTLS, noRoot bool) *MockHardwareBus {
		mbus := NewMockHardwareBus()
		rootBDF := uint32(0x0018)
		if noRoot {
			rootBDF = 0xFFFFFFFF
		}
		if is30 {
			setupCMP30HXWithRoot(mbus, bdf, rootBDF)
		} else {
			mbus.SetPCIConfig(bdf, 0, 0x1F0B10DE)
			mbus.SetPCICap(bdf, 0x78)
			mbus.SetPCIConfig(bdf, 0x78+0x0C, 0x00453D01)
			mbus.SetPCIConfig(bdf, 0x78+0x12, 0x00001101)
			mbus.SetPCIConfig(bdf, 0x78+0x30, 0x00000021)
			mbus.SetPCIConfig(bdf, 0x10, uint32(bar0))
			mbus.SetMMIO(bar0, 0x166000A1)
			if rootBDF != 0xFFFFFFFF {
				mbus.SetPCIConfig(rootBDF, 0, 0x3EC28086)
				mbus.SetPCIConfig(rootBDF, 0x0E, 0x00010000)
				mbus.SetPCIConfig(rootBDF, 0x18, 0x00040400)
				mbus.SetPCICap(rootBDF, 0x40)
				mbus.SetPCIConfig(rootBDF, 0x40+0x02, 0x00420010)
				mbus.SetPCIConfig(rootBDF, 0x40+0x0C, 0x00453D03)
				mbus.SetPCIConfig(rootBDF, 0x40+0x10, 0x00000000)
				mbus.SetPCIConfig(rootBDF, 0x40+0x30, 0x00000002)
			}
		}
		mbus.SetMMIO(bar0+0x00088610, 0x00000001)
		mbus.SetMMIO(bar0+0x0008841C, 0xC0A05500)
		mbus.SetMMIO(bar0+0x0008C2C0, 0x068731B7)
		mbus.SetMMIO(bar0+0x0008C040, 0x00005810)
		mbus.SetMMIO(bar0+0x0008C1C0, 0x00200036)
		mbus.SetMMIO(bar0+0x00088FE8, d0)
		mbus.SetMMIO(bar0+0x0008E1B0, plm)
		mbus.SetMMIO(bar0+0x00088084, 0x00453D01)
		mbus.SetMMIO(bar0+0x000880A4, 0x00000002)
		if gen2Speed {
			mbus.SetPCIConfig(bdf, 0x78+0x12, 0x00001102)
		}
		mbus.OnWriteMMIO = func(addr uint64, val uint32) {
			if addr == bar0+0x00088084 {
				mbus.SetMMIO(addr, 0x00453D01)
			}
			if addr == bar0+0x000880A4 {
				mbus.SetMMIO(addr, 0x00000002)
			}
		}
		if failTLS {
			mbus.OnWritePCIConfig = func(target, reg uint32, data []byte) {
				if target == bdf && reg == 0x78+0x30 {
					mbus.SetPCIConfig(bdf, reg, 0x00000001)
				}
			}
		}
		return mbus
	}

	cases := []struct {
		name      string
		is30      bool
		expXP3G   bool
		d0, plm   uint32
		gen2Speed bool
		failTLS   bool
		noRoot    bool
		want      bool
	}{
		{"30HX XVE_PLM_LOCKED open XP3G_PLM", true, false, 0xBADF5040, 0xFFFFFF8F, false, false, false, true},
		{"30HX XVE_CAP_LOCKED_GEN1 open XP3G_PLM", true, false, 0x00000000, 0xFFFFFF8F, false, false, false, true},
		{"30HX expXP3G already tried", true, true, 0xBADF5040, 0xFFFFFF8F, false, false, false, false},
		{"30HX XP3G_PLM PrivMasked", true, false, 0xBADF5040, 0xBADF5040, false, false, false, false},
		{"30HX XP3G_PLM all-ones", true, false, 0xBADF5040, 0xFFFFFFFF, false, false, false, false},
		{"30HX TLS write mismatch", true, false, 0xBADF5040, 0xFFFFFF8F, false, true, false, false},
		{"30HX missing root port", true, false, 0xBADF5040, 0xFFFFFF8F, false, false, true, false},
		{"30HX Gen2 already reached", true, false, 0xBADF5040, 0xFFFFFF8F, true, false, false, false},
		{"40HX never eligible", false, false, 0xBADF5040, 0xFFFFFF8F, false, false, false, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			prof := prof30
			if !tc.is30 {
				prof = prof40
			}
			var bus HardwareBus = setup(tc.is30, tc.d0, tc.plm, tc.gen2Speed, false, tc.noRoot)
			if tc.failTLS {
				mock := setup(tc.is30, tc.d0, tc.plm, tc.gen2Speed, false, tc.noRoot)
				bus = &failTLSWriteBus{MockHardwareBus: mock, failBDF: bdf}
			}
			v, err := newLinkNegotiator(bus, func(time.Duration) {}).ExecuteNegotiation(bdf, prof, NegotiationOptions{
				TargetGen: 2, ForceRoot: true, SkipDisplayRestart: true, ExperimentalXP3G: tc.expXP3G,
			})
			if err != nil {
				t.Fatalf("unexpected error: %v", err)
			}
			if v.CanRetryXP3G != tc.want {
				t.Fatalf("CanRetryXP3G=%v, want %v (status=%+v)", v.CanRetryXP3G, tc.want, v.StatusContract)
			}
		})
	}
}

type failTLSWriteBus struct {
	*MockHardwareBus
	failBDF uint32
}

func (b *failTLSWriteBus) WritePCIConfig(bdf, offset uint32, data []byte) error {
	if bdf == b.failBDF && offset == 0x78+0x30 {
		return errors.New("mock LNKCTL2 write error")
	}
	return b.MockHardwareBus.WritePCIConfig(bdf, offset, data)
}
