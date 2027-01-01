use egui::{RichText, Ui};

use crate::i18n::tr;
use crate::ui::state::{AppState, ConfirmModal, UiAction};
use crate::ui::theme::{banner_frame, section_card, status_pill, Palette, PAD_SM};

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
            ui.label(
                RichText::new(format!("{} · {}", gpu.name, gpu.bdf)).color(palette.text_muted),
            );
            super::overview::link_readout(ui, gpu, state.lang, palette);
            let mrrs_txt = gpu
                .mrrs_bytes
                .map(|v| format!("{v}B"))
                .unwrap_or_else(|| "N/A".to_string());
            let aspm_txt = gpu
                .aspm
                .map(|v| format!("{v}"))
                .unwrap_or_else(|| "N/A".to_string());
            ui.monospace(format!("MRRS: {mrrs_txt}    ASPM: {aspm_txt}"));
            ui.add_space(PAD_SM);
            if ui
                .add_enabled(
                    state.snapshot.is_admin && state.unique_cmp_target() && !state.busy,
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
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr(state.lang, "rust.pcie_rebar.rebar_section"))
                    .strong()
                    .size(15.0),
            );
            let enabled = state.snapshot.rebar_status.rebar_enabled;
            status_pill(
                ui,
                if state.snapshot.rebar_status.bar1_mib.is_none() {
                    "ReBAR N/A"
                } else if enabled {
                    "ReBAR ON"
                } else {
                    "ReBAR OFF"
                },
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
        let can_rebar =
            state.snapshot.is_admin && state.unique_cmp_target() && desktop_safe && !state.busy;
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

    // TU116 uses a live RM request, not the TU106 boot policy.
    let can_40hx_fw = state.can_use_40hx_firmware();
    section_card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr(state.lang, "rust.gen3.title"))
                    .strong()
                    .size(15.0),
            );
            if !can_40hx_fw {
                return;
            }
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
                if !state.unique_cmp_target() {
                    ui.label(tr(state.lang, "rust.gpu.ambiguous"));
                    return;
                }
                ui.label(tr(state.lang, "rust.gen3.default_gen2_note"));
                if state.primary_gpu().is_some_and(|g| g.is_30hx())
                    && ui
                        .add_enabled(
                            state.snapshot.is_admin && !state.busy,
                            egui::Button::new(tr(state.lang, "rust.gen3.apply_30hx")),
                        )
                        .clicked()
                {
                    state.queue_action(UiAction::ApplyGen3Tu116);
                }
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
                    state.snapshot.is_admin && can_40hx_fw && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.gen3.disable_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::SetGen3Experimental(false));
            }
        });
    });
}
