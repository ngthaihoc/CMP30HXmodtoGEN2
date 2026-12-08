package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"strings"
	"time"

	hxcore "40hxcore"
	"40hxcore/i18n"
)

func resolveRiotLang(explicit string) string {
	return i18n.ResolveForEntry(explicit, "CMP_UI_LANG")
}

func riotT(lang, key string, args ...map[string]any) string {
	return i18n.T(lang, key, args...)
}

func buildRiotSelfElevateArgs(lang string, rawArgs []string) []string {
	if _, ok := i18n.ParseLang(lang); !ok {
		return nil
	}
	for _, a := range rawArgs {
		if a == "-lang" || a == "--lang" || strings.HasPrefix(a, "-lang=") || strings.HasPrefix(a, "--lang=") {
			return nil
		}
	}
	return []string{"-lang", lang}
}

// CLIOptions chứa các cờ dòng lệnh
type CLIOptions struct {
	Lang        string
	Silent      bool
	Optimize    bool
	AutoSign    bool
	CheckSig    bool
	Gen2Warning bool
	JSONStatus  bool
	Confirmed   bool
	Elevated    bool
}

// ParseFlags phân tích cờ dòng lệnh từ mảng chuỗi
func ParseFlags(args []string) (CLIOptions, error) {
	preLang := resolveRiotLang("")
	fs := flag.NewFlagSet("UnlockRiotGame", flag.ContinueOnError)
	fs.SetOutput(io.Discard)

	var opts CLIOptions
	fs.StringVar(&opts.Lang, "lang", "", riotT(preLang, "riot.flag.lang"))
	fs.BoolVar(&opts.Silent, "silent", false, riotT(preLang, "riot.flag.silent"))
	fs.BoolVar(&opts.Optimize, "optimize", false, riotT(preLang, "riot.flag.optimize"))
	fs.BoolVar(&opts.AutoSign, "auto-sign", false, riotT(preLang, "riot.flag.auto_sign"))
	fs.BoolVar(&opts.CheckSig, "check-sig", false, riotT(preLang, "riot.flag.check_sig"))
	fs.BoolVar(&opts.Gen2Warning, "gen2-warning", false, riotT(preLang, "riot.flag.gen2_warning"))
	fs.BoolVar(&opts.JSONStatus, "json-status", false, riotT(preLang, "riot.flag.json_status"))
	fs.BoolVar(&opts.Confirmed, "y", false, riotT(preLang, "riot.flag.confirm"))
	fs.BoolVar(&opts.Confirmed, "confirm-riot", false, riotT(preLang, "riot.flag.confirm"))
	fs.BoolVar(&opts.Elevated, "elevated", false, "")

	err := fs.Parse(args)
	return opts, err
}

func (opts CLIOptions) validateConfirmation() error {
	if opts.Optimize && !opts.Confirmed && !opts.JSONStatus {
		lang := resolveRiotLang(opts.Lang)
		return errors.New(riotT(lang, "riot.cli.confirm_required"))
	}
	return nil
}

// RunCLI điều phối thực thi các tác vụ theo cờ dòng lệnh
func RunCLI(opts CLIOptions, log io.Writer, uefiMgr UEFIManager) error {
	if log == nil {
		log = os.Stdout
	}
	if uefiMgr == nil {
		uefiMgr = &DefaultUEFIManager{}
	}

	lang := resolveRiotLang(opts.Lang)

	if err := opts.validateConfirmation(); err != nil {
		fmt.Fprintln(log, err)
		return err
	}
	prof, _ := hxcore.FindGPUWithProfile()
	sbOn := hxcore.SecureBootOn()
	isWin11 := isWindows11()
	status := EvaluateRiotStatusForLang(lang, prof.DeviceID, prof.Name, sbOn, isWin11)
	is40HX := (status.Model == GPUModelCMP40HX)
	is30HX := (status.Model == GPUModelCMP30HX)

	if opts.JSONStatus {
		return json.NewEncoder(log).Encode(status)
	}

	if opts.AutoSign {
		fmt.Fprintln(log, riotT(lang, "riot.cli.autosign_start"))
		ctx, cancel := context.WithTimeout(context.Background(), 90*time.Second)
		defer cancel()
		res, err := uefiMgr.PrepareAndSignEFI(ctx, log)
		if err != nil {
			fmt.Fprintln(log, riotT(lang, "riot.cli.autosign_err", map[string]any{"err": err.Error()}))
			return err
		}
		fmt.Fprintln(log, riotT(lang, "riot.cli.autosign_done", map[string]any{
			"cert_c":       res.CertPathC,
			"cert_desktop": res.CertPathDesktop,
		}))
	}

	if opts.Optimize {
		if err := runOptimization(log, is40HX, is30HX, sbOn, isWin11); err != nil {
			return err
		}
	}

	if opts.CheckSig {
		fmt.Fprintln(log, riotT(lang, "riot.cli.sig_check_start"))
		valid, info, cat, err := CheckDriverSignatureEx("")
		if err != nil {
			fmt.Fprintln(log, riotT(lang, "riot.cli.sig_warn", map[string]any{"err": err.Error()}))
		} else if valid {
			fmt.Fprintln(log, riotT(lang, "riot.cli.sig_valid", map[string]any{
				"cat":  cat,
				"info": info,
			}))
		} else {
			fmt.Fprintln(log, riotT(lang, "riot.cli.sig_invalid", map[string]any{
				"cat":  cat,
				"info": info,
			}))
		}
	}

	if opts.Gen2Warning {
		fmt.Fprintln(log, GetGen2AspmExplanationForLang(lang))
	}

	return nil
}

// GetGen2AspmExplanation giải thích trạng thái PCIe 1.1 khi card nghỉ
func GetGen2AspmExplanation() string {
	return GetGen2AspmExplanationForLang(i18n.LangVI)
}

// GetGen2AspmExplanationForLang returns localized explanation of PCIe Gen 2.0 / ASPM idle behavior.
func GetGen2AspmExplanationForLang(lang string) string {
	return riotT(lang, "riot.aspm.guide")
}
