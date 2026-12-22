use egui::{RichText, Ui};

use crate::i18n::tr;
use crate::ui::state::{AppState, ConfirmModal, UiAction};
use crate::ui::theme::{banner_frame, section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.recovery.title"));
    ui.add_space(PAD_SM);

    banner_frame(ui, palette.pill_info, |ui| {
        ui.label(tr(state.lang, "rust.recovery.rollback_notice"));
    });
    ui.add_space(PAD_SM);

    let is_admin = state.snapshot.is_admin;
    let is_30hx = state.primary_gpu().is_some_and(|g| g.is_30hx());

    // Repair & migration actions
    section_card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    is_admin && is_30hx && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.recovery.csm_fix_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::CsmFix30hx);
            }
            if ui
                .add_enabled(
                    is_admin && is_30hx && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.recovery.xp3g_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::TryXp3g30hx);
            }
            if ui
                .add_enabled(
                    is_admin && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.gen3.disable_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::SetGen3Experimental(false));
            }
            if ui
                .add_enabled(
                    is_admin && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.riot.revert_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::RiotRevert);
            }
        });

        ui.add_space(PAD_SM);
        if state.snapshot.has_legacy_items() {
            banner_frame(ui, palette.pill_warn, |ui| {
                ui.label(RichText::new(tr(state.lang, "rust.migration.title")).strong());
                ui.label(RichText::new(tr(state.lang, "rust.migration.desc")).size(12.0));
                ui.add_space(4.0);
                if ui
                    .add_enabled(
                        is_admin && !state.busy,
                        egui::Button::new(tr(state.lang, "rust.migration.migrate_btn")),
                    )
                    .clicked()
                {
                    state.open_modal(ConfirmModal::LegacyMigrate);
                }
            });
            ui.add_space(PAD_SM);
        }

        if ui
            .add_enabled(
                is_admin && !state.busy,
                egui::Button::new(
                    RichText::new(tr(state.lang, "rust.recovery.uninstall_btn"))
                        .color(palette.pill_err)
                        .strong(),
                ),
            )
            .clicked()
        {
            state.open_modal(ConfirmModal::UninstallAll);
        }
    });

    ui.add_space(PAD_SM);

    // Leftover audit checklist
    section_card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(state.lang, "aio.action.uninstall.title")).strong());
            if state.snapshot.leftovers.is_empty() {
                status_pill(ui, "CLEAN", palette.pill_ok);
            } else {
                status_pill(
                    ui,
                    &format!("{}", state.snapshot.leftovers.len()),
                    palette.pill_warn,
                );
            }
        });
        ui.add_space(4.0);
        if state.snapshot.leftovers.is_empty() {
            ui.label(RichText::new(tr(state.lang, "rust.status.ready")).color(palette.text_muted));
        } else {
            for item in &state.snapshot.leftovers {
                ui.horizontal_wrapped(|ui| {
                    status_pill(ui, &format!("{:?}", item.kind), palette.pill_warn);
                    ui.monospace(&item.target);
                    ui.label(RichText::new(&item.detail).color(palette.text_muted));
                });
            }
        }
    });
}
