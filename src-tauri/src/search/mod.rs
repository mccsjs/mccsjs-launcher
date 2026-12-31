pub mod cache;
pub mod curseforge;
pub mod identify;
pub mod identity;
pub mod merge;
pub mod model;
pub mod modrinth;
pub mod resolve;
pub mod updates;

pub use model::*;

use std::time::Duration;

use crate::{
    error::{Error, Result},
    state::AppState,
};

fn all_not_supported() -> Error {
    Error::other("此操作需要指定具体来源")
}

const ALL_CHUNK: u32 = 50;
const SOURCE_TIMEOUT: Duration = Duration::from_secs(8);
const CURSEFORGE_SOURCE_TIMEOUT: Duration = Duration::from_secs(35);

#[derive(Default)]
struct Prefix {
    hits: Vec<ProjectSummary>,
    done: bool,
    failed: bool,
}

async fn fetch_more(
    state: &AppState,
    provider: Provider,
    kind: ContentKind,
    query: &SearchQuery,
    offset: u32,
) -> Result<(Vec<ProjectSummary>, bool)> {
    let page_query = SearchQuery {
        offset,
        limit: ALL_CHUNK,
        ..query.clone()
    };
    let page = match provider {
        Provider::Modrinth => modrinth::search(state, kind, &page_query).await?,
        Provider::Curseforge => curseforge::search(state, kind, &page_query).await?,
        Provider::All => unreachable!(),
    };
    let received = page.hits.len() as u32;
    let done = received < ALL_CHUNK || offset.saturating_add(received) >= page.total;
    Ok((page.hits, done))
}

fn category_key(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

async fn curseforge_categories(
    state: &AppState,
    kind: ContentKind,
    categories: &[String],
) -> Vec<String> {
    if categories.is_empty() {
        return Vec::new();
    }
    let (modrinth, curseforge) = tokio::join!(
        modrinth::taxonomy(state, kind, false),
        curseforge::taxonomy(state, kind),
    );
    let (Ok(modrinth), Ok(curseforge)) = (modrinth, curseforge) else {
        return Vec::new();
    };
    categories
        .iter()
        .filter_map(|id| {
            if id.parse::<u32>().is_ok() {
                return Some(id.clone());
            }
            let name = modrinth
                .categories
                .iter()
                .find(|category| category.id == *id)?
                .name
                .as_str();
            let key = category_key(name);
            curseforge
                .categories
                .iter()
                .filter(|category| {
                    let other = category_key(&category.name);
                    other == key
                        || other.starts_with(&key)
                        || key.starts_with(&other)
                        || (key.len() >= 4 && other.contains(&key))
                })
                .min_by_key(|category| category.name.len())
                .map(|category| category.id.clone())
        })
        .collect()
}

pub async fn search(
    state: &AppState,
    provider: Provider,
    kind: ContentKind,
    query: &SearchQuery,
) -> Result<SearchPage> {
    match provider {
        Provider::Modrinth => {
            let mut page = modrinth::search(state, kind, query).await?;
            identity::annotate(&mut page.hits);
            Ok(page)
        }
        Provider::Curseforge => {
            let mut page = curseforge::search(state, kind, query).await?;
            identity::annotate(&mut page.hits);
            Ok(page)
        }
        Provider::All => {
            let depth = query.offset.saturating_add(query.limit).max(1);
            let mut curseforge_query = query.clone();
            curseforge_query.categories = tokio::time::timeout(
                SOURCE_TIMEOUT,
                curseforge_categories(state, kind, &query.categories),
            )
            .await
            .unwrap_or_default();
            let mut modrinth = Prefix::default();
            let mut curseforge = Prefix::default();
            let mut merged: Vec<ProjectSummary>;
            let mut target = depth;
            loop {
                let need_modrinth =
                    !modrinth.done && (modrinth.hits.len() as u32) < target;
                let need_curseforge =
                    !curseforge.done && (curseforge.hits.len() as u32) < target;
                if need_modrinth || need_curseforge {
                    let modrinth_offset = modrinth.hits.len() as u32;
                    let curseforge_offset = curseforge.hits.len() as u32;
                    let (modrinth_page, curseforge_page) = tokio::join!(
                        async {
                            if need_modrinth {
                                match tokio::time::timeout(
                                    SOURCE_TIMEOUT,
                                    fetch_more(
                                        state,
                                        Provider::Modrinth,
                                        kind,
                                        query,
                                        modrinth_offset,
                                    ),
                                )
                                .await
                                {
                                    Ok(result) => result.map(Some),
                                    Err(_) => Err(Error::other("modrinth search timed out")),
                                }
                            } else {
                                Ok(None)
                            }
                        },
                        async {
                            if need_curseforge {
                                match tokio::time::timeout(
                                    CURSEFORGE_SOURCE_TIMEOUT,
                                    fetch_more(
                                        state,
                                        Provider::Curseforge,
                                        kind,
                                        &curseforge_query,
                                        curseforge_offset,
                                    ),
                                )
                                .await
                                {
                                    Ok(result) => result.map(Some),
                                    Err(_) => Err(Error::other("curseforge search timed out")),
                                }
                            } else {
                                Ok(None)
                            }
                        },
                    );
                    match modrinth_page {
                        Ok(Some((hits, done))) => {
                            modrinth.done = done;
                            modrinth.hits.extend(hits);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(%error, "cross-source search: modrinth failed");
                            modrinth.done = true;
                            modrinth.failed = true;
                        }
                    }
                    match curseforge_page {
                        Ok(Some((hits, done))) => {
                            curseforge.done = done;
                            curseforge.hits.extend(hits);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(%error, "cross-source search: curseforge failed");
                            curseforge.done = true;
                            curseforge.failed = true;
                        }
                    }
                    continue;
                }
                merged = merge::merge(
                    modrinth.hits.clone(),
                    curseforge.hits.clone(),
                    query.sort,
                );
                if merged.len() as u32 >= depth || (modrinth.done && curseforge.done) {
                    break;
                }
                target = target.saturating_add(ALL_CHUNK);
            }
            if merged.is_empty() && modrinth.failed && curseforge.failed {
                return Err(Error::other("两个来源都搜索失败"));
            }
            identity::annotate(&mut merged);
            let all_done = modrinth.done && curseforge.done;
            let total = merged.len() as u32;
            let offset = query.offset.min(total);
            let limit = query.limit;
            let hits: Vec<ProjectSummary> = merged
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .collect();
            let shown = offset.saturating_add(hits.len() as u32);
            let total = if all_done { total } else { shown };
            let has_more = shown < total || !all_done;
            let failed_sources = [
                modrinth.failed.then_some("modrinth".to_string()),
                curseforge.failed.then_some("curseforge".to_string()),
            ]
            .into_iter()
            .flatten()
            .collect();
            Ok(SearchPage {
                hits,
                total,
                offset,
                limit,
                has_more,
                failed_sources,
            })
        }
    }
}

pub async fn project_details(
    state: &AppState,
    provider: Provider,
    project_id: &str,
) -> Result<ProjectDetails> {
    match provider {
        Provider::Modrinth => modrinth::project_details(state, project_id).await,
        Provider::Curseforge => curseforge::project_details(state, project_id).await,
        Provider::All => Err(all_not_supported()),
    }
}

pub async fn project_versions(
    state: &AppState,
    provider: Provider,
    project_id: &str,
    kind: ContentKind,
    game_version: &str,
    loader: Option<&str>,
) -> Result<Vec<ProjectVersion>> {
    let mut versions = match provider {
        Provider::Modrinth => {
            modrinth::project_versions(state, project_id, kind, game_version, loader).await?
        }
        Provider::Curseforge => {
            curseforge::project_versions(state, project_id, kind, game_version, loader).await?
        }
        Provider::All => return Err(all_not_supported()),
    };
    versions.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(versions)
}

pub async fn resolve_projects(
    state: &AppState,
    provider: Provider,
    ids: &[String],
) -> Result<Vec<ProjectSummary>> {
    match provider {
        Provider::Modrinth => modrinth::resolve_projects(state, ids).await,
        Provider::Curseforge => curseforge::resolve_projects(state, ids).await,
        Provider::All => Err(all_not_supported()),
    }
}

pub async fn version_changelog(
    state: &AppState,
    provider: Provider,
    project_id: &str,
    version_id: &str,
) -> Result<Changelog> {
    match provider {
        Provider::Modrinth => modrinth::changelog(state, version_id).await,
        Provider::Curseforge => curseforge::changelog(state, project_id, version_id).await,
        Provider::All => Err(all_not_supported()),
    }
}

pub async fn taxonomy(
    state: &AppState,
    provider: Provider,
    kind: ContentKind,
    include_snapshots: bool,
) -> Result<FilterTaxonomy> {
    match provider {
        Provider::Modrinth | Provider::All => {
            modrinth::taxonomy(state, kind, include_snapshots).await
        }
        Provider::Curseforge => curseforge::taxonomy(state, kind).await,
    }
}

fn channel_rank(channel: &str) -> u8 {
    match channel {
        "release" => 0,
        "beta" => 1,
        _ => 2,
    }
}

pub fn pick_best(versions: Vec<ProjectVersion>) -> Option<ProjectVersion> {
    let mut compatible: Vec<ProjectVersion> =
        versions.into_iter().filter(|v| v.compatible).collect();
    compatible.sort_by(|a, b| {
        channel_rank(&a.channel)
            .cmp(&channel_rank(&b.channel))
            .then(b.date.cmp(&a.date))
    });
    compatible.into_iter().next()
}

pub async fn fetch_version(
    state: &AppState,
    provider: Provider,
    project_id: &str,
    kind: ContentKind,
    game_version: &str,
    loader: Option<&str>,
    version_id: Option<&str>,
) -> Result<ProjectVersion> {
    match (provider, version_id) {
        (Provider::Modrinth, Some(id)) => {
            let raw = modrinth::version(state, id).await?;
            Ok(modrinth::to_version(raw, game_version, loader, kind))
        }
        (Provider::Curseforge, Some(id)) => {
            let file = curseforge::version(state, project_id, id).await?;
            Ok(curseforge::to_version(
                file,
                project_id,
                game_version,
                loader,
                kind,
            ))
        }
        (Provider::All, Some(_)) => return Err(all_not_supported()),
        (provider, None) => {
            let versions =
                project_versions(state, provider, project_id, kind, game_version, loader).await?;
            pick_best(versions).ok_or_else(|| {
                Error::other(format!(
                    "此项目没有支持 {game_version} 的版本{}。",
                    loader
                        .map(|l| format!("（加载器 {l}）"))
                        .unwrap_or_default()
                ))
            })
        }
    }
}

pub fn download_url(version: &ProjectVersion) -> Result<(String, VersionFile)> {
    let file = version
        .primary_file()
        .ok_or_else(|| Error::other("此版本没有可下载的文件。"))?;
    let url = file.url.clone().ok_or_else(|| {
        Error::other(format!(
            "{} 无法自动下载。作者已关闭第三方下载，需要到项目页面手动获取。",
            file.file_name
        ))
    })?;
    Ok((url, file.clone()))
}

#[cfg(test)]
mod tests {
    use super::{pick_best, ProjectVersion};

    fn version(id: &str, channel: &str, date: &str, compatible: bool) -> ProjectVersion {
        ProjectVersion {
            server_pack_file_id: None,
            id: id.into(),
            project_id: "p".into(),
            name: id.into(),
            version_number: id.into(),
            channel: channel.into(),
            date: date.into(),
            downloads: 0,
            file_name: "a.jar".into(),
            size: None,
            game_versions: vec!["1.21".into()],
            loaders: vec!["fabric".into()],
            compatible,
            changelog: None,
            dependencies: Vec::new(),
            files: Vec::new(),
        }
    }

    #[test]
    fn prefers_newest_release_over_newer_beta() {
        let picked = pick_best(vec![
            version("beta", "beta", "2026-07-20T00:00:00Z", true),
            version("old", "release", "2026-01-01T00:00:00Z", true),
            version("new", "release", "2026-07-01T00:00:00Z", true),
        ]);
        assert_eq!(picked.unwrap().id, "new");
    }

    #[test]
    fn skips_incompatible_versions() {
        let picked = pick_best(vec![
            version("bad", "release", "2026-07-20T00:00:00Z", false),
            version("good", "beta", "2026-01-01T00:00:00Z", true),
        ]);
        assert_eq!(picked.unwrap().id, "good");
    }

    #[test]
    fn returns_nothing_when_all_incompatible() {
        assert!(pick_best(vec![version(
            "bad",
            "release",
            "2026-07-20T00:00:00Z",
            false
        )])
        .is_none());
    }
}
