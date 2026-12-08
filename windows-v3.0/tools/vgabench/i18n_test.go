package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"40hxcore/i18n"
)

type stubBenchDriver struct {
	failInit bool
}

func (s *stubBenchDriver) Init() error {
	if s.failInit {
		return errors.New("cuda_init_stub_fail")
	}
	return nil
}
func (s *stubBenchDriver) DriverVersion() (int, error)            { return 12040, nil }
func (s *stubBenchDriver) DeviceByPCIBusID(string) (int32, error) { return 0, nil }
func (s *stubBenchDriver) DeviceName(int32) (string, error)       { return "NVIDIA CMP 30HX", nil }
func (s *stubBenchDriver) ComputeCapability(int32) (int, int, error) {
	return 7, 5, nil
}
func (s *stubBenchDriver) CreateContext(int32) (uintptr, error) { return 1, nil }
func (s *stubBenchDriver) DestroyContext(uintptr) error         { return nil }
func (s *stubBenchDriver) AllocHost(n uintptr) ([]byte, error)  { return make([]byte, n), nil }
func (s *stubBenchDriver) FreeHost([]byte) error                { return nil }
func (s *stubBenchDriver) AllocDevice(uintptr) (uint64, error)  { return 1, nil }
func (s *stubBenchDriver) FreeDevice(uint64) error              { return nil }
func (s *stubBenchDriver) MemcpyHtoD(uint64, []byte) error      { return nil }
func (s *stubBenchDriver) MemcpyDtoH([]byte, uint64) error      { return nil }
func (s *stubBenchDriver) Synchronize() error                   { return nil }
func (s *stubBenchDriver) LoadModule(string) (uintptr, error)   { return 2, nil }
func (s *stubBenchDriver) UnloadModule(uintptr) error           { return nil }
func (s *stubBenchDriver) GetFunction(uintptr, string) (uintptr, error) {
	return 3, nil
}
func (s *stubBenchDriver) LaunchSAXPY(uintptr, uint32, uint64, uint64, uint64, float32) error {
	return nil
}

func setupBenchTestEnv(t *testing.T, langFile, cmpEnv string) {
	t.Helper()
	tmp := t.TempDir()
	localApp := filepath.Join(tmp, "LocalAppData")
	if err := os.MkdirAll(filepath.Join(localApp, "40HXUnlock"), 0755); err != nil {
		t.Fatalf("mkdir: %v", err)
	}
	if langFile != "" {
		if err := os.WriteFile(filepath.Join(localApp, "40HXUnlock", "lang.txt"), []byte(langFile), 0644); err != nil {
			t.Fatalf("write lang.txt: %v", err)
		}
	}
	t.Setenv("LOCALAPPDATA", localApp)
	t.Setenv("ProgramData", filepath.Join(tmp, "ProgramData"))
	t.Setenv("CMP_UI_LANG", cmpEnv)
}

func TestResolveBenchLangPriority(t *testing.T) {
	setupBenchTestEnv(t, "vi\n", "zh")
	if got := resolveBenchLang("en"); got != "en" {
		t.Fatalf("explicit en should override env/file, got %q", got)
	}
	if got := resolveBenchLang("xx-bad"); got != "zh" {
		t.Fatalf("invalid explicit flag should fall through to env zh, got %q", got)
	}

	setupBenchTestEnv(t, "vi\n", "bad-env")
	if got := resolveBenchLang(""); got != "vi" {
		t.Fatalf("invalid env should fall through to lang.txt=vi, got %q", got)
	}
}

func TestFormatBenchUsageAcrossLangs(t *testing.T) {
	seen := map[string]string{}
	for _, lang := range []string{i18n.LangVI, i18n.LangEN, i18n.LangZH} {
		u := formatBenchUsage(lang)
		seen[lang] = u
		for _, tok := range []string{"-bdf", "-size-mb", "-iters", "-timeout-ms", "-duration-ms", "-lang"} {
			if !strings.Contains(u, tok) {
				t.Fatalf("[%s] usage missing flag %q:\n%s", lang, tok, u)
			}
		}
	}
	if seen[i18n.LangVI] == seen[i18n.LangEN] || seen[i18n.LangEN] == seen[i18n.LangZH] {
		t.Fatalf("expected distinct localized usage strings across vi/en/zh")
	}
}

func TestExecuteCLIBenchJSONAndExitCodeInvariant(t *testing.T) {
	setupBenchTestEnv(t, "vi\n", "")

	// Invalid BDF across vi/en/zh and invalid -lang must return identical error JSON & exit code 2.
	for _, langArg := range []string{"vi", "en", "zh", "invalid-tag"} {
		var out, errOut bytes.Buffer
		code := executeCLI([]string{"-bdf", "bad-bdf", "-lang", langArg}, &stubBenchDriver{}, &out, &errOut)
		if code != 2 {
			t.Fatalf("[%s] expected exit code 2 for invalid BDF, got %d (out=%s err=%s)", langArg, code, out.String(), errOut.String())
		}
		var res BenchResult
		if err := json.Unmarshal(out.Bytes(), &res); err != nil {
			t.Fatalf("[%s] expected JSON output, got %v (%s)", langArg, err, out.String())
		}
		if res.Status != "error" || !strings.Contains(res.Reason, "invalid_target_bdf") {
			t.Fatalf("[%s] unexpected error payload: %+v", langArg, res)
		}
	}

	// CUDA failure must also stay exit code 2 & raw JSON reason across languages.
	for _, langArg := range []string{"vi", "en", "zh"} {
		var out, errOut bytes.Buffer
		code := executeCLI([]string{"-bdf", "0000:01:00.0", "-size-mb", "4", "-iters", "1", "-lang", langArg}, &stubBenchDriver{failInit: true}, &out, &errOut)
		if code != 2 {
			t.Fatalf("[%s] expected exit code 2 for cuda init fail, got %d", langArg, code)
		}
		var res BenchResult
		if err := json.Unmarshal(out.Bytes(), &res); err != nil {
			t.Fatalf("[%s] invalid JSON: %v", langArg, err)
		}
		if res.Status != "error" || !strings.Contains(res.Reason, "cuda_init_stub_fail") {
			t.Fatalf("[%s] unexpected cuda fail reason: %+v", langArg, res)
		}
	}

	// Help flag renders localized usage to stderr cleanly without crashing.
	var hOut, hErr bytes.Buffer
	code := executeCLI([]string{"-lang", "zh", "-h"}, &stubBenchDriver{}, &hOut, &hErr)
	if code != 0 {
		t.Fatalf("expected exit 0 on -h help, got %d", code)
	}
	if !strings.Contains(hErr.String(), "PCI BDF") || !strings.Contains(hErr.String(), "界面语言") {
		t.Fatalf("expected localized zh usage on stderr, got: %s", hErr.String())
	}
}
