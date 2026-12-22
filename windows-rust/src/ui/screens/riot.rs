use egui::{RichText, Ui};

use crate::i18n::tr;
use crate::ui::state::{AppState, ConfirmModal, UiAction};
use crate::ui::theme::{banner_frame, section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.riot.title"));
    ui.add_space(PAD_SM);

    let can_40hx_fw = state.can_use_40hx_firmware();
    let is_admin = state.snapshot.is_admin;

    section_card(ui, palette, |ui| {
        if let Some(riot) = &state.snapshot.riot_status {
            banner_frame(
                ui,
                if riot.can_play_valorant {
                    palette.pill_ok
                } else {
                    palette.pill_warn
                },
                |ui| {
                    ui.label(RichText::new(&riot.completion_title).strong());
                    ui.label(RichText::new(&riot.completion_detail).size(12.0));
                },
            );
            ui.add_space(PAD_SM);

            egui::Grid::new("riot_matrix")
                .num_columns(2)
                .spacing([16.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new(tr(state.lang, "riot.gui.lbl_gpu")).strong());
                    ui.label(&riot.gpu_desc);
                    ui.end_row();

                    ui.label(RichText::new(tr(state.lang, "riot.gui.lbl_os")).strong());
                    ui.label(&riot.os_desc);
                    ui.end_row();

                    ui.label(RichText::new(tr(state.lang, "riot.gui.lbl_sb")).strong());
                    ui.label(&riot.secure_boot_desc);
                    ui.end_row();

                    ui.label(RichText::new(tr(state.lang, "riot.gui.lbl_val")).strong());
                    ui.horizontal(|ui| {
                        status_pill(
                            ui,
                            if riot.can_play_valorant {
                                "OK"
                            } else {
                                "CHECK"
                            },
                            if riot.can_play_valorant {
                                palette.pill_ok
                            } else {
                                palette.pill_warn
                            },
                        );
                        ui.label(&riot.valorant_desc);
                    });
                    ui.end_row();

                    ui.label(RichText::new(tr(state.lang, "riot.gui.lbl_lol")).strong());
                    ui.horizontal(|ui| {
                        status_pill(
                            ui,
                            if riot.can_play_league_of_legends {
                                "OK"
                            } else {
                                "CHECK"
                            },
                            if riot.can_play_league_of_legends {
                                palette.pill_ok
                            } else {
                                palette.pill_warn
                            },
                        );
                        ui.label(&riot.lol_desc);
                    });
                    ui.end_row();
                });

            ui.add_space(PAD_SM);
            ui.label(
                RichText::new(&riot.recommendation)
                    .size(12.0)
                    .color(palette.text_muted),
            );
        } else {
            ui.label(tr(state.lang, "rust.status.gpu_missing"));
        }

        ui.add_space(PAD_SM);
        ui.horizontal_wrapped(|ui| {
            let can_opt = is_admin && !state.busy;
            if ui
                .add_enabled(
                    can_opt,
                    egui::Button::new(tr(state.lang, "rust.riot.optimize_btn")),
                )
                .clicked()
            {
                state.open_modal(ConfirmModal::RiotOptimize);
            }
            if ui
                .add_enabled(
                    can_opt,
                    egui::Button::new(tr(state.lang, "rust.riot.revert_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::RiotRevert);
            }
            if ui
                .add_enabled(
                    can_opt && can_40hx_fw && !state.snapshot.legacy_firmware,
                    egui::Button::new(tr(state.lang, "rust.riot.sign_efi_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::RiotSignEfi40hx);
            }
            if ui
                .add_enabled(
                    can_opt,
                    egui::Button::new(tr(state.lang, "rust.riot.bios_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::RebootBios);
            }
        });
    });

    if can_40hx_fw {
        ui.add_space(PAD_SM);
        section_card(ui, palette, |ui| {
            ui.label(RichText::new(tr(state.lang, "riot.gui.dlg_tensor_title")).strong());
            ui.add_space(4.0);
            ui.label(RichText::new(tr(state.lang, "riot.guide.tensor")).size(12.0));
        });
    }
}
