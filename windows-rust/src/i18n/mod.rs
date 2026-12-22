pub mod catalog;
pub mod fonts;

pub use catalog::{
    detect_lang, normalize_lang, parse_lang, read_lang_file, save_lang, tr, tr_args, Lang,
};
pub use fonts::{configure_egui_fonts, select_font_paths, FontSelection};
