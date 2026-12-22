use egui::{RichText, Ui};

use crate::benchmark::compare::MetricDelta;
use crate::i18n::tr;
use crate::ui::state::{AppState, UiAction};
use crate::ui::theme::{section_card, status_pill, Palette, PAD_SM};

pub fn render(ui: &mut Ui, state: &mut AppState, palette: &Palette) {
    ui.heading(tr(state.lang, "rust.benchmark.title"));
    ui.add_space(PAD_SM);

    let has_gpu = state.primary_gpu().is_some();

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
            ui.horizontal_wrapped(|ui| {
                status_pill(ui, "CUDA", palette.pill_ok);
                ui.monospace(format!(
                    "H2D: {:.2} GB/s  |  D2H: {:.2} GB/s  |  FP32: {:.1} GFLOPS",
                    cuda.h2d_bandwidth_gbps, cuda.d2h_bandwidth_gbps, cuda.fp32_gflops
                ));
            });
        }

        if let Some(ocl) = &state.snapshot.opencl_last {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                status_pill(ui, "OpenCL", palette.pill_info);
                let fp16_txt = if ocl.fp16_supported {
                    format!("{:.1} GFLOPS", ocl.fp16_gflops)
                } else {
                    "N/A".to_string()
                };
                ui.monospace(format!(
                    "H2D: {:.2} GB/s  |  D2H: {:.2} GB/s  |  FP32: {:.1} GFLOPS  |  FP16: {fp16_txt}",
                    ocl.h2d_bandwidth_gbps, ocl.d2h_bandwidth_gbps, ocl.fp32_gflops
                ));
            });
        }
    });

    if let Some(diff) = &state.snapshot.benchmark_diff {
        ui.add_space(PAD_SM);
        section_card(ui, palette, |ui| {
            ui.label(RichText::new("Before / After (Δ / %)").strong().size(15.0));
            ui.add_space(PAD_SM);
            egui::Grid::new("bench_diff_grid")
                .num_columns(5)
                .spacing([14.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Metric").strong());
                    ui.label(RichText::new("Before").strong());
                    ui.label(RichText::new("After").strong());
                    ui.label(RichText::new("Δ").strong());
                    ui.label(RichText::new("%").strong());
                    ui.end_row();

                    render_delta_row(ui, "CUDA H2D (GB/s)", diff.cuda_h2d_gbps.as_ref(), palette);
                    render_delta_row(ui, "CUDA D2H (GB/s)", diff.cuda_d2h_gbps.as_ref(), palette);
                    render_delta_row(
                        ui,
                        "CUDA FP32 (GFLOPS)",
                        diff.cuda_fp32_gflops.as_ref(),
                        palette,
                    );
                    render_delta_row(
                        ui,
                        "OpenCL H2D (GB/s)",
                        diff.opencl_h2d_gbps.as_ref(),
                        palette,
                    );
                    render_delta_row(
                        ui,
                        "OpenCL D2H (GB/s)",
                        diff.opencl_d2h_gbps.as_ref(),
                        palette,
                    );
                    render_delta_row(
                        ui,
                        "OpenCL FP32 (GFLOPS)",
                        diff.opencl_fp32_gflops.as_ref(),
                        palette,
                    );
                    render_delta_row(
                        ui,
                        "OpenCL FP16 (GFLOPS)",
                        diff.opencl_fp16_gflops.as_ref(),
                        palette,
                    );
                });
        });
    }
}

fn render_delta_row(ui: &mut Ui, label: &str, delta: Option<&MetricDelta>, palette: &Palette) {
    let Some(d) = delta else {
        return;
    };
    let color = if d.delta > 0.0 {
        palette.pill_ok
    } else if d.delta < 0.0 {
        palette.pill_err
    } else {
        palette.text_muted
    };
    let pct = d
        .percent_change
        .map(|p| format!("{p:+.2}%"))
        .unwrap_or_else(|| "N/A".to_string());
    ui.label(label);
    ui.monospace(format!("{:.2}", d.before));
    ui.monospace(format!("{:.2}", d.after));
    ui.monospace(RichText::new(format!("{:+.2}", d.delta)).color(color));
    ui.monospace(RichText::new(pct).color(color));
    ui.end_row();
}
