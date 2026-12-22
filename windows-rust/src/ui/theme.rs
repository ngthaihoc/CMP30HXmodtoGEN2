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

pub const PAD_SM: f32 = 6.0;
pub const PAD_MD: f32 = 12.0;
pub const PAD_LG: f32 = 16.0;
pub const CARD_ROUNDING: u8 = 8;
pub const PILL_ROUNDING: u8 = 10;
pub const SIDEBAR_WIDTH: f32 = 220.0;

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
                bg_base: Color32::from_rgb(15, 20, 27),
                bg_sidebar: Color32::from_rgb(19, 26, 35),
                bg_card: Color32::from_rgb(24, 33, 45),
                bg_elevated: Color32::from_rgb(31, 43, 58),
                border: Color32::from_rgb(47, 62, 82),
                text_primary: Color32::from_rgb(232, 238, 245),
                text_muted: Color32::from_rgb(148, 163, 184),
                accent: Color32::from_rgb(56, 189, 248),
                pill_ok: Color32::from_rgb(34, 197, 94),
                pill_warn: Color32::from_rgb(245, 158, 11),
                pill_err: Color32::from_rgb(239, 68, 68),
                pill_info: Color32::from_rgb(59, 130, 246),
                lane_active: Color32::from_rgb(34, 197, 94),
                lane_warn: Color32::from_rgb(245, 158, 11),
                lane_idle: Color32::from_rgb(51, 65, 85),
            },
            ThemeMode::Light => Self {
                mode,
                bg_base: Color32::from_rgb(244, 246, 249),
                bg_sidebar: Color32::from_rgb(234, 239, 245),
                bg_card: Color32::from_rgb(255, 255, 255),
                bg_elevated: Color32::from_rgb(241, 245, 249),
                border: Color32::from_rgb(203, 213, 225),
                text_primary: Color32::from_rgb(15, 23, 42),
                text_muted: Color32::from_rgb(71, 85, 105),
                accent: Color32::from_rgb(2, 132, 199),
                pill_ok: Color32::from_rgb(22, 163, 74),
                pill_warn: Color32::from_rgb(217, 119, 6),
                pill_err: Color32::from_rgb(220, 38, 38),
                pill_info: Color32::from_rgb(37, 99, 235),
                lane_active: Color32::from_rgb(22, 163, 74),
                lane_warn: Color32::from_rgb(217, 119, 6),
                lane_idle: Color32::from_rgb(203, 213, 225),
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
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.28);
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.bg_fill = p.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.hovered.bg_fill = p.accent.gamma_multiply(0.18);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.bg_fill = p.accent.gamma_multiply(0.32);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    ctx.set_visuals(visuals);
    p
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
        .inner_margin(Margin::same(PAD_MD as i8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

pub fn banner_frame<R>(ui: &mut Ui, tint: Color32, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(tint.gamma_multiply(0.14))
        .stroke(Stroke::new(1.0_f32, tint.gamma_multiply(0.65)))
        .corner_radius(CornerRadius::same(CARD_ROUNDING))
        .inner_margin(Margin::symmetric(PAD_MD as i8, PAD_SM as i8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) {
    let text_color = if color.r() as u16 + color.g() as u16 + color.b() as u16 > 520 {
        Color32::from_rgb(15, 23, 42)
    } else {
        Color32::WHITE
    };
    egui::Frame::new()
        .fill(color.gamma_multiply(0.9))
        .corner_radius(CornerRadius::same(PILL_ROUNDING))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(text_color));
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
    let lane_w = 11.0;
    let lane_h = 16.0;
    let gap = 3.0;
    let total_w = lanes as f32 * lane_w + (lanes - 1) as f32 * gap;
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
