mod atlauncher;
pub(crate) mod gamedir;
pub(crate) mod instances;
mod modrinth;
mod prism;

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{
    db::Db,
    error::{Error, Result},
    files::FileManager,
    tasks::TaskHandle,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherKind {
    Atlauncher,
    Prism,
    Modrinth,
    Official,
    Hmcl,
    Pcl2,
    Pcl2ce,
    Curseforge,
    Gdlauncher,
    Axolotl,
    Generic,
}

impl LauncherKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Atlauncher => "atlauncher",
            Self::Prism => "prism",
            Self::Modrinth => "modrinth",
            Self::Official => "official",
            Self::Hmcl => "hmcl",
            Self::Pcl2 => "pcl2",
            Self::Pcl2ce => "pcl2ce",
            Self::Curseforge => "curseforge",
            Self::Gdlauncher => "gdlauncher",
            Self::Axolotl => "axolotl",
            Self::Generic => "generic",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "atlauncher" => Ok(Self::Atlauncher),
            "prism" => Ok(Self::Prism),
            "modrinth" => Ok(Self::Modrinth),
            "official" => Ok(Self::Official),
            "hmcl" => Ok(Self::Hmcl),
            "pcl2" => Ok(Self::Pcl2),
            "pcl2ce" => Ok(Self::Pcl2ce),
            "curseforge" => Ok(Self::Curseforge),
            "gdlauncher" => Ok(Self::Gdlauncher),
            "axolotl" => Ok(Self::Axolotl),
            "generic" => Ok(Self::Generic),
            other => Err(Error::other(format!("unknown launcher {other}"))),
        }
    }

    /// 游戏目录型来源
    pub fn uses_game_dir(self) -> bool {
        matches!(
            self,
            Self::Official
                | Self::Hmcl
                | Self::Pcl2
                | Self::Pcl2ce
                | Self::Curseforge
                | Self::Gdlauncher
                | Self::Axolotl
                | Self::Generic
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Official => "官方启动器",
            Self::Hmcl => "HMCL",
            Self::Pcl2 => "PCL2",
            Self::Pcl2ce => "PCL2 CE",
            Self::Curseforge => "CurseForge App",
            Self::Gdlauncher => "GDLauncher",
            Self::Axolotl => "Axolotl",
            Self::Atlauncher => "ATLauncher",
            Self::Prism => "Prism / MultiMC",
            Self::Modrinth => "Modrinth App",
            Self::Generic => ".minecraft 文件夹",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportMode {
    Copy,
    Symlink,
}

impl ImportMode {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "copy" => Ok(Self::Copy),
            "symlink" => Ok(Self::Symlink),
            other => Err(Error::other(format!("unknown import mode {other}"))),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LauncherSource {
    pub kind: LauncherKind,
    pub label: String,
    pub root: String,
    pub instance_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrationCandidate {
    pub id: String,
    pub name: String,
    pub version_id: String,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    pub icon_data_url: Option<String>,
    pub pack: Option<String>,
    pub mod_count: usize,
    pub file_count: usize,
    pub total_bytes: u64,
    pub last_played_ms: Option<i64>,
    pub warnings: Vec<String>,
    pub importable: bool,
    pub imported: bool,
    /// 源版本目录名
    #[serde(default)]
    pub raw_id: Option<String>,
    /// 共享目录单版本
    #[serde(default)]
    pub shared_dir: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrationScan {
    pub kind: LauncherKind,
    pub root: String,
    pub candidates: Vec<MigrationCandidate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrationOutcome {
    pub imported: Vec<String>,
    pub failed: Vec<(String, String)>,
}

pub fn detect(files: &FileManager) -> Vec<LauncherSource> {
    [
        atlauncher::detect(files),
        prism::detect(files),
        modrinth::detect(files),
    ]
    .into_iter()
    .flatten()
    .chain(gamedir::detect(files))
    .collect()
}

pub fn scan(
    files: &FileManager,
    db: &Db,
    kind: LauncherKind,
    root: &Path,
) -> Result<MigrationScan> {
    if kind.uses_game_dir() {
        return gamedir::scan(files, db, kind, root);
    }

    let already: std::collections::HashSet<String> = db
        .imported_sources(kind.as_str())
        .unwrap_or_default()
        .into_iter()
        .collect();

    let mut scan = match kind {
        LauncherKind::Atlauncher => atlauncher::scan(files, root)?,
        LauncherKind::Prism => prism::scan(files, root)?,
        LauncherKind::Modrinth => modrinth::scan(files, root)?,
        _ => unreachable!(),
    };

    for candidate in &mut scan.candidates {
        if already.contains(&candidate.id) {
            candidate.imported = true;
            candidate.importable = false;
        }
    }
    Ok(scan)
}

pub fn import(
    files: &FileManager,
    db: &Db,
    kind: LauncherKind,
    root: &Path,
    ids: &[String],
    mode: ImportMode,
    task: &TaskHandle,
) -> Result<MigrationOutcome> {
    if kind.uses_game_dir() {
        let scan = gamedir::scan(files, db, kind, root)?;
        let candidates: Vec<_> = scan
            .candidates
            .into_iter()
            .filter(|c| ids.contains(&c.id) && c.importable && !c.imported)
            .collect();
        return gamedir::import(files, db, kind, root, &candidates, mode, task);
    }
    match kind {
        LauncherKind::Atlauncher => atlauncher::import(files, db, root, ids, task),
        LauncherKind::Prism => prism::import(files, db, root, ids, task),
        LauncherKind::Modrinth => modrinth::import(files, db, root, ids, task),
        _ => unreachable!(),
    }
}

pub(super) fn relative_within(root: &Path, path: &Path) -> Option<PathBuf> {
    let relative = path.strip_prefix(root).ok()?;
    if relative
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    Some(relative.to_path_buf())
}

pub(super) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

pub(super) fn candidate_roots(segments: &[&str]) -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(appdata));
    }
    if let Some(home) = home_dir() {
        roots.push(home);
    }

    roots
        .into_iter()
        .flat_map(|root| segments.iter().map(move |name| root.join(name)))
        .collect()
}

/// 遍历目录
pub(super) fn walk_files(
    files: &FileManager,
    root: &Path,
    skip: &dyn Fn(&Path) -> bool,
) -> Result<Vec<(PathBuf, u64)>> {
    let mut pending = vec![root.to_path_buf()];
    let mut output = Vec::new();

    while let Some(directory) = pending.pop() {
        let entries = match files.read_external_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for path in entries {
            if skip(&path) {
                continue;
            }
            let Ok(metadata) = files.external_symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                output.push((path, metadata.len()));
            }
        }
    }

    Ok(output)
}
