use egui::{RichText, Ui};

use crate::i18n::{tr, tr_args, Lang};
use crate::ui::state::{AppState, GpuEntry, UiAction};
use crate::ui::theme::{lane_strip, section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    let lang = state.lang;
    ui.horizontal_wrapped(|ui| {
        ui.heading(tr(lang, "rust.overview.title"));
        if ui
            .add_enabled(
                !state.busy,
                crate::ui::theme::primary_button(tr(lang, "rust.overview.refresh_btn"), palette),
            )
            .clicked()
        {
            state.queue_action(UiAction::Refresh);
        }
    });
    ui.add_space(PAD_SM);
    if state.snapshot.gpus.len() > 1 {
        let mut selected = state.snapshot.selected_gpu_idx;
        ui.add_enabled_ui(!state.busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (idx, gpu) in state.snapshot.gpus.iter().enumerate() {
                    ui.selectable_value(&mut selected, idx, format!("{} · {}", gpu.name, gpu.bdf));
                }
            });
        });
        state.select_gpu(selected);
    }
    section_card(ui, palette, |ui| {
        let Some(gpu) = state.primary_gpu() else {
            ui.strong(tr(lang, "rust.overview.hardware_card"));
            ui.label(tr(lang, "rust.status.gpu_missing"));
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&gpu.name).strong().size(19.));
            if let Some(profile) = &gpu.profile {
                status_pill(ui, profile.family, palette.pill_info);
            } else {
                status_pill(ui, tr(lang, "rust.overview.unsupported"), palette.pill_warn);
            }
            ui.label(
                RichText::new(&gpu.bdf)
                    .monospace()
                    .color(palette.text_muted),
            );
        });
        ui.separator();
        link_readout(ui, gpu, lang, palette);
        ui.separator();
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
        measurements(
            ui,
            palette,
            &[
                ("VRAM", vram),
                (tr(lang, "rust.overview.temperature"), temp),
                (tr(lang, "rust.overview.clock"), clk),
                (tr(lang, "rust.overview.driver"), drv),
            ],
        );
    });
    ui.add_space(PAD_SM);
    section_card(ui, palette, |ui| {
        ui.strong(tr(lang, "rust.overview.policy_card"));
        let legacy = state.snapshot.legacy_firmware;
        let fw = state.can_use_40hx_firmware();
        let sb = match (state.snapshot.secure_boot_on, fw, state.unique_cmp_target()) {
            (false, _, _) => "check.sb.off_ok",
            (true, true, _) => "check.sb.on_warn",
            (true, false, true) if state.primary_gpu().is_some_and(GpuEntry::is_30hx) => {
                "check.sb.on_30hx"
            }
            _ => "check.state.on",
        };
        let mut row = |label: &str, key: &str, warn: bool| {
            ui.separator();
            let value = RichText::new(tr(lang, key)).color(if warn {
                palette.pill_warn
            } else {
                palette.text_primary
            });
            let label = RichText::new(label).color(palette.text_muted);
            if ui.available_width() >= 520. {
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(204., 0.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_width(204.);
                            ui.label(label);
                        },
                    );
                    ui.add(egui::Label::new(value).wrap());
                });
            } else {
                ui.label(label);
                ui.label(value);
            }
        };
        row(
            tr(lang, "rust.overview.boot"),
            if legacy {
                "check.boot.legacy"
            } else {
                "check.boot.uefi"
            },
            legacy,
        );
        row("Secure Boot", sb, state.snapshot.secure_boot_on && fw);
        row(
            tr(lang, "rust.autostart.title"),
            if state.snapshot.autostart_enabled {
                "rust.autostart.status_on"
            } else {
                "rust.autostart.status_off"
            },
            false,
        );
        if fw || state.snapshot.gen3_opt_in_active {
            row(
                "Gen3 · EFI 40HX",
                if state.snapshot.gen3_opt_in_active {
                    "rust.gen3.status_on"
                } else {
                    "rust.gen3.status_off"
                },
                state.snapshot.gen3_opt_in_active,
            );
        }
    });
}

pub(super) fn measurements(ui: &mut Ui, p: &Palette, items: &[(&str, String)]) {
    let columns = match ui.available_width() {
        w if w >= 680. => 4,
        w if w >= 340. => 2,
        _ => 1,
    };
    for row in items.chunks(columns) {
        ui.columns(columns, |cells| {
            for (cell, (name, value)) in cells.iter_mut().zip(row) {
                cell.label(RichText::new(*name).size(12.).color(p.text_muted));
                cell.label(RichText::new(value).monospace().size(15.));
            }
        });
    }
}

pub(super) fn link_readout(ui: &mut Ui, gpu: &GpuEntry, lang: Lang, p: &Palette) {
    let speed = |gen: Option<u32>| {
        gen.filter(|v| *v > 0)
            .map(|v| format!("Gen{v}"))
            .unwrap_or_else(|| "N/A".into())
    };
    let link = |gen, width: Option<u32>| match width.filter(|v| *v > 0) {
        Some(w) => format!("{} x{w}", speed(gen)),
        None => speed(gen),
    };
    let live = link(gpu.pcie_current_gen, gpu.pcie_current_width);
    let max = link(gpu.pcie_max_gen, gpu.pcie_max_width);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Live: {live}"))
                .size(20.)
                .monospace()
                .strong(),
        );
        ui.monospace(format!("TLS: {}", speed(gpu.pcie_tls_target)));
        ui.label(
            RichText::new(format!("{}: {max}", tr(lang, "rust.overview.max"))).color(p.text_muted),
        );
    });
    if let Some(width @ 1..=16) = gpu.pcie_current_width {
        lane_strip(
            ui,
            p,
            width,
            gpu.pcie_max_width.unwrap_or(width),
            gpu.pcie_current_gen,
            gpu.pcie_tls_target,
        );
    }
    if let (true, Some(cur_gen), Some(target)) = (
        gpu.idle_gen1_needs_load_check,
        gpu.pcie_current_gen,
        gpu.pcie_tls_target,
    ) {
        let msg = tr_args(
            lang,
            "check.state.30hx_tls",
            &[
                ("tls", &target.to_string()),
                ("speed", &cur_gen.to_string()),
            ],
        );
        ui.label(RichText::new(msg).color(p.pill_warn));
    }
}
