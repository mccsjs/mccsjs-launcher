use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::{
    config::{Instance, LauncherSettings},
    files::FileManager,
    meta::version::VersionJson,
};

struct CachedProbe {
    signature: (Option<SystemTime>, u64),
    info: JavaInfo,
}

static PROBE_CACHE: LazyLock<Mutex<HashMap<String, CachedProbe>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

const JAVA_CACHE_FILE: &str = "java-cache.json";
const JAVA_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(serde::Serialize, serde::Deserialize)]
struct JavaCache {
    fetched_at: u64,
    candidates: Vec<JavaInfo>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_java_cache(root: &Path) -> Option<Vec<JavaInfo>> {
    let text = std::fs::read_to_string(root.join(JAVA_CACHE_FILE)).ok()?;
    let cache: JavaCache = serde_json::from_str(&text).ok()?;
    if now_secs().saturating_sub(cache.fetched_at) >= JAVA_CACHE_TTL_SECS {
        return None;
    }
    let mut candidates = cache.candidates;
    candidates.retain(|candidate| Path::new(&candidate.path).is_file());
    for candidate in &mut candidates {
        if candidate.version.major == 0 {
            candidate.version = JavaVersion::from_major(candidate.major);
        }
    }
    (!candidates.is_empty()).then_some(candidates)
}

fn save_java_cache(root: &Path, candidates: &[JavaInfo]) {
    let cache = JavaCache {
        fetched_at: now_secs(),
        candidates: candidates.to_vec(),
    };
    if let Ok(json) = serde_json::to_string(&cache) {
        let _ = std::fs::write(root.join(JAVA_CACHE_FILE), json);
    }
}

pub fn invalidate_cache(root: &Path) {
    let _ = std::fs::remove_file(root.join(JAVA_CACHE_FILE));
    PROBE_CACHE.lock().unwrap().clear();
}

pub mod managed;
pub mod requirement;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize)]
pub struct JavaVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
    pub revision: u32,
}

impl JavaVersion {
    pub fn from_major(major: u32) -> Self {
        Self {
            major,
            minor: 0,
            build: 0,
            revision: 0,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let clean = text
            .trim()
            .replace('_', ".")
            .replace('+', ".")
            .split('-')
            .next()
            .unwrap_or_default()
            .to_string();
        let clean = clean.strip_prefix("1.").unwrap_or(&clean);
        let parts: Vec<&str> = clean.split('.').filter(|part| !part.is_empty()).collect();
        if parts.is_empty() {
            return None;
        }
        let mut values = [0u32; 4];
        for (index, part) in parts.iter().take(4).enumerate() {
            values[index] = part.parse().ok()?;
        }
        let version = Self {
            major: values[0],
            minor: values[1],
            build: values[2],
            revision: values[3],
        };
        (version.major > 0 && version.major < 100).then_some(version)
    }

    pub fn label(self) -> String {
        if self.minor == 0 && self.build == 0 && self.revision == 0 {
            self.major.to_string()
        } else {
            format!("{}.{}.{}.{}", self.major, self.minor, self.build, self.revision)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct JavaRange {
    pub min: Option<JavaVersion>,
    pub max: Option<JavaVersion>,
}

impl JavaRange {
    pub fn all() -> Self {
        Self {
            min: None,
            max: None,
        }
    }

    pub fn at_least(version: JavaVersion) -> Self {
        Self {
            min: Some(version),
            max: None,
        }
    }

    pub fn less_than(version: JavaVersion) -> Self {
        Self {
            min: None,
            max: Some(version),
        }
    }

    pub fn exact(major: u32) -> Self {
        Self {
            min: Some(JavaVersion::from_major(major)),
            max: Some(JavaVersion::from_major(major + 1)),
        }
    }

    pub fn contains(&self, version: &JavaVersion) -> bool {
        self.min.map_or(true, |min| *version >= min)
            && self.max.map_or(true, |max| *version < max)
    }

    pub fn intersect(&mut self, other: JavaRange) {
        if let Some(min) = other.min {
            self.min = Some(match self.min {
                Some(current) => current.max(min),
                None => min,
            });
        }
        if let Some(max) = other.max {
            self.max = Some(match self.max {
                Some(current) => current.min(max),
                None => max,
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!((self.min, self.max), (Some(min), Some(max)) if min >= max)
    }

    pub fn label(&self) -> String {
        match (self.min, self.max) {
            (None, None) => "任意 Java".to_string(),
            (Some(min), None) => format!("Java {} 或更高", min.label()),
            (None, Some(max)) => format!("低于 Java {}", max.major),
            (Some(min), Some(max)) if max.major == min.major + 1 => format!("Java {}", min.major),
            (Some(min), Some(max)) => format!("Java {} ~ {}", min.label(), max.label()),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let value = text.trim();
        if value.is_empty() || value.eq_ignore_ascii_case("auto") {
            return Some(Self::all());
        }
        let value = value.trim_start_matches(">=").trim_start_matches('>');
        if let Some(rest) = value.strip_suffix('+') {
            return JavaVersion::parse(rest).map(Self::at_least);
        }
        if let Some(rest) = value.strip_prefix('<') {
            return JavaVersion::parse(rest).map(Self::less_than);
        }
        if let Some((left, right)) = value.split_once("..").or_else(|| value.split_once('-')) {
            let left = JavaVersion::parse(left)?;
            let mut right = JavaVersion::parse(right)?;
            if right <= left {
                right = JavaVersion::from_major(left.major + 1);
            }
            return Some(Self {
                min: Some(left),
                max: Some(right),
            });
        }
        let version = JavaVersion::parse(value)?;
        Some(Self::exact(version.major))
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct JavaInfo {
    pub path: String,
    pub major: u32,
    #[serde(default)]
    pub version: JavaVersion,
}

#[derive(Debug, Clone, Serialize)]
pub struct JavaStatus {
    pub required_major: u32,
    pub required_range: String,
    pub found: Option<JavaInfo>,
    pub ok: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum JavaMode {
    #[default]
    Auto,
    Range,
    VersionFolder,
    Forced,
}

fn version_text(text: &str) -> Option<String> {
    if let Some(rest) = text.split_once("version \"").map(|(_, rest)| rest) {
        return rest.split('"').next().map(str::to_string);
    }
    text.split_once("openjdk ")
        .map(|(_, rest)| rest.split_whitespace().next().unwrap_or_default().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
fn parse_major(text: &str) -> Option<u32> {
    JavaVersion::parse(&version_text(text)?).map(|version| version.major)
}

pub async fn probe(path: &str) -> Option<JavaInfo> {
    let signature = std::fs::metadata(path)
        .ok()
        .map(|meta| (meta.modified().ok(), meta.len()));
    if let Some(signature) = signature {
        let cache = PROBE_CACHE.lock().unwrap();
        if let Some(cached) = cache.get(path) {
            if cached.signature == signature {
                return Some(cached.info.clone());
            }
        }
    }

    let mut command = tokio::process::Command::new(path);
    crate::process::hide_window(&mut command);
    command.kill_on_drop(true);
    let output = match tokio::time::timeout(
        PROBE_TIMEOUT,
        command.arg("-XshowSettings:properties").arg("-version").output(),
    )
    .await
    {
        Ok(Ok(output)) => output,
        _ => return None,
    };
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    if !text.to_ascii_lowercase().contains("64-bit") {
        return None;
    }
    let version = JavaVersion::parse(&version_text(&text)?)?;

    let info = JavaInfo {
        path: path.to_string(),
        major: version.major,
        version,
    };
    if let Some(signature) = signature {
        PROBE_CACHE.lock().unwrap().insert(
            path.to_string(),
            CachedProbe {
                signature,
                info: info.clone(),
            },
        );
    }
    Some(info)
}

fn java_binary() -> &'static str {
    "java.exe"
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

pub fn runtime_binaries_in(files: &FileManager, root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = files.read_external_dir(root) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for base in entries {
        for relative in ["bin", "jre/bin"] {
            let bin = base.join(relative).join(java_binary());
            if files.is_external_file(&bin) {
                found.push(bin);
            }
        }
    }
    found
}

fn install_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = [
        "C:\\Program Files\\Java",
        "C:\\Program Files\\Eclipse Adoptium",
        "C:\\Program Files\\Amazon Corretto",
        "C:\\Program Files\\Zulu",
        "C:\\Program Files (x86)\\Java",
        "C:\\Program Files (x86)\\Minecraft Launcher\\runtime",
        "C:\\Program Files (x86)\\Minecraft\\runtime",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();

    if let Ok(program_files) = std::env::var("ProgramFiles") {
        let microsoft = PathBuf::from(program_files).join("Microsoft");
        if let Ok(entries) = std::fs::read_dir(&microsoft) {
            roots.extend(entries.flatten().filter_map(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("jdk-")
                    .then(|| entry.path())
            }));
        }
    }

    if let Some(home) = home_dir() {
        for relative in [
            ".jdks",
            ".gradle/jdks",
            ".sdkman/candidates/java",
            "scoop/apps",
            "curseforge/minecraft/Install/runtime",
        ] {
            roots.push(home.join(relative));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        roots.push(local.join("Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local/runtime"));
        roots.push(local.join(".ftba/bin/runtime"));
        roots.push(local.join("ATLauncher/runtimes/minecraft"));
        roots.push(local.join("ModrinthApp/meta/java_versions"));
        roots.push(local.join("PrismLauncher/java"));
    }
    roots
}

async fn candidates(files: &FileManager, explicit: Option<&str>) -> Vec<JavaInfo> {
    let root = files.paths().root.clone();
    if explicit.is_none() {
        if let Some(cached) = load_java_cache(&root) {
            return cached;
        }
    }
    let mut paths: Vec<String> = Vec::new();
    let managed_root = files.paths().runtimes();
    if let Some(path) = explicit {
        paths.push(path.to_string());
    }
    for variable in ["JAVA_HOME", "JDK_HOME"] {
        if let Ok(home) = std::env::var(variable) {
            paths.push(
                PathBuf::from(home)
                    .join("bin")
                    .join(java_binary())
                    .display()
                    .to_string(),
            );
        }
    }
    paths.push(java_binary().to_string());
    if let Some(home) = home_dir() {
        paths.push(
            home.join(".nix-profile/bin")
                .join(java_binary())
                .display()
                .to_string(),
        );
    }
    paths.extend(
        runtime_binaries_in(files, &managed_root)
            .into_iter()
            .map(|path| path.display().to_string()),
    );
    for root in install_roots() {
        paths.extend(
            runtime_binaries_in(files, &root)
                .into_iter()
                .map(|p| p.display().to_string()),
        );
    }

    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| {
        let key = files
            .canonicalize_external(path)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| path.clone());
        seen.insert(key)
    });

    let mut found: Vec<JavaInfo> = Vec::new();
    for path in paths {
        match probe(&path).await {
            Some(info) => found.push(info),
            None => tracing::trace!(path, "not a usable java runtime"),
        }
    }
    tracing::debug!(count = found.len(), "probed java runtimes");
    sort_javas(&mut found);
    if explicit.is_none() {
        save_java_cache(&root, &found);
    }
    found
}

pub fn sort_javas(found: &mut [JavaInfo]) {
    let roots = install_roots();
    found.sort_by_key(|java| {
        let path = Path::new(&java.path);
        let preferred = roots.iter().position(|root| path.starts_with(root));
        (
            preferred.unwrap_or(usize::MAX),
            (java.major as i64 - 21).abs(),
        )
    });
}

pub async fn list_all(files: &FileManager) -> Vec<JavaInfo> {
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for info in candidates(files, None).await {
        let canonical = files
            .canonicalize_external(&info.path)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| info.path.clone());
        if seen.insert(canonical.clone()) {
            result.push(JavaInfo {
                path: canonical,
                major: info.major,
                version: info.version,
            });
        }
    }
    sort_javas(&mut result);
    result
}

pub fn pick_range(found: &[JavaInfo], range: &JavaRange) -> Option<JavaInfo> {
    found
        .iter()
        .find(|java| range.contains(&java.version))
        .cloned()
}

pub fn pick(found: &[JavaInfo], required: u32) -> Option<JavaInfo> {
    pick_range(found, &JavaRange::at_least(JavaVersion::from_major(required)))
        .or_else(|| found.iter().max_by_key(|java| java.major).cloned())
}

pub async fn find_for_major(
    files: &FileManager,
    required: u32,
    explicit: Option<&str>,
) -> Option<JavaInfo> {
    if let Some(path) = explicit.map(str::trim).filter(|p| !p.is_empty()) {
        match probe(path).await {
            Some(info) => {
                tracing::info!(
                    path,
                    major = info.major,
                    required,
                    "using the pinned java runtime"
                );
                return Some(info);
            }
            None => tracing::warn!(
                path,
                "the pinned java runtime could not be run, falling back to detection"
            ),
        }
    }

    let found = candidates(files, None).await;
    let picked = pick(&found, required);
    match &picked {
        Some(java) => {
            tracing::debug!(required, major = java.major, path = %java.path, "java selected")
        }
        None => tracing::warn!(required, "no java runtime found on this system"),
    }
    picked
}

pub async fn find_forced(path: &str) -> Option<JavaInfo> {
    let java = probe(path.trim()).await?;
    tracing::info!(path = %java.path, major = java.major, "using the pinned java runtime");
    Some(java)
}

pub async fn find_in_folder(files: &FileManager, folder: &Path) -> Option<JavaInfo> {
    for path in runtime_binaries_in(files, folder) {
        if let Some(java) = probe(&path.display().to_string()).await {
            return Some(java);
        }
    }
    None
}

pub async fn find_for_range(files: &FileManager, range: &JavaRange) -> Option<JavaInfo> {
    let found = candidates(files, None).await;
    if let Some(java) = pick_range(&found, range) {
        return Some(java);
    }
    invalidate_cache(&files.paths().root);
    let refreshed = candidates(files, None).await;
    let picked = pick_range(&refreshed, range);
    match &picked {
        Some(java) => tracing::info!(range = %range.label(), major = java.major, path = %java.path, "java selected"),
        None => tracing::warn!(range = %range.label(), "no java runtime in the required range"),
    }
    picked
}

pub struct JavaChoice {
    pub range: JavaRange,
    pub java: Option<JavaInfo>,
}

pub fn instance_mode(settings: &LauncherSettings, instance: &Instance) -> JavaMode {
    settings
        .instance_java_modes
        .get(&instance.id)
        .copied()
        .unwrap_or_else(|| {
            if instance.java_path.as_deref().is_some_and(|path| !path.trim().is_empty()) {
                JavaMode::Forced
            } else {
                JavaMode::Auto
            }
        })
}

pub async fn select_for_instance(
    files: &FileManager,
    instance: &Instance,
    version: &VersionJson,
    settings: &LauncherSettings,
) -> JavaChoice {
    let mode = instance_mode(settings, instance);
    let auto_range = requirement::for_instance(instance, version);
    let range = if mode == JavaMode::Range {
        settings
            .instance_java_ranges
            .get(&instance.id)
            .and_then(|text| JavaRange::parse(text))
            .unwrap_or(auto_range)
    } else {
        auto_range
    };
    let java = match mode {
        JavaMode::Forced => {
            let explicit = instance
                .java_path
                .as_deref()
                .or(settings.java_path.as_deref())
                .unwrap_or_default();
            if explicit.trim().is_empty() {
                None
            } else {
                find_forced(explicit).await
            }
        }
        JavaMode::VersionFolder => find_in_folder(files, Path::new(&instance.dir)).await,
        _ => {
            if let Some(path) = settings.java_path.as_deref().filter(|path| !path.trim().is_empty()) {
                match find_forced(path).await {
                    Some(java) if range.contains(&java.version) => Some(java),
                    Some(java) => {
                        tracing::warn!(major = java.major, "global java is outside the required range");
                        None
                    }
                    None => find_for_range(files, &range).await,
                }
            } else {
                find_for_range(files, &range).await
            }
        }
    };
    JavaChoice { range, java }
}

pub fn install_major_for(range: &JavaRange) -> u32 {
    range
        .min
        .map(|min| min.major)
        .or_else(|| range.max.map(|max| max.major.saturating_sub(1).max(8)))
        .unwrap_or(21)
}

#[cfg(test)]
mod tests {
    use super::{install_roots, java_binary, parse_major, pick, runtime_binaries_in, JavaInfo, JavaRange, JavaVersion};
    use crate::{files::FileManager, paths::Paths};

    fn java(major: u32) -> JavaInfo {
        JavaInfo {
            path: format!(r"C:\Program Files\Java\java-{major}\bin\java.exe"),
            major,
            version: JavaVersion::from_major(major),
        }
    }

    #[test]
    fn finds_runtimes_in_every_supported_layout() {
        let root = std::env::temp_dir().join(format!("mccsjs-jvm-{}", uuid::Uuid::new_v4()));
        for relative in ["jdk-21/bin", "zulu-17/bin", "legacy-8/jre/bin"] {
            let dir = root.join(relative);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(java_binary()), b"").unwrap();
        }
        std::fs::create_dir_all(root.join("not-a-jdk/share")).unwrap();

        let files = FileManager::new(Paths::plain(root.clone())).unwrap();
        let found = runtime_binaries_in(&files, &root);
        assert_eq!(found.len(), 3, "found: {found:?}");
        assert!(found.iter().all(|p| p.ends_with(java_binary())));
        assert!(runtime_binaries_in(&files, &root.join("missing")).is_empty());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn looks_in_version_manager_directories() {
        let roots = install_roots();
        let rendered: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
        for expected in [".jdks", r"C:\Program Files\Java"] {
            assert!(
                rendered.iter().any(|r| r.contains(expected)),
                "no root covering {expected} in {rendered:?}"
            );
        }
    }

    #[test]
    fn prefers_the_closest_runtime_that_meets_the_requirement() {
        let found = vec![java(8), java(17), java(21), java(25)];
        assert_eq!(pick(&found, 17).unwrap().major, 17);
        assert_eq!(
            pick(&found, 18).unwrap().major,
            21,
            "should not jump past 21 to 25"
        );
        assert_eq!(pick(&found, 8).unwrap().major, 8);
        assert!(pick(&[], 21).is_none());
    }

    #[test]
    fn falls_back_to_the_newest_when_nothing_is_new_enough() {
        let found = vec![java(8), java(17)];
        assert_eq!(pick(&found, 21).unwrap().major, 17);
    }

    #[test]
    fn does_not_depend_on_the_order_runtimes_were_found() {
        let ordered = vec![java(8), java(17), java(21), java(25)];
        let shuffled = vec![java(25), java(8), java(21), java(17)];
        for required in [8, 17, 18, 21, 26] {
            assert_eq!(
                pick(&ordered, required).unwrap().major,
                pick(&shuffled, required).unwrap().major,
                "required {required} depended on discovery order"
            );
        }
    }

    #[test]
    fn parses_legacy_and_modern() {
        assert_eq!(parse_major("openjdk version \"1.8.0_292\""), Some(8));
        assert_eq!(parse_major("openjdk version \"17.0.1\" 2021"), Some(17));
        assert_eq!(parse_major("java version \"21\""), Some(21));
        assert_eq!(parse_major("openjdk version \"11.0.2\""), Some(11));
    }
}
