use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use cmp_unlock::config::{DriverStrategy, Gen2RetryPolicy};
use cmp_unlock::i18n::{tr, Lang};
use cmp_unlock::platform::PathConfig;
use cmp_unlock::ui::state::{AppState, ConfirmModal, JobEvent, NavTab, UiAction, UiSnapshot};
use cmp_unlock::ui::theme::ThemeMode;
use cmp_unlock::ui::CmpUnlockApp;
use cmp_unlock::update::UpdateCheckResult;
use cmp_unlock::APP_VERSION_TAG;

fn ui_context() -> egui::Context {
    let ctx = egui::Context::default();
    assert!(cmp_unlock::i18n::configure_egui_fonts(
        &ctx,
        &test_paths().fonts_dir()
    ));
    ctx
}

fn test_paths() -> PathConfig {
    PathConfig {
        program_data: PathBuf::from("test-program-data"),
        program_files: PathBuf::from("test-program-files"),
        system_root: PathBuf::from("test-system-root"),
        local_app_data: PathBuf::from("test-local-app-data"),
    }
}

fn collect_rendered_text(output: &egui::FullOutput) -> Vec<String> {
    let mut texts = Vec::new();
    for clipped in &output.shapes {
        collect_shape_text(&clipped.shape, &mut texts);
    }
    texts
}

fn collect_shape_text(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.job.text.clone()),
        egui::Shape::Vec(list) => {
            for s in list {
                collect_shape_text(s, out);
            }
        }
        _ => {}
    }
}

fn render_once(ctx: &egui::Context, app: &mut CmpUnlockApp) -> egui::FullOutput {
    ctx.run(egui::RawInput::default(), |ctx| {
        app.render_frame(ctx);
    })
}

fn assert_no_leaked_i18n_keys(texts: &[String], context: &str) {
    for t in texts {
        for prefix in ["rust.", "aio.", "riot.", "check.", "common."] {
            assert!(
                !t.starts_with(prefix),
                "leaked raw i18n key '{t}' in {context}"
            );
        }
    }
}

#[test]
fn all_8_screens_all_3_langs_both_themes_render_cleanly() {
    let ctx = ui_context();
    for lang in Lang::ALL {
        for theme in [ThemeMode::Dark, ThemeMode::Light] {
            let mut state = AppState::from_snapshot(
                lang,
                test_paths(),
                UiSnapshot::sample_40hx(lang).with_benchmark_data(),
            );
            state.theme = theme;
            let mut app = CmpUnlockApp::new_offline(state);

            for tab in NavTab::ALL {
                app.state.tab = tab;
                let out = render_once(&ctx, &mut app);
                let texts = collect_rendered_text(&out);
                assert!(
                    !texts.is_empty(),
                    "empty render for {lang:?}/{theme:?}/{tab:?}"
                );
                assert_no_leaked_i18n_keys(&texts, &format!("{lang:?}/{theme:?}/{tab:?}"));
                let expected_title = tr(lang, "rust.app.title");
                assert!(
                    texts.iter().any(|s| s.contains(expected_title)),
                    "missing header title for {lang:?}/{theme:?}/{tab:?}"
                );
            }
        }
    }
}

#[test]
fn all_gpu_scenarios_and_banners_render_without_leaks() {
    let ctx = ui_context();
    let lang = Lang::Vi;
    let scenarios: Vec<(&str, UiSnapshot)> = vec![
        ("30hx", UiSnapshot::sample_30hx(lang)),
        ("40hx", UiSnapshot::sample_40hx(lang)),
        ("multi_gpu", UiSnapshot::sample_multi_gpu(lang)),
        ("unsupported", UiSnapshot::sample_unsupported_gpu(lang)),
        ("no_gpu", UiSnapshot::sample_no_gpu(lang)),
        ("non_admin", UiSnapshot::sample_non_admin(lang)),
        (
            "update_stable",
            UiSnapshot::sample_30hx(lang).with_update_banner("v4.1.0", false),
        ),
        (
            "update_rc",
            UiSnapshot::sample_40hx(lang).with_update_banner("v4.1.0-rc1", true),
        ),
        (
            "legacy_migration",
            UiSnapshot::sample_30hx(lang).with_legacy_migration(),
        ),
        (
            "bench_and_leftovers",
            UiSnapshot::sample_40hx(lang)
                .with_benchmark_data()
                .with_leftovers(),
        ),
    ];

    for (name, snap) in scenarios {
        let state = AppState::from_snapshot(lang, test_paths(), snap);
        let mut app = CmpUnlockApp::new_offline(state);
        for tab in [
            NavTab::Overview,
            NavTab::Unlock,
            NavTab::PcieRebar,
            NavTab::Riot,
            NavTab::Benchmark,
            NavTab::Diagnostics,
            NavTab::Recovery,
            NavTab::Settings,
        ] {
            app.state.tab = tab;
            let out = render_once(&ctx, &mut app);
            let texts = collect_rendered_text(&out);
            assert_no_leaked_i18n_keys(&texts, &format!("{name}/{tab:?}"));
        }
    }
}

#[test]
fn idle_gen1_vs_tls_gen2_is_clearly_distinguished() {
    let ctx = ui_context();
    let state = AppState::from_snapshot(Lang::En, test_paths(), UiSnapshot::sample_30hx(Lang::En));
    let mut app = CmpUnlockApp::new_offline(state);
    let out = render_once(&ctx, &mut app);
    let joined = collect_rendered_text(&out).join("\n");
    assert!(joined.contains("TLS: Gen2"));
    assert!(joined.contains("Live: Gen1 x16"));
}

#[test]
fn tu116_offers_a_separate_live_gen3_action_without_40hx_efi() {
    let mut state =
        AppState::from_snapshot(Lang::En, test_paths(), UiSnapshot::sample_30hx(Lang::En));
    state.snapshot.is_admin = true;
    state.tab = NavTab::PcieRebar;
    let mut app = CmpUnlockApp::new_offline(state);
    let ctx = ui_context();
    assert!(!app.state.can_use_40hx_firmware());
    click_label(&ctx, &mut app, tr(Lang::En, "rust.gen3.apply_30hx"));
    assert!(app.state.pending_actions.is_empty());
    assert!(app.state.confirm_modal());
    assert_eq!(app.state.pending_actions, vec![UiAction::ApplyGen3Tu116]);
}

#[test]
fn gen3_safety_lockout_on_30hx_unsupported_and_no_gpu() {
    for snap in [
        UiSnapshot::sample_30hx(Lang::Vi),
        UiSnapshot::sample_unsupported_gpu(Lang::Vi),
        UiSnapshot::sample_no_gpu(Lang::Vi),
        UiSnapshot::sample_multi_gpu(Lang::Vi), // 30HX selected by default -> locked out
    ] {
        let mut state = AppState::from_snapshot(Lang::Vi, test_paths(), snap);
        assert!(!state.can_use_40hx_firmware());
        assert!(!state.snapshot.gen3_opt_in_active);
        state.open_modal(ConfirmModal::Gen3Enable40hx);
        state.gen3_risk_ack = true;
        assert!(!state.confirm_modal());
        assert!(state.pending_actions.is_empty());
    }
}

#[test]
fn gen3_modal_confirm_stays_disabled_until_checkbox_ticked_and_cancel_resets() {
    let ctx = ui_context();
    let state = AppState::from_snapshot(Lang::Vi, test_paths(), UiSnapshot::sample_40hx(Lang::Vi));
    let mut app = CmpUnlockApp::new_offline(state);
    app.state.tab = NavTab::PcieRebar;
    assert!(!app.state.snapshot.gen3_opt_in_active);
    assert!(!app.state.gen3_risk_ack);

    // Open modal -> checkbox starts unchecked -> confirm refused.
    app.state.open_modal(ConfirmModal::Gen3Enable40hx);
    let out = render_once(&ctx, &mut app);
    let texts = collect_rendered_text(&out);
    assert_no_leaked_i18n_keys(&texts, "gen3_modal_unchecked");
    assert!(texts
        .iter()
        .any(|s| s.contains(tr(Lang::Vi, "rust.gen3.warning_title"))));
    assert!(!app.state.confirm_modal());
    assert!(app.state.pending_actions.is_empty());
    assert_eq!(app.state.modal, Some(ConfirmModal::Gen3Enable40hx));

    // Tick checkbox -> render -> confirm now succeeds and queues experimental enable.
    app.state.gen3_risk_ack = true;
    let out_checked = render_once(&ctx, &mut app);
    assert_no_leaked_i18n_keys(&collect_rendered_text(&out_checked), "gen3_modal_checked");
    assert!(app.state.confirm_modal());
    assert_eq!(app.state.modal, None);
    assert!(!app.state.gen3_risk_ack);
    assert_eq!(
        app.state.pending_actions,
        vec![UiAction::SetGen3Experimental(true)]
    );

    // Reopen, tick, then cancel -> risk checkbox resets to false.
    app.state.open_modal(ConfirmModal::Gen3Enable40hx);
    app.state.gen3_risk_ack = true;
    app.state.close_modal();
    assert_eq!(app.state.modal, None);
    assert!(!app.state.gen3_risk_ack);
}

#[test]
fn uninstall_all_and_other_modals_open_cancel_and_confirm() {
    let ctx = ui_context();
    let state = AppState::from_snapshot(
        Lang::Zh,
        test_paths(),
        UiSnapshot::sample_30hx(Lang::Zh).with_legacy_migration(),
    );
    let mut app = CmpUnlockApp::new_offline(state);

    for (modal, expected_action) in [
        (ConfirmModal::UninstallAll, UiAction::UninstallAll),
        (ConfirmModal::AutoStartInstall, UiAction::SetAutostart(true)),
        (ConfirmModal::LegacyMigrate, UiAction::MigrateLegacy),
        (ConfirmModal::RiotOptimize, UiAction::RiotOptimize),
    ] {
        app.state.pending_actions.clear();
        app.state.open_modal(modal);
        let out = render_once(&ctx, &mut app);
        assert_no_leaked_i18n_keys(&collect_rendered_text(&out), &format!("{modal:?}"));
        app.state.close_modal();
        assert!(app.state.pending_actions.is_empty());

        app.state.open_modal(modal);
        assert!(app.state.confirm_modal());
        assert_eq!(app.state.pending_actions, vec![expected_action]);
    }
}

#[test]
fn update_banner_shows_versions_and_dismiss_never_auto_downloads() {
    let ctx = ui_context();
    let snap = UiSnapshot::sample_30hx(Lang::En).with_update_banner("v4.2.0", false);
    let state = AppState::from_snapshot(Lang::En, test_paths(), snap);
    let mut app = CmpUnlockApp::new_offline(state);

    assert!(app.state.snapshot.update_banner_visible());
    let joined = collect_rendered_text(&render_once(&ctx, &mut app)).join("\n");
    assert!(joined.contains("v4.2.0"));
    assert!(joined.contains(APP_VERSION_TAG));

    app.state.dismiss_update();
    assert!(!app.state.snapshot.update_banner_visible());
    assert_eq!(app.state.pending_actions, vec![UiAction::DismissUpdate]);
}

#[test]
fn background_job_channel_updates_ui_non_blockingly() {
    let (tx, rx) = mpsc::channel();
    let mut state =
        AppState::from_snapshot(Lang::Vi, test_paths(), UiSnapshot::sample_30hx(Lang::Vi));
    state.busy = true;
    state.job_rx = Some(rx);

    tx.send(JobEvent::Log("step 1".to_string())).unwrap();
    tx.send(JobEvent::UpdateChecked(UpdateCheckResult {
        current_version: APP_VERSION_TAG.to_string(),
        available: true,
        latest_version: Some("v4.0.1".to_string()),
        is_prerelease: false,
    }))
    .unwrap();
    tx.send(JobEvent::Finished {
        message: "done".to_string(),
        ok: true,
    })
    .unwrap();
    drop(tx);

    state.poll_jobs();
    assert!(!state.busy);
    assert!(state.job_rx.is_none());
    assert!(state.snapshot.update_banner_visible());
    assert!(state.snapshot.logs.iter().any(|l| l == "step 1"));
    assert_eq!(state.snapshot.last_status_message.as_deref(), Some("done"));
}

fn find_text_center(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    let mut found = None;
    for clipped in &output.shapes {
        find_shape_text_center(&clipped.shape, label, &mut found);
    }
    found.unwrap_or_else(|| panic!("button/text '{label}' not found in rendered frame"))
}

fn find_shape_text_center(shape: &egui::Shape, label: &str, out: &mut Option<egui::Pos2>) {
    match shape {
        egui::Shape::Text(t) if t.galley.job.text == label => {
            *out = Some(t.galley.rect.translate(t.pos.to_vec2()).center());
        }
        egui::Shape::Vec(list) => {
            for s in list {
                find_shape_text_center(s, label, out);
            }
        }
        _ => {}
    }
}

fn click_label(ctx: &egui::Context, app: &mut CmpUnlockApp, label: &str) {
    click_at_size(ctx, app, label, [1280., 820.]);
}

fn click_at_size(ctx: &egui::Context, app: &mut CmpUnlockApp, label: &str, size: [f32; 2]) {
    let screen = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), size.into()));
    // A centered modal can already contain text while its first frame still uses the previous size.
    let mut render = || {
        ctx.run(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| app.render_frame(ctx),
        )
    };
    let _ = render();
    let pos = find_text_center(&render(), label);
    for pressed in [true, false] {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| app.render_frame(ctx),
        );
    }
}

#[test]
fn real_clicks_exercise_header_sidebar_banners_and_all_modals() {
    let ctx = ui_context();
    let snap = UiSnapshot::sample_40hx(Lang::En)
        .with_update_banner("v4.3.0", false)
        .with_legacy_migration();
    let mut state = AppState::from_snapshot(Lang::En, test_paths(), snap);
    state.snapshot.is_admin = false;
    state.busy = true;
    state.snapshot.last_status_message = Some("status note".to_string());
    let mut app = CmpUnlockApp::new_offline(state);

    // Click theme toggle in header
    assert_eq!(app.state.theme, ThemeMode::Dark);
    let theme_label = tr(Lang::En, app.state.theme.label_key()).to_string();
    click_label(&ctx, &mut app, &theme_label);
    assert_eq!(app.state.theme, ThemeMode::Light);

    // Click sidebar nav tabs
    for tab in [NavTab::Unlock, NavTab::PcieRebar, NavTab::Overview] {
        let label = tr(Lang::En, tab.label_key()).to_string();
        click_label(&ctx, &mut app, &label);
        assert_eq!(app.state.tab, tab);
    }

    // Click non-admin elevate banner button & update dismiss button
    click_label(&ctx, &mut app, tr(Lang::En, "rust.admin.elevate_btn"));
    assert!(app.state.pending_actions.contains(&UiAction::ElevateAdmin));
    click_label(&ctx, &mut app, tr(Lang::En, "rust.update.dismiss_btn"));
    assert!(!app.state.snapshot.update_banner_visible());
    assert!(app.state.pending_actions.contains(&UiAction::DismissUpdate));

    // Legacy migration banner click opens modal (needs admin & not busy)
    app.state.snapshot.is_admin = true;
    app.state.busy = false;
    click_label(&ctx, &mut app, tr(Lang::En, "rust.migration.migrate_btn"));
    assert_eq!(app.state.modal, Some(ConfirmModal::LegacyMigrate));
    click_label(
        &ctx,
        &mut app,
        tr(Lang::En, "rust.autostart.confirm_cancel"),
    );
    assert_eq!(app.state.modal, None);

    // Click cancel and confirm on all 5 ConfirmModal variants
    for (modal, confirm_key, expected_action) in [
        (
            ConfirmModal::UninstallAll,
            "aio.modal.confirm",
            UiAction::UninstallAll,
        ),
        (
            ConfirmModal::AutoStartInstall,
            "rust.autostart.confirm_accept",
            UiAction::SetAutostart(true),
        ),
        (
            ConfirmModal::LegacyMigrate,
            "rust.migration.migrate_btn",
            UiAction::MigrateLegacy,
        ),
        (
            ConfirmModal::RiotOptimize,
            "aio.modal.confirm",
            UiAction::RiotOptimize,
        ),
    ] {
        app.state.pending_actions.clear();
        app.state.open_modal(modal);
        click_label(
            &ctx,
            &mut app,
            tr(Lang::En, "rust.autostart.confirm_cancel"),
        );
        assert_eq!(app.state.modal, None);
        assert!(app.state.pending_actions.is_empty());

        app.state.open_modal(modal);
        click_label(&ctx, &mut app, tr(Lang::En, confirm_key));
        assert_eq!(app.state.modal, None);
        assert_eq!(app.state.pending_actions, vec![expected_action]);
    }

    // Gen3 modal: click checkbox, click cancel (resets), reopen, click checkbox, click confirm
    app.state.pending_actions.clear();
    app.state.open_modal(ConfirmModal::Gen3Enable40hx);
    click_label(&ctx, &mut app, tr(Lang::En, "rust.gen3.confirm_checkbox"));
    assert!(app.state.gen3_risk_ack);
    click_label(
        &ctx,
        &mut app,
        tr(Lang::En, "rust.autostart.confirm_cancel"),
    );
    assert!(!app.state.gen3_risk_ack);

    app.state.open_modal(ConfirmModal::Gen3Enable40hx);
    click_label(&ctx, &mut app, tr(Lang::En, "rust.gen3.confirm_checkbox"));
    click_label(&ctx, &mut app, tr(Lang::En, "rust.gen3.enable_btn"));
    assert_eq!(
        app.state.pending_actions,
        vec![UiAction::SetGen3Experimental(true)]
    );

    // Poll JobEvent::Finished { ok: false } through render_frame
    let (tx, rx) = mpsc::channel();
    app.state.busy = true;
    app.state.job_rx = Some(rx);
    tx.send(JobEvent::Log("working".to_string())).unwrap();
    tx.send(JobEvent::Finished {
        message: "failed job".to_string(),
        ok: false,
    })
    .unwrap();
    drop(tx);
    let _ = render_once(&ctx, &mut app);
    assert!(!app.state.busy);
    assert_eq!(
        app.state.snapshot.last_status_message.as_deref(),
        Some("failed job")
    );
}

#[test]
fn mixed_cmp_cannot_target_automatic_writes_or_share_results() {
    let mut state = AppState::from_snapshot(
        Lang::En,
        test_paths(),
        UiSnapshot::sample_multi_gpu(Lang::En),
    );
    state.snapshot.cuda_last = Some(Default::default());
    state.select_gpu(1);
    assert_eq!(state.primary_gpu().unwrap().bdf, "0000:05:00.0");
    assert!(state.snapshot.cuda_last.is_none());
    assert!(!state.can_use_40hx_firmware());
    state.queue_action(UiAction::UnlockGen2 { force_root: false });
    assert!(state.pending_actions.is_empty());
}

#[test]
fn efi_install_requires_a_distinct_confirmation() {
    let mut state =
        AppState::from_snapshot(Lang::Vi, test_paths(), UiSnapshot::sample_40hx(Lang::Vi));
    state.queue_action(UiAction::InstallEfi40hx);
    assert!(state.pending_actions.is_empty());
    state.close_modal();
    assert!(!state.confirm_modal());
    state.queue_action(UiAction::InstallEfi40hx);
    assert!(state.confirm_modal());
    assert_eq!(state.pending_actions, vec![UiAction::InstallEfi40hx]);
}

#[test]
fn save_policy_modal_blocks_strategy_changes_and_navigation() {
    let ctx = ui_context();
    let lang = Lang::En;
    let mut state = AppState::from_snapshot(lang, test_paths(), UiSnapshot::sample_40hx(lang));
    state.tab = NavTab::Settings;
    state.snapshot.driver_strategy = DriverStrategy::Watchdog;
    let mut app = CmpUnlockApp::new_offline(state);
    click_label(&ctx, &mut app, tr(lang, "rust.unlock.save_policy_btn"));
    let modal = Some(ConfirmModal::SystemChange(UiAction::SavePolicy));
    assert_eq!(app.state.modal, modal);

    for key in ["rust.unlock.strategy_transient", NavTab::Unlock.label_key()] {
        click_label(&ctx, &mut app, tr(lang, key));
        assert_eq!(app.state.snapshot.driver_strategy, DriverStrategy::Watchdog);
        assert_eq!(app.state.tab, NavTab::Settings);
        assert_eq!(app.state.modal, modal);
        assert!(app.state.pending_actions.is_empty());
    }
}

#[test]
fn busy_frames_keep_polling_until_job_finishes_without_input() {
    let ctx = ui_context();
    let (tx, rx) = mpsc::channel();
    let mut state = AppState::new(Lang::En, test_paths());
    state.busy = true;
    state.job_rx = Some(rx);
    let mut app = CmpUnlockApp::new_offline(state);

    for frame in 0..45 {
        let input = egui::RawInput {
            time: Some(f64::from(frame) / 30.0),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| app.render_frame(ctx));
        assert!(app.state.busy);
        assert!(out.viewport_output[&egui::ViewportId::ROOT].repaint_delay < Duration::MAX);
    }
    tx.send(JobEvent::Finished {
        message: "done".into(),
        ok: true,
    })
    .unwrap();
    render_once(&ctx, &mut app);
    assert!(!app.state.busy);
    assert_eq!(
        app.state.snapshot.last_status_message.as_deref(),
        Some("done")
    );
}

#[test]
fn same_gpu_refresh_preserves_policy_and_does_not_invent_desktop_verification() {
    let retry = Gen2RetryPolicy {
        count: 5,
        interval_min: 2,
    };
    for verified in [false, true] {
        let mut snap = UiSnapshot::sample_40hx(Lang::En).with_legacy_migration();
        snap.driver_strategy = DriverStrategy::Watchdog;
        snap.retry_policy = retry;
        if !verified {
            snap.laptop_check = UiSnapshot::default().laptop_check;
        }
        let mut state = AppState::from_snapshot(Lang::En, test_paths(), snap);
        let (tx, rx) = mpsc::channel();
        state.job_rx = Some(rx);
        let mut refreshed = UiSnapshot::sample_40hx(Lang::En);
        refreshed.laptop_check = UiSnapshot::default().laptop_check;
        refreshed.secure_boot_on = true;
        tx.send(JobEvent::SnapshotUpdated(Box::new(refreshed)))
            .unwrap();
        state.poll_jobs();
        assert!(state.snapshot.secure_boot_on);
        assert_eq!(state.snapshot.laptop_check.is_safe_desktop(), verified);
        assert_eq!(state.snapshot.driver_strategy, DriverStrategy::Watchdog);
        assert_eq!(state.snapshot.retry_policy, retry);
        assert!(state.snapshot.has_legacy_items());
    }
}

#[test]
fn fresh_laptop_detection_overrides_previously_verified_desktop() {
    let lang = Lang::En;
    let mut state = AppState::from_snapshot(lang, test_paths(), UiSnapshot::sample_40hx(lang));
    assert!(state.snapshot.laptop_check.is_safe_desktop());
    let (tx, rx) = mpsc::channel();
    state.job_rx = Some(rx);
    let mut refreshed = UiSnapshot::sample_40hx(lang);
    refreshed.laptop_check.is_laptop = true;
    refreshed.laptop_check.details.clear();
    tx.send(JobEvent::SnapshotUpdated(Box::new(refreshed)))
        .unwrap();
    state.poll_jobs();
    assert!(state.snapshot.laptop_check.is_laptop);
    assert!(!state.snapshot.laptop_check.is_safe_desktop());
}

#[test]
fn recovery_only_claims_clean_after_an_empty_scan() {
    let ctx = ui_context();
    let mut app = CmpUnlockApp::new_offline(AppState::new(Lang::En, test_paths()));
    app.state.tab = NavTab::Recovery;
    let text = collect_rendered_text(&render_once(&ctx, &mut app)).join("\n");
    assert!(text.contains(tr(Lang::En, "rust.recovery.title")));
    let clean = tr(Lang::En, "rust.recovery.clean_badge");
    assert!(!text.contains(clean));

    let (tx, rx) = mpsc::channel();
    app.state.job_rx = Some(rx);
    tx.send(JobEvent::LeftoversChecked(Vec::new())).unwrap();
    app.state.poll_jobs();
    let text = collect_rendered_text(&render_once(&ctx, &mut app)).join("\n");
    assert!(text.contains(clean));
}

#[test]
fn efi_install_confirmation_discloses_efi_and_gsp_in_every_language() {
    for lang in Lang::ALL {
        let ctx = ui_context();
        let state = AppState::from_snapshot(lang, test_paths(), UiSnapshot::sample_40hx(lang));
        let mut app = CmpUnlockApp::new_offline(state);
        let background = collect_rendered_text(&render_once(&ctx, &mut app));
        app.state.queue_action(UiAction::InstallEfi40hx);
        render_once(&ctx, &mut app);
        let mut dialog = collect_rendered_text(&render_once(&ctx, &mut app));
        dialog.retain(|text| !background.contains(text));
        for term in ["EFI", "GSP"] {
            assert!(
                dialog.iter().any(|text| text.contains(term)),
                "missing {term} in {lang:?} confirmation: {dialog:?}"
            );
        }
    }
}

#[test]
fn unknown_gpu_does_not_get_30hx_specific_advice() {
    let lang = Lang::Vi;
    for mut snap in [
        UiSnapshot::sample_no_gpu(lang),
        UiSnapshot::sample_unsupported_gpu(lang),
    ] {
        snap.secure_boot_on = true;
        let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(lang, test_paths(), snap));
        let ctx = ui_context();
        for tab in [NavTab::Unlock, NavTab::PcieRebar, NavTab::Overview] {
            app.state.tab = tab;
            let text = collect_rendered_text(&render_once(&ctx, &mut app)).join("\n");
            for key in [
                "check.gsp.na_30hx",
                "rust.gen3.default_gen2_note",
                "check.sb.on_30hx",
            ] {
                assert!(!text.contains(tr(lang, key)), "{tab:?}: {key}");
            }
        }
    }
}

#[test]
fn compact_view_keeps_confirmation_buttons_on_screen() {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 420.0));
    for lang in Lang::ALL {
        let ctx = ui_context();
        let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
            lang,
            test_paths(),
            UiSnapshot::sample_40hx(lang),
        ));
        app.state.open_modal(ConfirmModal::UninstallAll);
        let mut frame = || {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| app.render_frame(ctx),
            )
        };
        frame();
        frame();
        let output = frame();
        for key in ["rust.autostart.confirm_cancel", "aio.modal.confirm"] {
            assert!(
                screen.contains(find_text_center(&output, tr(lang, key))),
                "{lang:?}: {key}"
            );
        }
    }
}

#[test]
fn benchmark_retry_replaces_old_error_and_discards_failed_measurements() {
    let mut sample = UiSnapshot::sample_40hx(Lang::En).with_benchmark_data();
    let mut state = AppState::new(Lang::En, test_paths());
    let (tx, rx) = mpsc::channel();
    state.job_rx = Some(rx);
    let mut cuda = sample.cuda_last.take().unwrap();
    let mut opencl = sample.opencl_last.take().unwrap();
    for (error, success) in [
        (
            JobEvent::CudaBenchDone(Err("old failure".into())),
            JobEvent::CudaBenchDone(Ok(cuda.clone())),
        ),
        (
            JobEvent::OpenClBenchDone(Err("old failure".into())),
            JobEvent::OpenClBenchDone(Ok(opencl.clone())),
        ),
    ] {
        tx.send(error).unwrap();
        state.poll_jobs();
        assert!(!state.snapshot.last_status_ok);
        tx.send(success).unwrap();
        state.poll_jobs();
        assert!(state.snapshot.last_status_ok);
        assert_ne!(
            state.snapshot.last_status_message.as_deref(),
            Some("old failure")
        );
    }
    cuda.status = "failed".into();
    opencl.status = "failed".into();
    tx.send(JobEvent::CudaBenchDone(Ok(cuda))).unwrap();
    tx.send(JobEvent::OpenClBenchDone(Ok(opencl))).unwrap();
    state.poll_jobs();
    assert!(!state.snapshot.last_status_ok);
    assert!(state.snapshot.cuda_last.is_none() && state.snapshot.opencl_last.is_none());
}

fn frame(
    ctx: &egui::Context,
    app: &mut CmpUnlockApp,
    size: [f32; 2],
    key: Option<egui::Key>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
        ..Default::default()
    };
    if let Some(key) = key {
        input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    ctx.run(input, |ctx| app.render_frame(ctx))
}

#[test]
fn missing_link_never_becomes_zero_or_an_invented_lane_count() {
    let mut snap = UiSnapshot::sample_30hx(Lang::En);
    let gpu = &mut snap.gpus[0];
    gpu.pcie_current_gen = None;
    gpu.pcie_current_width = None;
    gpu.pcie_max_width = None;
    gpu.idle_gen1_needs_load_check = false;
    let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(Lang::En, test_paths(), snap));
    let ctx = ui_context();
    for tab in [NavTab::Overview, NavTab::PcieRebar] {
        app.state.tab = tab;
        let labels = collect_rendered_text(&render_once(&ctx, &mut app)).join("\n");
        assert!(
            !labels.contains("Gen0") && !labels.contains(" x0") && !labels.contains(" x16"),
            "{labels}"
        );
        assert!(
            labels.contains("Live: N/A") && labels.contains("TLS: Gen2"),
            "{labels}"
        );
    }
}

#[test]
fn modal_identifies_action_and_escape_cancels_without_dispatch() {
    let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
        Lang::Vi,
        test_paths(),
        UiSnapshot::sample_30hx(Lang::Vi),
    ));
    let ctx = ui_context();
    let size = [760., 420.];
    app.state.queue_action(UiAction::ApplyGen3Tu116);
    frame(&ctx, &mut app, size, None);
    let out = frame(&ctx, &mut app, size, None);
    assert!(collect_rendered_text(&out)
        .iter()
        .any(|s| s == tr(Lang::Vi, "rust.gen3.apply_30hx")));
    frame(&ctx, &mut app, size, Some(egui::Key::Escape));
    assert_eq!(app.state.modal, None);
    assert!(app.state.pending_actions.is_empty());
}

#[test]
fn responsive_controls_stay_inside_the_viewport() {
    for lang in Lang::ALL {
        let ctx = ui_context();
        let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
            lang,
            test_paths(),
            UiSnapshot::sample_40hx(lang)
                .with_benchmark_data()
                .with_leftovers(),
        ));
        for width in [320., 768., 1024., 1440.] {
            for tab in NavTab::ALL {
                app.state.tab = tab;
                let size = [width, 900.];
                frame(&ctx, &mut app, size, None);
                let out = frame(&ctx, &mut app, size, None);
                for shape in &out.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        // In a right-aligned layout TextShape::pos is the right edge, not the left.
                        let rect = t.galley.rect.translate(t.pos.to_vec2());
                        assert!(
                            rect.left() >= -1.0 && rect.right() <= width + 1.,
                            "{width} {lang:?}/{tab:?} at {rect:?}: {}",
                            t.galley.job.text
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn keyboard_moves_focus_and_escape_resets_the_risk_checkbox() {
    let lang = Lang::En;
    let ctx = ui_context();
    let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
        lang,
        test_paths(),
        UiSnapshot::sample_40hx(lang),
    ));
    let size = [1024., 768.];
    frame(&ctx, &mut app, size, None);
    frame(&ctx, &mut app, size, Some(egui::Key::Tab));
    let first = ctx.memory(|m| m.focused());
    assert!(first.is_some());
    app.state.open_modal(ConfirmModal::Gen3Enable40hx);
    frame(&ctx, &mut app, size, None);
    frame(&ctx, &mut app, size, None);
    let modal_focus = ctx.memory(|m| m.focused());
    assert!(modal_focus.is_some() && modal_focus != first);
    app.state.gen3_risk_ack = true;
    frame(&ctx, &mut app, size, Some(egui::Key::Escape));
    assert!(!app.state.gen3_risk_ack && app.state.modal.is_none());
    assert!(app.state.pending_actions.is_empty());
}

#[test]
fn benchmark_columns_align_and_policy_labels_share_a_left_edge() {
    let ctx = ui_context();
    let lang = Lang::En;
    let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
        lang,
        test_paths(),
        UiSnapshot::sample_40hx(lang).with_benchmark_data(),
    ));
    let out = frame(&ctx, &mut app, [1120., 780.], None);
    let lefts = |output: &egui::FullOutput, label: &str| {
        output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == label => {
                    Some(t.pos.x + t.galley.rect.left())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let boot = lefts(&out, tr(lang, "rust.overview.boot"));
    let secure = lefts(&out, "Secure Boot");
    assert_eq!(boot.len(), 1);
    assert_eq!(boot, secure);
    app.state.tab = NavTab::Benchmark;
    let out = frame(&ctx, &mut app, [1440., 900.], None);
    for label in ["H2D", "D2H", "FP32"] {
        let x = lefts(&out, label);
        assert_eq!(x.len(), 2);
        assert_eq!(x[0], x[1], "{label}");
    }
}

#[test]
fn gsp_confirmation_names_the_requested_change_in_each_language() {
    for lang in Lang::ALL {
        for (enable, key) in [(true, "check.state.on"), (false, "check.state.off")] {
            let ctx = ui_context();
            let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
                lang,
                test_paths(),
                UiSnapshot::sample_40hx(lang),
            ));
            app.state.queue_action(UiAction::SetGsp40hx(enable));
            render_once(&ctx, &mut app);
            let text = collect_rendered_text(&render_once(&ctx, &mut app));
            assert!(text.contains(&format!("GSP: {}", tr(lang, key))));
            assert!(app.state.pending_actions.is_empty());
        }
    }
}

#[test]
fn compact_menu_can_reach_settings_and_return_without_starting_a_job() {
    for lang in Lang::ALL {
        let ctx = ui_context();
        let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
            lang,
            test_paths(),
            UiSnapshot::sample_40hx(lang),
        ));
        let size = [768., 700.];
        for tab in [NavTab::Settings, NavTab::Overview] {
            let current = tr(lang, app.state.tab.label_key());
            click_at_size(&ctx, &mut app, current, size);
            click_at_size(&ctx, &mut app, tr(lang, tab.label_key()), size);
            assert_eq!(app.state.tab, tab);
            assert!(app.state.pending_actions.is_empty());
        }
    }
}

#[test]
fn rescan_is_visually_distinct_and_queue_only() {
    let ctx = ui_context();
    let lang = Lang::En;
    let mut app = CmpUnlockApp::new_offline(AppState::from_snapshot(
        lang,
        test_paths(),
        UiSnapshot::sample_no_gpu(lang),
    ));
    let label = tr(lang, "rust.overview.refresh_btn");
    for theme in [ThemeMode::Dark, ThemeMode::Light] {
        app.state.theme = theme;
        let out = frame(&ctx, &mut app, [1120., 780.], None);
        let pos = find_text_center(&out, label);
        let accent = cmp_unlock::ui::theme::Palette::for_mode(theme).accent;
        assert!(out.shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Rect(r) if r.rect.contains(pos) && r.fill == accent)
        ));
    }
    click_label(&ctx, &mut app, label);
    assert_eq!(app.state.pending_actions, vec![UiAction::Refresh]);
}
