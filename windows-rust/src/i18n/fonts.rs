use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const VI_FONT_CANDIDATES: &[&str] = &["segoeui.ttf"];
const CJK_FONT_CANDIDATES: &[&str] = &["msyh.ttc", "msyh.ttf", "simhei.ttf"];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontSelection {
    pub vietnamese: Option<PathBuf>,
    pub cjk: Option<PathBuf>,
}

fn find_first_file(dir: &Path, candidates: &[&str]) -> Option<PathBuf> {
    for name in candidates {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
    }
    None
}

/// Selects system fonts for Vietnamese and Simplified Chinese rendering without panicking if missing.
pub fn select_font_paths(fonts_dir: &Path) -> FontSelection {
    FontSelection {
        vietnamese: find_first_file(fonts_dir, VI_FONT_CANDIDATES),
        cjk: find_first_file(fonts_dir, CJK_FONT_CANDIDATES),
    }
}

/// Installs Vietnamese (`segoeui.ttf`) and Simplified Chinese fallback fonts into `egui::Context`.
pub fn configure_egui_fonts(ctx: &egui::Context, fonts_dir: &Path) {
    let selection = select_font_paths(fonts_dir);
    if selection.vietnamese.is_none() && selection.cjk.is_none() {
        return;
    }

    let mut fonts = egui::FontDefinitions::default();
    let mut updated = false;

    if let Some(path) = selection.vietnamese {
        if let Ok(bytes) = fs::read(&path) {
            fonts.font_data.insert(
                "cmp_vi".to_string(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.insert(0, "cmp_vi".to_string());
            }
            updated = true;
        }
    }

    if let Some(path) = selection.cjk {
        if let Ok(bytes) = fs::read(&path) {
            fonts.font_data.insert(
                "cmp_cjk".to_string(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                family.push("cmp_cjk".to_string());
            }
            if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                family.push("cmp_cjk".to_string());
            }
            updated = true;
        }
    }

    if updated {
        ctx.set_fonts(fonts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        configure_egui_fonts(&ctx, dir.path());
    }

    #[test]
    fn configure_egui_fonts_loads_vi_and_cjk_candidates() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("segoeui.ttf"), b"vi-font-bytes").unwrap();
        fs::write(dir.path().join("msyh.ttf"), b"cjk-font-bytes").unwrap();
        let ctx = egui::Context::default();
        configure_egui_fonts(&ctx, dir.path());

        let vi_only = tempfile::tempdir().unwrap();
        fs::write(vi_only.path().join("segoeui.ttf"), b"vi-only").unwrap();
        configure_egui_fonts(&egui::Context::default(), vi_only.path());

        let cjk_only = tempfile::tempdir().unwrap();
        fs::write(cjk_only.path().join("simhei.ttf"), b"cjk-only").unwrap();
        configure_egui_fonts(&egui::Context::default(), cjk_only.path());
    }
}
