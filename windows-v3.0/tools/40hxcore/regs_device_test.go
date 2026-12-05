package hxcore

import (
	"errors"
	"os"
	"path/filepath"
	"syscall"
	"testing"
)

func TestOpenDeviceSharesExistingFile(t *testing.T) {
	file, err := os.CreateTemp(t.TempDir(), "shared-device-")
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()

	h, err := OpenDevice(file.Name())
	if err != nil {
		t.Fatalf("open shared file: %v", err)
	}
	defer CloseHandle(h)
}

func TestOpenDevicePreservesWin32Error(t *testing.T) {
	name := filepath.Join(t.TempDir(), "missing-device")
	_, err := OpenDevice(name)
	if !errors.Is(err, syscall.ERROR_FILE_NOT_FOUND) {
		t.Fatalf("OpenDevice(%q) error = %v; want ERROR_FILE_NOT_FOUND", name, err)
	}
}
