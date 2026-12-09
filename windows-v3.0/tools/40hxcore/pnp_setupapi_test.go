package hxcore

import (
	"errors"
	"fmt"
	"reflect"
	"syscall"
	"testing"
	"time"
	"unsafe"

	"golang.org/x/sys/windows"
)

type pnpTestNode struct {
	id          string
	enumerator  interface{}
	bus         interface{}
	address     interface{}
	propertyErr windows.SPDRP
}

func pnpTestGPU(bus, address uint32) pnpTestNode {
	return pnpTestNode{`PCI\VEN_10DE&DEV_1F0B\TEST`, "PCI", bus, address, 0}
}

type pnpTestCall struct {
	node  windows.DEVINST
	state windows.DICS_STATE
}

type pnpTestAPI struct {
	nodes      []pnpTestNode
	pciErr     error
	openErr    error
	enumErr    error
	setFail    windows.DICS_STATE
	callFail   map[windows.DICS_STATE]int
	devStatus  uint32
	statusErr  error
	destroyErr error
	sets       []pnpTestCall
	calls      []pnpTestCall
	destroyed  int
}

// These hooks are process-global, so tests using this fixture must stay serial.
func installPnpTestAPI(t *testing.T, fake *pnpTestAPI) {
	t.Helper()
	oldPCI, oldOpen, oldClose := pciRd, setupDiGetClassDevsEx, setupDiDestroyDeviceInfoList
	oldEnum, oldID, oldProp := setupDiEnumDeviceInfo, setupDiGetDeviceInstanceId, setupDiGetDeviceRegistryProperty
	oldSet, oldCall, oldStatus, oldSleep := setupDiSetClassInstallParams, setupDiCallClassInstaller, setupDiGetDevNodeStatus, pnpResetSleep
	t.Cleanup(func() {
		pciRd, setupDiGetClassDevsEx, setupDiDestroyDeviceInfoList = oldPCI, oldOpen, oldClose
		setupDiEnumDeviceInfo, setupDiGetDeviceInstanceId, setupDiGetDeviceRegistryProperty = oldEnum, oldID, oldProp
		setupDiSetClassInstallParams, setupDiCallClassInstaller, setupDiGetDevNodeStatus, pnpResetSleep = oldSet, oldCall, oldStatus, oldSleep
	})
	pciRd = func(_ syscall.Handle, bdf, reg uint32) (uint32, error) {
		if bdf != 0x0113 || reg != 0 {
			t.Fatalf("unexpected PCI read: BDF=%#x reg=%#x", bdf, reg)
		}
		return 0x1F0B10DE, fake.pciErr
	}
	setupDiGetClassDevsEx = func(_ *windows.GUID, _ string, _ uintptr, flags windows.DIGCF, _ windows.DevInfo, _ string) (windows.DevInfo, error) {
		if flags&windows.DIGCF_PRESENT == 0 {
			t.Fatal("PnP enumeration must exclude absent devices")
		}
		return windows.DevInfo(1), fake.openErr
	}
	setupDiDestroyDeviceInfoList = func(windows.DevInfo) error { fake.destroyed++; return fake.destroyErr }
	setupDiEnumDeviceInfo = func(_ windows.DevInfo, i int) (*windows.DevInfoData, error) {
		if i == len(fake.nodes) {
			if fake.enumErr != nil {
				return nil, fake.enumErr
			}
			return nil, windows.ERROR_NO_MORE_ITEMS
		}
		return &windows.DevInfoData{DevInst: windows.DEVINST(i)}, nil
	}
	setupDiGetDeviceInstanceId = func(_ windows.DevInfo, node *windows.DevInfoData) (string, error) {
		return fake.nodes[int(node.DevInst)].id, nil
	}
	setupDiGetDeviceRegistryProperty = func(_ windows.DevInfo, node *windows.DevInfoData, prop windows.SPDRP) (interface{}, error) {
		n := fake.nodes[int(node.DevInst)]
		if prop == n.propertyErr {
			return nil, windows.ERROR_INVALID_DATA
		}
		switch prop {
		case windows.SPDRP_ENUMERATOR_NAME:
			return n.enumerator, nil
		case windows.SPDRP_BUSNUMBER:
			return n.bus, nil
		case windows.SPDRP_ADDRESS:
			return n.address, nil
		default:
			t.Fatalf("unexpected property: %#x", prop)
			return nil, windows.ERROR_INVALID_DATA
		}
	}
	states := make(map[windows.DEVINST]windows.DICS_STATE)
	setupDiSetClassInstallParams = func(_ windows.DevInfo, node *windows.DevInfoData, header *windows.ClassInstallHeader, size uint32) error {
		if size != uint32(unsafe.Sizeof(windows.PropChangeParams{})) {
			t.Fatal("unexpected property-change structure size")
		}
		state := (*windows.PropChangeParams)(unsafe.Pointer(header)).StateChange
		fake.sets = append(fake.sets, pnpTestCall{node.DevInst, state})
		if state == fake.setFail {
			return windows.ERROR_ACCESS_DENIED
		}
		states[node.DevInst] = state
		return nil
	}
	setupDiGetDevNodeStatus = func(status, problem *uint32, _ windows.DEVINST, _ uint32) error {
		*status = fake.devStatus
		if *status == 0 {
			*status = windows.DN_STARTED
		}
		*problem = 0
		return fake.statusErr
	}
	setupDiCallClassInstaller = func(fn windows.DI_FUNCTION, _ windows.DevInfo, node *windows.DevInfoData) error {
		if fake.destroyed != 0 {
			t.Fatal("installer/recovery called after device info list was destroyed")
		}
		if fn != windows.DIF_PROPERTYCHANGE {
			t.Fatalf("unexpected class installer function: %#x", fn)
		}
		state := states[node.DevInst]
		fake.calls = append(fake.calls, pnpTestCall{node.DevInst, state})
		if fake.callFail[state] > 0 {
			fake.callFail[state]--
			return windows.ERROR_GEN_FAILURE
		}
		return nil
	}
	pnpResetSleep = func(time.Duration) {}
}

func TestPnpResetDeviceRejectsNon40HX(t *testing.T) {
	for _, id := range []uint32{0, 0xFFFFFFFF, 0x218910DE, 0x1F0B1234, 0x999910DE} {
		t.Run(fmt.Sprintf("PCI ID %#x", id), func(t *testing.T) {
			node := pnpTestGPU(1, 2<<16|3)
			node.id = fmt.Sprintf(`PCI\VEN_%04X&DEV_%04X\TEST`, uint16(id), uint16(id>>16))
			fake := &pnpTestAPI{nodes: []pnpTestNode{node}}
			installPnpTestAPI(t, fake)
			pciRd = func(syscall.Handle, uint32, uint32) (uint32, error) { return id, nil }
			if (&ProductionBus{}).PnpResetDevice(0x0113) {
				t.Error("reset must refuse unsupported GPU or invalid PCI ID")
			}
			if len(fake.sets) != 0 || len(fake.calls) != 0 {
				t.Errorf("unsupported GPU received mutations: sets=%v calls=%v", fake.sets, fake.calls)
			}
		})
	}
}

func TestPnpResetDeviceSelectsOneFullBDF(t *testing.T) {
	fake := &pnpTestAPI{nodes: []pnpTestNode{
		pnpTestGPU(2, (2<<16)|3), // Same model, different bus.
		pnpTestGPU(1, (2<<16)|4), // Same slot, different function.
		pnpTestGPU(1, (2<<16)|3),
	}}
	installPnpTestAPI(t, fake)
	if !(&ProductionBus{}).PnpResetDevice(0x0113) {
		t.Fatal("expected target GPU reset to succeed")
	}
	want := []pnpTestCall{{2, windows.DICS_PROPCHANGE}}
	if !reflect.DeepEqual(fake.calls, want) || !reflect.DeepEqual(fake.sets, want) {
		t.Fatalf("target selection: sets=%v calls=%v, want %v", fake.sets, fake.calls, want)
	}
	if fake.destroyed != 1 {
		t.Fatalf("device info list destroyed %d times, want 1", fake.destroyed)
	}
}

func TestPnpResetDeviceFailsClosed(t *testing.T) {
	const address = uint32(2<<16 | 3)
	badEnumerator := pnpTestGPU(1, address)
	badEnumerator.enumerator = uint32(1)
	nonPCI := pnpTestGPU(1, address)
	nonPCI.enumerator = "USB"
	badBus := pnpTestGPU(1, address)
	badBus.bus = "1"
	badAddress := pnpTestGPU(1, address)
	badAddress.address = "131075"
	cases := []struct {
		name string
		fake pnpTestAPI
	}{
		{"no candidate", pnpTestAPI{}},
		{"PCI read fails", pnpTestAPI{pciErr: errors.New("PCI unavailable")}},
		{"open fails", pnpTestAPI{openErr: windows.ERROR_ACCESS_DENIED}},
		{"duplicate BDF", pnpTestAPI{nodes: []pnpTestNode{pnpTestGPU(1, address), pnpTestGPU(1, address)}}},
		{"partial enumeration", pnpTestAPI{nodes: []pnpTestNode{pnpTestGPU(1, address)}, enumErr: windows.ERROR_ACCESS_DENIED}},
		{"device not started", pnpTestAPI{nodes: []pnpTestNode{pnpTestGPU(1, address)}, devStatus: windows.DN_HAS_PROBLEM}},
		{"device status unavailable", pnpTestAPI{nodes: []pnpTestNode{pnpTestGPU(1, address)}, statusErr: windows.ERROR_ACCESS_DENIED}},
		{"enumerator wrong type", pnpTestAPI{nodes: []pnpTestNode{badEnumerator}}},
		{"non PCI", pnpTestAPI{nodes: []pnpTestNode{nonPCI}}},
		{"bus wrong type", pnpTestAPI{nodes: []pnpTestNode{badBus}}},
		{"address wrong type", pnpTestAPI{nodes: []pnpTestNode{badAddress}}},
	}
	for _, prop := range []windows.SPDRP{windows.SPDRP_ENUMERATOR_NAME, windows.SPDRP_BUSNUMBER, windows.SPDRP_ADDRESS} {
		node := pnpTestGPU(1, address)
		node.propertyErr = prop
		cases = append(cases, struct {
			name string
			fake pnpTestAPI
		}{fmt.Sprintf("missing property %#x", prop), pnpTestAPI{nodes: []pnpTestNode{node}}})
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			installPnpTestAPI(t, &tc.fake)
			if (&ProductionBus{}).PnpResetDevice(0x0113) {
				t.Fatal("expected unverified/ambiguous target to be refused")
			}
			if len(tc.fake.sets) != 0 || len(tc.fake.calls) != 0 {
				t.Fatalf("unexpected mutation: sets=%v calls=%v", tc.fake.sets, tc.fake.calls)
			}
			if tc.fake.pciErr == nil && tc.fake.openErr == nil && tc.fake.destroyed != 1 {
				t.Fatal("device info list was not destroyed")
			}
		})
	}
}

func TestPnpResetDeviceChecksFallbackErrors(t *testing.T) {
	prop, disable, enable := windows.DICS_PROPCHANGE, windows.DICS_DISABLE, windows.DICS_ENABLE
	cases := []struct {
		name      string
		setFail   windows.DICS_STATE
		callFails []windows.DICS_STATE
		want      bool
		wantCalls []windows.DICS_STATE
	}{
		{"property change succeeds", 0, nil, true, []windows.DICS_STATE{prop}},
		{"property parameters fail", prop, nil, false, nil},
		{"fallback succeeds", 0, []windows.DICS_STATE{prop}, true, []windows.DICS_STATE{prop, disable, enable}},
		{"disable parameters fail", disable, []windows.DICS_STATE{prop}, false, []windows.DICS_STATE{prop}},
		{"disable fails and enable restores state", 0, []windows.DICS_STATE{prop, disable}, false, []windows.DICS_STATE{prop, disable, enable}},
		{"enable parameters fail", enable, []windows.DICS_STATE{prop}, false, []windows.DICS_STATE{prop, disable}},
		{"enable fails and recovery retries", 0, []windows.DICS_STATE{prop, enable}, false, []windows.DICS_STATE{prop, disable, enable, enable}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			fake := &pnpTestAPI{
				nodes:   []pnpTestNode{pnpTestGPU(1, 2<<16|3)},
				setFail: tc.setFail, callFail: make(map[windows.DICS_STATE]int),
			}
			for _, state := range tc.callFails {
				fake.callFail[state]++
			}
			installPnpTestAPI(t, fake)
			if got := (&ProductionBus{}).PnpResetDevice(0x0113); got != tc.want {
				t.Errorf("PnP reset = %t, want %t", got, tc.want)
			}
			var states []windows.DICS_STATE
			for _, call := range fake.calls {
				states = append(states, call.state)
			}
			if !reflect.DeepEqual(states, tc.wantCalls) {
				t.Errorf("installer calls = %v, want %v", states, tc.wantCalls)
			}
			if fake.destroyed != 1 {
				t.Fatal("device info list was not destroyed")
			}
		})
	}
}
