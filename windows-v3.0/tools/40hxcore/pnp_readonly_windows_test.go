package hxcore

import (
	"errors"
	"os"
	"regexp"
	"strconv"
	"strings"
	"testing"

	"golang.org/x/sys/windows"
	"golang.org/x/sys/windows/registry"
)

// ponytail: test-only parser supports captured VI/EN/ZH PCI text and pci.sys
// resource triples; add a sample/test before supporting another locale/format.
var pciLocationPattern = regexp.MustCompile(`^(?:PCI bus|Bus PCI) ([0-9]+), (?:device|thiết bị) ([0-9]+), (?:function|chức năng) ([0-9]+)$|^PCI 总线 ([0-9]+), 设备 ([0-9]+), 功能 ([0-9]+)$|^@System32\\drivers\\pci\.sys,#[0-9]+;[^;]+;\(([0-9]+),([0-9]+),([0-9]+)\)$`)

func pciLocationBDF(location string) (uint32, bool) {
	matches := pciLocationPattern.FindStringSubmatch(location)
	if matches == nil {
		return 0, false
	}
	for start := 1; start < len(matches); start += 3 {
		if matches[start] == "" {
			continue
		}
		var parts [3]uint32
		for i, bits := range []int{8, 5, 3} {
			value, err := strconv.ParseUint(matches[start+i], 10, bits)
			if err != nil {
				return 0, false
			}
			parts[i] = uint32(value)
		}
		return parts[0]<<8 | parts[1]<<3 | parts[2], true
	}
	return 0, false
}

func TestPCILocationBDF(t *testing.T) {
	cases := []struct {
		location string
		want     uint32
		ok       bool
	}{
		{"PCI bus 1, device 2, function 3", 0x0113, true},
		{"Bus PCI 1, thiết bị 2, chức năng 3", 0x0113, true},
		{"PCI 总线 1, 设备 2, 功能 3", 0x0113, true},
		{`@System32\drivers\pci.sys,#65536;PCI bus %1, device %2, function %3;(7,0,1)`, 0x0701, true},
		{`@System32\drivers\pci.sys,#65536;PCI 总线 %1, 设备 %2, 功能 %3;(1,2,3)`, 0x0113, true},
		{`@System32\drivers\pci.sys,#65536;PCI bus %1, device %2, function %3;(256,0,0)`, 0, false},
		{`@System32\drivers\pci.sys,#65536;PCI bus %1, device %2, function %3;(1,2)`, 0, false},
		{`@System32\drivers\pci.sys,#65536;PCI bus %1, device %2, function %3;(1,2,3,4)`, 0, false},
		{`@System32\drivers\pci.sys,#65536;PCI bus %1, device %2, function %3;(1,2,3) trailing`, 0, false},
		{`unknown;(1,2,3)`, 0, false},
		{"PCI bus 0, device 0, function 0", 0, true},
		{"PCI bus 255, device 31, function 7", 0xFFFF, true},
		{"PCI bus 256, device 0, function 0", 0, false},
		{"PCI bus 1, device 32, function 0", 0, false},
		{"PCI bus 1, device 0, function 8", 0, false},
		{"PCI bus -1, device 2, function 3", 0, false},
		{"PCI bus 1, device 2", 0, false},
		{"PCI bus 1, device 2, function 3, adapter 4", 0, false},
		{"unknown", 0, false},
		{"NOTPCI 1, 2, 3", 0, false},
		{"PCI 1, 2, 3", 0, false},
		{"PCI bus 1 extra, device 2, function 3", 0, false},
		{`@System32\drivers\pci.sys,#65536;PCI bus %1, device %2, function %3;(1x,2,3)`, 0, false},
	}
	for _, tc := range cases {
		t.Run(tc.location, func(t *testing.T) {
			if got, ok := pciLocationBDF(tc.location); got != tc.want || ok != tc.ok {
				t.Errorf("BDF = %#x, %t; want %#x, %t", got, ok, tc.want, tc.ok)
			}
		})
	}
}

// Opt in locally with CMP_SETUPAPI_READONLY=1 and go test -count=1 -v
// -run '^TestWindowsSetupAPI_ReadOnlyMatchesRegistryBDF$' .
// This test calls only real read APIs: no HardwareBus, driver handles, or PnP changes.
func TestWindowsSetupAPI_ReadOnlyMatchesRegistryBDF(t *testing.T) {
	if os.Getenv("CMP_SETUPAPI_READONLY") != "1" {
		t.Skip("Chỉ chạy đọc SetupAPI thật khi CMP_SETUPAPI_READONLY=1; bộ test mặc định giữ offline.")
	}
	devices, err := windows.SetupDiGetClassDevsEx(nil, "PCI", 0, windows.DIGCF_ALLCLASSES|windows.DIGCF_PRESENT, 0, "")
	if errors.Is(err, windows.ERROR_ACCESS_DENIED) {
		t.Skip("Không có quyền đọc danh sách PCI; chưa xác minh SetupAPI trên máy này.")
	}
	if err != nil {
		t.Fatalf("Đọc danh sách PCI thất bại: %v", err)
	}
	defer func() {
		if err := windows.SetupDiDestroyDeviceInfoList(devices); err != nil {
			t.Errorf("Đóng danh sách PCI thất bại: %v", err)
		}
	}()

	var present, compared, missingProperties, missingRegistry, unparsed int
	for i := 0; ; i++ {
		node, err := windows.SetupDiEnumDeviceInfo(devices, i)
		if errors.Is(err, windows.ERROR_NO_MORE_ITEMS) {
			break
		}
		if err != nil {
			t.Fatalf("Duyệt danh sách PCI thất bại tại node %d: %v", i, err)
		}
		present++
		id, err := windows.SetupDiGetDeviceInstanceId(devices, node)
		if err != nil || !strings.HasPrefix(strings.ToUpper(id), `PCI\`) {
			missingProperties++
			continue
		}
		enumerator, enumErr := windows.SetupDiGetDeviceRegistryProperty(devices, node, windows.SPDRP_ENUMERATOR_NAME)
		bus, busErr := windows.SetupDiGetDeviceRegistryProperty(devices, node, windows.SPDRP_BUSNUMBER)
		address, addressErr := windows.SetupDiGetDeviceRegistryProperty(devices, node, windows.SPDRP_ADDRESS)
		enumName, enumOK := enumerator.(string)
		busNumber, busOK := bus.(uint32)
		deviceAddress, addressOK := address.(uint32)
		if enumErr != nil || busErr != nil || addressErr != nil || !enumOK || !busOK || !addressOK {
			missingProperties++
			continue
		}

		// Match the exact present Instance ID, not the first GPU/ghost in Enum\PCI.
		key, err := registry.OpenKey(registry.LOCAL_MACHINE, `SYSTEM\CurrentControlSet\Enum\`+id, registry.QUERY_VALUE)
		if err != nil {
			missingRegistry++
			continue
		}
		location, _, locationErr := key.GetStringValue("LocationInformation")
		closeErr := key.Close()
		if closeErr != nil {
			t.Errorf("Đóng khóa Registry của node %d thất bại: %v", i, closeErr)
		}
		if locationErr != nil {
			missingRegistry++
			continue
		}
		expected, ok := pciLocationBDF(location)
		if !ok {
			unparsed++
			continue
		}
		compared++
		if !pnpDeviceMatchesBDF(enumName, busNumber, deviceAddress, expected) {
			// Do not print Instance IDs, which can contain device serial numbers.
			t.Errorf("Node PCI %d không khớp: enum=%q bus=%d address=%#x, Registry BDF=%02X:%02X.%X",
				i, enumName, busNumber, deviceAddress, expected>>8, (expected>>3)&31, expected&7)
		}
	}
	t.Logf("PCI hiện diện=%d; đối chiếu=%d; thiếu/sai kiểu property=%d; thiếu Registry=%d; location không rõ=%d",
		present, compared, missingProperties, missingRegistry, unparsed)
	if compared == 0 {
		t.Skip("Không có node PCI đủ dữ liệu để đối chiếu; chưa xác minh SetupAPI trên máy này.")
	}
}
