package main

import (
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"strings"

	"40hxcore/i18n"
)

func resolveBenchLang(explicit string) string {
	return i18n.ResolveForEntry(explicit, "CMP_UI_LANG")
}

func formatBenchUsage(lang string) string {
	var sb strings.Builder
	sb.WriteString(i18n.T(lang, "vgabench.usage.header") + "\n")
	sb.WriteString(fmt.Sprintf("  -bdf string\n    \t%s\n", i18n.T(lang, "vgabench.flag.bdf")))
	sb.WriteString(fmt.Sprintf("  -size-mb int\n    \t%s (default 64)\n", i18n.T(lang, "vgabench.flag.size_mb")))
	sb.WriteString(fmt.Sprintf("  -iters int\n    \t%s (default 5)\n", i18n.T(lang, "vgabench.flag.iters")))
	sb.WriteString(fmt.Sprintf("  -timeout-ms int\n    \t%s (default 15000)\n", i18n.T(lang, "vgabench.flag.timeout_ms")))
	sb.WriteString(fmt.Sprintf("  -duration-ms int\n    \t%s (default 0)\n", i18n.T(lang, "vgabench.flag.duration_ms")))
	sb.WriteString(fmt.Sprintf("  -lang string\n    \t%s\n", i18n.T(lang, "vgabench.flag.lang")))
	return sb.String()
}

func extractLangFlag(args []string) string {
	for i := 0; i < len(args); i++ {
		a := args[i]
		if a == "-lang" || a == "--lang" {
			if i+1 < len(args) {
				return args[i+1]
			}
		}
		if strings.HasPrefix(a, "-lang=") {
			return strings.TrimPrefix(a, "-lang=")
		}
		if strings.HasPrefix(a, "--lang=") {
			return strings.TrimPrefix(a, "--lang=")
		}
	}
	return ""
}

func executeCLI(args []string, drv CudaDriver, stdout, stderr io.Writer) int {
	lang := resolveBenchLang(extractLangFlag(args))
	fs := flag.NewFlagSet("vgabench", flag.ContinueOnError)
	fs.SetOutput(stderr)

	flagLang := fs.String("lang", "", i18n.T(lang, "vgabench.flag.lang"))
	bdf := fs.String("bdf", "", i18n.T(lang, "vgabench.flag.bdf"))
	sizeMB := fs.Int("size-mb", 64, i18n.T(lang, "vgabench.flag.size_mb"))
	iters := fs.Int("iters", 5, i18n.T(lang, "vgabench.flag.iters"))
	timeoutMs := fs.Int("timeout-ms", 15000, i18n.T(lang, "vgabench.flag.timeout_ms"))
	durationMs := fs.Int("duration-ms", 0, i18n.T(lang, "vgabench.flag.duration_ms"))
	fs.Usage = func() {
		fmt.Fprint(stderr, formatBenchUsage(lang))
	}

	if err := fs.Parse(args); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return 0
		}
		return 1
	}
	_ = flagLang

	res := RunBenchmark(drv, BenchConfig{
		BDF:        *bdf,
		SizeMB:     *sizeMB,
		Iterations: *iters,
		TimeoutMs:  *timeoutMs,
		DurationMs: *durationMs,
	})

	enc := json.NewEncoder(stdout)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(res); err != nil {
		fmt.Fprintf(stderr, "{\"status\":\"error\",\"reason\":%q}\n", err.Error())
		return 1
	}
	if res.Status != "ok" {
		return 2
	}
	return 0
}

func main() {
	if code := executeCLI(os.Args[1:], NewRealCudaDriver(), os.Stdout, os.Stderr); code != 0 {
		os.Exit(code)
	}
}
