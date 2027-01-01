use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Dark => "rust.theme.dark",
            Self::Light => "rust.theme.light",
        }
    }
}

pub const PAD_SM: f32 = 8.0;
pub const PAD_MD: f32 = 12.0;
pub const PAD_LG: f32 = 16.0;
pub const CARD_ROUNDING: u8 = 6;
pub const PILL_ROUNDING: u8 = 4;
pub const SIDEBAR_WIDTH: f32 = 212.0;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub mode: ThemeMode,
    pub bg_base: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub bg_elevated: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub pill_ok: Color32,
    pub pill_warn: Color32,
    pub pill_err: Color32,
    pub pill_info: Color32,
    pub lane_active: Color32,
    pub lane_warn: Color32,
    pub lane_idle: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                mode,
                bg_base: Color32::from_rgb(15, 19, 23),
                bg_sidebar: Color32::from_rgb(20, 25, 30),
                bg_card: Color32::from_rgb(25, 31, 37),
                bg_elevated: Color32::from_rgb(34, 42, 49),
                border: Color32::from_rgb(54, 65, 74),
                text_primary: Color32::from_rgb(237, 243, 247),
                text_muted: Color32::from_rgb(169, 184, 196),
                accent: Color32::from_rgb(94, 221, 198),
                pill_ok: Color32::from_rgb(119, 222, 166),
                pill_warn: Color32::from_rgb(255, 198, 100),
                pill_err: Color32::from_rgb(255, 139, 138),
                pill_info: Color32::from_rgb(134, 199, 255),
                lane_active: Color32::from_rgb(94, 221, 198),
                lane_warn: Color32::from_rgb(255, 198, 100),
                lane_idle: Color32::from_rgb(72, 88, 99),
            },
            ThemeMode::Light => Self {
                mode,
                bg_base: Color32::from_rgb(242, 245, 247),
                bg_sidebar: Color32::from_rgb(252, 253, 254),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_elevated: Color32::from_rgb(236, 241, 244),
                border: Color32::from_rgb(199, 210, 218),
                text_primary: Color32::from_rgb(24, 34, 44),
                text_muted: Color32::from_rgb(73, 91, 106),
                accent: Color32::from_rgb(0, 97, 87),
                pill_ok: Color32::from_rgb(14, 102, 61),
                pill_warn: Color32::from_rgb(128, 71, 0),
                pill_err: Color32::from_rgb(165, 34, 43),
                pill_info: Color32::from_rgb(25, 83, 151),
                lane_active: Color32::from_rgb(0, 109, 95),
                lane_warn: Color32::from_rgb(145, 81, 0),
                lane_idle: Color32::from_rgb(189, 201, 211),
            },
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = Palette::for_mode(mode);
    let mut visuals = match mode {
        ThemeMode::Dark => egui::Visuals::dark(),
        ThemeMode::Light => egui::Visuals::light(),
    };
    visuals.panel_fill = p.bg_base;
    visuals.window_fill = p.bg_card;
    visuals.faint_bg_color = p.bg_elevated;
    visuals.extreme_bg_color = p.bg_sidebar;
    visuals.override_text_color = Some(p.text_primary);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.window_corner_radius = CornerRadius::same(CARD_ROUNDING);
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.14);
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, p.border);
    visuals.widgets.inactive.fg_stroke.color = p.text_primary;
    for widget in [&mut visuals.widgets.hovered, &mut visuals.widgets.active] {
        widget.bg_fill = p.bg_elevated;
        widget.weak_bg_fill = p.accent.gamma_multiply(0.14);
        widget.bg_stroke = Stroke::new(1.5_f32, p.accent);
        widget.fg_stroke.color = p.accent;
        widget.expansion = 0.;
    }
    ctx.style_mut(|style| {
        style.visuals = visuals;
        style.spacing.item_spacing = egui::vec2(8., 6.);
        style.spacing.button_padding = egui::vec2(12., 7.);
        style.spacing.interact_size.y = 32.;
        style.spacing.combo_height = 384.;
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(23.));
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
    });
    p
}

pub(super) fn primary_button(text: &str, p: &Palette) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(p.bg_base)).fill(p.accent)
}

pub fn section_card<R>(
    ui: &mut Ui,
    palette: &Palette,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(palette.bg_card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(CARD_ROUNDING))
        .inner_margin(Margin::same(PAD_LG as i8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

pub fn banner_frame<R>(ui: &mut Ui, tint: Color32, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(tint.gamma_multiply(0.07))
        .stroke(Stroke::new(1_f32, tint.gamma_multiply(0.36)))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(PAD_MD as i8, PAD_SM as i8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.09))
        .corner_radius(CornerRadius::same(PILL_ROUNDING))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).size(12.).strong().color(color)).wrap());
        });
}

/// Visual 16-lane PCIe strip highlighting active negotiated lanes and link speed health.
pub fn lane_strip(
    ui: &mut Ui,
    palette: &Palette,
    active_width: u32,
    max_width: u32,
    current_gen: Option<u32>,
    target_gen: Option<u32>,
) {
    let lanes = 16usize;
    let total_w = ui.available_width().clamp(64., 480.);
    let gap = 4.;
    let lane_w = (total_w - (lanes - 1) as f32 * gap) / lanes as f32;
    let lane_h = 12.;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(total_w, lane_h), egui::Sense::hover());
    let painter = ui.painter_at(rect);

    let speed_short = match (current_gen, target_gen) {
        (Some(cur), Some(tgt)) if cur < tgt => true,
        (Some(cur), None) if cur <= 1 => true,
        _ => false,
    };

    for idx in 0..lanes {
        let x = rect.min.x + idx as f32 * (lane_w + gap);
        let cell = egui::Rect::from_min_size(egui::pos2(x, rect.min.y), egui::vec2(lane_w, lane_h));
        let fill = if (idx as u32) < active_width {
            if speed_short {
                palette.lane_warn
            } else {
                palette.lane_active
            }
        } else if (idx as u32) < max_width {
            palette.lane_idle.gamma_multiply(0.75)
        } else {
            palette.lane_idle.gamma_multiply(0.35)
        };
        painter.rect_filled(cell, CornerRadius::same(2), fill);
        painter.rect_stroke(
            cell,
            CornerRadius::same(2),
            Stroke::new(0.5_f32, palette.border),
            egui::StrokeKind::Inside,
        );
    }
}
