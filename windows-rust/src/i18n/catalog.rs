use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use crate::error::{CmpError, CmpResult};

const VI_JSON: &str = include_str!("../../assets/locales/vi.json");
const EN_JSON: &str = include_str!("../../assets/locales/en.json");
const ZH_JSON: &str = include_str!("../../assets/locales/zh.json");

const ENV_UI_LANG: &str = "CMP_UI_LANG";
const MAX_LANG_FILE_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    Vi,
    En,
    Zh,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Vi, Lang::En, Lang::Zh];

    pub fn with_cjk(self, cjk_available: bool) -> Self {
        if self == Self::Zh && !cjk_available {
            Self::En
        } else {
            self
        }
    }

    pub fn available(cjk_available: bool) -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .filter(move |lang| lang.with_cjk(cjk_available) == *lang)
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Vi => "vi",
            Lang::En => "en",
            Lang::Zh => "zh",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Lang::Vi => "Tiếng Việt",
            Lang::En => "English",
            Lang::Zh => "简体中文",
        }
    }
}

fn catalog(lang: Lang) -> &'static HashMap<String, String> {
    static VI: OnceLock<HashMap<String, String>> = OnceLock::new();
    static EN: OnceLock<HashMap<String, String>> = OnceLock::new();
    static ZH: OnceLock<HashMap<String, String>> = OnceLock::new();

    match lang {
        Lang::Vi => VI.get_or_init(|| parse_catalog(VI_JSON, "vi.json")),
        Lang::En => EN.get_or_init(|| parse_catalog(EN_JSON, "en.json")),
        Lang::Zh => ZH.get_or_init(|| parse_catalog(ZH_JSON, "zh.json")),
    }
}

fn parse_catalog(raw: &str, label: &str) -> HashMap<String, String> {
    serde_json::from_str(raw)
        .unwrap_or_else(|err| panic!("embedded locale {label} must be valid JSON: {err}"))
}

/// Parses known language codes/aliases; returns `None` for empty or unknown values.
pub fn parse_lang(raw: &str) -> Option<Lang> {
    let lower = raw
        .trim_start_matches('\u{feff}')
        .trim()
        .to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower == "en" || lower == "english" || lower.starts_with("en-") || lower.starts_with("en_") {
        Some(Lang::En)
    } else if lower == "zh"
        || lower == "cn"
        || lower == "chs"
        || lower == "cht"
        || lower == "chinese"
        || lower.starts_with("zh-")
        || lower.starts_with("zh_")
        || lower.contains("china")
    {
        Some(Lang::Zh)
    } else if lower == "vi"
        || lower == "vn"
        || lower == "vietnamese"
        || lower.starts_with("vi-")
        || lower.starts_with("vi_")
    {
        Some(Lang::Vi)
    } else {
        None
    }
}

/// Normalizes a raw language string into `Lang`, defaulting to `Lang::Vi`.
pub fn normalize_lang(raw: &str) -> Lang {
    parse_lang(raw).unwrap_or(Lang::Vi)
}

/// Looks up a translation key in `lang`, falling back to `Lang::Vi`, then `key` itself.
pub fn tr(lang: Lang, key: &str) -> &str {
    if let Some(val) = catalog(lang).get(key) {
        return val.as_str();
    }
    if lang != Lang::Vi {
        if let Some(val) = catalog(Lang::Vi).get(key) {
            return val.as_str();
        }
    }
    key
}

/// Looks up `key` in `lang` and replaces every `{name}` placeholder with `value`.
pub fn tr_args(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let mut out = tr(lang, key).to_string();
    for (name, value) in args {
        let needle = format!("{{{name}}}");
        out = out.replace(&needle, value);
    }
    out
}

/// Safely reads a single-line UTF-8 `lang.txt` preference file.
pub fn read_lang_file(path: &Path) -> Option<Lang> {
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_LANG_FILE_BYTES {
        return None;
    }
    let text = std::str::from_utf8(&bytes).ok()?;
    let trimmed = text
        .trim_start_matches('\u{feff}')
        .trim_matches(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
    if trimmed.is_empty() || trimmed.contains(['\r', '\n']) {
        return None;
    }
    parse_lang(trimmed)
}

fn detect_lang_with_env(
    cli_lang: Option<&str>,
    env_lang: Option<&str>,
    lang_txt_path: Option<&Path>,
) -> Lang {
    if let Some(raw) = cli_lang {
        if let Some(lang) = parse_lang(raw) {
            return lang;
        }
    }
    if let Some(raw) = env_lang {
        if let Some(lang) = parse_lang(raw) {
            return lang;
        }
    }
    if let Some(path) = lang_txt_path {
        if let Some(lang) = read_lang_file(path) {
            return lang;
        }
    }
    Lang::Vi
}

/// Resolves language priority: CLI arg -> `CMP_UI_LANG` -> `lang.txt` -> `Lang::Vi`.
pub fn detect_lang(cli_lang: Option<&str>, lang_txt_path: Option<&Path>) -> Lang {
    let env_val = std::env::var(ENV_UI_LANG).ok();
    detect_lang_with_env(cli_lang, env_val.as_deref(), lang_txt_path)
}

/// Atomically persists the selected language code to `path`.
pub fn save_lang(path: &Path, lang: Lang) -> CmpResult<()> {
    if path.as_os_str().is_empty() {
        return Err(CmpError::Other("empty language file path".to_string()));
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;

    let tmp_name = format!(
        ".lang.{}.{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let tmp_path = dir.join(tmp_name);

    let write_res = (|| -> CmpResult<()> {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(format!("{}\n", lang.code()).as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn extract_placeholders(value: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let bytes = value.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'{' {
                if let Some(rel_end) = value[i + 1..].find('}') {
                    let token = &value[i + 1..i + 1 + rel_end];
                    if !token.is_empty()
                        && token
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    {
                        out.insert(token.to_string());
                    }
                    i += rel_end + 2;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    #[test]
    fn offline_fonts_render_all_project_languages() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let available = crate::i18n::configure_egui_fonts(&ctx, dir.path());
        assert!(
            available,
            "Chinese should not require the Windows language pack"
        );
        let mut required = std::collections::BTreeSet::new();
        for lang in Lang::ALL {
            required.extend(lang.display_name().chars());
            for text in catalog(lang).values() {
                required.extend(
                    text.chars()
                        .filter(|ch| !ch.is_control() && *ch != '\u{fe0f}'),
                );
            }
        }
        for dpi in [1.0, 1.25, 1.5, 2.0] {
            ctx.set_pixels_per_point(dpi);
            let _ = ctx.run(Default::default(), |ctx| {
                assert_eq!(ctx.pixels_per_point(), dpi);
                ctx.fonts(|fonts| {
                    for id in [
                        egui::FontId::proportional(12.),
                        egui::FontId::proportional(14.),
                        egui::FontId::monospace(13.),
                        egui::FontId::monospace(14.),
                        egui::FontId::monospace(15.),
                    ] {
                        let missing: String = required
                            .iter()
                            .copied()
                            .filter(|ch| !fonts.has_glyph(&id, *ch))
                            .collect();
                        assert!(missing.is_empty(), "{id:?}: {missing}");
                        let sample =
                            "Tiếng Việt: Ắ ặ Ễ ề ệ ộ ỡ ự ỳ ỹ Đđ · English · 简体中文 诊断与恢复";
                        let layout =
                            fonts.layout_no_wrap(sample.into(), id.clone(), egui::Color32::WHITE);
                        let bounds = layout.mesh_bounds;
                        assert!(
                            bounds.top() >= -1. && bounds.bottom() <= layout.size().y + 1.,
                            "{id:?} at {dpi}x: ink {bounds:?} outside {:?}",
                            layout.rect
                        );
                        for glyph in &layout.rows[0].glyphs {
                            if !glyph.chr.is_whitespace() {
                                assert!(
                                    glyph.uv_rect.size.x > 0.0 && glyph.uv_rect.size.y > 0.0,
                                    "{id:?}: empty glyph {}",
                                    glyph.chr
                                );
                            }
                        }
                    }
                });
            });
        }
    }

    #[test]
    fn locales_have_exact_key_set_equality() {
        let vi: BTreeSet<&String> = catalog(Lang::Vi).keys().collect();
        let en: BTreeSet<&String> = catalog(Lang::En).keys().collect();
        let zh: BTreeSet<&String> = catalog(Lang::Zh).keys().collect();

        let en_missing: Vec<_> = vi.difference(&en).collect();
        let en_extra: Vec<_> = en.difference(&vi).collect();
        let zh_missing: Vec<_> = vi.difference(&zh).collect();
        let zh_extra: Vec<_> = zh.difference(&vi).collect();

        assert!(
            en_missing.is_empty(),
            "en.json missing keys: {en_missing:?}"
        );
        assert!(en_extra.is_empty(), "en.json extra keys: {en_extra:?}");
        assert!(
            zh_missing.is_empty(),
            "zh.json missing keys: {zh_missing:?}"
        );
        assert!(zh_extra.is_empty(), "zh.json extra keys: {zh_extra:?}");
    }

    #[test]
    fn rust_keys_present_non_empty_and_placeholders_match() {
        let vi = catalog(Lang::Vi);
        let en = catalog(Lang::En);
        let zh = catalog(Lang::Zh);

        let required = [
            "rust.tab.overview",
            "rust.tab.unlock",
            "rust.tab.pcie_rebar",
            "rust.tab.riot",
            "rust.tab.benchmark",
            "rust.tab.diagnostics",
            "rust.tab.recovery",
            "rust.tab.settings",
            "rust.theme.dark",
            "rust.theme.light",
            "rust.autostart.confirm_title",
            "rust.autostart.confirm_body",
            "rust.system.confirm_title",
            "rust.system.confirm_body",
            "rust.system.confirm_accept",
            "rust.refresh.ok",
            "rust.gpu.select",
            "rust.gpu.ambiguous",
            "rust.gpu.missing_bdf",
            "rust.gen3.warning_title",
            "rust.gen3.warning_body",
            "rust.gen3.enable_btn",
            "rust.gen3.disable_btn",
            "rust.migration.banner",
            "rust.admin.badge",
            "rust.update.banner_stable",
            "rust.update.banner_rc",
        ];

        for key in required {
            assert!(vi.contains_key(key), "missing required key: {key}");
        }

        for (key, vi_val) in vi.iter().filter(|(k, _)| k.starts_with("rust.")) {
            let en_val = &en[key];
            let zh_val = &zh[key];
            assert!(!vi_val.trim().is_empty(), "empty vi value for {key}");
            assert!(!en_val.trim().is_empty(), "empty en value for {key}");
            assert!(!zh_val.trim().is_empty(), "empty zh value for {key}");

            let p_vi = extract_placeholders(vi_val);
            assert_eq!(
                p_vi,
                extract_placeholders(en_val),
                "en placeholders mismatch for {key}"
            );
            assert_eq!(
                p_vi,
                extract_placeholders(zh_val),
                "zh placeholders mismatch for {key}"
            );
        }
    }

    #[test]
    fn missing_cjk_only_disables_chinese_in_the_gui() {
        assert!(Lang::available(false).eq([Lang::Vi, Lang::En]));
        assert!(Lang::available(true).eq([Lang::Vi, Lang::En, Lang::Zh]));
        assert_eq!(Lang::Zh.with_cjk(false), Lang::En);
        assert_eq!(Lang::Vi.with_cjk(false), Lang::Vi);
        assert_eq!(Lang::En.with_cjk(false), Lang::En);
        assert_eq!(Lang::Zh.with_cjk(true), Lang::Zh);
    }

    #[test]
    fn parse_and_normalize_lang_aliases() {
        assert_eq!(parse_lang("vi"), Some(Lang::Vi));
        assert_eq!(parse_lang("\u{feff} VN "), Some(Lang::Vi));
        assert_eq!(parse_lang("vi-VN"), Some(Lang::Vi));
        assert_eq!(parse_lang("en_US"), Some(Lang::En));
        assert_eq!(parse_lang("English"), Some(Lang::En));
        assert_eq!(parse_lang("zh-CN"), Some(Lang::Zh));
        assert_eq!(parse_lang("chs"), Some(Lang::Zh));
        assert_eq!(parse_lang(""), None);
        assert_eq!(parse_lang("fr"), None);
        assert_eq!(normalize_lang("fr"), Lang::Vi);
        assert_eq!(normalize_lang("zh"), Lang::Zh);
    }

    #[test]
    fn tr_and_tr_args_work_with_fallback() {
        assert_eq!(tr(Lang::En, "common.ok"), "OK");
        assert_eq!(tr(Lang::Zh, "common.cancel"), "取消");
        assert_eq!(tr(Lang::Vi, "rust.missing.key"), "rust.missing.key");
        let rendered = tr_args(
            Lang::En,
            "rust.update.banner_stable",
            &[("version", "v4.0.0"), ("current", "v3.5.0")],
        );
        assert!(rendered.contains("v4.0.0"));
        assert!(rendered.contains("v3.5.0"));
    }

    #[test]
    fn detect_lang_follows_priority_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("lang.txt");
        save_lang(&file, Lang::Zh).unwrap();

        assert_eq!(
            detect_lang_with_env(Some("en"), Some("vi"), Some(&file)),
            Lang::En
        );
        assert_eq!(
            detect_lang_with_env(Some("invalid"), Some("en"), Some(&file)),
            Lang::En
        );
        assert_eq!(
            detect_lang_with_env(None, Some("invalid"), Some(&file)),
            Lang::Zh
        );
        assert_eq!(detect_lang_with_env(None, None, None), Lang::Vi);
    }

    #[test]
    fn save_and_read_lang_file_handles_overwrite_and_bom() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested").join("lang.txt");
        save_lang(&file, Lang::En).unwrap();
        assert_eq!(read_lang_file(&file), Some(Lang::En));

        save_lang(&file, Lang::Zh).unwrap();
        assert_eq!(read_lang_file(&file), Some(Lang::Zh));

        fs::write(&file, "\u{feff}vi-VN\r\n").unwrap();
        assert_eq!(read_lang_file(&file), Some(Lang::Vi));

        fs::write(&file, "vi\nen\n").unwrap();
        assert_eq!(read_lang_file(&file), None);

        fs::write(&file, vec![b'a'; MAX_LANG_FILE_BYTES + 1]).unwrap();
        assert_eq!(read_lang_file(&file), None);
    }
}
