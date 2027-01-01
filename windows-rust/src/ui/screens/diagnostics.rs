use egui::{RichText, Ui};

use crate::i18n::tr;
use crate::ui::state::{AppState, UiAction};
use crate::ui::theme::{section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.diagnostics.title"));
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                !state.busy,
                crate::ui::theme::primary_button(
                    tr(state.lang, "rust.diagnostics.scan_btn"),
                    palette,
                ),
            )
            .clicked()
        {
            state.queue_action(UiAction::ScanDiagnostics);
        }
        if ui
            .add_enabled(
                !state.busy,
                egui::Button::new(tr(state.lang, "rust.diagnostics.export_zip_btn")),
            )
            .clicked()
        {
            state.queue_action(UiAction::ExportOfflineReport);
        }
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
        ui.label(RichText::new(tr(state.lang, "rust.diagnostics.mmio_title")).strong());
        ui.add_space(4.0);
        if state.snapshot.diag_report.mmio_shadow_regs.is_empty() {
            ui.label(
                RichText::new(tr(state.lang, "check.val.unreadable")).color(palette.text_muted),
            );
        } else {
            let compact = ui.available_width() < 520.;
            if !compact {
                ui.columns(3, |col| {
                    col[0].strong(tr(state.lang, "rust.diagnostics.reg_col"));
                    col[1].strong(tr(state.lang, "rust.diagnostics.offset_col"));
                    col[2].strong(tr(state.lang, "rust.diagnostics.value_col"));
                });
            }
            for reg in &state.snapshot.diag_report.mmio_shadow_regs {
                ui.separator();
                let value = if let Some(v) = reg.value {
                    RichText::new(format!("0x{v:08X}"))
                } else if reg.priv_masked {
                    RichText::new("PRIV_MASKED").color(palette.pill_warn)
                } else {
                    RichText::new(reg.error.as_deref().unwrap_or("N/A")).color(palette.text_muted)
                };
                if compact {
                    ui.strong(&reg.name);
                    ui.monospace(format!("0x{:05X}", reg.offset));
                    ui.label(value.monospace());
                } else {
                    ui.columns(3, |col| {
                        col[0].monospace(&reg.name);
                        col[1].monospace(format!("0x{:05X}", reg.offset));
                        col[2].label(value.monospace());
                    });
                }
            }
        }
    });

    ui.add_space(PAD_SM);

    // Session log viewer
    section_card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr(state.lang, "rust.diagnostics.logs_title"));
            if ui
                .add_enabled(
                    !state.snapshot.logs.is_empty(),
                    egui::Button::new(tr(state.lang, "riot.gui.btn_clear_log")),
                )
                .clicked()
            {
                state.snapshot.logs.clear();
            }
        });
        if state.snapshot.logs.is_empty() {
            ui.label(
                RichText::new(tr(state.lang, "rust.diagnostics.empty")).color(palette.text_muted),
            );
        }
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
