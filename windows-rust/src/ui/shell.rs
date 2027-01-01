use egui::{vec2, Align, Color32, Frame, Layout, Margin, RichText, Stroke, Ui};

use super::state::{AppState, NavTab};
use super::theme::{Palette, PAD_MD, SIDEBAR_WIDTH};
use crate::i18n::{tr, Lang};
use crate::resources::APP_VERSION_TAG;

pub(super) fn render(ctx: &egui::Context, state: &mut AppState, p: &Palette) {
    let width = ctx.screen_rect().width();
    let compact = width < 900.;
    let chrome = Frame::new()
        .fill(p.bg_sidebar)
        .inner_margin(Margin::symmetric(16, 10));
    egui::TopBottomPanel::top("header")
        .frame(chrome)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                chip(ui, p.accent);
                ui.label(
                    RichText::new(tr(state.lang, "rust.app.title"))
                        .strong()
                        .size(17.),
                );
                if width >= 680. {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        controls(ui, state, p)
                    });
                }
            });
            if compact {
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("navigation")
                        .selected_text(tr(state.lang, state.tab.label_key()))
                        .width(164.)
                        .show_ui(ui, |ui| navigation(ui, state, p, false));
                    if width < 680. {
                        admin_label(ui, state, p);
                    }
                });
            }
        });
    egui::TopBottomPanel::bottom("status_bar")
        .frame(chrome.inner_margin(Margin::symmetric(16, 6)))
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (key, tint) = if state.busy {
                    ("rust.status.busy", p.pill_warn)
                } else {
                    ("rust.status.ready", p.pill_ok)
                };
                ui.label(RichText::new(tr(state.lang, key)).strong().color(tint));
                ui.label(
                    RichText::new(APP_VERSION_TAG)
                        .monospace()
                        .color(p.text_muted),
                );
                ui.label(
                    RichText::new(tr(state.lang, "rust.status.hardware_unverified"))
                        .size(12.)
                        .color(p.text_muted),
                );
            });
        });
    if !compact {
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(SIDEBAR_WIDTH)
            .frame(chrome.inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("navigation")
                    .show(ui, |ui| {
                        navigation(ui, state, p, true);
                    });
            });
    }
}

fn admin_label(ui: &mut Ui, state: &AppState, p: &Palette) {
    let admin = state.snapshot.is_admin;
    let key = if admin {
        "rust.admin.badge"
    } else {
        "rust.admin.missing_badge"
    };
    ui.label(
        RichText::new(tr(state.lang, key))
            .size(12.)
            .strong()
            .color(if admin { p.pill_ok } else { p.pill_warn }),
    );
}

fn controls(ui: &mut Ui, state: &mut AppState, p: &Palette) {
    admin_label(ui, state, p);
    if ui.button(tr(state.lang, state.theme.label_key())).clicked() {
        state.toggle_theme();
    }
    egui::ComboBox::from_id_salt("header_lang")
        .selected_text(state.lang.display_name())
        .width(108.0)
        .show_ui(ui, |ui| {
            let mut next = state.lang;
            for lang in Lang::available(state.cjk_available) {
                if ui
                    .selectable_label(state.lang == lang, lang.display_name())
                    .clicked()
                {
                    next = lang;
                }
            }
            if next != state.lang {
                state.set_lang(next);
            }
        });
}

fn navigation(ui: &mut Ui, state: &mut AppState, p: &Palette, sidebar: bool) {
    ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
        ui.spacing_mut().interact_size.y = if sidebar { 40. } else { 32. };
        for tab in NavTab::ALL {
            if sidebar {
                let group = match tab {
                    NavTab::Overview => Some("rust.nav.device"),
                    NavTab::Benchmark => Some("rust.nav.tools"),
                    NavTab::Recovery => Some("rust.nav.system"),
                    _ => None,
                };
                if let Some(key) = group {
                    ui.add_space(PAD_MD);
                    ui.label(
                        RichText::new(tr(state.lang, key))
                            .color(p.text_muted)
                            .size(12.)
                            .strong(),
                    );
                }
            }
            let active = state.tab == tab;
            let text = RichText::new(tr(state.lang, tab.label_key())).size(14.);
            let row = ui.selectable_label(
                active,
                if active {
                    text.strong().color(p.accent)
                } else {
                    text
                },
            );
            if active && sidebar {
                let rect = row.rect.shrink2(vec2(0., 8.));
                ui.painter().vline(
                    rect.left() + 2.,
                    rect.y_range(),
                    Stroke::new(3_f32, p.accent),
                );
            }
            if row.clicked() {
                state.tab = tab;
                if !sidebar {
                    ui.close_menu();
                }
            }
        }
    });
}

fn chip(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::hover());
    let pen = Stroke::new(2_f32, color);
    let painter = ui.painter();
    painter.rect_stroke(rect.shrink(4.), 3., pen, egui::StrokeKind::Inside);
    painter.rect_filled(rect.shrink(9.), 1., color);
    for d in [-6., 0., 6.] {
        for edge in [-1., 1.] {
            for axis in [vec2(1., 0.), vec2(0., 1.)] {
                let origin = rect.center() + axis.rot90() * d;
                painter.line_segment(
                    [origin + axis * (edge * 10.), origin + axis * (edge * 14.)],
                    pen,
                );
            }
        }
    }
}
