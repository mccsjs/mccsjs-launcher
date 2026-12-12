//! 跨源身份表

use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
struct Pair {
    curseforge: &'static str,
    modrinth: &'static str,
}

struct Index {
    curseforge: HashMap<&'static str, Pair>,
    modrinth: HashMap<&'static str, Pair>,
}

const DATA: &str = include_str!("data/twins.tsv");

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let mut index = Index {
        curseforge: HashMap::new(),
        modrinth: HashMap::new(),
    };
    for line in DATA.lines() {
        let Some((curseforge, modrinth)) = line.split_once('\t') else {
            continue;
        };
        if curseforge.is_empty() || modrinth.is_empty() {
            continue;
        }
        let pair = Pair {
            curseforge,
            modrinth,
        };
        index.curseforge.insert(curseforge, pair);
        index.modrinth.insert(modrinth, pair);
    }
    index
});

fn pair(source: &str, slug: &str) -> Option<Pair> {
    let lower;
    let slug = if slug.bytes().any(|byte| byte.is_ascii_uppercase()) {
        lower = slug.to_ascii_lowercase();
        lower.as_str()
    } else {
        slug
    };
    match source {
        "curseforge" => INDEX.curseforge.get(slug).copied(),
        "modrinth" => INDEX.modrinth.get(slug).copied(),
        _ => None,
    }
}

/// 同一项目的稳定标识
pub fn key(source: &str, slug: Option<&str>) -> Option<&'static str> {
    pair(source, slug?).map(|pair| pair.curseforge)
}

/// 另一平台的 slug
pub fn twin(source: &str, slug: Option<&str>) -> Option<&'static str> {
    let pair = pair(source, slug?)?;
    Some(if source == "modrinth" {
        pair.curseforge
    } else {
        pair.modrinth
    })
}

/// 补上另一平台
pub fn annotate(hits: &mut [super::ProjectSummary]) {
    for hit in hits {
        hit.twin_slug = twin(&hit.source, hit.slug.as_deref()).map(str::to_owned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_both_sides() {
        assert_eq!(
            key("curseforge", Some("iron-chests-for-fabric")),
            Some("iron-chests-for-fabric")
        );
        assert_eq!(
            key("modrinth", Some("cyberanner-ironchest")),
            Some("iron-chests-for-fabric")
        );
        assert_eq!(
            twin("modrinth", Some("cyberanner-ironchest")),
            Some("iron-chests-for-fabric")
        );
    }

    #[test]
    fn ignores_unknown_slugs() {
        assert_eq!(key("modrinth", Some("not-in-the-table")), None);
        assert_eq!(twin("curseforge", Some("not-in-the-table")), None);
        assert_eq!(key("modrinth", None), None);
    }
}
