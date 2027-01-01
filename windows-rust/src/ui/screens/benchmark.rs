use egui::{RichText, Ui};

use crate::benchmark::compare::MetricDelta;
use crate::i18n::tr;
use crate::ui::state::{AppState, UiAction};
use crate::ui::theme::{section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.benchmark.title"));
    ui.add_space(PAD_SM);

    let has_gpu = state.primary_gpu().is_some_and(|gpu| !gpu.bdf.is_empty());
    if let Some(gpu) = state.primary_gpu() {
        ui.label(
            RichText::new(format!(
                "{}: {} · {}",
                tr(state.lang, "rust.gpu.select"),
                gpu.name,
                gpu.bdf
            ))
            .color(palette.text_muted),
        );
        if !has_gpu {
            ui.label(tr(state.lang, "rust.gpu.missing_bdf"));
        }
    } else {
        ui.label(tr(state.lang, "rust.status.gpu_missing"));
    }
    section_card(ui, palette, |ui| {
        ui.horizontal_wrapped(|ui| {
            let enabled = has_gpu && !state.busy;
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(tr(state.lang, "rust.benchmark.run_cuda_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::RunCudaBench);
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(tr(state.lang, "rust.benchmark.run_opencl_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::RunOpenClBench);
            }
            if ui
                .add_enabled(
                    (state.snapshot.cuda_last.is_some() || state.snapshot.opencl_last.is_some())
                        && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.benchmark.save_snapshot_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::SaveBaseline);
            }
            if ui
                .add_enabled(
                    state.snapshot.baseline_snapshot.is_some() && !state.busy,
                    egui::Button::new(tr(state.lang, "rust.benchmark.compare_btn")),
                )
                .clicked()
            {
                state.queue_action(UiAction::CompareBaseline);
            }
        });

        ui.add_space(PAD_SM);

        if state.snapshot.cuda_last.is_none() && state.snapshot.opencl_last.is_none() {
            ui.label(
                RichText::new(tr(state.lang, "rust.benchmark.unavailable"))
                    .color(palette.text_muted),
            );
            return;
        }

        if let Some(cuda) = &state.snapshot.cuda_last {
            ui.separator();
            status_pill(ui, "CUDA", palette.pill_info);
            super::overview::measurements(
                ui,
                palette,
                &[
                    ("H2D", format!("{:.2} GB/s", cuda.h2d_bandwidth_gbps)),
                    ("D2H", format!("{:.2} GB/s", cuda.d2h_bandwidth_gbps)),
                    ("FP32", format!("{:.1} GFLOPS", cuda.fp32_gflops)),
                ],
            );
        }
        if let Some(ocl) = &state.snapshot.opencl_last {
            ui.separator();
            status_pill(ui, "OpenCL", palette.pill_info);
            super::overview::measurements(
                ui,
                palette,
                &[
                    ("H2D", format!("{:.2} GB/s", ocl.h2d_bandwidth_gbps)),
                    ("D2H", format!("{:.2} GB/s", ocl.d2h_bandwidth_gbps)),
                    ("FP32", format!("{:.1} GFLOPS", ocl.fp32_gflops)),
                    (
                        "FP16",
                        if ocl.fp16_supported {
                            format!("{:.1} GFLOPS", ocl.fp16_gflops)
                        } else {
                            "N/A".into()
                        },
                    ),
                ],
            );
        }
    });

    if let Some(diff) = &state.snapshot.benchmark_diff {
        ui.add_space(PAD_SM);
        section_card(ui, palette, |ui| {
            ui.label(
                RichText::new(tr(state.lang, "rust.table.before_after"))
                    .strong()
                    .size(15.0),
            );
            ui.add_space(PAD_SM);
            let stacked = ui.available_width() < 560.;
            if !stacked {
                ui.columns(5, |col| {
                    col[0].strong(tr(state.lang, "rust.table.metric"));
                    col[1].strong(tr(state.lang, "rust.table.before"));
                    col[2].strong(tr(state.lang, "rust.table.after"));
                    col[3].strong("Δ");
                    col[4].strong("%");
                });
            }
            let mut metric = |label: &str, delta: Option<&MetricDelta>| {
                if let Some(d) = delta {
                    ui.separator();
                    let color = if d.delta > 0. {
                        palette.pill_ok
                    } else if d.delta < 0. {
                        palette.pill_err
                    } else {
                        palette.text_muted
                    };
                    let pct = d
                        .percent_change
                        .map(|p| format!("{p:+.2}%"))
                        .unwrap_or_else(|| "N/A".to_string());
                    let delta = format!("{:+.2}", d.delta);
                    if stacked {
                        ui.strong(label);
                        ui.label(format!(
                            "{}: {:.2}   {}: {:.2}",
                            tr(state.lang, "rust.table.before"),
                            d.before,
                            tr(state.lang, "rust.table.after"),
                            d.after
                        ));
                        ui.label(
                            RichText::new(format!("Δ {delta}   {pct}"))
                                .monospace()
                                .color(color),
                        );
                    } else {
                        ui.columns(5, |col| {
                            col[0].label(label);
                            col[1].monospace(format!("{:.2}", d.before));
                            col[2].monospace(format!("{:.2}", d.after));
                            col[3].monospace(RichText::new(delta).color(color));
                            col[4].monospace(RichText::new(pct).color(color));
                        });
                    }
                }
            };
            metric("CUDA H2D (GB/s)", diff.cuda_h2d_gbps.as_ref());
            metric("CUDA D2H (GB/s)", diff.cuda_d2h_gbps.as_ref());
            metric("CUDA FP32 (GFLOPS)", diff.cuda_fp32_gflops.as_ref());
            metric("OpenCL H2D (GB/s)", diff.opencl_h2d_gbps.as_ref());
            metric("OpenCL D2H (GB/s)", diff.opencl_d2h_gbps.as_ref());
            metric("OpenCL FP32 (GFLOPS)", diff.opencl_fp32_gflops.as_ref());
            metric("OpenCL FP16 (GFLOPS)", diff.opencl_fp16_gflops.as_ref());
        });
    }
}
