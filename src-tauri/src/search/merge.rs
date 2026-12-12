//! 跨来源搜索归并：交错排序、按名字与作者去重、下载量相加。

use super::ProjectSummary;

/// 显示用的名字规范化：忽略大小写、标点与加载器括号。
fn name_key(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u8;
    for ch in title.chars() {
        match ch {
            '(' | '[' | '（' | '【' => depth += 1,
            ')' | ']' | '）' | '】' => depth = depth.saturating_sub(1),
            _ if depth == 0 && (ch.is_alphanumeric() || ch.is_whitespace()) => {
                for lower in ch.to_lowercase() {
                    out.push(lower);
                }
            }
            _ => {}
        }
    }
    out.split_whitespace().collect()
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

/// 归并两源：同名同作者视为同一项目，下载量与关注数相加，显示首选来源那份。
pub fn merge(
    modrinth: Vec<ProjectSummary>,
    curseforge: Vec<ProjectSummary>,
    sort: super::SortOrder,
) -> Vec<ProjectSummary> {
    let pages = vec![modrinth, curseforge];
    let hits = interleave(&pages);
    let mut out: Vec<ProjectSummary> = Vec::new();
    let mut by_name: Vec<(String, String, usize)> = Vec::new();

    for hit in hits {
        let nk = name_key(&hit.title);
        let ak = author_key(&hit.author);
        let twin = by_name
            .iter()
            .find(|(name, author, _)| *name == nk && *author == ak)
            .map(|(_, _, index)| *index);
        if let Some(index) = twin {
            let entry = &mut out[index];
            // 同一项目已存在时累加计数，不重复插入。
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
}
