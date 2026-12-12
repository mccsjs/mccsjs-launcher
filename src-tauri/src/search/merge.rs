//! 跨源归并

use std::collections::HashMap;

use super::{identity, ProjectSummary};

/// 判断加载器括号
fn is_note_word(word: &str) -> bool {
    let word = word.to_lowercase();
    matches!(
        word.as_str(),
        "fabric" | "forge" | "neoforge" | "neo" | "quilt" | "and"
    ) || is_version_word(&word)
}

/// 判断版本号
fn is_version_word(word: &str) -> bool {
    !word.is_empty()
        && word.split('.').all(|part| {
            !part.is_empty() && (part == "x" || part.chars().all(|c| c.is_ascii_digit()))
        })
}

fn is_loader_note(note: &str) -> bool {
    let words = note
        .split(|c: char| c.is_whitespace() || "&+/,|-".contains(c))
        .filter(|word| !word.is_empty());
    let mut count = 0;
    for word in words {
        if !is_note_word(word) {
            return false;
        }
        count += 1;
    }
    count > 0
}

fn matching_close(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '（' => Some('）'),
        '【' => Some('】'),
        _ => None,
    }
}

/// 规范化名字
fn name_key(title: &str) -> String {
    let chars: Vec<char> = title.chars().collect();
    let mut kept = String::new();
    let mut index = 0;
    while index < chars.len() {
        let open = chars[index];
        let Some(close) = matching_close(open) else {
            kept.push(open);
            index += 1;
            continue;
        };
        let mut depth = 1usize;
        let mut inner = String::new();
        let mut end = index + 1;
        while end < chars.len() {
            let ch = chars[end];
            if ch == open {
                depth += 1;
                inner.push(ch);
            } else if ch == close {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                inner.push(ch);
            } else {
                inner.push(ch);
            }
            end += 1;
        }
        if end < chars.len() && is_loader_note(&inner) {
            index = end + 1;
            continue;
        }
        kept.push_str(&inner);
        index = if end < chars.len() { end + 1 } else { end };
    }
    kept.chars()
        .filter(|ch| ch.is_alphanumeric() || ch.is_whitespace())
        .flat_map(|ch| ch.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect()
}

/// 作者名规范化：只留字母数字。
fn author_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// 交错两源结果：相关度排序时按位置交替，保证两边都露脸。
fn interleave(pages: &[Vec<ProjectSummary>]) -> Vec<ProjectSummary> {
    let longest = pages.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..longest {
        for page in pages {
            if let Some(hit) = page.get(i) {
                out.push(hit.clone());
            }
        }
    }
    out
}

/// 归并两源
pub fn merge(
    modrinth: Vec<ProjectSummary>,
    curseforge: Vec<ProjectSummary>,
    sort: super::SortOrder,
) -> Vec<ProjectSummary> {
    let pages = vec![modrinth, curseforge];
    let hits = interleave(&pages);
    let mut out: Vec<ProjectSummary> = Vec::new();
    let mut by_identity: HashMap<&'static str, usize> = HashMap::new();
    let mut by_name: Vec<(String, String, usize)> = Vec::new();

    for hit in hits {
        if let Some(key) = identity::key(&hit.source, hit.slug.as_deref()) {
            if let Some(index) = by_identity.get(key).copied() {
                if out[index].source == hit.source {
                    continue;
                }
                let entry = &mut out[index];
                entry.downloads = entry.downloads.saturating_add(hit.downloads);
                entry.follows = entry.follows.saturating_add(hit.follows);
                continue;
            }
            by_identity.insert(key, out.len());
            out.push(hit);
            continue;
        }

        let nk = name_key(&hit.title);
        let ak = author_key(&hit.author);
        let matches: Vec<usize> = if ak.is_empty() || nk.is_empty() {
            Vec::new()
        } else {
            by_name
                .iter()
                .filter(|(name, author, _)| *name == nk && *author == ak)
                .map(|(_, _, index)| *index)
                .collect()
        };
        let twin = (matches.len() == 1)
            .then(|| matches[0])
            .filter(|index| out.get(*index).is_some_and(|entry| entry.source != hit.source));
        if let Some(index) = twin {
            let entry = &mut out[index];
            entry.downloads = entry.downloads.saturating_add(hit.downloads);
            entry.follows = entry.follows.saturating_add(hit.follows);
            continue;
        }
        by_name.push((nk, ak, out.len()));
        out.push(hit);
    }

    match sort {
        super::SortOrder::Downloads => {
            out.sort_by(|a, b| b.downloads.cmp(&a.downloads));
        }
        super::SortOrder::Follows => {
            out.sort_by(|a, b| b.follows.cmp(&a.follows));
        }
        super::SortOrder::Newest | super::SortOrder::Updated => {
            out.sort_by(|a, b| b.updated.cmp(&a.updated));
        }
        super::SortOrder::Relevance => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(source: &str, id: &str, title: &str, author: &str, downloads: u64) -> ProjectSummary {
        ProjectSummary {
            source: source.into(),
            id: id.into(),
            slug: None,
            title: title.into(),
            description: String::new(),
            icon_url: None,
            downloads,
            follows: 0,
            author: author.into(),
            categories: Vec::new(),
            game_versions: Vec::new(),
            loaders: Vec::new(),
            updated: None,
            color: None,
            twin_slug: None,
            server_address: None,
            server_content_kind: None,
            server_content_version: None,
            recommended_game_version: None,
        }
    }

    #[test]
    fn merges_same_project_and_sums_downloads() {
        let merged = merge(
            vec![hit("modrinth", "m1", "Sodium", "JellySquid", 100)],
            vec![hit("curseforge", "c1", "Sodium (Fabric)", "jellysquid", 200)],
            super::super::SortOrder::Relevance,
        );
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].downloads, 300);
    }

    #[test]
    fn keeps_different_authors_separate() {
        let merged = merge(
            vec![hit("modrinth", "m1", "Sodium", "JellySquid", 100)],
            vec![hit("curseforge", "c1", "Sodium", "SomeoneElse", 200)],
            super::super::SortOrder::Relevance,
        );
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn keeps_same_source_titles_separate() {
        let merged = merge(
            vec![
                hit("modrinth", "m1", "Sodium", "JellySquid", 100),
                hit("modrinth", "m2", "Sodium", "JellySquid", 200),
            ],
            Vec::new(),
            super::super::SortOrder::Relevance,
        );
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn ignores_loader_notes_but_keeps_other_notes() {
        assert_eq!(name_key("Sodium (Fabric/Forge/NeoForge)"), "sodium");
        assert_eq!(name_key("JourneyMap [1.21.x]"), "journeymap");
        assert_eq!(name_key("Sodium (Unofficial)"), "sodium unofficial");

        let merged = merge(
            vec![hit("modrinth", "m1", "Sodium", "JellySquid", 100)],
            vec![hit("curseforge", "c1", "Sodium (Unofficial)", "JellySquid", 200)],
            super::super::SortOrder::Relevance,
        );
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn keeps_empty_authors_separate() {
        let merged = merge(
            vec![hit("modrinth", "m1", "Sodium", "", 100)],
            vec![hit("curseforge", "c1", "Sodium", "", 200)],
            super::super::SortOrder::Relevance,
        );
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn sorts_newest_first() {
        let mut older = hit("modrinth", "m1", "Older", "A", 100);
        older.updated = Some("2026-01-01T00:00:00Z".into());
        let mut newer = hit("curseforge", "c1", "Newer", "B", 200);
        newer.updated = Some("2026-06-01T00:00:00Z".into());
        let merged = merge(
            vec![older],
            vec![newer],
            super::super::SortOrder::Newest,
        );
        assert_eq!(merged[0].title, "Newer");
    }

    fn with_slug(mut project: ProjectSummary, slug: &str) -> ProjectSummary {
        project.slug = Some(slug.into());
        project
    }

    #[test]
    fn merges_by_identity_across_names() {
        let merged = merge(
            vec![with_slug(
                hit("modrinth", "m1", "Iron Chests", "Cyberanner", 100),
                "cyberanner-ironchest",
            )],
            vec![with_slug(
                hit("curseforge", "c1", "更多箱子", "someone", 200),
                "iron-chests-for-fabric",
            )],
            super::super::SortOrder::Relevance,
        );
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].downloads, 300);
    }

    #[test]
    fn keeps_different_identities_separate() {
        let merged = merge(
            vec![with_slug(hit("modrinth", "m1", "Same", "A", 100), "jei")],
            vec![with_slug(hit("curseforge", "c1", "Same", "A", 200), "sodium")],
            super::super::SortOrder::Relevance,
        );
        assert_eq!(merged.len(), 2);
    }
}
