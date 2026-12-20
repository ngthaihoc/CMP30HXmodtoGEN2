package main

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"

	hxcore "40hxcore"
)

var (
	batchIsAdmin          = hxcore.IsAdmin
	batchRunDriverSession = hxcore.RunTransientDriverSession
)

func detectBatchOrSystemMode() string {
	if strings.EqualFold(strings.TrimSpace(os.Getenv("CMP_RUN_MODE")), "system") {
		return "system"
	}
	u := strings.ToUpper(strings.TrimSpace(os.Getenv("USERNAME")))
	if u == "SYSTEM" || strings.HasSuffix(u, "$") {
		return "system"
	}
	return "batch"
}

// runCMP30HXBatchUnlock is the entry point for the batch setup and its startup task.
func runCMP30HXBatchUnlock() error {
	sess := hxcore.NewDiagSession("UnlockAIO", hxcore.AppVersion, detectBatchOrSystemMode())
	sess.DeviceID = "2189"
	sess.RecordStep("admin_check")

	if !batchIsAdmin() {
		err := fmt.Errorf("CMP 30HX batch unlock requires an elevated process")
		_, _ = sess.SaveOutcome(1, string(hxcore.StatusDrvFail), "ADMIN_REQUIRED", err.Error())
		return err
	}

	InitEmbeddedDriverHook()
	var status hxcore.StatusContract
	sess.RecordStep("driver_session")
	sessionErr := batchRunDriverSession(true, func(bus hxcore.HardwareBus) error {
		sess.RecordStep("gen2_negotiate")
		verdict, err := hxcore.NewLinkNegotiator(bus).Unlock(hxcore.NegotiationOptions{
			TargetGen: 2, DeviceID: 0x2189, SkipDisplayRestart: true,
		})
		status = verdict.StatusContract
		return err
	})
	if sessionErr != nil {
		if status.StatusCode == "" || status.StatusCode == hxcore.StatusGen2Success {
			status.StatusCode = hxcore.StatusDrvFail
		}
		if status.ErrorCode == "" || status.ErrorCode == "NONE" {
			status.ErrorCode = hxcore.ClassifyDriverErrorCode(sessionErr.Error())
		}
		status.Details = append(status.Details, sessionErr.Error())
	}
	dir := filepath.Dir(hxcore.Gen2StatusPath())
	if err := os.MkdirAll(dir, 0o755); err != nil {
		_, _ = sess.SaveOutcome(1, string(status.StatusCode), "STATUS_DIR_CREATE_FAILED", err.Error())
		return err
	}
	batchStatusPath := filepath.Join(dir, "cmp30hx_batch_status.txt")
	// cmd.exe's findstr /x requires CRLF line endings.
	report := strings.ReplaceAll(hxcore.FormatStatus(status), "\n", "\r\n")
	if err := os.WriteFile(batchStatusPath, []byte(report), 0o644); err != nil {
		_, _ = sess.SaveOutcome(1, string(status.StatusCode), "STATUS_WRITE_FAILED", err.Error())
		return err
	}
	sess.AddLogPath("batch_status", batchStatusPath)

	if sessionErr != nil {
		_, _ = sess.SaveOutcome(1, string(status.StatusCode), status.ErrorCode, sessionErr.Error())
		return sessionErr
	}
	if status.StatusCode != hxcore.StatusGen2Success {
		err := fmt.Errorf("CMP 30HX batch unlock: %s", status.StatusCode)
		rawMsg := strings.Join(status.Details, " | ")
		if rawMsg == "" {
			rawMsg = err.Error()
		}
		_, _ = sess.SaveOutcome(1, string(status.StatusCode), status.ErrorCode, rawMsg)
		return err
	}
	_, _ = sess.SaveOutcome(0, string(status.StatusCode), "NONE", "")
	return nil
}
