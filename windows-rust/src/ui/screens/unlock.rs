use egui::{RichText, Ui};

use crate::cmp40hx::compute::ComputeStatus;
use crate::i18n::{tr, tr_args};
use crate::ui::state::{AppState, UiAction};
use crate::ui::theme::{banner_frame, section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.unlock.title"));
    ui.add_space(PAD_SM);

    let can_40hx_fw = state.can_use_40hx_firmware();
    let is_admin = state.snapshot.is_admin;
    let has_gpu = state.primary_gpu().is_some();

    section_card(ui, palette, |ui| {
        if let Some(gpu) = state.primary_gpu() {
            let label = tr_args(
                state.lang,
                "rust.status.gpu_detected",
                &[("name", &gpu.name), ("bdf", &gpu.bdf)],
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).strong());
                if gpu.is_30hx() {
                    status_pill(ui, "CMP 30HX · TU116", palette.pill_info);
                } else if gpu.is_40hx() {
                    status_pill(ui, "CMP 40HX · TU106", palette.pill_ok);
                } else {
                    status_pill(ui, "UNSUPPORTED", palette.pill_warn);
                }
            });
            ui.add_space(PAD_SM);

            if gpu.is_30hx() {
                banner_frame(ui, palette.pill_info, |ui| {
                    ui.label(tr(state.lang, "rust.gen3.default_gen2_note"));
                    ui.label(
                        RichText::new(tr(state.lang, "check.gsp.na_30hx"))
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                });
                ui.add_space(PAD_SM);
            }
        } else {
            ui.label(tr(state.lang, "rust.status.gpu_missing"));
            ui.add_space(PAD_SM);
        }

        // Common safe Gen2 unlock controls
        ui.horizontal_wrapped(|ui| {
            let can_run = is_admin && has_gpu && !state.busy;
            if ui
                .add_enabled(
                    can_run,
                    egui::Button::new(tr(state.lang, "rust.unlock.gen2_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::UnlockGen2 { force_root: false });
            }
            if ui
                .add_enabled(
                    can_run,
                    egui::Button::new(tr(state.lang, "rust.unlock.force_root_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::UnlockGen2 { force_root: true });
            }
            if !can_40hx_fw
                && ui
                    .add_enabled(
                        can_run && state.primary_gpu().is_some_and(|g| g.is_30hx()),
                        egui::Button::new(tr(state.lang, "rust.recovery.csm_fix_btn")),
                    )
                    .clicked()
            {
                state.queue_action(UiAction::CsmFix30hx);
            }
        });
    });

    ui.add_space(PAD_SM);

    // 40HX-only firmware section: EFI / GSP / Tensor Core SS0 & SS1
    section_card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("EFI · GSP · Tensor Core (SS0/SS1)").strong());
            if can_40hx_fw {
                status_pill(ui, "CMP 40HX", palette.pill_ok);
            } else {
                status_pill(ui, "LOCKED", palette.pill_err);
            }
        });
        ui.add_space(PAD_SM);

        if !can_40hx_fw {
            banner_frame(ui, palette.pill_warn, |ui| {
                ui.label(tr(state.lang, "check.gsp.na_30hx"));
                ui.label(
                    RichText::new(tr(state.lang, "rust.gen3.default_gen2_note"))
                        .size(12.0)
                        .color(palette.text_muted),
                );
            });
            ui.add_space(4.0);
        }

        if let Some(gpu) = state.primary_gpu() {
            ui.horizontal_wrapped(|ui| {
                let compute_key = match gpu.compute_status {
                    Some(ComputeStatus::Unlocked) => "check.val.perf_max",
                    Some(ComputeStatus::Locked) => "check.val.perf_locked",
                    _ => "check.val.unreadable",
                };
                ui.monospace(format!(
                    "SS0: {}  |  SS1: {}  |  {}",
                    gpu.ss0
                        .map(|v| format!("0x{v:08X}"))
                        .unwrap_or_else(|| "N/A".to_string()),
                    gpu.ss1
                        .map(|v| format!("0x{v:08X}"))
                        .unwrap_or_else(|| "N/A".to_string()),
                    tr(state.lang, compute_key),
                ));
            });

            let gsp_key = if !can_40hx_fw {
                "check.gsp.na_30hx"
            } else {
                match gpu.gsp_enabled {
                    Some(true) => "check.gsp.on",
                    Some(false) => "check.gsp.off",
                    None => "check.gsp.no_key",
                }
            };
            ui.label(format!("GSP: {}", tr(state.lang, gsp_key)));
        }

        ui.add_space(PAD_SM);
        // Strictly disabled on 30HX / unsupported / no GPU / Legacy firmware / non-admin.
        let fw_btn_ok = can_40hx_fw && is_admin && !state.busy;
        let efi_btn_ok = fw_btn_ok && !state.snapshot.legacy_firmware;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(efi_btn_ok, egui::Button::new("40HXUNLK.EFI"))
                .clicked()
            {
                state.queue_action(UiAction::InstallEfi40hx);
            }
            if ui
                .add_enabled(
                    fw_btn_ok,
                    egui::Button::new(format!("GSP: {}", tr(state.lang, "check.state.on"))),
                )
                .clicked()
            {
                state.queue_action(UiAction::SetGsp40hx(true));
            }
            if ui
                .add_enabled(
                    fw_btn_ok,
                    egui::Button::new(format!("GSP: {}", tr(state.lang, "check.state.off"))),
                )
                .clicked()
            {
                state.queue_action(UiAction::SetGsp40hx(false));
            }
        });
    });
}
