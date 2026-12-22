use egui::{RichText, Ui};

use crate::i18n::tr;
use crate::ui::state::{AppState, UiAction};
use crate::ui::theme::{section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.heading(tr(state.lang, "rust.diagnostics.title"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(state.lang, "rust.diagnostics.export_zip_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::ExportOfflineReport);
            }
            if ui
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(state.lang, "rust.diagnostics.scan_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::ScanDiagnostics);
            }
        });
    });
    ui.add_space(PAD_SM);

    // System checks summary
    section_card(ui, palette, |ui| {
        let rep = &state.snapshot.diag_report;
        ui.horizontal_wrapped(|ui| {
            status_pill(ui, &rep.os_version, palette.pill_info);
            status_pill(ui, &rep.firmware_mode, palette.pill_info);
            status_pill(
                ui,
                tr(
                    state.lang,
                    if state.snapshot.is_admin {
                        "rust.admin.badge"
                    } else {
                        "rust.admin.missing_badge"
                    },
                ),
                if state.snapshot.is_admin {
                    palette.pill_ok
                } else {
                    palette.pill_warn
                },
            );
            if state.snapshot.hvci_on {
                status_pill(ui, tr(state.lang, "aio.diag.hvci_title"), palette.pill_warn);
            }
            if state.snapshot.test_signing_on {
                status_pill(ui, "TestSigning ON", palette.pill_warn);
            }
        });

        if !rep.error_codes.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for code in &rep.error_codes {
                    status_pill(ui, code, palette.pill_err);
                }
            });
        }
    });

    ui.add_space(PAD_SM);

    // 8 MMIO shadow registers dump (read-only)
    section_card(ui, palette, |ui| {
        ui.label(RichText::new("MMIO Shadow Registers (8)").strong());
        ui.add_space(4.0);
        if state.snapshot.diag_report.mmio_shadow_regs.is_empty() {
            ui.label(
                RichText::new(tr(state.lang, "check.val.unreadable")).color(palette.text_muted),
            );
        } else {
            egui::Grid::new("mmio_grid")
                .num_columns(3)
                .spacing([18.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Register").strong());
                    ui.label(RichText::new("Offset").strong());
                    ui.label(RichText::new("Value").strong());
                    ui.end_row();
                    for reg in &state.snapshot.diag_report.mmio_shadow_regs {
                        ui.monospace(&reg.name);
                        ui.monospace(format!("0x{:05X}", reg.offset));
                        if let Some(v) = reg.value {
                            ui.monospace(format!("0x{v:08X}"));
                        } else if reg.priv_masked {
                            ui.monospace(RichText::new("PRIV_MASKED").color(palette.pill_warn));
                        } else {
                            ui.monospace(
                                RichText::new(reg.error.as_deref().unwrap_or("N/A"))
                                    .color(palette.text_muted),
                            );
                        }
                        ui.end_row();
                    }
                });
        }
    });

    ui.add_space(PAD_SM);

    // Session log viewer
    section_card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(state.lang, "rust.diagnostics.logs_title")).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(tr(state.lang, "riot.gui.btn_clear_log"))
                    .clicked()
                {
                    state.snapshot.logs.clear();
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("diag_logs_scroll")
            .max_height(180.0)
            .show(ui, |ui| {
                for line in &state.snapshot.logs {
                    ui.monospace(line);
                }
            });
    });
}
