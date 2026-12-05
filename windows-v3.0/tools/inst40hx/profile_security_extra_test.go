package main

import (
	"strings"
	"testing"
)

func Test30HXGuidanceWarnsAboutExistingEFIWithoutRecommendingIt(t *testing.T) {
	st := &guiState{}
	items := []statusItem{{"Card đồ hoạ", true, ""}, {"GPU CMP 30HX", true, ""}, {"Secure Boot", true, ""}, {"Chế độ Boot", false, ""}}
	items = append(items, firmwareStatusItems(true, false, true, true, "")...)
	guide := st.envGuide(items)
	if !strings.Contains(guide, "40HXUNLK.EFI") || !strings.Contains(guide, "40HX Unlock") {
		t.Fatalf("missing warning: %s", guide)
	}
	for _, bad := range []string{"Tích chọn [EFI", "Boot Option #1", "mbr2gpt", "Secure Boot=Disabled"} {
		if strings.Contains(guide, bad) {
			t.Fatalf("unsafe guidance %q: %s", bad, guide)
		}
	}
}
