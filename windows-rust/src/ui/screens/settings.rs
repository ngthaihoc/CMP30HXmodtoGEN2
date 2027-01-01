use egui::{RichText, Ui};

use crate::config::{
    DriverStrategy, RETRY_COUNT_MAX, RETRY_COUNT_MIN, RETRY_INTERVAL_MAX, RETRY_INTERVAL_MIN,
};
use crate::i18n::{tr, tr_args, Lang};
use crate::resources::APP_VERSION_TAG;
use crate::ui::state::{AppState, ConfirmModal, UiAction};
use crate::ui::theme::{section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.settings.title"));
    ui.add_space(PAD_SM);

    // Appearance & language
    section_card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr(state.lang, "rust.settings.lang_label")).strong());
            let mut next_lang = state.lang;
            for lang in Lang::available(state.cjk_available) {
                if ui
                    .selectable_label(state.lang == lang, lang.display_name())
                    .clicked()
                {
                    next_lang = lang;
                }
            }
            if next_lang != state.lang {
                state.set_lang(next_lang);
            }
        });

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr(state.lang, "rust.settings.theme_label")).strong());
            for mode in [
                crate::ui::theme::ThemeMode::Dark,
                crate::ui::theme::ThemeMode::Light,
            ] {
                if ui
                    .selectable_label(state.theme == mode, tr(state.lang, mode.label_key()))
                    .clicked()
                {
                    state.theme = mode;
                }
            }
        });
    });

    ui.add_space(PAD_SM);

    // Autostart (fixed exe under %ProgramFiles%\CMP Unlock\CMPUnlock.exe, behind confirm modal)
    section_card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr(state.lang, "rust.autostart.title")).strong());
            let on = state.snapshot.autostart_enabled;
            status_pill(
                ui,
                tr(
                    state.lang,
                    if on {
                        "rust.autostart.status_on"
                    } else {
                        "rust.autostart.status_off"
                    },
                ),
                if on {
                    palette.pill_ok
                } else {
                    palette.pill_info
                },
            );
        });
        ui.add_space(4.0);
        ui.label(RichText::new(tr(state.lang, "rust.autostart.desc")).size(12.0));
        ui.monospace(r"%ProgramFiles%\CMP Unlock\CMPUnlock.exe");
        ui.add_space(PAD_SM);
        let can_edit = state.snapshot.is_admin && !state.busy;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    can_edit && state.unique_cmp_target() && !state.snapshot.autostart_enabled,
                    egui::Button::new(tr(state.lang, "rust.autostart.install_btn")),
                )
                .clicked()
            {
                state.open_modal(ConfirmModal::AutoStartInstall);
            }
            if ui
                .add_enabled(
                    can_edit && state.snapshot.autostart_enabled,
                    egui::Button::new(tr(state.lang, "rust.autostart.remove_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::SetAutostart(false));
            }
        });
    });

    ui.add_space(PAD_SM);

    // Driver strategy & Gen2 retry policy
    section_card(ui, palette, |ui| {
        ui.label(RichText::new(tr(state.lang, "rust.unlock.strategy_label")).strong());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (strat, key) in [
                (DriverStrategy::Transient, "rust.unlock.strategy_transient"),
                (DriverStrategy::Watchdog, "rust.unlock.strategy_watchdog"),
                (DriverStrategy::Resident, "rust.unlock.strategy_resident"),
            ] {
                if ui
                    .selectable_label(state.snapshot.driver_strategy == strat, tr(state.lang, key))
                    .clicked()
                {
                    state.snapshot.driver_strategy = strat;
                }
            }
        });

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(state.lang, "rust.unlock.retry_count_label"));
            ui.add(egui::Slider::new(
                &mut state.snapshot.retry_policy.count,
                RETRY_COUNT_MIN..=RETRY_COUNT_MAX,
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(state.lang, "rust.unlock.retry_interval_label"));
            ui.add(egui::Slider::new(
                &mut state.snapshot.retry_policy.interval_min,
                RETRY_INTERVAL_MIN..=RETRY_INTERVAL_MAX,
            ));
        });
        ui.add_space(4.0);
        if ui
            .add_enabled(
                state.snapshot.is_admin && !state.busy,
                egui::Button::new(tr(state.lang, "rust.unlock.save_policy_btn")),
            )
            .clicked()
        {
            state.queue_action(UiAction::SavePolicy);
        }
    });

    ui.add_space(PAD_SM);

    // Version & manual update check (never auto-downloads)
    section_card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{}: {APP_VERSION_TAG}",
                tr(state.lang, "rust.settings.version_label")
            ));
            if ui
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(state.lang, "rust.settings.check_update_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::CheckUpdate);
            }
        });
        ui.add_space(4.0);
        if let Some(res) = &state.snapshot.update_result {
            if !res.available {
                ui.label(
                    RichText::new(tr_args(
                        state.lang,
                        "rust.update.up_to_date",
                        &[("current", &res.current_version)],
                    ))
                    .color(palette.pill_ok),
                );
            }
        }
        ui.label(
            RichText::new(tr(state.lang, "rust.update.offline_note"))
                .size(12.0)
                .color(palette.text_muted),
        );
        ui.collapsing("CMP Unlock · MIT", |ui| {
            ui.add(egui::Label::new(include_str!("../../../../LICENSE")).wrap());
            ui.add(egui::Label::new(include_str!("../../../NOTICE")).wrap());
        });
        ui.collapsing("Third-party licenses", |ui| {
            ui.add(egui::Label::new(include_str!("../../../THIRD-PARTY.txt")).wrap());
        });
        ui.collapsing("Noto Sans SC · SIL OFL 1.1", |ui| {
            ui.add(egui::Label::new(include_str!("../../../assets/fonts/OFL.txt")).wrap());
        });
    });
}
