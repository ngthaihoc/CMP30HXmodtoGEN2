use std::cell::RefCell;
use std::path::{Path, PathBuf};

use cmp_unlock::benchmark::{BenchResult, BenchmarkSnapshot, OpenClBenchResult};
use cmp_unlock::cli::{
    execute_cli, normalize_legacy_args, parse_cli, BenchmarkOpts, BenchmarkOutput, CliAction,
    CliBackend, Gen3StatusOutput, RunStartupOpts, StatusSnapshot,
};
use cmp_unlock::cmp30hx::{Cmp30hxStatus, FirmwareInfo, SystemDiagnostic};
use cmp_unlock::diagnostics::{DiagnosticReport, ExportedReportPaths, StatusCode, StatusContract};
use cmp_unlock::error::{CmpError, CmpResult};
use cmp_unlock::hardware::{
    lookup_gpu_profile, GpuProfile, PCI_DEV_CMP_30HX, PCI_DEV_CMP_40HX, PCI_VENDOR_NVIDIA,
};
use cmp_unlock::i18n::Lang;
use cmp_unlock::rebar::{RebarOpResult, RebarStatus};
use cmp_unlock::riot::{GpuModel, RiotStatus};
use cmp_unlock::APP_VERSION_TAG;

struct MockCliBackend {
    lang_path: PathBuf,
    admin: bool,
    profile: Option<GpuProfile>,
    calls: RefCell<Vec<String>>,
    last_startup: Option<RunStartupOpts>,
    last_bench: Option<BenchmarkOpts>,
}

impl MockCliBackend {
    fn new(temp_dir: &Path, admin: bool, profile: Option<GpuProfile>) -> Self {
        Self {
            lang_path: temp_dir.join("lang.txt"),
            admin,
            profile,
            calls: RefCell::new(Vec::new()),
            last_startup: None,
            last_bench: None,
        }
    }

    fn record(&self, msg: impl Into<String>) {
        self.calls.borrow_mut().push(msg.into());
    }

    fn p30() -> Option<GpuProfile> {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_30HX)
    }

    fn p40() -> Option<GpuProfile> {
        lookup_gpu_profile(PCI_VENDOR_NVIDIA, PCI_DEV_CMP_40HX)
    }
}

impl CliBackend for MockCliBackend {
    fn lang_file_path(&self) -> PathBuf {
        self.lang_path.clone()
    }

    fn is_admin(&self) -> bool {
        self.admin
    }

    fn detected_profile(&self) -> Option<GpuProfile> {
        self.profile.clone()
    }

    fn status(&self, lang: Lang, offline: bool) -> CmpResult<StatusSnapshot> {
        self.record(format!("status:offline={offline}:lang={}", lang.code()));
        Ok(StatusSnapshot {
            version: APP_VERSION_TAG.to_string(),
            lang: lang.code().to_string(),
            is_admin: self.admin,
            is_windows_11: true,
            legacy_firmware: false,
            secure_boot_on: false,
            offline,
            detected_profile: self.profile.as_ref().map(|p| p.name.to_string()),
            device_id: self.profile.as_ref().map(|p| p.device_id),
            firmware_allowed: self
                .profile
                .as_ref()
                .is_some_and(|p| p.device_id == PCI_DEV_CMP_40HX),
            gpus: Vec::new(),
            gen2_status: StatusContract {
                status_code: StatusCode::Gen2Success,
                speed_current: 2,
                width_current: 16,
                ..StatusContract::default()
            },
            gen3_status: "disabled".to_string(),
            gsp_enabled: None,
            rebar: RebarStatus::default(),
            autostart_enabled: false,
        })
    }

    fn diagnose(
        &self,
        offline: bool,
        out_dir: Option<&Path>,
    ) -> CmpResult<(DiagnosticReport, Option<ExportedReportPaths>)> {
        self.record(format!("diagnose:offline={offline}"));
        let report = DiagnosticReport {
            version: APP_VERSION_TAG.to_string(),
            is_admin: self.admin,
            firmware_mode: "UEFI".to_string(),
            ..DiagnosticReport::default()
        };
        let exported = out_dir.map(|d| ExportedReportPaths {
            txt_path: d.join("diag.txt"),
            json_path: d.join("diag.json"),
        });
        Ok((report, exported))
    }

    fn benchmark(&mut self, opts: &BenchmarkOpts) -> CmpResult<BenchmarkOutput> {
        self.record("benchmark");
        self.last_bench = Some(opts.clone());
        let cuda = opts.cuda.then(|| BenchResult {
            status: "ok".to_string(),
            h2d_bandwidth_gbps: 6.1,
            d2h_bandwidth_gbps: 6.0,
            fp32_gflops: 1200.0,
            ..BenchResult::default()
        });
        let opencl = opts.opencl.then(|| OpenClBenchResult {
            status: "ok".to_string(),
            fp16_supported: true,
            fp16_gflops: 2400.0,
            fp32_gflops: 1200.0,
            ..OpenClBenchResult::default()
        });
        Ok(BenchmarkOutput {
            snapshot: BenchmarkSnapshot::new(
                opts.bdf
                    .clone()
                    .unwrap_or_else(|| "0000:01:00.0".to_string()),
                "Mock GPU".to_string(),
                Some(2),
                Some(16),
                cuda,
                opencl,
            ),
            baseline_path: opts
                .save_baseline
                .then(|| "benchmarks/baseline.json".to_string()),
            diff: None,
        })
    }

    fn install(&mut self, autostart: bool, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record(format!("install:autostart={autostart}"));
        Ok("installed".to_string())
    }

    fn install_autostart(&mut self, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record("autostart");
        Ok("installed".to_string())
    }
    fn uninstall(&mut self, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record("uninstall");
        Ok("uninstalled".to_string())
    }

    fn restore(&mut self, riot: bool, gen3: bool, all: bool, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record(format!("restore:riot={riot}:gen3={gen3}:all={all}"));
        Ok("restored".to_string())
    }

    fn gen3_status(&self) -> CmpResult<Gen3StatusOutput> {
        self.record("gen3_status");
        Ok(Gen3StatusOutput {
            supported: true,
            reg_link_speed: None,
            task_installed: false,
            last_status: "disabled".to_string(),
            risk_warning: "risk".to_string(),
        })
    }

    fn gen3_enable(&mut self, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record("gen3_enable");
        Ok("gen3 enabled".to_string())
    }

    fn gen3_apply(&mut self, silent: bool) -> CmpResult<String> {
        self.record(format!("gen3_apply:silent={silent}"));
        Ok("gen3 applied".to_string())
    }

    fn gen3_apply_30hx(&mut self, silent: bool) -> CmpResult<String> {
        self.record(format!("gen3_apply_30hx:silent={silent}"));
        Ok("CMP 30HX: Gen3 x16".into())
    }

    fn gen3_disable(&mut self) -> CmpResult<String> {
        self.record("gen3_disable");
        Ok("gen3 disabled".to_string())
    }

    fn csm_scan(&self) -> CmpResult<SystemDiagnostic> {
        self.record("csm_scan");
        Ok(SystemDiagnostic {
            firmware: FirmwareInfo::default(),
            gpu: Cmp30hxStatus::default(),
            watchdog: false,
        })
    }

    fn csm_fix(&mut self, confirmed: bool) -> CmpResult<Vec<String>> {
        assert!(confirmed);
        self.record("csm_fix");
        Ok(vec!["csm fixed".to_string()])
    }

    fn csm_watchdog_install(&mut self) -> CmpResult<Vec<String>> {
        self.record("csm_watchdog_install");
        Ok(vec!["watchdog installed".to_string()])
    }

    fn csm_watchdog_remove(&mut self) -> CmpResult<Vec<String>> {
        self.record("csm_watchdog_remove");
        Ok(vec!["watchdog removed".to_string()])
    }

    fn riot_status(&self, lang: Lang) -> CmpResult<RiotStatus> {
        self.record(format!("riot_status:{}", lang.code()));
        Ok(RiotStatus {
            model: GpuModel::Cmp30hx,
            is_win11: true,
            secure_boot_on: false,
            has_tensor_core: false,
            can_play_valorant: true,
            can_play_league_of_legends: true,
            needs_efi_signing: false,
            recommended_secure_boot: "off".to_string(),
            banner_text: "ok".to_string(),
            completion_title: "done".to_string(),
            completion_detail: "ok".to_string(),
            gpu_desc: "CMP 30HX".to_string(),
            display_host_desc: String::new(),
            os_desc: "Win11".to_string(),
            secure_boot_desc: "off".to_string(),
            valorant_desc: "ok".to_string(),
            lol_desc: "ok".to_string(),
            recommendation: "ready".to_string(),
        })
    }

    fn riot_optimize(&mut self, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record("riot_optimize");
        Ok("riot optimized".to_string())
    }

    fn riot_restore(&mut self, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record("riot_restore");
        Ok("riot restored".to_string())
    }

    fn riot_sign_efi(&mut self, _lang: Lang, confirmed: bool) -> CmpResult<String> {
        assert!(confirmed);
        self.record("riot_sign_efi");
        Ok("efi signed".to_string())
    }

    fn rebar_status(&self) -> CmpResult<RebarStatus> {
        self.record("rebar_status");
        Ok(RebarStatus::default())
    }

    fn rebar_setup(
        &mut self,
        _lang: Lang,
        size_gb: u32,
        confirmed: bool,
    ) -> CmpResult<RebarOpResult> {
        assert!(confirmed);
        self.record(format!("rebar_setup:{size_gb}"));
        Ok(RebarOpResult {
            success: true,
            attempted: true,
            pending_reboot: true,
            verified: false,
            message: "rebar scheduled".to_string(),
            ..RebarOpResult::default()
        })
    }

    fn rebar_remove(&mut self, _lang: Lang, confirmed: bool) -> CmpResult<RebarOpResult> {
        assert!(confirmed);
        self.record("rebar_remove");
        Ok(RebarOpResult {
            success: true,
            attempted: true,
            pending_reboot: true,
            verified: false,
            message: "rebar removed".to_string(),
            ..RebarOpResult::default()
        })
    }

    fn run_startup(&mut self, opts: &RunStartupOpts) -> CmpResult<String> {
        self.record("run_startup");
        self.last_startup = Some(opts.clone());
        Ok("startup ok".to_string())
    }
}

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|v| (*v).to_string()).collect()
}

fn run_cmd(args: &[&str], backend: &mut MockCliBackend) -> CmpResult<cmp_unlock::cli::CliOutput> {
    let CliAction::Command(cli) = parse_cli(&s(args)).expect("args should parse") else {
        panic!("expected Command for {args:?}");
    };
    execute_cli(&cli, backend)
}

#[test]
fn no_args_and_lang_only_launch_gui() {
    assert_eq!(parse_cli(&[]).unwrap(), CliAction::Gui { lang: None });
    assert_eq!(
        parse_cli(&s(&["/lang=zh"])).unwrap(),
        CliAction::Gui {
            lang: Some("zh".to_string())
        }
    );
    assert_eq!(
        parse_cli(&s(&["--lang", "en"])).unwrap(),
        CliAction::Gui {
            lang: Some("en".to_string())
        }
    );
}

#[test]
fn legacy_flag_normalization_covers_all_documented_flags() {
    assert_eq!(
        normalize_legacy_args(&s(&["-gen2-30hx", "-silent", "-batch"])),
        s(&["run-startup", "--gen2-30hx", "--batch", "--silent"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-gen2", "-force-root-gen2", "-exp-xp3g-30hx"])),
        s(&["run-startup", "--force-root-gen2", "--exp-xp3g-30hx"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-scan", "-fix"])),
        s(&["csm", "fix"])
    );
    assert_eq!(normalize_legacy_args(&s(&["-scan"])), s(&["csm", "scan"]));
    assert_eq!(
        normalize_legacy_args(&s(&["-gen3-enable-40hx", "-confirm-gen3-40hx"])),
        s(&["gen3", "enable", "--confirm-gen3-40hx"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-gen3-status-40hx"])),
        s(&["gen3", "status"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-gen3-40hx", "-silent"])),
        s(&["gen3", "apply", "--silent"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-gen3-disable-40hx"])),
        s(&["gen3", "disable"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-optimize", "-confirm-riot"])),
        s(&["riot", "optimize", "--yes"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-json-status", "/lang=zh"])),
        s(&["status", "--json", "--lang", "zh"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-status", "-lang", "en"])),
        s(&["status", "--lang", "en"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-uninstall", "-y"])),
        s(&["uninstall", "--yes"])
    );
    // Scoped confirmation must NOT unlock uninstall.
    assert!(parse_cli(&s(&["-uninstall", "-confirm-riot"])).is_err());
    // Scoped Gen3 confirmation must NOT attach to unrelated commands.
    assert!(parse_cli(&s(&["-status", "-confirm-gen3-40hx"])).is_err());
}

#[test]
fn read_only_commands_work_without_admin_and_emit_valid_json() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = MockCliBackend::new(tmp.path(), false, MockCliBackend::p30());

    let out = run_cmd(&["status", "--json", "--offline", "--lang", "vi"], &mut b).unwrap();
    assert_eq!(out.exit_code, 0);
    let parsed: StatusSnapshot = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(parsed.lang, "vi");
    assert!(parsed.offline);
    assert!(!parsed.firmware_allowed);

    let diag = run_cmd(
        &[
            "diagnose",
            "--offline",
            "--json",
            "--out",
            &tmp.path().display().to_string(),
        ],
        &mut b,
    )
    .unwrap();
    let diag_json: serde_json::Value = serde_json::from_str(&diag.stdout).unwrap();
    assert!(diag_json["report"].is_object());
    assert!(diag_json["json_path"]
        .as_str()
        .unwrap()
        .ends_with("diag.json"));

    let bench = run_cmd(
        &[
            "benchmark",
            "--cuda",
            "--opencl",
            "--bdf",
            "0000:01:00.0",
            "--save-baseline",
            "--compare",
            &tmp.path().join("prev.json").display().to_string(),
            "--json",
        ],
        &mut b,
    )
    .unwrap();
    let bench_json: BenchmarkOutput = serde_json::from_str(&bench.stdout).unwrap();
    assert!(bench_json.snapshot.cuda.is_some());
    assert!(bench_json.snapshot.opencl.is_some());
    assert!(bench_json.baseline_path.is_some());
    assert_eq!(
        b.last_bench.as_ref().unwrap().bdf.as_deref(),
        Some("0000:01:00.0")
    );

    assert_eq!(
        run_cmd(&["gen3", "status", "--json"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["csm", "scan", "--json"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["riot", "status", "--json"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["rebar", "status", "--json"], &mut b)
            .unwrap()
            .exit_code,
        0
    );

    // --help must succeed without admin.
    let err = parse_cli(&s(&["--help"])).unwrap_err();
    assert!(!err.use_stderr());
}

#[test]
fn language_selection_renders_vi_en_and_zh() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = MockCliBackend::new(tmp.path(), false, MockCliBackend::p30());

    let vi = run_cmd(&["status", "--lang", "vi"], &mut b).unwrap().stdout;
    let en = run_cmd(&["status", "-lang=en"], &mut b).unwrap().stdout;
    let zh = run_cmd(&["-json-status", "/lang=zh"], &mut b)
        .unwrap()
        .stdout;
    let zh_text = run_cmd(&["status", "/lang=zh"], &mut b).unwrap().stdout;

    assert!(vi.contains("Trạng thái CMP Unlock"));
    assert!(en.contains("CMP Unlock Status"));
    assert!(zh_text.contains("CMP Unlock 状态"));
    assert!(zh.contains("\"lang\": \"zh\""));
}

#[test]
fn mutating_commands_refuse_without_confirmation() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = MockCliBackend::new(tmp.path(), true, MockCliBackend::p40());

    let gen3_err = run_cmd(&["gen3", "enable"], &mut b).unwrap_err();
    assert!(matches!(gen3_err, CmpError::ConfirmationRequired(_)));
    assert!(gen3_err.to_string().contains("CMP 40HX"));

    for args in [
        &["riot", "optimize"][..],
        &["riot", "restore"][..],
        &["riot", "sign-efi"][..],
        &["install"][..],
        &["uninstall"][..],
        &["restore", "--all"][..],
        &["gen3", "disable"][..],
        &["csm", "watchdog-install"][..],
        &["csm", "watchdog-remove"][..],
        &["csm", "fix"][..],
        &["rebar", "setup", "--size-gb", "8"][..],
        &["rebar", "remove"][..],
        &["-scan", "-fix"][..],
    ] {
        let err = run_cmd(args, &mut b).unwrap_err();
        assert!(
            matches!(err, CmpError::ConfirmationRequired(_)),
            "expected ConfirmationRequired for {args:?}, got {err:?}"
        );
    }
    assert!(b.calls.borrow().is_empty());
}

#[test]
fn gen3_apply_30hx_is_explicit_and_never_runs_the_40hx_boot_action() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = MockCliBackend::new(tmp.path(), true, MockCliBackend::p30());
    run_cmd(&["gen3", "apply-30hx"], &mut b).unwrap();
    assert_eq!(*b.calls.borrow(), ["gen3_apply_30hx:silent=false"]);
    for profile in [MockCliBackend::p40(), None] {
        let mut wrong = MockCliBackend::new(tmp.path(), true, profile);
        assert!(run_cmd(&["gen3", "apply-30hx"], &mut wrong).is_err());
        assert!(wrong.calls.borrow().is_empty());
    }
}

#[test]
fn gen3_boot_and_40hx_actions_are_rejected_on_30hx_and_unknown_gpu() {
    let tmp = tempfile::tempdir().unwrap();
    for profile in [MockCliBackend::p30(), None] {
        let mut b = MockCliBackend::new(tmp.path(), true, profile);
        for args in [
            &["gen3", "enable", "--confirm-gen3-40hx"][..],
            &["-gen3-enable-40hx", "-confirm-gen3-40hx"][..],
            &["gen3", "apply", "--silent"][..],
            &["riot", "sign-efi", "--yes"][..],
        ] {
            let err = run_cmd(args, &mut b).unwrap_err();
            assert!(
                matches!(err, CmpError::SafetyRejected(_)),
                "expected SafetyRejected for {args:?}, got {err:?}"
            );
        }
        assert!(b.calls.borrow().is_empty());
    }
}

#[test]
fn non_admin_write_commands_return_access_denied() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = MockCliBackend::new(tmp.path(), false, MockCliBackend::p40());

    for args in [
        &["install", "--autostart", "--yes"][..],
        &["uninstall", "--yes"][..],
        &["restore", "--riot", "--gen3", "--all", "--yes"][..],
        &["gen3", "enable", "--confirm-gen3-40hx"][..],
        &["gen3", "apply", "--silent"][..],
        &["gen3", "disable"][..],
        &["csm", "fix", "--yes"][..],
        &["csm", "watchdog-install"][..],
        &["csm", "watchdog-remove"][..],
        &["riot", "optimize", "--yes"][..],
        &["riot", "restore", "--yes"][..],
        &["riot", "sign-efi", "--yes"][..],
        &["rebar", "setup", "--size-gb", "8", "--yes"][..],
        &["rebar", "remove", "--yes"][..],
        &["run-startup", "--silent"][..],
        &["-gen2-30hx", "-silent", "-batch"][..],
    ] {
        let err = run_cmd(args, &mut b).unwrap_err();
        assert!(
            matches!(err, CmpError::AccessDenied(_)),
            "expected AccessDenied for {args:?}, got {err:?}"
        );
    }
    assert!(b.calls.borrow().is_empty());
}

#[test]
fn confirmed_admin_commands_dispatch_all_subcommands() {
    let tmp = tempfile::tempdir().unwrap();
    let mut b = MockCliBackend::new(tmp.path(), true, MockCliBackend::p40());

    assert_eq!(
        run_cmd(&["install", "--autostart", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["uninstall", "--yes"], &mut b).unwrap().exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["restore", "--riot", "--gen3", "--all", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["-gen3-enable-40hx", "-confirm-gen3-40hx"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["gen3", "apply", "--silent"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["gen3", "disable", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["csm", "fix", "--yes"], &mut b).unwrap().exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["csm", "watchdog-install", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["csm", "watchdog-remove", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["-optimize", "-confirm-riot"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["riot", "restore", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["riot", "sign-efi", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["rebar", "setup", "--size-gb", "8", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(&["rebar", "remove", "--yes"], &mut b)
            .unwrap()
            .exit_code,
        0
    );
    assert_eq!(
        run_cmd(
            &["-gen2-30hx", "-silent", "-batch", "-exp-xp3g-30hx"],
            &mut b
        )
        .unwrap()
        .exit_code,
        0
    );

    let startup = b.last_startup.unwrap();
    assert!(startup.silent && startup.gen2_30hx && startup.batch && startup.exp_xp3g_30hx);
    let calls = b.calls.borrow();
    assert!(calls.contains(&"install:autostart=true".to_string()));
    assert!(calls.contains(&"gen3_enable".to_string()));
    assert!(calls.contains(&"riot_optimize".to_string()));
    assert!(calls.contains(&"rebar_setup:8".to_string()));
}

#[test]
fn text_outputs_error_formatting_and_edge_cases_are_covered() {
    use cmp_unlock::benchmark::compare_snapshots;
    use cmp_unlock::cli::{format_cli_error, Cli};

    struct CustomRebarBackend {
        inner: MockCliBackend,
        setup_res: RebarOpResult,
        remove_res: RebarOpResult,
        opencl_fp16: bool,
        with_diff: bool,
    }

    impl CliBackend for CustomRebarBackend {
        fn lang_file_path(&self) -> PathBuf {
            self.inner.lang_file_path()
        }
        fn is_admin(&self) -> bool {
            self.inner.is_admin()
        }
        fn detected_profile(&self) -> Option<GpuProfile> {
            self.inner.detected_profile()
        }
        fn status(&self, lang: Lang, offline: bool) -> CmpResult<StatusSnapshot> {
            self.inner.status(lang, offline)
        }
        fn diagnose(
            &self,
            offline: bool,
            out_dir: Option<&Path>,
        ) -> CmpResult<(DiagnosticReport, Option<ExportedReportPaths>)> {
            self.inner.diagnose(offline, out_dir)
        }
        fn benchmark(&mut self, opts: &BenchmarkOpts) -> CmpResult<BenchmarkOutput> {
            let mut out = self.inner.benchmark(opts)?;
            if let Some(o) = &mut out.snapshot.opencl {
                o.fp16_supported = self.opencl_fp16;
            }
            if self.with_diff {
                out.diff = Some(compare_snapshots(&out.snapshot, &out.snapshot));
            }
            Ok(out)
        }
        fn install(&mut self, autostart: bool, confirmed: bool) -> CmpResult<String> {
            self.inner.install(autostart, confirmed)
        }
        fn install_autostart(&mut self, confirmed: bool) -> CmpResult<String> {
            self.inner.install_autostart(confirmed)
        }
        fn uninstall(&mut self, confirmed: bool) -> CmpResult<String> {
            self.inner.uninstall(confirmed)
        }
        fn restore(&mut self, r: bool, g: bool, a: bool, c: bool) -> CmpResult<String> {
            self.inner.restore(r, g, a, c)
        }
        fn gen3_status(&self) -> CmpResult<Gen3StatusOutput> {
            self.inner.gen3_status()
        }
        fn gen3_enable(&mut self, confirmed: bool) -> CmpResult<String> {
            self.inner.gen3_enable(confirmed)
        }
        fn gen3_apply(&mut self, silent: bool) -> CmpResult<String> {
            self.inner.gen3_apply(silent)
        }
        fn gen3_apply_30hx(&mut self, silent: bool) -> CmpResult<String> {
            self.inner.gen3_apply_30hx(silent)
        }
        fn gen3_disable(&mut self) -> CmpResult<String> {
            self.inner.gen3_disable()
        }
        fn csm_scan(&self) -> CmpResult<SystemDiagnostic> {
            self.inner.csm_scan()
        }
        fn csm_fix(&mut self, confirmed: bool) -> CmpResult<Vec<String>> {
            self.inner.csm_fix(confirmed)
        }
        fn csm_watchdog_install(&mut self) -> CmpResult<Vec<String>> {
            self.inner.csm_watchdog_install()
        }
        fn csm_watchdog_remove(&mut self) -> CmpResult<Vec<String>> {
            self.inner.csm_watchdog_remove()
        }
        fn riot_status(&self, lang: Lang) -> CmpResult<RiotStatus> {
            self.inner.riot_status(lang)
        }
        fn riot_optimize(&mut self, confirmed: bool) -> CmpResult<String> {
            self.inner.riot_optimize(confirmed)
        }
        fn riot_restore(&mut self, confirmed: bool) -> CmpResult<String> {
            self.inner.riot_restore(confirmed)
        }
        fn riot_sign_efi(&mut self, lang: Lang, confirmed: bool) -> CmpResult<String> {
            self.inner.riot_sign_efi(lang, confirmed)
        }
        fn rebar_status(&self) -> CmpResult<RebarStatus> {
            self.inner.rebar_status()
        }
        fn rebar_setup(
            &mut self,
            _lang: Lang,
            _size_gb: u32,
            _confirmed: bool,
        ) -> CmpResult<RebarOpResult> {
            Ok(self.setup_res.clone())
        }
        fn rebar_remove(&mut self, _lang: Lang, _confirmed: bool) -> CmpResult<RebarOpResult> {
            Ok(self.remove_res.clone())
        }
        fn run_startup(&mut self, opts: &RunStartupOpts) -> CmpResult<String> {
            self.inner.run_startup(opts)
        }
    }

    let tmp = tempfile::tempdir().unwrap();
    let mut b = CustomRebarBackend {
        inner: MockCliBackend::new(tmp.path(), true, MockCliBackend::p40()),
        setup_res: RebarOpResult {
            success: false,
            message: "setup fallback".to_string(),
            error: Some("laptop blocked".to_string()),
            ..RebarOpResult::default()
        },
        remove_res: RebarOpResult {
            success: false,
            message: "remove fallback".to_string(),
            error: None,
            ..RebarOpResult::default()
        },
        opencl_fp16: false,
        with_diff: true,
    };

    // Empty command returns empty stdout.
    let empty = Cli {
        lang: None,
        json: false,
        silent: false,
        offline: false,
        yes: false,
        elevated: false,
        command: None,
    };
    assert_eq!(execute_cli(&empty, &mut b).unwrap().stdout, "");

    // format_cli_error text & json
    let e_txt = format_cli_error(false, &CmpError::Other("oops".to_string()));
    assert_eq!(e_txt.exit_code, 1);
    assert_eq!(e_txt.stderr, "oops\n");
    let e_json = format_cli_error(true, &CmpError::Other("oops".to_string()));
    assert_eq!(e_json.exit_code, 1);
    assert!(e_json.stderr.contains("\"ok\":false"));

    // Restore without flags fails.
    let CliAction::Command(cli) = parse_cli(&s(&["restore", "--yes"])).unwrap() else {
        panic!("expected command");
    };
    assert!(execute_cli(&cli, &mut b).is_err());

    // Diagnose text with and without --out.
    for args in [
        vec!["diagnose", "--offline"],
        vec!["diagnose", "--out", &tmp.path().display().to_string()],
        vec!["diagnose", "--json"],
    ] {
        let CliAction::Command(c) =
            parse_cli(&args.iter().map(|v| v.to_string()).collect::<Vec<_>>()).unwrap()
        else {
            panic!("expected command");
        };
        let out = execute_cli(&c, &mut b).unwrap();
        assert_eq!(out.exit_code, 0);
    }

    // Benchmark text variants: cuda-only, opencl-only (fp16 off & on), both + baseline + diff.
    for args in [
        &["benchmark", "--cuda"][..],
        &["benchmark", "--opencl"][..],
        &["benchmark", "--save-baseline", "--json"][..],
    ] {
        let CliAction::Command(c) = parse_cli(&s(args)).unwrap() else {
            panic!("expected command");
        };
        let out = execute_cli(&c, &mut b).unwrap();
        assert_eq!(out.exit_code, 0);
    }
    b.opencl_fp16 = true;
    let CliAction::Command(c) = parse_cli(&s(&["benchmark", "--save-baseline"])).unwrap() else {
        panic!("expected command");
    };
    let bench_txt = execute_cli(&c, &mut b).unwrap().stdout;
    assert!(
        bench_txt.contains("CUDA:")
            && bench_txt.contains("OpenCL:")
            && bench_txt.contains("baseline:")
            && bench_txt.contains("compare: attached")
    );

    // Non-JSON text outputs across subcommands.
    for args in [
        &["gen3", "status"][..],
        &["gen3", "apply"][..],
        &["csm", "scan"][..],
        &["riot", "status"][..],
        &["rebar", "status"][..],
        &["restore", "--riot", "--yes"][..],
        &["restore", "--gen3", "--yes"][..],
        &["install", "--yes", "--json"][..],
        &["gen3", "apply", "--silent"][..],
        &["run-startup", "--batch", "--silent"][..],
    ] {
        let CliAction::Command(c) = parse_cli(&s(args)).unwrap() else {
            panic!("expected command");
        };
        assert_eq!(execute_cli(&c, &mut b).unwrap().exit_code, 0);
    }

    // Rebar failure branches (JSON exit_code=1 + text error Some / None).
    for (args, expect_err) in [
        (&["rebar", "setup", "--size-gb", "8", "--yes"][..], true),
        (&["rebar", "remove", "--yes"][..], true),
        (
            &["rebar", "setup", "--size-gb", "8", "--yes", "--json"][..],
            false,
        ),
        (&["rebar", "remove", "--yes", "--json"][..], false),
    ] {
        let CliAction::Command(c) = parse_cli(&s(args)).unwrap() else {
            panic!("expected command");
        };
        let res = execute_cli(&c, &mut b);
        if expect_err {
            assert!(res.is_err());
        } else {
            let out = res.unwrap();
            assert_eq!(out.exit_code, 1);
            let parsed: serde_json::Value = serde_json::from_str(&out.stdout).unwrap();
            assert_eq!(parsed["ok"], serde_json::Value::Bool(false));
        }
    }

    // Legacy normalization edge cases: -fix alone, trailing -lang, slash flags, version, modern + legacy flags.
    assert_eq!(normalize_legacy_args(&s(&["-fix"])), s(&["csm", "fix"]));
    assert_eq!(
        normalize_legacy_args(&s(&[
            "/offline",
            "/json",
            "/silent",
            "/yes",
            "-elevated",
            "-lang"
        ])),
        s(&[
            "--offline",
            "--json",
            "--silent",
            "--yes",
            "--elevated",
            "--lang"
        ])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["status", "-json", "extra"])),
        s(&["status", "extra", "--json"])
    );
    assert_eq!(
        normalize_legacy_args(&s(&["-v", "--version", "-h"])),
        s(&["-v", "--version", "-h"])
    );
    assert!(parse_cli(&s(&["--version"])).is_err());
    assert!(parse_cli(&s(&["--unknown-flag"])).is_err());
}
