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

            for (key, detail, playable) in [
                ("riot.gui.lbl_gpu", &riot.gpu_desc, None),
                ("riot.gui.lbl_os", &riot.os_desc, None),
                ("riot.gui.lbl_sb", &riot.secure_boot_desc, None),
                (
                    "riot.gui.lbl_val",
                    &riot.valorant_desc,
                    Some(riot.can_play_valorant),
                ),
                (
                    "riot.gui.lbl_lol",
                    &riot.lol_desc,
                    Some(riot.can_play_league_of_legends),
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(tr(state.lang, key));
                    if let Some(ok) = playable {
                        if ok {
                            status_pill(ui, "OK", palette.pill_ok);
                        } else {
                            status_pill(ui, tr(state.lang, "rust.status.check"), palette.pill_warn);
                        }
                    }
                    ui.label(detail);
                });
                ui.separator();
            }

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
        let can_opt = is_admin && !state.busy;
        ui.horizontal_wrapped(|ui| {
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
        });
        ui.separator();
        ui.strong("EFI · BIOS");
        ui.horizontal_wrapped(|ui| {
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
