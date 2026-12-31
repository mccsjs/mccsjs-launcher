use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use tauri::{AppHandle, Manager};

use crate::error::Result;

pub const OVERRIDES_FILE: &str = "paths.json";
pub const PORTABLE_DIR: &str = "mcl";
const DATA_DIR_ENV: &str = "MCCSJS_DATA_DIR";
const DB_FILE: &str = "mccsjs.db";

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DataRoot {
    Versions,
    Libraries,
    Assets,
    Runtimes,
    Snapshots,
    Cache,
}

impl DataRoot {
    pub const ALL: [DataRoot; 5] = [
        DataRoot::Versions,
        DataRoot::Libraries,
        DataRoot::Assets,
        DataRoot::Runtimes,
        DataRoot::Cache,
    ];

    pub fn directory(self) -> &'static str {
        match self {
            DataRoot::Versions => "meta/versions",
            DataRoot::Libraries => "libraries",
            DataRoot::Assets => "assets",
            DataRoot::Runtimes => "runtime",
            DataRoot::Snapshots => "snapshots",
            DataRoot::Cache => "cache",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DataRoot::Versions => "版本库",
            DataRoot::Libraries => "依赖库",
            DataRoot::Assets => "资源文件",
            DataRoot::Runtimes => "Java 运行时",
            DataRoot::Snapshots => "快照",
            DataRoot::Cache => "缓存",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            DataRoot::Versions => "所有实例共享的游戏版本 json 与客户端 jar。",
            DataRoot::Libraries => "所有实例共用的依赖 jar。",
            DataRoot::Assets => "各版本共用的音效、语言和材质。",
            DataRoot::Runtimes => "mccsjs 为你安装的 Java 版本。",
            DataRoot::Snapshots => "压缩的实例备份。",
            DataRoot::Cache => "可重新下载的元数据和文件，丢失无碍。",
        }
    }
}



#[derive(Debug, Clone)]
pub struct VersionRoots {
    pub versions: PathBuf,
    pub libraries: PathBuf,
    pub assets: PathBuf,
}

impl VersionRoots {
    pub fn linked(root: &Path, shared: &VersionRoots) -> Self {
        let pick = |sub: &str, fallback: &PathBuf| {
            let candidate = root.join(sub);
            if candidate.is_dir() {
                candidate
            } else {
                fallback.clone()
            }
        };
        Self {
            versions: pick("versions", &shared.versions),
            libraries: pick("libraries", &shared.libraries),
            assets: pick("assets", &shared.assets),
        }
    }

    pub fn version_dir(&self, id: &str) -> PathBuf {
        self.versions.join(id)
    }
    pub fn version_json(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{id}.json"))
    }
    pub fn version_jar(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{id}.jar"))
    }
    pub fn assets_objects(&self) -> PathBuf {
        self.assets.join("objects")
    }
}

#[allow(dead_code)]
pub const MAX_EXTRA_ROOTS: usize = 64;

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
    game_root: PathBuf,
    overrides: Arc<RwLock<BTreeMap<DataRoot, PathBuf>>>,
    extras: Arc<RwLock<Vec<PathBuf>>>,
}

fn resolve_root(app: &AppHandle) -> Result<(PathBuf, PathBuf)> {
    if let Some(path) = std::env::var_os(DATA_DIR_ENV) {
        let path = PathBuf::from(path);
        if !path.as_os_str().is_empty() {
            tracing::info!(dir = %path.display(), "using {DATA_DIR_ENV}");
            let game = path.join(".minecraft");
            return Ok((path, game));
        }
    }
    if crate::build_info::CHANNEL != "dev" {
        if let Some(dir) = portable_root() {
            adopt_portable(app, &dir);
            if std::fs::create_dir_all(&dir).is_ok() {
                let game = dir
                    .parent()
                    .unwrap_or_else(|| dir.as_path())
                    .join(".minecraft");
                prepare_portable(&game);
                return Ok((dir, game));
            }
            tracing::warn!(dir = %dir.display(), "could not create the portable directory");
        }
    }
    let root = app.path().app_data_dir()?;
    let game = root.join(".minecraft");
    Ok((root, game))
}

fn portable_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let base = exe.parent()?.to_path_buf();
    if base.components().any(|part| part.as_os_str() == "target") {
        return None;
    }
    let probe = base.join(".mccsjs-write-probe");
    if std::fs::write(&probe, b"probe").is_ok() {
        let _ = std::fs::remove_file(&probe);
        Some(base.join(PORTABLE_DIR))
    } else {
        tracing::warn!(dir = %base.display(), "install directory is not writable");
        None
    }
}

fn adopt_portable(app: &AppHandle, target: &Path) {
    if target.join(DB_FILE).exists() {
        return;
    }
    let Ok(legacy) = app.path().app_data_dir() else {
        return;
    };
    if !legacy.is_dir() || legacy == target || !legacy.join(DB_FILE).exists() {
        return;
    }
    if !target.exists() {
        if std::fs::rename(&legacy, target).is_ok() {
            tracing::info!(from = %legacy.display(), to = %target.display(), "moved data next to the executable");
            return;
        }
    }
    if std::fs::create_dir_all(target).is_err() {
        return;
    }
    for name in [
        DB_FILE,
        "mccsjs.db-wal",
        "mccsjs.db-shm",
        OVERRIDES_FILE,
        "settings.json",
        "linked-roots.json",
        "java-cache.json",
    ] {
        let source = legacy.join(name);
        if source.is_file() {
            let _ = std::fs::copy(&source, target.join(name));
        }
    }
    for name in ["skins", "media"] {
        let source = legacy.join(name);
        if source.is_dir() {
            let _ = copy_tree(&source, &target.join(name));
        }
    }
    tracing::info!(from = %legacy.display(), to = %target.display(), "copied essential data next to the executable");
}

fn prepare_portable(game: &Path) {
    let _ = std::fs::create_dir_all(game.join("versions"));
}

fn copy_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let destination = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else {
            let _ = std::fs::copy(entry.path(), &destination);
        }
    }
    Ok(())
}

impl Paths {
    pub fn resolve(app: &AppHandle) -> Result<Self> {
        let (root, game_root) = resolve_root(app)?;
        let overrides = read_overrides(&root);
        Ok(Self::with_game_root(root, game_root, overrides))
    }

    #[cfg(test)]
    pub fn plain(root: PathBuf) -> Self {
        Self::relocated(root, BTreeMap::new())
    }

    #[cfg(test)]
    pub fn relocated(root: PathBuf, overrides: BTreeMap<DataRoot, PathBuf>) -> Self {
        let game_root = root.join(".minecraft");
        Self::with_game_root(root, game_root, overrides)
    }

    pub(crate) fn with_game_root(
        root: PathBuf,
        game_root: PathBuf,
        overrides: BTreeMap<DataRoot, PathBuf>,
    ) -> Self {
        let paths = Self {
            root,
            game_root,
            overrides: Arc::new(RwLock::new(BTreeMap::new())),
            extras: Arc::new(RwLock::new(Vec::new())),
        };
        let custom = overrides
            .into_iter()
            .filter(|(slot, path)| paths.default_for(*slot) != *path)
            .collect();
        *paths.overrides.write().unwrap() = custom;
        paths
    }

    pub fn adopt(&self, overrides: BTreeMap<DataRoot, PathBuf>) {
        *self.overrides.write().unwrap() = overrides;
    }

    #[allow(dead_code)]
    pub fn adopt_extras(&self, extras: Vec<PathBuf>) {
        let managed = self.managed_roots();
        let mut kept: Vec<PathBuf> = Vec::new();
        for path in extras {
            if !path.is_absolute() || managed.iter().any(|root| path.starts_with(root)) {
                continue;
            }
            if kept.iter().any(|other| path.starts_with(other)) {
                continue;
            }
            kept.retain(|other| !other.starts_with(&path));
            kept.push(path);
            if kept.len() == MAX_EXTRA_ROOTS {
                break;
            }
        }
        *self.extras.write().unwrap() = kept;
    }

    fn located(&self, slot: DataRoot) -> PathBuf {
        self.overrides
            .read()
            .unwrap()
            .get(&slot)
            .cloned()
            .unwrap_or_else(|| self.default_for(slot))
    }

    pub fn overrides(&self) -> BTreeMap<DataRoot, PathBuf> {
        self.overrides.read().unwrap().clone()
    }

    pub fn located_at(&self, slot: DataRoot) -> PathBuf {
        self.located(slot)
    }

    pub fn default_for(&self, slot: DataRoot) -> PathBuf {
        if !self.game_root.starts_with(&self.root)
            && matches!(
                slot,
                DataRoot::Libraries | DataRoot::Assets | DataRoot::Runtimes
            )
        {
            return self.game_root.join(slot.directory());
        }
        self.root.join(slot.directory())
    }

    fn managed_roots(&self) -> Vec<PathBuf> {
        let mut roots = vec![self.root.clone()];
        if !self.game_root.starts_with(&self.root) {
            roots.push(self.game_root.clone());
        }
        for path in self.overrides.read().unwrap().values() {
            if !path.starts_with(&self.root) && !path.starts_with(&self.game_root) {
                roots.push(path.clone());
            }
        }
        roots
    }

    pub fn capability_roots(&self) -> Vec<PathBuf> {
        let mut roots = self.managed_roots();
        roots.sort_by_key(|path| std::cmp::Reverse(path.as_os_str().len()));
        roots.dedup();
        roots
    }

    pub fn extra_roots(&self) -> Vec<PathBuf> {
        let managed = self.capability_roots();
        let mut roots = self
            .extras
            .read()
            .unwrap()
            .iter()
            .filter(|path| !managed.iter().any(|root| path.starts_with(root)))
            .cloned()
            .collect::<Vec<_>>();
        roots.sort_by_key(|path| std::cmp::Reverse(path.as_os_str().len()));
        roots.dedup();
        roots
    }

    pub fn unavailable(&self) -> Vec<(DataRoot, PathBuf)> {
        self.overrides
            .read()
            .unwrap()
            .iter()
            .filter(|(_, path)| !parent_exists(path))
            .map(|(slot, path)| (*slot, path.clone()))
            .collect()
    }

    pub fn versions(&self) -> PathBuf {
        self.located(DataRoot::Versions)
    }
    pub fn version_roots(&self) -> VersionRoots {
        VersionRoots {
            versions: self.versions(),
            libraries: self.libraries(),
            assets: self.assets(),
        }
    }
    pub fn version_dir(&self, id: &str) -> PathBuf {
        self.versions().join(id)
    }
    pub fn version_json(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{id}.json"))
    }
    pub fn version_jar(&self, id: &str) -> PathBuf {
        self.version_dir(id).join(format!("{id}.jar"))
    }
    pub fn libraries(&self) -> PathBuf {
        self.located(DataRoot::Libraries)
    }
    pub fn assets(&self) -> PathBuf {
        self.located(DataRoot::Assets)
    }
    pub fn assets_indexes(&self) -> PathBuf {
        self.assets().join("indexes")
    }
    pub fn assets_objects(&self) -> PathBuf {
        self.assets().join("objects")
    }
    pub fn natives_dir(&self, id: &str) -> PathBuf {
        self.meta_dir().join("natives").join(id)
    }
    pub fn meta_dir(&self) -> PathBuf {
        self.root.join("meta")
    }
    pub fn minecraft_dir(&self) -> PathBuf {
        self.game_root.clone()
    }
    pub fn minecraft_versions(&self) -> PathBuf {
        self.minecraft_dir().join("versions")
    }
    pub fn runtimes(&self) -> PathBuf {
        self.located(DataRoot::Runtimes)
    }
    pub fn staging(&self) -> PathBuf {
        self.root.join("staging")
    }
    pub fn modpack_upgrade_journals(&self) -> PathBuf {
        self.root.join("modpack-upgrade-journals")
    }
    pub fn modpack_upgrade_journal(&self, instance_id: &str) -> Option<PathBuf> {
        let id = instance_id.trim();
        if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
            return None;
        }
        let parent = self.modpack_upgrade_journals();
        let path = parent.join(format!("{id}.json"));
        (path.parent() == Some(parent.as_path())).then_some(path)
    }
    pub fn snapshots(&self) -> PathBuf {
        self.located(DataRoot::Snapshots)
    }
    pub fn cache(&self) -> PathBuf {
        self.located(DataRoot::Cache)
    }
    pub fn snapshot_blobs(&self) -> PathBuf {
        self.snapshots().join("blobs")
    }
    pub fn snapshot_instances(&self) -> PathBuf {
        self.snapshots().join("instances")
    }
    pub fn snapshot_restore_journals(&self) -> PathBuf {
        self.snapshots().join("restore-journals")
    }
    pub fn instance_snapshots(&self, instance_id: &str) -> PathBuf {
        self.snapshot_instances().join(instance_id)
    }
    pub fn snapshot_dir(&self, instance_id: &str, snapshot_id: &str) -> PathBuf {
        self.instance_snapshots(instance_id)
            .join(format!("{snapshot_id}.json"))
    }
    pub fn snapshot_blob(&self, sha256: &str) -> Option<PathBuf> {
        if sha256.len() != 64
            || !sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return None;
        }
        Some(
            self.snapshot_blobs()
                .join(&sha256[..2])
                .join(format!("{sha256}.zst")),
        )
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn run_log(&self, running_id: &str, stream: &str) -> PathBuf {
        self.logs()
            .join("runs")
            .join(format!("{running_id}.{stream}.log"))
    }
    pub fn media(&self) -> PathBuf {
        self.root.join("media")
    }

    pub fn banner_library(&self) -> PathBuf {
        self.root.join("media").join("library")
    }

    pub fn home_background(&self, extension: &str) -> PathBuf {
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.media()
            .join(format!("home-background-{}.{extension}", &id[..12]))
    }

    pub fn skins(&self) -> PathBuf {
        self.root.join("media").join("skins")
    }

    pub fn new_instance_dir(&self, name: &str) -> PathBuf {
        let stem = name
            .chars()
            .map(|c| {
                if c.is_control() || "<>:\"/\\|?*".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect::<String>();
        let stem = stem.trim().trim_matches('.').trim();
        let stem = if stem.is_empty() {
            "instance".to_string()
        } else {
            stem.chars().take(64).collect::<String>()
        };
        let base = self.minecraft_versions();
        let mut candidate = base.join(&stem);
        let mut suffix = 2;
        while candidate.exists() {
            candidate = base.join(format!("{stem}-{suffix}"));
            suffix += 1;
        }
        candidate
    }

    pub fn snapshot_dir_checked(&self, instance_id: &str, snapshot_id: &str) -> Option<PathBuf> {
        let instance_id = instance_id.trim();
        if instance_id.is_empty()
            || instance_id.contains('/')
            || instance_id.contains('\\')
            || instance_id.contains("..")
        {
            return None;
        }
        let snapshot_id = snapshot_id.trim();
        if snapshot_id.is_empty()
            || snapshot_id.contains('/')
            || snapshot_id.contains('\\')
            || snapshot_id.contains("..")
        {
            return None;
        }
        let parent = self.instance_snapshots(instance_id);
        let path = parent.join(format!("{snapshot_id}.json"));
        (path.parent() == Some(parent.as_path())).then_some(path)
    }

    pub fn snapshot_restore_journal_checked(&self, instance_id: &str) -> Option<PathBuf> {
        let instance_id = instance_id.trim();
        if instance_id.is_empty()
            || instance_id.contains('/')
            || instance_id.contains('\\')
            || instance_id.contains("..")
        {
            return None;
        }
        let parent = self.snapshot_restore_journals();
        let path = parent.join(format!("{instance_id}.json"));
        (path.parent() == Some(parent.as_path())).then_some(path)
    }

    pub fn manifest_cache(&self) -> PathBuf {
        self.root.join("version_manifest_v2.json")
    }
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("launcher.json")
    }
    pub fn accounts_file(&self) -> PathBuf {
        self.root.join("accounts.json")
    }
    pub fn instances_file(&self) -> PathBuf {
        self.root.join("instances.json")
    }
}

pub fn parent_exists(path: &Path) -> bool {
    match path.parent() {
        Some(parent) => parent.is_dir(),
        None => false,
    }
}

fn read_overrides(root: &Path) -> BTreeMap<DataRoot, PathBuf> {
    let Ok(bytes) = std::fs::read(root.join(OVERRIDES_FILE)) else {
        return BTreeMap::new();
    };
    match serde_json::from_slice::<BTreeMap<DataRoot, PathBuf>>(&bytes) {
        Ok(map) => map
            .into_iter()
            .filter(|(_, path)| path.is_absolute())
            .collect(),
        Err(error) => {
            tracing::warn!(error = %error, "ignoring an unreadable {OVERRIDES_FILE}");
            BTreeMap::new()
        }
    }
}

pub fn write_overrides(root: &Path, overrides: &BTreeMap<DataRoot, PathBuf>) -> Result<()> {
    let path = root.join(OVERRIDES_FILE);
    if overrides.is_empty() {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    std::fs::write(&path, serde_json::to_vec_pretty(overrides)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use super::{DataRoot, Paths};

    fn paths() -> Paths {
        Paths::plain(std::env::temp_dir().join("mccsjs-paths-test"))
    }

    #[test]
    fn blank_and_traversing_ids_are_refused() {
        let p = paths();
        assert!(p.modpack_upgrade_journal("").is_none());
        assert!(p.modpack_upgrade_journal("   ").is_none());
        assert!(p.modpack_upgrade_journal("..").is_none());
        assert!(p.modpack_upgrade_journal("../..").is_none());
        assert!(p.modpack_upgrade_journal("a/b").is_none());
    }

    #[test]
    fn real_ids_resolve_under_their_own_folder() {
        let p = paths();
        assert_eq!(
            p.modpack_upgrade_journal("c4dbff5d-a385-47fb-9710-7d33bd154c3f")
                .unwrap()
                .parent(),
            Some(p.modpack_upgrade_journals().as_path())
        );
    }

    #[test]
    fn extra_roots_drop_anything_already_covered() {
        let p = paths();
        let external = std::env::temp_dir().join("mccsjs-external-root");
        p.adopt_extras(vec![
            p.root.join("versions").join("inside"),
            external.clone(),
            external.join("world"),
            PathBuf::from("relative/path"),
        ]);
        assert_eq!(p.extra_roots(), vec![external]);
        assert!(p.capability_roots().iter().all(|root| *root == p.root));
        assert!(p.unavailable().is_empty());
    }

    #[test]
    fn runtimes_stays_inside_a_managed_root() {
        let root = std::env::temp_dir().join(format!("mccsjs-runtimes-{}", uuid::Uuid::new_v4()));
        let external = root.join("elsewhere").join(".minecraft");
        std::fs::create_dir_all(external.join("versions")).unwrap();
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert(DataRoot::Versions, external.join("versions"));
        overrides.insert(DataRoot::Libraries, external.join("libraries"));
        overrides.insert(DataRoot::Assets, external.join("assets"));
        let paths = Paths::relocated(root.join("data"), overrides);

        assert_eq!(paths.runtimes(), root.join("data").join("runtime"));
        assert!(paths.runtimes().starts_with(&root));
    }
    #[test]
    fn an_extra_root_replaces_the_nested_ones_it_covers() {
        let p = paths();
        let external = std::env::temp_dir().join("mccsjs-external-root");
        p.adopt_extras(vec![external.join("world"), external.clone()]);
        assert_eq!(p.extra_roots(), vec![external]);
    }

    #[test]
    fn snapshot_ids_cannot_escape_their_instance() {
        let p = paths();
        assert!(p.snapshot_dir_checked("instance", "snapshot").is_some());
        assert!(p.snapshot_dir_checked("instance", "../other").is_none());
        assert!(p.snapshot_dir_checked("../instance", "snapshot").is_none());
        assert!(p.snapshot_blob(&"a".repeat(64)).is_some());
        assert!(p.snapshot_blob("not-a-hash").is_none());
    }

    #[test]
    fn portable_game_content_lives_outside_launcher_data() {
        let base = std::env::temp_dir().join(format!("mccsjs-game-root-{}", std::process::id()));
        let root = base.join("mcl");
        let game = base.join(".minecraft");
        let paths = Paths::with_game_root(root.clone(), game.clone(), BTreeMap::new());

        assert_eq!(paths.minecraft_versions(), game.join("versions"));
        assert!(!paths.minecraft_versions().starts_with(&root));
        assert!(paths.capability_roots().contains(&game));
    }

    #[test]
    fn portable_defaults_are_global_and_need_no_overrides() {
        let base = std::env::temp_dir().join(format!("mccsjs-portable-{}", uuid::Uuid::new_v4()));
        let root = base.join("mcl");
        let game = base.join(".minecraft");
        let paths = Paths::with_game_root(root.clone(), game.clone(), BTreeMap::new());

        for (slot, sub) in [
            (DataRoot::Libraries, "libraries"),
            (DataRoot::Assets, "assets"),
            (DataRoot::Runtimes, "runtime"),
        ] {
            let expected = game.join(sub);
            assert_eq!(paths.default_for(slot), expected);
            assert_eq!(paths.located_at(slot), expected);
        }
        assert_eq!(paths.runtimes(), paths.located_at(DataRoot::Runtimes));
        assert_eq!(
            paths.default_for(DataRoot::Versions),
            root.join("meta/versions")
        );
        assert_eq!(paths.default_for(DataRoot::Cache), root.join("cache"));
    }

    #[test]
    fn legacy_portable_overrides_are_dropped_on_load() {
        let base = std::env::temp_dir().join(format!("mccsjs-legacy-{}", uuid::Uuid::new_v4()));
        let root = base.join("mcl");
        let game = base.join(".minecraft");
        let custom = base.join("elsewhere");
        let overrides = BTreeMap::from([
            (DataRoot::Libraries, game.join("libraries")),
            (DataRoot::Assets, game.join("assets")),
            (DataRoot::Runtimes, game.join("runtime")),
            (DataRoot::Cache, custom.clone()),
        ]);
        let paths = Paths::with_game_root(root, game, overrides);

        assert_eq!(
            paths.overrides(),
            BTreeMap::from([(DataRoot::Cache, custom)])
        );
        assert_eq!(
            paths.located_at(DataRoot::Libraries),
            paths.default_for(DataRoot::Libraries)
        );
    }
}
