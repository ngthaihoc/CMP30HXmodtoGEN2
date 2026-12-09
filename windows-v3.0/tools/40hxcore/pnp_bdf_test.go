package hxcore

import "testing"

func TestPnpDeviceMatchesFullBDF(t *testing.T) {
	const targetBDF = uint32(0x0113) // 01:02.3
	tests := []struct {
		name      string
		enum      string
		bus       uint32
		address   uint32
		wantMatch bool
	}{
		{name: "exact BDF", enum: "PCI", bus: 1, address: (2 << 16) | 3, wantMatch: true},
		{name: "same device different function", enum: "PCI", bus: 1, address: (2 << 16) | 4},
		{name: "same slot different bus", enum: "PCI", bus: 2, address: (2 << 16) | 3},
		{name: "non PCI enumerator", enum: "USB", bus: 1, address: (2 << 16) | 3},
		{name: "invalid function", enum: "PCI", bus: 1, address: (2 << 16) | 8},
		{name: "invalid device", enum: "PCI", bus: 1, address: (32 << 16) | 3},
		{name: "invalid bus", enum: "PCI", bus: 256, address: (2 << 16) | 3},
		{name: "same device ID on separate GPU BDF", enum: "PCI", bus: 2, address: (2 << 16) | 3},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := pnpDeviceMatchesBDF(tt.enum, tt.bus, tt.address, targetBDF); got != tt.wantMatch {
				t.Fatalf("pnpDeviceMatchesBDF(%q, %d, 0x%08X, 0x%08X) = %t, want %t", tt.enum, tt.bus, tt.address, targetBDF, got, tt.wantMatch)
			}
		})
	}
}
