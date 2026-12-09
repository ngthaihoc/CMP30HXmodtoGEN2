package main

import (
	"testing"

	hxcore "40hxcore"
)

func TestResetPnpWithBusUsesDetected40HXBDF(t *testing.T) {
	const gpuBDF = uint32(0x0113) // 01:02.3
	bus := hxcore.NewMockHardwareBus()
	bus.SetPCIConfig(gpuBDF, 0x00, 0x1F0B10DE)
	var resetBDF uint32
	bus.OnPnpReset = func(bdf uint32) bool {
		resetBDF = bdf
		return true
	}

	if err := resetPnpWithBus(bus); err != nil {
		t.Fatalf("resetPnpWithBus: %v", err)
	}
	if resetBDF != gpuBDF {
		t.Fatalf("PnP reset BDF = %#x, want %#x", resetBDF, gpuBDF)
	}
}

func TestResetPnpWithBusReportsResetFailure(t *testing.T) {
	bus := hxcore.NewMockHardwareBus()
	bus.SetPCIConfig(0x0100, 0x00, 0x1F0B10DE)
	bus.OnPnpReset = func(uint32) bool { return false }

	if err := resetPnpWithBus(bus); err == nil {
		t.Fatal("expected failed PnP reset to return an error")
	}
}

func TestResetPnpWithBusRefuses30HX(t *testing.T) {
	bus := hxcore.NewMockHardwareBus()
	bus.SetPCIConfig(0x0100, 0x00, 0x218910DE)

	if err := resetPnpWithBus(bus); err == nil {
		t.Fatal("expected 30HX PnP reset to be refused")
	}
	if bus.PnpResetCalled {
		t.Fatal("PnP reset must not be called for 30HX")
	}
}
