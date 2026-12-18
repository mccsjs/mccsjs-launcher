use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{
    config::Instance,
    db::{Db, InstanceLink},
    error::{Error, Result},
    files::FileManager,
    tasks::TaskHandle,
};

use super::{
    relative_within, walk_files, ImportMode, LauncherKind, LauncherSource, MigrationCandidate,
    MigrationOutcome, MigrationScan,
};

const MINECRAFT_DIRS: [&str; 2] = [".minecraft", "minecraft"];

const DATA_DIRS: [&str; 12] = [
    "saves",
    "mods",
    "config",
    "resourcepacks",
    "shaderpacks",
    "screenshots",
    "logs",
    "crash-reports",
    "mods-old",
    "mods-disabled",
    "schematics",
    "tools",
];
const DATA_FILES: [&str; 4] = [
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
];
const SKIP_DIRS: [&str; 8] = [
    "libraries",
    "assets",
    "natives",
    "versions",
    "cache",
    "downloads",
    "crash-reports-cache",
    ".hmcl",
];

#[derive(Debug, Deserialize)]
struct VersionMeta {
    #[serde(default)]
    id: String,
    #[serde(rename = "inheritsFrom", default)]
    inherits_from: Option<String>,
    #[serde(rename = "clientVersion", default)]
    client_version: Option<String>,
    #[serde(default)]
    arguments: Option<serde_json::Value>,
    #[serde(default)]
    libraries: Vec<serde_json::Value>,
    #[serde(default)]
    patches: Vec<serde_json::Value>,
}

#[derive(Debug, Clone)]
struct GameRoot {
    path: PathBuf,
    label: String,
}

pub fn detect(files: &FileManager) -> Vec<LauncherSource> {
    let mut out = Vec::new();

    for kind in [
        LauncherKind::Official,
        LauncherKind::Hmcl,
        LauncherKind::Pcl2,
        LauncherKind::Pcl2ce,
        LauncherKind::Curseforge,
        LauncherKind::Gdlauncher,
        LauncherKind::Axolotl,
    ] {
        if let Some(source) = detect_kind(files, kind) {
            out.push(source);
        }
    }
    out
}

pub fn source_for_path(kind: LauncherKind, root: &Path) -> LauncherSource {
    LauncherSource {
        kind,
        label: kind.label().to_string(),
        root: root.display().to_string(),
        instance_count: 0,
    }
}

fn detect_kind(files: &FileManager, kind: LauncherKind) -> Option<LauncherSource> {
    match kind {
        LauncherKind::Official => {
            let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
            for name in MINECRAFT_DIRS {
                let root = appdata.join(name);
                if files.is_external_file(root.join("versions")) {
                    return Some(source_with_count(files, kind, &root));
                }
            }
            None
        }
        LauncherKind::Hmcl => {
            let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
            let config = appdata.join(".hmcl").join("hmcl.json");
            if !files.is_external_file(&config) {
                return None;
            }
            let game = appdata.join(".minecraft");
            if files.is_external_dir(&game) {
                Some(source_with_count(files, kind, &game))
            } else {
                None
            }
        }
        LauncherKind::Pcl2 | LauncherKind::Pcl2ce => {
            let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
            let marker = if kind == LauncherKind::Pcl2 {
                appdata.join("PCL")
            } else {
                appdata.join("PCLCE")
            };
            if !files.is_external_dir(&marker) {
                return None;
            }
            let game = appdata.join(".minecraft");
            if files.is_external_dir(&game) {
                Some(source_with_count(files, kind, &game))
            } else {
                None
            }
        }
        LauncherKind::Curseforge => {
            let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
            let root = appdata.join("curseforge").join("minecraft");
            for base in [&root, &root.join("Instances")] {
                if files.is_external_dir(base) {
                    return Some(source_with_count(files, kind, base));
                }
            }
            None
        }
        LauncherKind::Gdlauncher => {
            let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
            let root = appdata.join("gdlauncher_next").join("instances");
            if files.is_external_dir(&root) {
                Some(source_with_count(files, kind, &root))
            } else {
                None
            }
        }
        LauncherKind::Axolotl => {
            let appdata = std::env::var_os("APPDATA").map(PathBuf::from)?;
            let root = appdata.join("axolotl").join("instances");
            if files.is_external_dir(&root) {
                Some(source_with_count(files, kind, &root))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn source_with_count(files: &FileManager, kind: LauncherKind, root: &Path) -> LauncherSource {
    let count = scan_roots(files, kind, root)
        .map(|(roots, _)| roots.len())
        .unwrap_or(0);
    LauncherSource {
        kind,
        label: kind.label().to_string(),
        root: root.display().to_string(),
        instance_count: count,
    }
}

fn scan_roots(
    files: &FileManager,
    kind: LauncherKind,
    root: &Path,
) -> Result<(Vec<GameRoot>, bool)> {
    let mut roots = Vec::new();

    if matches!(
        kind,
        LauncherKind::Curseforge | LauncherKind::Gdlauncher | LauncherKind::Axolotl
    ) {
        let base = if kind == LauncherKind::Curseforge
            && root.file_name().and_then(|n| n.to_str()) != Some("Instances")
        {
            root.join("Instances")
        } else {
            root.to_path_buf()
        };
        if let Ok(entries) = files.read_external_dir(&base) {
            for path in entries {
                if files.is_external_dir(&path) {
                    let game = if files.is_external_dir(&path.join(".minecraft")) {
                        path.join(".minecraft")
                    } else {
                        path.clone()
                    };
                    let label = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("instance")
                        .to_string();
                    roots.push(GameRoot { path: game, label });
                }
            }
        }
        return Ok((roots, false));
    }

    if files.is_external_dir(&root.join("versions")) {
        roots.push(GameRoot {
            path: root.to_path_buf(),
            label: kind.label().to_string(),
        });
        return Ok((roots, true));
    }

    if let Ok(entries) = files.read_external_dir(root) {
        for path in entries {
            if files.is_external_dir(&path.join("versions")) {
                let label = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("instance")
                    .to_string();
                roots.push(GameRoot { path, label });
            }
        }
    }
    Ok((roots, false))
}

fn list_versions(files: &FileManager, game: &Path) -> Vec<(String, VersionMeta)> {
    let versions = game.join("versions");
    let Ok(entries) = files.read_external_dir(&versions) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for dir in entries {
        if !files.is_external_dir(&dir) {
            continue;
        }
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.is_empty() || name == "." || name == ".." || name.contains("..") {
            continue;
        }
        let json = dir.join(format!("{name}.json"));
        let Ok(bytes) = files.read_external(&json) else {
            continue;
        };
        let Ok(meta) = serde_json::from_slice::<VersionMeta>(&bytes) else {
            continue;
        };
        out.push((name.to_string(), meta));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn meta_version(meta: &VersionMeta) -> Option<String> {
    if let Some(v) = meta.client_version.as_deref().filter(|v| !v.is_empty()) {
        return Some(v.to_string());
    }
    for patch in &meta.patches {
        if patch.get("id").and_then(|v| v.as_str()) == Some("game") {
            if let Some(v) = patch.get("version").and_then(|v| v.as_str()) {
                if !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    if let Some(args) = meta
        .arguments
        .as_ref()
        .and_then(|v| v.get("game"))
        .and_then(|v| v.as_array())
    {
        for (index, arg) in args.iter().enumerate() {
            if arg.as_str() == Some("--fml.mcVersion") {
                if let Some(v) = args.get(index + 1).and_then(|v| v.as_str()) {
                    if !v.is_empty() {
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    for lib in &meta.libraries {
        let Some(name) = lib.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        for needle in [
            "net.minecraftforge:forge:",
            "net.neoforged:neoforge:",
            "net.fabricmc:fabric-loader:",
        ] {
            if let Some(at) = name.find(needle) {
                let tail = &name[at + needle.len()..];
                let version = tail.split('-').next().unwrap_or("");
                if !version.is_empty() {
                    return Some(version.to_string());
                }
            }
        }
    }
    meta.inherits_from
        .clone()
        .filter(|v| !v.is_empty())
        .or_else(|| Some(meta.id.clone()).filter(|v| !v.is_empty() && v.len() < 12))
}

fn meta_loader(meta: &VersionMeta) -> (Option<String>, Option<String>) {
    for lib in &meta.libraries {
        let Some(name) = lib.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        for (needle, loader) in [
            ("net.neoforged:neoforge:", "neoforge"),
            ("net.minecraftforge:forge:", "forge"),
            ("net.fabricmc:fabric-loader:", "fabric"),
            ("org.quiltmc:quilt-loader:", "quilt"),
        ] {
            if let Some(at) = name.find(needle) {
                let tail = &name[at + needle.len()..];
                let version = tail
                    .split(':')
                    .next()
                    .unwrap_or("")
                    .split('-')
                    .filter(|part| part.chars().next().is_some_and(|c| c.is_ascii_digit()))
                    .next_back()
                    .unwrap_or("");
                return (
                    Some(loader.to_string()),
                    (!version.is_empty()).then(|| version.to_string()),
                );
            }
        }
    }
    (None, None)
}

fn version_info(raw: &str, meta: &VersionMeta) -> (String, Option<String>, Option<String>) {
    let version = meta_version(meta).unwrap_or_else(|| raw.to_string());
    let (json_loader, json_loader_version) = meta_loader(meta);

    let lower = raw.to_lowercase();
    let mut loader = None;
    let mut loader_version = None;
    for (needle, name) in [
        ("neoforge", "neoforge"),
        ("forge", "forge"),
        ("fabric", "fabric"),
        ("quilt", "quilt"),
    ] {
        if let Some(at) = lower.find(needle) {
            let tail = lower[at + needle.len()..]
                .trim_start_matches(|c: char| c == '-' || c == '_' || c == ' ');
            loader_version = tail
                .split(|c: char| c == '-' || c == '_' || c == ' ')
                .find(|part| part.chars().next().is_some_and(|c| c.is_ascii_digit()))
                .map(str::to_string);
            loader = Some(name.to_string());
            break;
        }
    }

    (
        version,
        json_loader.or(loader),
        json_loader_version.or(loader_version),
    )
}

pub fn scan(
    files: &FileManager,
    db: &Db,
    kind: LauncherKind,
    root: &Path,
) -> Result<MigrationScan> {
    let (roots, shared) = scan_roots(files, kind, root)?;
    let already: HashSet<String> = db
        .imported_sources(kind.as_str())
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut candidates = Vec::new();
    for game in roots {
        if !shared {
            let label = game.label.clone();
            let marker = game.path.join("minecraftinstance.json");
            let version = if files.is_external_file(&marker) {
                read_curseforge_version(files, &marker).unwrap_or_default()
            } else {
                String::new()
            };
            let (loader, loader_version) = if files.is_external_file(&marker) {
                read_curseforge_loader(files, &marker)
            } else {
                (None, None)
            };
            let entries = collect_data(files, &game.path);
            let id = stable_id(kind, &game.path, "");
            candidates.push(MigrationCandidate {
                name: label,
                id: id.clone(),
                version_id: version.clone(),
                loader: loader.clone(),
                loader_version: loader_version.clone(),
                icon_data_url: None,
                pack: None,
                mod_count: count_mods(files, &game.path),
                file_count: entries.len(),
                total_bytes: entries.iter().map(|(_, size)| size).sum(),
                last_played_ms: None,
                warnings: if version.is_empty() {
                    vec!["未能识别 Minecraft 版本，导入后需手动选择".to_string()]
                } else {
                    Vec::new()
                },
                importable: !entries.is_empty() || !version.is_empty(),
                imported: already.contains(&id),
                raw_id: None,
                shared_dir: false,
            });
            continue;
        }

        let versions = list_versions(files, &game.path);
        for (raw, meta) in versions {
            let (version, loader, loader_version) = version_info(&raw, &meta);
            let id = stable_id(kind, &game.path, &raw);
            let entries = collect_data(files, &game.path);
            let size = entries.iter().map(|(_, n)| n).sum::<u64>()
                + version_dir_size(files, &game.path, &raw);
            candidates.push(MigrationCandidate {
                name: if raw == version {
                    raw.clone()
                } else {
                    format!("{raw}（{version}）")
                },
                id: id.clone(),
                version_id: version,
                loader,
                loader_version,
                icon_data_url: None,
                pack: None,
                mod_count: count_mods(files, &game.path),
                file_count: entries.len(),
                total_bytes: size,
                last_played_ms: None,
                warnings: Vec::new(),
                importable: true,
                imported: already.contains(&id),
                raw_id: Some(raw),
                shared_dir: true,
            });
        }
    }

    candidates.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(MigrationScan {
        kind,
        root: root.display().to_string(),
        candidates,
    })
}

fn stable_id(kind: LauncherKind, root: &Path, raw: &str) -> String {
    let path = root.to_string_lossy();
    if raw.is_empty() {
        format!("{}|{}", kind.as_str(), path)
    } else {
        format!("{}|{}|{}", kind.as_str(), path, raw)
    }
}

fn read_curseforge_version(files: &FileManager, marker: &Path) -> Result<String> {
    #[derive(Deserialize)]
    struct Doc {
        #[serde(rename = "gameVersion", default)]
        game_version: String,
    }
    let bytes = files.read_external(marker)?;
    let doc: Doc = serde_json::from_slice(&bytes)?;
    Ok(doc.game_version)
}

fn read_curseforge_loader(files: &FileManager, marker: &Path) -> (Option<String>, Option<String>) {
    #[derive(Deserialize)]
    struct Doc {
        #[serde(rename = "loaderVersion", default)]
        loader_version: Option<LoaderInfo>,
    }
    #[derive(Deserialize)]
    struct LoaderInfo {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        version: Option<String>,
    }
    let Ok(bytes) = files.read_external(marker) else {
        return (None, None);
    };
    let Ok(doc) = serde_json::from_slice::<Doc>(&bytes) else {
        return (None, None);
    };
    let Some(info) = doc.loader_version else {
        return (None, None);
    };
    let name = info.name.map(|n| n.to_lowercase()).and_then(|n| {
        if n.contains("forge") && !n.contains("neo") {
            Some("forge".to_string())
        } else if n.contains("neo") {
            Some("neoforge".to_string())
        } else if n.contains("fabric") {
            Some("fabric".to_string())
        } else if n.contains("quilt") {
            Some("quilt".to_string())
        } else {
            None
        }
    });
    (name, info.version)
}

fn count_mods(files: &FileManager, game: &Path) -> usize {
    files
        .read_external_dir(&game.join("mods"))
        .map(|entries| entries.len())
        .unwrap_or(0)
}

fn collect_data(files: &FileManager, game: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    for dir in DATA_DIRS {
        let source = game.join(dir);
        if !files.is_external_dir(&source) {
            continue;
        }
        if let Ok(entries) = walk_files(files, &source, &|path| {
            path.components().any(|c| {
                c.as_os_str()
                    .to_str()
                    .is_some_and(|name| SKIP_DIRS.contains(&name))
            })
        }) {
            out.extend(entries);
        }
    }
    for name in DATA_FILES {
        let file = game.join(name);
        if let Ok(metadata) = files.external_symlink_metadata(&file) {
            if metadata.is_file() {
                out.push((file, metadata.len()));
            }
        }
    }
    out
}

fn version_dir_size(files: &FileManager, game: &Path, raw: &str) -> u64 {
    let dir = game.join("versions").join(raw);
    walk_files(files, &dir, &|_| false)
        .map(|entries| entries.iter().map(|(_, size)| *size).sum())
        .unwrap_or(0)
}

fn resolve_candidate(
    files: &FileManager,
    kind: LauncherKind,
    root: &Path,
    candidate: &MigrationCandidate,
) -> Result<(PathBuf, Option<String>)> {
    let prefix = format!("{}|", kind.as_str());
    let encoded = candidate
        .id
        .strip_prefix(&prefix)
        .ok_or_else(|| Error::other("invalid candidate id"))?;
    let mut parts = encoded.splitn(2, '|');
    let game = PathBuf::from(parts.next().unwrap_or(""));
    let raw = parts.next().map(str::to_string);

    if game != root && !game.starts_with(root) {
        return Err(Error::other("candidate path is outside the selected root"));
    }
    if !files.is_external_dir(&game) {
        return Err(Error::other("candidate folder no longer exists"));
    }
    Ok((game, raw))
}

fn resolve_game_root(game: &Path, raw: Option<&str>) -> PathBuf {
    let Some(raw) = raw else {
        return game.to_path_buf();
    };
    let version = game.join("versions").join(raw);
    if version.is_dir()
        && ["mods", "saves", "config", "resourcepacks", "shaderpacks"]
            .iter()
            .any(|name| version.join(name).is_dir())
    {
        return version;
    }
    game.to_path_buf()
}

fn copy_file(files: &FileManager, source: &Path, target: &Path) -> Result<()> {
    if let Some(parent) = target.parent() {
        files.ensure_dir(parent)?;
    }
    files.copy_external_into_sync(source, target)?;
    Ok(())
}

pub fn import(
    files: &FileManager,
    db: &Db,
    kind: LauncherKind,
    root: &Path,
    candidates: &[MigrationCandidate],
    mode: ImportMode,
    task: &TaskHandle,
) -> Result<MigrationOutcome> {
    let scan = scan(files, db, kind, root)?;
    let mut planned = Vec::new();
    let mut total_bytes = 0u64;

    for candidate in candidates {
        let found = scan
            .candidates
            .iter()
            .find(|c| c.id == candidate.id && c.importable && !c.imported)
            .ok_or_else(|| Error::other(format!("candidate {} is not importable", candidate.id)))?;
        let (game, raw) = resolve_candidate(files, kind, root, found)?;
        let game_root = resolve_game_root(&game, raw.as_deref());
        let entries = collect_data(files, &game_root);
        total_bytes += entries.iter().map(|(_, size)| *size).sum::<u64>();
        planned.push((found.clone(), game, raw, game_root, entries));
    }

    task.stage("copying");
    let mut outcome = MigrationOutcome {
        imported: Vec::new(),
        failed: Vec::new(),
    };
    let mut done = 0u64;

    for (candidate, game, raw, game_root, entries) in planned {
        if task.token().is_cancelled() {
            return Err(Error::Cancelled);
        }
        let instance_id = uuid::Uuid::new_v4().to_string();
        let linked = mode == ImportMode::Symlink;
        let managed = if linked {
            game_root.clone()
        } else {
            files.paths().new_instance_dir(&candidate.name)
        };
        let game_dir = managed.clone();
        let link = if linked {
            raw.as_deref().and_then(|version_id| {
                let json = game
                    .join("versions")
                    .join(version_id)
                    .join(format!("{version_id}.json"));
                files.is_external_file(&json).then(|| InstanceLink {
                    root: game.display().to_string(),
                    version_id: version_id.to_string(),
                    version_json: json.display().to_string(),
                })
            })
        } else {
            None
        };
        let result = (|done: &mut u64| -> Result<()> {
            if !linked {
                files.ensure_dir(&managed)?;
                for (path, size) in &entries {
                    if task.token().is_cancelled() {
                        return Err(Error::Cancelled);
                    }
                    let Some(relative) = relative_within(&game_root, path) else {
                        continue;
                    };
                    copy_file(files, path, &managed.join(relative))?;
                    *done += size;
                    task.progress(*done, total_bytes, *done, total_bytes);
                }
                if let Some(raw) = raw.as_deref() {
                    let source = game.join("versions").join(raw);
                    let dest = managed.join("versions").join(raw);
                    files.ensure_dir(&dest)?;
                    for name in [format!("{raw}.json"), format!("{raw}.jar")] {
                        let from = source.join(&name);
                        if files.is_external_file(&from) {
                            copy_file(files, &from, &dest.join(&name))?;
                        }
                    }
                }
                for dir in ["mods", "saves", "config", "resourcepacks", "shaderpacks"] {
                    let _ = files.ensure_dir(managed.join(dir));
                }
            }
            let instance = Instance {
                id: instance_id.clone(),
                name: candidate.name.clone(),
                version_id: candidate.version_id.clone(),
                created_at: chrono::Utc::now(),
                min_memory_mb: None,
                max_memory_mb: None,
                java_path: None,
                last_played_at: candidate.last_played_ms.map(|ms| ms / 1000),
                playtime_secs: 0,
                dir: game_dir.display().to_string(),
                dir_override: Some(game_dir.display().to_string()),
                logo: None,
                loader: candidate.loader.clone(),
                loader_version: candidate.loader_version.clone(),
                launch_version_id: link.as_ref().map(|item| item.version_id.clone()),
                pack_provider: None,
                pack_project_id: None,
                pack_version_id: None,
                import_source: Some(kind.as_str().to_string()),
                import_source_id: Some(candidate.id.clone()),
                banner_id: None,
                notes: None,
                wrapper_command: None,
                pre_launch_command: None,
                post_exit_command: None,
                adjunct_loaders: None,
                auto_cover: true,
                cover_screenshot: None,
                jvm_args: None,
                jvm_args_mode: None,
                env_vars: None,
                env_vars_mode: None,
            };
            db.insert_instance(&instance)?;
            if let Some(item) = &link {
                db.set_instance_link(&instance_id, item)?;
            }
            if linked {
                files.paths().adopt_extras(vec![game_dir.clone()]);
                files.reopen()?;
            }
            Ok(())
        })(&mut done);

        match result {
            Ok(()) => {
                tracing::info!(instance = %instance_id, source = %candidate.id, linked, "game dir imported");
                outcome.imported.push(instance_id);
            }
            Err(error) => {
                if !linked {
                    let _ = files.remove_instance_path(&managed);
                }
                let _ = db.delete_instance(&instance_id);
                if matches!(error, Error::Cancelled) {
                    return Err(error);
                }
                tracing::warn!(source = %candidate.id, error = %error, "game dir import failed");
                outcome
                    .failed
                    .push((candidate.name.clone(), error.to_string()));
            }
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_info_detects_loaders() {
        let meta = VersionMeta {
            id: "1.20.1-forge-47.1.0".into(),
            inherits_from: Some("1.20.1".into()),
            client_version: None,
            arguments: None,
            libraries: Vec::new(),
            patches: Vec::new(),
        };
        let (version, loader, lv) = version_info("1.20.1-forge-47.1.0", &meta);
        assert_eq!(version, "1.20.1");
        assert_eq!(loader.as_deref(), Some("forge"));
        assert_eq!(lv.as_deref(), Some("47.1.0"));

        let meta2 = VersionMeta {
            id: "fabric-loader-0.16.10-1.21.1".into(),
            inherits_from: None,
            client_version: None,
            arguments: None,
            libraries: Vec::new(),
            patches: Vec::new(),
        };
        let (version2, loader2, _) = version_info("fabric-loader-0.16.10-1.21.1", &meta2);
        assert_eq!(version2, "fabric-loader-0.16.10-1.21.1");
        assert_eq!(loader2.as_deref(), Some("fabric"));
    }

    #[test]
    fn version_info_reads_forge_json_content() {
        let meta = VersionMeta {
            id: "GTSW".into(),
            inherits_from: None,
            client_version: None,
            arguments: Some(serde_json::json!({
                "game": ["--fml.mcVersion", "1.20.1", "--fml.forgeVersion", "47.4.18"]
            })),
            libraries: vec![serde_json::json!({
                "name": "net.minecraftforge:forge:1.20.1-47.4.18:universal"
            })],
            patches: Vec::new(),
        };
        let (version, loader, lv) = version_info("GTSW", &meta);
        assert_eq!(version, "1.20.1");
        assert_eq!(loader.as_deref(), Some("forge"));
        assert_eq!(lv.as_deref(), Some("47.4.18"));
    }

    #[test]
    fn stable_id_is_scoped() {
        let a = stable_id(
            LauncherKind::Official,
            Path::new("C:/a/.minecraft"),
            "1.20.1",
        );
        let b = stable_id(LauncherKind::Hmcl, Path::new("C:/a/.minecraft"), "1.20.1");
        assert_ne!(a, b);
        assert!(a.starts_with("official|"));
    }

    #[test]
    fn stable_id_survives_windows_drive() {
        let id = stable_id(
            LauncherKind::Official,
            Path::new("C:\\Users\\me\\.minecraft"),
            "1.20.1",
        );
        let encoded = id.strip_prefix("official|").unwrap();
        let mut parts = encoded.splitn(2, '|');
        let game = PathBuf::from(parts.next().unwrap());
        let raw = parts.next();
        assert_eq!(game, Path::new("C:\\Users\\me\\.minecraft"));
        assert_eq!(raw, Some("1.20.1"));
    }
}

pub fn repair_metadata(files: &FileManager, db: &Db) -> Result<usize> {
    let mut repaired = 0;
    for instance in db.list_instances(files)? {
        let Some(override_dir) = instance.dir_override.as_deref() else {
            continue;
        };
        let raw = instance
            .import_source_id
            .as_deref()
            .and_then(|id| id.rsplit('|').next())
            .filter(|name| !name.is_empty())
            .unwrap_or(&instance.name);
        let root = PathBuf::from(override_dir);
        if root.starts_with(files.paths().versions()) {
            continue;
        }
        let mut game = None;
        for candidate in root.ancestors() {
            if candidate.join("versions").is_dir() {
                game = Some(candidate.to_path_buf());
                break;
            }
        }
        let Some(game) = game else {
            continue;
        };
        let json = game.join("versions").join(raw).join(format!("{raw}.json"));
        let Ok(bytes) = files.read_external(&json) else {
            continue;
        };
        let Ok(meta) = serde_json::from_slice::<VersionMeta>(&bytes) else {
            continue;
        };
        let (version, loader, loader_version) = version_info(raw, &meta);
        if version != instance.version_id
            || loader != instance.loader
            || loader_version != instance.loader_version
        {
            db.update_instance_version(
                &instance.id,
                &version,
                loader.as_deref(),
                loader_version.as_deref(),
            )?;
            repaired += 1;
        }
    }
    Ok(repaired)
}
