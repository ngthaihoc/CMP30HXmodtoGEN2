use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::CmpResult;

const LEAGUE_RELATIVE_PATHS: [&str; 12] = [
    r"Riot Games\League of Legends\Config\game.cfg",
    r"Riot Games\League of Legends\Game\Config\game.cfg",
    r"League of Legends\Config\game.cfg",
    r"League of Legends\Game\Config\game.cfg",
    r"VNGGames\League of Legends\Config\game.cfg",
    r"VNGGames\League of Legends\Game\Config\game.cfg",
    r"Games\League of Legends\Config\game.cfg",
    r"Games\League of Legends\Game\Config\game.cfg",
    r"Games\Riot Games\League of Legends\Config\game.cfg",
    r"Games\Riot Games\League of Legends\Game\Config\game.cfg",
    r"Garena\Games\32787\Game\Config\game.cfg",
    r"Garena\Games\32787\Config\game.cfg",
];

const GENERAL_SETTINGS: [(&str, &str); 4] = [
    ("WindowMode", "2"),
    ("BorderlessWindow", "1"),
    ("PreferDX9LegacyMode", "0"),
    ("DX11Support", "1"),
];

/// Returns `<cfg_path>.cmp.bak` without replacing the `.cfg` extension.
pub fn backup_path_for_league_cfg(cfg_path: &Path) -> PathBuf {
    let mut name = cfg_path.as_os_str().to_os_string();
    name.push(".cmp.bak");
    PathBuf::from(name)
}

/// Ensures `[General]` in League of Legends `game.cfg` uses Borderless Windowed and DX11
/// with CRLF line endings. Creates `<cfg_path>.cmp.bak` once before the first edit.
pub fn configure_league_config(cfg_path: &Path) -> CmpResult<()> {
    let original = fs::read_to_string(cfg_path)?;
    let rendered = render_league_config(&original);

    if rendered != original {
        let backup = backup_path_for_league_cfg(cfg_path);
        if !backup.exists() {
            fs::write(&backup, original.as_bytes())?;
        }
        fs::write(cfg_path, rendered.as_bytes())?;
    }
    Ok(())
}

/// Restores `game.cfg` from `<cfg_path>.cmp.bak` and removes the backup file.
/// Returns `Ok(false)` when no backup exists.
pub fn restore_league_config(cfg_path: &Path) -> CmpResult<bool> {
    let backup = backup_path_for_league_cfg(cfg_path);
    if !backup.exists() {
        return Ok(false);
    }
    let data = fs::read(&backup)?;
    fs::write(cfg_path, &data)?;
    fs::remove_file(&backup)?;
    Ok(true)
}

/// Scans Riot Games, VNGGames, Garena, and Games subdirectories under `roots`
/// for existing League of Legends `game.cfg` files (deduplicated case-insensitively).
pub fn find_league_configs(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();

    for root in roots {
        for rel in LEAGUE_RELATIVE_PATHS {
            let mut candidate = root.clone();
            for segment in rel.split('\\') {
                candidate.push(segment);
            }
            if candidate.is_file() {
                let key = candidate.to_string_lossy().to_ascii_lowercase();
                if seen.insert(key) {
                    found.push(candidate);
                }
            }
        }
    }

    found
}

fn render_league_config(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + GENERAL_SETTINGS.len() + 2);

    let mut in_general = false;
    let mut general_found = false;
    let mut seen_flags = [false; GENERAL_SETTINGS.len()];

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = if idx == 0 {
            line.trim_start_matches('\u{feff}').trim()
        } else {
            line.trim()
        };
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_general {
                append_missing_general(&mut out, &mut seen_flags);
                in_general = false;
            }
            if trimmed.eq_ignore_ascii_case("[General]") {
                in_general = true;
                general_found = true;
            }
            out.push((*line).to_string());
            continue;
        }

        if in_general {
            if let Some((key, _)) = trimmed.split_once('=') {
                let k = key.trim();
                if let Some((pos, (setting, val))) = GENERAL_SETTINGS
                    .iter()
                    .enumerate()
                    .find(|(_, (name, _))| name.eq_ignore_ascii_case(k))
                {
                    if !seen_flags[pos] {
                        out.push(format!("{setting}={val}"));
                        seen_flags[pos] = true;
                    }
                    continue;
                }
            }
        }

        if idx + 1 == lines.len() && trimmed.is_empty() {
            continue;
        }
        out.push((*line).to_string());
    }

    if in_general {
        append_missing_general(&mut out, &mut seen_flags);
    }

    if !general_found {
        if out.last().is_some_and(|l| !l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push("[General]".to_string());
        for (setting, val) in GENERAL_SETTINGS {
            out.push(format!("{setting}={val}"));
        }
    }

    let mut buf = out.join("\r\n");
    buf.push_str("\r\n");
    buf
}

fn append_missing_general(out: &mut Vec<String>, seen: &mut [bool; GENERAL_SETTINGS.len()]) {
    for (idx, (setting, val)) in GENERAL_SETTINGS.iter().enumerate() {
        if !seen[idx] {
            out.push(format!("{setting}={val}"));
            seen[idx] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_preserves_bom_without_duplicating_general() {
        let rendered = render_league_config("\u{feff}[General]\nWindowMode=0\nWidth=1920\n");
        assert_eq!(
            rendered,
            "\u{feff}[General]\r\nWindowMode=2\r\nWidth=1920\r\nBorderlessWindow=1\r\nPreferDX9LegacyMode=0\r\nDX11Support=1\r\n"
        );
        assert_eq!(render_league_config(&rendered), rendered);
    }

    #[test]
    fn configure_creates_backup_once_writes_crlf_is_idempotent_and_restores() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("game.cfg");
        let bak = backup_path_for_league_cfg(&cfg);
        assert!(bak.ends_with("game.cfg.cmp.bak"));

        let original =
            "[General]\nWindowMode=0\nWidth=1920\nPreferDX9LegacyMode=1\n\n[HUD]\nScale=1\n";
        fs::write(&cfg, original).unwrap();

        configure_league_config(&cfg).unwrap();
        let first = fs::read_to_string(&cfg).unwrap();
        assert_eq!(
            first,
            "[General]\r\nWindowMode=2\r\nWidth=1920\r\nPreferDX9LegacyMode=0\r\n\r\nBorderlessWindow=1\r\nDX11Support=1\r\n[HUD]\r\nScale=1\r\n"
        );
        assert_eq!(fs::read_to_string(&bak).unwrap(), original);

        // Second run must be idempotent and never clobber the original backup.
        configure_league_config(&cfg).unwrap();
        assert_eq!(fs::read_to_string(&cfg).unwrap(), first);
        assert_eq!(fs::read_to_string(&bak).unwrap(), original);

        // Restore brings back exact original bytes and deletes backup.
        assert!(restore_league_config(&cfg).unwrap());
        assert_eq!(fs::read_to_string(&cfg).unwrap(), original);
        assert!(!bak.exists());
        assert!(!restore_league_config(&cfg).unwrap());
    }

    #[test]
    fn configure_adds_general_section_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("game.cfg");
        fs::write(&cfg, "[HUD]\nShowFPS=1\n").unwrap();

        configure_league_config(&cfg).unwrap();
        let content = fs::read_to_string(&cfg).unwrap();
        assert_eq!(
            content,
            "[HUD]\r\nShowFPS=1\r\n\r\n[General]\r\nWindowMode=2\r\nBorderlessWindow=1\r\nPreferDX9LegacyMode=0\r\nDX11Support=1\r\n"
        );
    }

    #[test]
    fn find_league_configs_scans_riot_vng_garena_and_deduplicates() {
        let root1 = tempfile::tempdir().unwrap();
        let root2 = tempfile::tempdir().unwrap();

        let riot_cfg = root1
            .path()
            .join("Riot Games")
            .join("League of Legends")
            .join("Config")
            .join("game.cfg");
        let vng_cfg = root1
            .path()
            .join("VNGGames")
            .join("League of Legends")
            .join("Game")
            .join("Config")
            .join("game.cfg");
        let garena_cfg = root2
            .path()
            .join("Garena")
            .join("Games")
            .join("32787")
            .join("Game")
            .join("Config")
            .join("game.cfg");

        for p in [&riot_cfg, &vng_cfg, &garena_cfg] {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "[General]\n").unwrap();
        }

        let roots = vec![
            root1.path().to_path_buf(),
            root1.path().to_path_buf(),
            root2.path().to_path_buf(),
        ];
        let found = find_league_configs(&roots);
        assert_eq!(found, vec![riot_cfg, vng_cfg, garena_cfg]);
    }
}
