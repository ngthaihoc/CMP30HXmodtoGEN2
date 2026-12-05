package main

import (
	hxcore "40hxcore"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestSecureBootRequirementOnlyFor40HXFirmware(t *testing.T) {
	p30, _ := hxcore.LookupGPUProfile(0x10de, 0x2189)
	p40, _ := hxcore.LookupGPUProfile(0x10de, 0x1f0b)
	if requiresFirmwareSecureBootDisabled(p30, true) || !requiresFirmwareSecureBootDisabled(p40, true) || requiresFirmwareSecureBootDisabled(hxcore.GPUProfile{}, false) {
		t.Fatal("incorrect EFI Secure Boot policy")
	}
}

func TestRequireFirmwareSigningProfile(t *testing.T) {
	p30, _ := hxcore.LookupGPUProfile(0x10de, 0x2189)
	p40, _ := hxcore.LookupGPUProfile(0x10de, 0x1f0b)
	for _, tc := range []struct {
		profile        hxcore.GPUProfile
		found, allowed bool
	}{{p30, true, false}, {p40, true, true}, {hxcore.GPUProfile{}, false, false}} {
		response := httptest.NewRecorder()
		allowed := requireFirmwareSigningProfile(response, tc.profile, tc.found)
		if allowed != tc.allowed || (!allowed && response.Code != http.StatusForbidden) {
			t.Fatalf("allowed=%v code=%d", allowed, response.Code)
		}
	}
}
