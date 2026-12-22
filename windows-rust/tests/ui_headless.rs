use std::path::PathBuf;
use std::sync::mpsc;

use cmp_unlock::i18n::{tr, Lang};
use cmp_unlock::platform::PathConfig;
use cmp_unlock::ui::state::{AppState, ConfirmModal, JobEvent, NavTab, UiAction, UiSnapshot};
use cmp_unlock::ui::theme::ThemeMode;
use cmp_unlock::ui::CmpUnlockApp;
use cmp_unlock::update::UpdateCheckResult;
use cmp_unlock::APP_VERSION_TAG;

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
    let ctx = egui::Context::default();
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
    let ctx = egui::Context::default();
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
    let ctx = egui::Context::default();
    let state = AppState::from_snapshot(Lang::En, test_paths(), UiSnapshot::sample_30hx(Lang::En));
    let mut app = CmpUnlockApp::new_offline(state);
    let out = render_once(&ctx, &mut app);
    let joined = collect_rendered_text(&out).join("\n");
    assert!(joined.contains("TLS: Gen2"));
    assert!(joined.contains("Live: Gen1 x16"));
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
    let ctx = egui::Context::default();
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
    let ctx = egui::Context::default();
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
    let ctx = egui::Context::default();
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
            *out = Some(t.pos + t.galley.size() * 0.5);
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
    let screen = Some(egui::Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        egui::vec2(1280.0, 820.0),
    ));
    let mut first = ctx.run(
        egui::RawInput {
            screen_rect: screen,
            ..Default::default()
        },
        |ctx| app.render_frame(ctx),
    );
    // Newly opened egui::Window layouts settle on the second frame.
    if first.shapes.iter().all(|c| {
        let mut found = None;
        find_shape_text_center(&c.shape, label, &mut found);
        found.is_none()
    }) {
        first = ctx.run(
            egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| app.render_frame(ctx),
        );
    }
    let pos = find_text_center(&first, label);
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
    let ctx = egui::Context::default();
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
    let mut state = AppState::from_snapshot(Lang::En, test_paths(), UiSnapshot::sample_multi_gpu(Lang::En));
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
    let mut state = AppState::from_snapshot(Lang::Vi, test_paths(), UiSnapshot::sample_40hx(Lang::Vi));
    state.queue_action(UiAction::InstallEfi40hx);
    assert!(state.pending_actions.is_empty());
    state.close_modal();
    assert!(!state.confirm_modal());
    state.queue_action(UiAction::InstallEfi40hx);
    assert!(state.confirm_modal());
    assert_eq!(state.pending_actions, vec![UiAction::InstallEfi40hx]);
}
