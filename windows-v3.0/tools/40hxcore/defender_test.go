package hxcore

import (
	"path/filepath"
	"testing"
)

func TestExclusionPathsOnlyContainsExactSystemDriverFiles(t *testing.T) {
	t.Setenv("SystemRoot", `C:\Windows`)
	t.Setenv("ProgramData", `C:\ProgramData\40HXUnlock\drivers`)

	got := ExclusionPaths()
	want := []string{
		filepath.Join(`C:\Windows`, "System32", "drivers", "ThrottleStop.sys"),
		filepath.Join(`C:\Windows`, "System32", "drivers", "WinRing0x64.sys"),
	}
	if len(got) != len(want) {
		t.Fatalf("got %d exclusion paths %v, want only %v", len(got), got, want)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("exclusion path %d = %q, want %q", i, got[i], want[i])
		}
	}
}
