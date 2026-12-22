use egui::{RichText, Ui};

use crate::i18n::{tr, tr_args};
use crate::ui::state::{AppState, UiAction};
use crate::ui::theme::{lane_strip, section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.heading(tr(state.lang, "rust.overview.title"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(state.lang, "rust.overview.refresh_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::Refresh);
            }
        });
    });
    ui.add_space(PAD_SM);

    // Hardware & GPU cards
    section_card(ui, palette, |ui| {
        ui.label(
            RichText::new(tr(state.lang, "rust.overview.hardware_card"))
                .strong()
                .size(15.0),
        );
        ui.add_space(PAD_SM);

        if state.snapshot.gpus.is_empty() {
            ui.horizontal(|ui| {
                status_pill(ui, "NO GPU", palette.pill_err);
                ui.label(tr(state.lang, "rust.status.gpu_missing"));
            });
            return;
        }

        let selected = state
            .snapshot
            .selected_gpu_idx
            .min(state.snapshot.gpus.len().saturating_sub(1));
        let mut new_selected = selected;

        for (idx, gpu) in state.snapshot.gpus.iter().enumerate() {
            let is_sel = idx == selected;
            let frame_stroke = if is_sel {
                palette.accent
            } else {
                palette.border
            };
            egui::Frame::new()
                .fill(palette.bg_elevated)
                .stroke(egui::Stroke::new(1.0_f32, frame_stroke))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let label = tr_args(
                            state.lang,
                            "rust.status.gpu_detected",
                            &[("name", &gpu.name), ("bdf", &gpu.bdf)],
                        );
                        if ui
                            .selectable_label(is_sel, RichText::new(label).strong())
                            .clicked()
                        {
                            new_selected = idx;
                        }
                        if let Some(prof) = &gpu.profile {
                            status_pill(ui, prof.family, palette.pill_info);
                        } else {
                            status_pill(ui, "UNSUPPORTED", palette.pill_warn);
                        }
                        if gpu.is_30hx() {
                            status_pill(ui, "GEN2 DEFAULT", palette.pill_ok);
                        } else if gpu.is_40hx() {
                            status_pill(ui, "40HX", palette.pill_info);
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let vram = match (gpu.telemetry.vram_used_mb, gpu.telemetry.vram_total_mb) {
                            (Some(used), Some(total)) => format!("{used} / {total} MiB"),
                            (None, Some(total)) => format!("{total} MiB"),
                            _ => "N/A".to_string(),
                        };
                        let temp = gpu
                            .telemetry
                            .temp_c
                            .map(|t| format!("{t} °C"))
                            .unwrap_or_else(|| "N/A".to_string());
                        let clk = gpu
                            .telemetry
                            .clock_gpu_mhz
                            .map(|c| format!("{c} MHz"))
                            .unwrap_or_else(|| "N/A".to_string());
                        let drv = gpu
                            .telemetry
                            .driver_version
                            .clone()
                            .unwrap_or_else(|| "N/A".to_string());
                        ui.monospace(format!("VRAM: {vram}"));
                        ui.separator();
                        ui.monospace(format!("Temp: {temp}"));
                        ui.separator();
                        ui.monospace(format!("Clock: {clk}"));
                        ui.separator();
                        ui.monospace(format!("Driver: {drv}"));
                    });

                    ui.add_space(6.0);
                    let cur_gen = gpu.pcie_current_gen.unwrap_or(0);
                    let cur_w = gpu.pcie_current_width.unwrap_or(0);
                    let max_w = gpu.pcie_max_width.unwrap_or(16);
                    ui.horizontal(|ui| {
                        lane_strip(
                            ui,
                            palette,
                            cur_w,
                            max_w,
                            gpu.pcie_current_gen,
                            gpu.pcie_tls_target,
                        );
                        ui.add_space(8.0);
                        ui.monospace(tr_args(
                            state.lang,
                            "rust.status.link_summary",
                            &[("gen", &cur_gen.to_string()), ("width", &cur_w.to_string())],
                        ));
                    });

                    ui.horizontal_wrapped(|ui| {
                        let tls_txt = gpu
                            .pcie_tls_target
                            .map(|v| format!("Gen{v}"))
                            .unwrap_or_else(|| "N/A".to_string());
                        let live_txt = gpu
                            .pcie_current_gen
                            .map(|v| format!("Gen{v} x{cur_w}"))
                            .unwrap_or_else(|| "N/A".to_string());
                        ui.label(
                            RichText::new(format!("TLS: {tls_txt}  |  Live: {live_txt}"))
                                .size(12.0)
                                .color(palette.text_muted),
                        );
                        if gpu.idle_gen1_needs_load_check {
                            let note = tr_args(
                                state.lang,
                                "check.state.30hx_tls",
                                &[
                                    ("tls", &gpu.pcie_tls_target.unwrap_or(2).to_string()),
                                    ("speed", &cur_gen.to_string()),
                                ],
                            );
                            status_pill(ui, &note, palette.pill_warn);
                        }
                    });
                });
            ui.add_space(PAD_SM);
        }

        if new_selected != selected {
            state.snapshot.selected_gpu_idx = new_selected;
            state.snapshot.refresh_riot_status(state.lang);
        }
    });

    ui.add_space(PAD_SM);

    // Active policy summary card
    section_card(ui, palette, |ui| {
        ui.label(
            RichText::new(tr(state.lang, "rust.overview.policy_card"))
                .strong()
                .size(15.0),
        );
        ui.add_space(PAD_SM);
        ui.horizontal_wrapped(|ui| {
            let boot_key = if state.snapshot.legacy_firmware {
                "check.boot.legacy"
            } else {
                "check.boot.uefi"
            };
            status_pill(
                ui,
                tr(state.lang, boot_key),
                if state.snapshot.legacy_firmware {
                    palette.pill_warn
                } else {
                    palette.pill_ok
                },
            );

            let sb_key = if state.snapshot.secure_boot_on {
                if state.can_use_40hx_firmware() {
                    "check.sb.on_warn"
                } else {
                    "check.sb.on_30hx"
                }
            } else {
                "check.sb.off_ok"
            };
            status_pill(
                ui,
                tr(state.lang, sb_key),
                if state.snapshot.secure_boot_on && state.can_use_40hx_firmware() {
                    palette.pill_warn
                } else {
                    palette.pill_ok
                },
            );

            let autostart_key = if state.snapshot.autostart_enabled {
                "rust.autostart.status_on"
            } else {
                "rust.autostart.status_off"
            };
            status_pill(
                ui,
                tr(state.lang, autostart_key),
                if state.snapshot.autostart_enabled {
                    palette.pill_ok
                } else {
                    palette.pill_info
                },
            );

            let gen3_key = if state.snapshot.gen3_opt_in_active {
                "rust.gen3.status_on"
            } else {
                "rust.gen3.status_off"
            };
            status_pill(
                ui,
                tr(state.lang, gen3_key),
                if state.snapshot.gen3_opt_in_active {
                    palette.pill_warn
                } else {
                    palette.pill_ok
                },
            );
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr(state.lang, "rust.status.hardware_unverified"))
                .size(12.0)
                .color(palette.text_muted),
        );
    });
}
