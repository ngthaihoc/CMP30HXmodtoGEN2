use std::path::{Path, PathBuf};
use std::sync::Arc;

const VI_FONT_CANDIDATES: &[&str] = &["segoeui.ttf"];
const CJK_FONT_CANDIDATES: &[&str] = &["msyh.ttc", "msyh.ttf", "simhei.ttf"];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontSelection {
    pub vietnamese: Option<PathBuf>,
    pub cjk: Option<PathBuf>,
}

fn font_paths<'a>(dir: &'a Path, candidates: &'a [&str]) -> impl Iterator<Item = PathBuf> + 'a {
    candidates
        .iter()
        .map(|name| dir.join(name))
        .filter(|p| p.is_file())
}

/// Discover optional Windows font paths. The GUI uses its bundled font instead.
pub fn select_font_paths(fonts_dir: &Path) -> FontSelection {
    FontSelection {
        vietnamese: font_paths(fonts_dir, VI_FONT_CANDIDATES).next(),
        cjk: font_paths(fonts_dir, CJK_FONT_CANDIDATES).next(),
    }
}

/// The bundled SC face covers Vietnamese, English and Simplified Chinese offline.
/// Keep the directory parameter for callers of the original Windows font API.
pub fn configure_egui_fonts(ctx: &egui::Context, _fonts_dir: &Path) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    let noto =
        egui::FontData::from_static(include_bytes!("../../assets/fonts/NotoSansSC-Regular.otf"));
    // Hack has a shorter line box: keep ASCII fixed-width and fit Vietnamese marks inside it.
    let fallback = noto.clone().tweak(egui::FontTweak {
        scale: 0.83,
        ..Default::default()
    });
    for (name, data, family, index) in [
        ("Noto Sans SC", noto, egui::FontFamily::Proportional, 0),
        (
            "Noto Sans SC Mono Fallback",
            fallback,
            egui::FontFamily::Monospace,
            1,
        ),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(data));
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(index, name.into());
    }
    ctx.set_fonts(fonts);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn select_font_paths_empty_dir_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let sel = select_font_paths(dir.path());
        assert_eq!(sel, FontSelection::default());
    }

    #[test]
    fn select_font_paths_prefers_segoeui_and_msyh_ttc() {
        let dir = tempfile::tempdir().unwrap();
        let vi = dir.path().join("segoeui.ttf");
        let simhei = dir.path().join("simhei.ttf");
        let msyh_ttf = dir.path().join("msyh.ttf");
        let msyh_ttc = dir.path().join("msyh.ttc");

        fs::write(&vi, b"fake").unwrap();
        fs::write(&simhei, b"fake").unwrap();
        assert_eq!(
            select_font_paths(dir.path()),
            FontSelection {
                vietnamese: Some(vi.clone()),
                cjk: Some(simhei),
            }
        );

        fs::write(&msyh_ttf, b"fake").unwrap();
        assert_eq!(select_font_paths(dir.path()).cjk, Some(msyh_ttf));

        fs::write(&msyh_ttc, b"fake").unwrap();
        assert_eq!(
            select_font_paths(dir.path()),
            FontSelection {
                vietnamese: Some(vi),
                cjk: Some(msyh_ttc),
            }
        );
    }

    #[test]
    fn select_font_paths_ignores_directories_with_font_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("segoeui.ttf")).unwrap();
        fs::create_dir(dir.path().join("msyh.ttc")).unwrap();
        assert_eq!(select_font_paths(dir.path()), FontSelection::default());
    }

    #[test]
    fn configure_egui_fonts_safe_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        assert!(configure_egui_fonts(&ctx, dir.path()));
    }

    #[test]
    fn broken_fonts_do_not_crash_the_first_frame() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("segoeui.ttf"), b"vi-font-bytes").unwrap();
        fs::write(dir.path().join("msyh.ttf"), b"cjk-font-bytes").unwrap();
        let ctx = egui::Context::default();
        assert!(configure_egui_fonts(&ctx, dir.path()));
        let _ = ctx.run(Default::default(), |ctx| {
            assert!(ctx
                .fonts(|fonts| fonts
                    .has_glyphs(&egui::FontId::default(), "English Tiếng Việt 简体中文")));
        });
    }

    #[test]
    fn local_latin_font_cannot_shadow_embedded_chinese() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("msyh.ttc"), b"broken").unwrap();
        let defaults = egui::FontDefinitions::default();
        let latin = &defaults.font_data["Ubuntu-Light"].font;
        fs::write(dir.path().join("simhei.ttf"), latin.as_ref()).unwrap();
        let ctx = egui::Context::default();
        assert!(configure_egui_fonts(&ctx, dir.path()));
        let _ = ctx.run(Default::default(), |ctx| {
            assert!(ctx.fonts(|fonts| fonts.has_glyphs(&egui::FontId::monospace(14.), "简体中文")));
        });
    }
}
