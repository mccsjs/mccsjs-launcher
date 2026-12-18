use std::path::Path;

use crate::{
    error::{Error, Result},
    meta::version::VersionJson,
};

const DEFAULT_GAME_LANGUAGE: &str = "zh_cn";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LanguageCodeStyle {
    Unsupported,
    LegacyRegionCase,
    Lowercase,
}

/// 根据版本号判断语言代码格式
fn style_from_version_id(version_id: &str) -> LanguageCodeStyle {
    let id = version_id.trim();
    if id.starts_with("a1.")
        || id.starts_with("b1.")
        || id.starts_with("c0.")
        || id.starts_with("inf-")
    {
        return LanguageCodeStyle::Unsupported;
    }
    let bytes = id.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        let major: u32 = id[start..i].parse().unwrap_or(0);
        if i < bytes.len() && bytes[i] == b'.' {
            let minor_start = i + 1;
            let mut j = minor_start;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > minor_start {
                let minor: u32 = id[minor_start..j].parse().unwrap_or(0);
                if major == 1 {
                    return if minor >= 11 {
                        LanguageCodeStyle::Lowercase
                    } else if minor >= 1 {
                        LanguageCodeStyle::LegacyRegionCase
                    } else {
                        LanguageCodeStyle::Unsupported
                    };
                }
                return LanguageCodeStyle::Lowercase;
            }
        }
        // 快照版本（如 23w42a）等视为现代版本
        return LanguageCodeStyle::Lowercase;
    }
    LanguageCodeStyle::Lowercase
}

fn normalize_language_code(code: &str, legacy_region_case: bool) -> Option<String> {
    let code = code.trim().replace('-', "_");
    if code.is_empty() || code.eq_ignore_ascii_case("none") {
        return None;
    }
    match code.split_once('_') {
        Some((language, _)) if language.is_empty() => None,
        Some((language, region)) if region.is_empty() => Some(language.to_lowercase()),
        Some((language, region)) => {
            let region = if legacy_region_case {
                region.to_uppercase()
            } else {
                region.to_lowercase()
            };
            Some(format!("{}_{}", language.to_lowercase(), region))
        }
        None => Some(code.to_lowercase()),
    }
}

fn current_language(options_txt: &str) -> Option<String> {
    options_txt.lines().find_map(|line| {
        line.strip_prefix("lang:")
            .map(|value| value.trim().to_string())
    })
}

fn option_value<'a>(options_txt: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}:");
    options_txt
        .lines()
        .find_map(|line| line.strip_prefix(&prefix).map(str::trim))
}

fn set_option(content: &str, key: &str, value: &str) -> String {
    let prefix = format!("{key}:");
    let mut lines: Vec<String> = content.lines().map(str::to_owned).collect();
    if let Some(pos) = lines.iter().position(|line| line.starts_with(&prefix)) {
        lines[pos] = format!("{key}:{value}");
    } else {
        lines.push(format!("{key}:{value}"));
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn needs_unicode_font(language: &str) -> bool {
    language
        .split(['-', '_'])
        .next()
        .is_some_and(|part| {
            part.eq_ignore_ascii_case("zh")
                || part.eq_ignore_ascii_case("ja")
                || part.eq_ignore_ascii_case("ko")
        })
}

fn language_options(
    version_id: &str,
    options_txt: &str,
    has_saves: bool,
) -> Vec<(String, String)> {
    let style = style_from_version_id(version_id);
    if matches!(style, LanguageCodeStyle::Unsupported) {
        return Vec::new();
    }
    let legacy = matches!(style, LanguageCodeStyle::LegacyRegionCase);
    let current = current_language(options_txt);
    let fresh = current.is_none() || !has_saves;
    let desired = if fresh {
        normalize_language_code(DEFAULT_GAME_LANGUAGE, legacy)
    } else {
        current
            .as_deref()
            .and_then(|code| normalize_language_code(code, legacy))
    };
    let Some(desired) = desired else {
        return Vec::new();
    };
    let mut updates = Vec::new();
    if current.as_deref() != Some(desired.as_str()) {
        updates.push(("lang".to_string(), desired));
    }
    if fresh
        && needs_unicode_font(DEFAULT_GAME_LANGUAGE)
        && option_value(options_txt, "forceUnicodeFont") != Some("true")
    {
        updates.push(("forceUnicodeFont".to_string(), "true".to_string()));
    }
    updates
}

/// 为新实例写入默认中文语言，保留玩家已有选择
pub(super) fn apply_default_language(version: &VersionJson, game_dir: &Path) -> Result<()> {
    let root_id = version.base_id.as_deref().unwrap_or(&version.id);
    let path = game_dir.join("options.txt");
    let has_saves = game_dir.join("saves").is_dir();
    let original = match std::fs::read(&path) {
        Ok(bytes) => {
            if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
                return Ok(());
            }
            String::from_utf8_lossy(&bytes).into_owned()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(Error::other(format!("读取 options.txt 失败：{error}"))),
    };
    let updates = language_options(root_id, &original, has_saves);
    if updates.is_empty() {
        return Ok(());
    }
    let mut updated = original;
    for (key, value) in updates {
        updated = set_option(&updated, &key, &value);
    }
    std::fs::write(&path, updated.as_bytes())
        .map_err(|error| Error::other(format!("写入 options.txt 失败：{error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_modern_instance_gets_chinese() {
        assert_eq!(
            language_options("1.20.1", "", false),
            vec![
                ("lang".to_string(), "zh_cn".to_string()),
                ("forceUnicodeFont".to_string(), "true".to_string()),
            ]
        );
    }

    #[test]
    fn fresh_legacy_instance_uses_region_case() {
        assert_eq!(
            language_options("1.7.10", "", false),
            vec![
                ("lang".to_string(), "zh_CN".to_string()),
                ("forceUnicodeFont".to_string(), "true".to_string()),
            ]
        );
    }

    #[test]
    fn very_old_version_is_left_alone() {
        assert!(language_options("1.0", "", false).is_empty());
        assert!(language_options("b1.7.3", "", false).is_empty());
    }

    #[test]
    fn existing_player_language_is_kept() {
        assert!(language_options("1.20.1", "lang:en_us\n", true).is_empty());
        assert_eq!(
            language_options("1.20.1", "lang:en_us\n", false),
            vec![
                ("lang".to_string(), "zh_cn".to_string()),
                ("forceUnicodeFont".to_string(), "true".to_string()),
            ]
        );
    }

    #[test]
    fn casing_is_normalized_for_version() {
        assert_eq!(
            language_options("1.12.2", "lang:zh_CN\n", true),
            vec![("lang".to_string(), "zh_cn".to_string())]
        );
        assert_eq!(
            language_options("1.7.10", "lang:zh_cn\n", true),
            vec![("lang".to_string(), "zh_CN".to_string())]
        );
    }

    #[test]
    fn snapshot_is_modern() {
        assert_eq!(
            language_options("23w42a", "", false),
            vec![
                ("lang".to_string(), "zh_cn".to_string()),
                ("forceUnicodeFont".to_string(), "true".to_string()),
            ]
        );
    }

    #[test]
    fn set_option_replaces_first_line_only() {
        let updated = set_option("fov:90\nlang:en_us\nlang:ja_jp\n", "lang", "zh_cn");
        assert_eq!(updated, "fov:90\nlang:zh_cn\nlang:ja_jp\n");
        assert_eq!(set_option("fov:90", "lang", "zh_cn"), "fov:90\nlang:zh_cn\n");
    }
}
