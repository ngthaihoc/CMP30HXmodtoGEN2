package main

import (
	hxcore "40hxcore"
	"testing"
)

func TestFilterSelectedComponentsForProfile(t *testing.T) {
	prof30, _ := hxcore.LookupGPUProfile(0x10de, 0x2189)
	prof40, _ := hxcore.LookupGPUProfile(0x10de, 0x1f0b)
	for _, tc := range []struct {
		name    string
		profile hxcore.GPUProfile
		found   bool
		want    bool
	}{
		{"30HX", prof30, true, false},
		{"40HX", prof40, true, true},
		{"unknown", hxcore.GPUProfile{}, false, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			input := map[string]bool{"gsp": true, "efi": true, "drv": true}
			got := filterSelectedComponentsForProfile(input, tc.profile, tc.found)
			if got["gsp"] != tc.want || got["efi"] != tc.want || !got["drv"] {
				t.Fatalf("unexpected components: %#v", got)
			}
			if !input["gsp"] || !input["efi"] {
				t.Fatal("input was mutated")
			}
		})
	}
}

func TestStatusItemsForCMP30HX(t *testing.T) {
	items := firmwareStatusItems(true, false, true, false, "")
	if len(items) != 3 || !items[0].Ok || items[1].Ok || !items[2].Ok {
		t.Fatalf("unexpected 30HX firmware status: %#v", items)
	}
}

func TestInstallationProfilePrefers30HX(t *testing.T) {
	got, ok := installationProfileFromNames([]string{"VEN_10DE&DEV_1F0B", "ven_10de&dev_2189&subsys_1234"})
	if !ok || got.DeviceID != 0x2189 {
		t.Fatalf("30HX was not selected in a mixed system: %#v, %v", got, ok)
	}
}
