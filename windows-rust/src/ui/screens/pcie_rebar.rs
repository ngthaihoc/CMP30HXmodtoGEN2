use egui::{RichText, Ui};

use crate::i18n::tr;
use crate::ui::state::{AppState, ConfirmModal, UiAction};
use crate::ui::theme::{banner_frame, lane_strip, section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.pcie_rebar.title"));
    ui.add_space(PAD_SM);

    // PCIe status section
    section_card(ui, palette, |ui| {
        ui.label(
            RichText::new(tr(state.lang, "rust.pcie_rebar.pcie_section"))
                .strong()
                .size(15.0),
        );
        ui.add_space(PAD_SM);

        if let Some(gpu) = state.primary_gpu() {
            let cur_gen = gpu.pcie_current_gen.unwrap_or(0);
            let max_gen = gpu.pcie_max_gen.unwrap_or(0);
            let cur_w = gpu.pcie_current_width.unwrap_or(0);
            let max_w = gpu.pcie_max_width.unwrap_or(16);
            let tls_txt = gpu
                .pcie_tls_target
                .map(|v| format!("Gen{v}"))
                .unwrap_or_else(|| "N/A".to_string());
            let mrrs_txt = gpu
                .mrrs_bytes
                .map(|v| format!("{v}B"))
                .unwrap_or_else(|| "N/A".to_string());
            let aspm_txt = gpu
                .aspm
                .map(|v| format!("{v}"))
                .unwrap_or_else(|| "N/A".to_string());

            lane_strip(
                ui,
                palette,
                cur_w,
                max_w,
                gpu.pcie_current_gen,
                gpu.pcie_tls_target,
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.monospace(format!(
                    "Live: Gen{cur_gen} x{cur_w} / Max: Gen{max_gen} x{max_w}"
                ));
                ui.separator();
                ui.monospace(format!("TLS: {tls_txt}"));
                ui.separator();
                ui.monospace(format!("MRRS: {mrrs_txt}"));
                ui.separator();
                ui.monospace(format!("ASPM: {aspm_txt}"));
            });
            ui.add_space(PAD_SM);
            if ui
                .add_enabled(
                    state.snapshot.is_admin && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.unlock.gen2_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::UnlockGen2 { force_root: false });
            }
        } else {
            ui.label(tr(state.lang, "rust.status.gpu_missing"));
        }
    });

    ui.add_space(PAD_SM);

    // Resizable BAR section with hard laptop safety lock
    section_card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(state.lang, "rust.pcie_rebar.rebar_section"))
                    .strong()
                    .size(15.0),
            );
            let enabled = state.snapshot.rebar_status.rebar_enabled;
            status_pill(
                ui,
                if enabled { "ReBAR ON" } else { "ReBAR OFF" },
                if enabled {
                    palette.pill_ok
                } else {
                    palette.pill_info
                },
            );
        });
        ui.add_space(PAD_SM);

        let bar1 = state
            .snapshot
            .rebar_status
            .bar1_mib
            .map(|m| format!("{m} MiB"))
            .unwrap_or_else(|| "N/A".to_string());
        let max_bar = state
            .snapshot
            .rebar_status
            .supported_max_mib
            .map(|m| format!("{m} MiB"))
            .unwrap_or_else(|| "N/A".to_string());
        ui.monospace(format!("BAR1: {bar1}  |  Max: {max_bar}"));

        let desktop_safe = state.snapshot.laptop_check.is_safe_desktop();
        if !desktop_safe {
            ui.add_space(4.0);
            banner_frame(ui, palette.pill_err, |ui| {
                ui.label(tr(state.lang, "rust.pcie_rebar.laptop_blocked"));
            });
        }

        ui.add_space(PAD_SM);
        let can_rebar = state.snapshot.is_admin && desktop_safe && !state.busy;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    can_rebar,
                    egui::Button::new(tr(state.lang, "rust.pcie_rebar.rebar_enable_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::SetupRebar);
            }
            if ui
                .add_enabled(
                    state.snapshot.is_admin && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.pcie_rebar.rebar_revert_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::RevertRebar);
            }
        });
    });

    ui.add_space(PAD_SM);

    // CMP 40HX-only experimental PCIe Gen3 section (default OFF, confirmation modal with checkbox)
    let can_40hx_fw = state.can_use_40hx_firmware();
    section_card(ui, palette, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr(state.lang, "rust.gen3.title"))
                    .strong()
                    .size(15.0),
            );
            let on = state.snapshot.gen3_opt_in_active;
            status_pill(
                ui,
                tr(
                    state.lang,
                    if on {
                        "rust.gen3.status_on"
                    } else {
                        "rust.gen3.status_off"
                    },
                ),
                if on {
                    palette.pill_warn
                } else {
                    palette.pill_ok
                },
            );
        });
        ui.add_space(PAD_SM);

        if !can_40hx_fw {
            banner_frame(ui, palette.pill_info, |ui| {
                ui.label(tr(state.lang, "rust.gen3.default_gen2_note"));
                ui.label(
                    RichText::new(tr(state.lang, "rust.gen3.rollback_hint"))
                        .size(12.0)
                        .color(palette.text_muted),
                );
            });
            return;
        }

        banner_frame(ui, palette.pill_warn, |ui| {
            ui.label(RichText::new(tr(state.lang, "rust.gen3.warning_title")).strong());
            ui.label(RichText::new(tr(state.lang, "rust.gen3.warning_body")).size(12.0));
            ui.label(
                RichText::new(tr(state.lang, "rust.gen3.rollback_hint"))
                    .size(12.0)
                    .color(palette.text_muted),
            );
        });
        ui.add_space(PAD_SM);

        let enable_allowed = can_40hx_fw
            && state.snapshot.is_admin
            && !state.snapshot.legacy_firmware
            && !state.busy;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    enable_allowed,
                    egui::Button::new(tr(state.lang, "rust.gen3.enable_btn")),
                )
                .clicked()
            {
                state.open_modal(ConfirmModal::Gen3Enable40hx);
            }
            if ui
                .add_enabled(
                    state.snapshot.is_admin && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.gen3.disable_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::SetGen3Experimental(false));
            }
        });
    });
}
