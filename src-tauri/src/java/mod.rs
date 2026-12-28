use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use futures::StreamExt;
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

pub const MANAGED_MAJORS: &[u32] = &[8, 17, 21, 25];

const JAVA_CACHE_FILE: &str = "java-cache.json";
const JAVA_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const PROBE_CONCURRENCY: usize = 8;
const BFS_MAX_DEPTH: usize = 5;
const BFS_MAX_DIRS_PER_ROOT: usize = 10_000;
const BFS_CONCURRENCY: usize = 4;

const DIR_KEYWORDS: &[&str] = &[
    "java",
    "jdk",
    "jre",
    "dragonwell",
    "azul",
    "zulu",
    "oracle",
    "openjdk",
    "corretto",
    "eclipse",
    "temurin",
    "hotspot",
    "semeru",
    "kona",
    "bellsoft",
    "liberica",
    "graal",
    "sdkman",
    "environment",
    "runtime",
    "x86_64",
    "amd64",
    "arm64",
    "minecraft",
    "launcher",
    "hmcl",
];

const EXCLUDED_DIRS: &[&str] = &[
    "javapath",
    "java8path",
    "common files",
    "node_modules",
    "assets",
    "libraries",
    "resourcepacks",
    "shaderpacks",
    "screenshots",
    "saves",
    "logs",
    "crash-reports",
    "cache",
    "mods",
    "versions",
    ".git",
];

static FULL_SCAN_STARTED: AtomicBool = AtomicBool::new(false);
static FULL_SCAN_DONE: AtomicBool = AtomicBool::new(false);
static FULL_SCAN_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));
static FULL_SCAN_RESULT: LazyLock<Mutex<Vec<JavaInfo>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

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

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
pub struct JavaInfo {
    pub path: String,
    pub major: u32,
    #[serde(default)]
    pub version: JavaVersion,
    #[serde(default)]
    pub arch: Option<String>,
    /// 找到但不可用的原因
    #[serde(default)]
    pub issue: Option<String>,
}

impl JavaInfo {
    pub fn usable(&self) -> bool {
        self.issue.is_none()
    }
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

fn property_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (name, value) = line.trim().split_once('=')?;
        (name.trim() == key)
            .then(|| value.trim())
            .filter(|value| !value.is_empty())
    })
}

fn normalize_arch(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" => "amd64",
        "x86" | "i386" | "i486" | "i586" | "i686" => "x86",
        "aarch64" | "arm64" => "aarch64",
        "arm" => "arm",
        other => other,
    }
    .to_string()
}

fn issue_for(arch: Option<&str>) -> Option<String> {
    match arch {
        Some("x86") => Some("仅 32 位，需要 64 位 Java".to_string()),
        _ => None,
    }
}

struct ReleaseInfo {
    version: JavaVersion,
    arch: Option<String>,
}

/// 读 release 文件，不启动 JVM
fn release_info(java: &Path) -> Option<ReleaseInfo> {
    let home = java.parent()?.parent()?;
    let text = std::fs::read_to_string(home.join("release")).ok()?;
    let mut version = None;
    let mut arch = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        match key.trim() {
            "JAVA_VERSION" => version = JavaVersion::parse(value),
            "OS_ARCH" => arch = Some(normalize_arch(value)),
            _ => {}
        }
    }
    Some(ReleaseInfo {
        version: version?,
        arch,
    })
}

async fn run_java(path: &str, args: &[&str]) -> Option<String> {
    let mut command = tokio::process::Command::new(path);
    crate::process::hide_window(&mut command);
    command.kill_on_drop(true);
    command.args(args);
    let output = tokio::time::timeout(PROBE_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    (!text.trim().is_empty()).then_some(text)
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

    let (version, arch) = match release_info(Path::new(path)) {
        Some(release) => (release.version, release.arch),
        None => {
            let mut text = run_java(path, &["-XshowSettings:properties", "-version"])
                .await
                .unwrap_or_default();
            let mut version = property_value(&text, "java.version")
                .and_then(JavaVersion::parse)
                .or_else(|| version_text(&text).and_then(|value| JavaVersion::parse(&value)));
            let mut arch = property_value(&text, "os.arch").map(normalize_arch);
            if version.is_none() {
                // 老版本只打横幅，换 -version 再试一次
                if let Some(banner) = run_java(path, &["-version"]).await {
                    version = version_text(&banner)
                        .and_then(|value| JavaVersion::parse(&value));
                    if arch.is_none() && banner.to_ascii_lowercase().contains("64-bit") {
                        arch = Some("amd64".to_string());
                    }
                    text.push_str(&banner);
                }
            }
            if arch.is_none() && text.to_ascii_lowercase().contains("64-bit") {
                arch = Some("amd64".to_string());
            }
            (version?, arch)
        }
    };

    let info = JavaInfo {
        path: path.to_string(),
        major: version.major,
        version,
        issue: issue_for(arch.as_deref()),
        arch,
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
        for relative in ["bin", "jre/bin", "jbr/bin"] {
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
        "C:\\Program Files\\BellSoft",
        "C:\\Program Files\\Dragonwell",
        "C:\\Program Files\\Tencent",
        "C:\\Program Files\\Huawei",
        "C:\\Program Files\\Android",
        "C:\\Program Files\\JetBrains",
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
        roots.push(local.join("Programs"));
    }
    roots
}

/// 官方启动器 runtime/<组件>/<平台>/<安装>/bin
fn official_runtime_binaries() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(data).join(".minecraft").join("runtime"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(
            PathBuf::from(local)
                .join("Packages")
                .join("Microsoft.4297127D64EC6_8wekyb3d8bbwe")
                .join("LocalCache")
                .join("Local")
                .join("runtime"),
        );
    }
    let mut found = Vec::new();
    for root in roots {
        let Ok(components) = std::fs::read_dir(&root) else {
            continue;
        };
        for component in components.flatten() {
            let Ok(platforms) = std::fs::read_dir(component.path()) else {
                continue;
            };
            for platform in platforms.flatten() {
                let Ok(installs) = std::fs::read_dir(platform.path()) else {
                    continue;
                };
                for install in installs.flatten() {
                    for relative in ["bin", "jre.bundle/Contents/Home/bin"] {
                        let bin = install.path().join(relative).join(java_binary());
                        if bin.is_file() {
                            found.push(bin);
                        }
                    }
                }
            }
        }
    }
    found
}

fn decode_console(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => {
            let (text, _, _) = encoding_rs::GBK.decode(bytes);
            text.into_owned()
        }
    }
}

#[cfg(windows)]
fn registry_binaries() -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;

    const KEYS: &[&str] = &[
        r"HKLM\SOFTWARE\JavaSoft\Java Runtime Environment",
        r"HKLM\SOFTWARE\JavaSoft\Java Development Kit",
        r"HKLM\SOFTWARE\JavaSoft\JRE",
        r"HKLM\SOFTWARE\JavaSoft\JDK",
        r"HKLM\SOFTWARE\Eclipse Foundation\JDK",
        r"HKLM\SOFTWARE\Eclipse Adoptium\JRE",
        r"HKLM\SOFTWARE\Eclipse Adoptium\JDK",
        r"HKLM\SOFTWARE\Microsoft\JDK",
        r"HKLM\SOFTWARE\Azul Systems\Zulu",
        r"HKLM\SOFTWARE\BellSoft\Liberica",
        r"HKCU\SOFTWARE\JavaSoft\JRE",
        r"HKCU\SOFTWARE\JavaSoft\JDK",
        r"HKCU\SOFTWARE\Eclipse Adoptium\JDK",
        r"HKCU\SOFTWARE\Microsoft\JDK",
        r"HKCU\SOFTWARE\Azul Systems\Zulu",
        r"HKCU\SOFTWARE\BellSoft\Liberica",
    ];
    const VALUES: &[&str] = &["JavaHome", "InstallationPath", "Path"];

    let mut found = Vec::new();
    for key in KEYS {
        for view in ["/reg:64", "/reg:32"] {
            let Ok(output) = std::process::Command::new("reg")
                .args(["query", key, "/s", view])
                .creation_flags(0x0800_0000)
                .output()
            else {
                continue;
            };
            if !output.status.success() {
                continue;
            }
            let text = decode_console(&output.stdout);
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                let Some(name) = parts.next() else {
                    continue;
                };
                let Some(kind) = parts.next() else {
                    continue;
                };
                if !kind.starts_with("REG_") || !VALUES.contains(&name) {
                    continue;
                }
                let value = line
                    .split_whitespace()
                    .skip(2)
                    .collect::<Vec<_>>()
                    .join(" ");
                let value = value.trim().trim_matches('"');
                if value.is_empty() {
                    continue;
                }
                let home = PathBuf::from(value);
                for relative in ["bin", "jre/bin"] {
                    found.push(home.join(relative).join(java_binary()));
                }
            }
        }
    }
    found.retain(|path| path.is_file());
    found.sort();
    found.dedup();
    found
}

#[cfg(not(windows))]
fn registry_binaries() -> Vec<PathBuf> {
    Vec::new()
}

fn dir_java_binaries(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for relative in ["", "bin", "jre/bin", "jbr/bin"] {
        let base = if relative.is_empty() {
            dir.to_path_buf()
        } else {
            dir.join(relative)
        };
        let bin = base.join(java_binary());
        if bin.is_file() {
            found.push(bin);
        }
    }
    found
}

fn bfs_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = home_dir() {
        roots.push(home);
    }
    if let Some(data) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(data));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local));
    }
    #[cfg(windows)]
    {
        if let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() {
            for disk in disks.iter() {
                if disk.is_removable() {
                    continue;
                }
                let mount = disk.mount_point().to_path_buf();
                roots.push(mount.join("Program Files"));
                roots.push(mount.join("Program Files (x86)"));
                roots.push(mount);
            }
        }
    }
    roots.retain(|root| root.is_dir());
    roots.sort();
    roots.dedup();
    roots
}

fn bfs_scan(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut scanned = 0usize;
    let mut queue = VecDeque::from([(root.to_path_buf(), 0usize)]);
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if EXCLUDED_DIRS.iter().any(|excluded| name.contains(excluded)) {
                continue;
            }
            if depth == 0 && !DIR_KEYWORDS.iter().any(|keyword| name.contains(keyword)) {
                continue;
            }
            scanned += 1;
            if scanned > BFS_MAX_DIRS_PER_ROOT {
                return found;
            }
            found.extend(dir_java_binaries(&path));
            if depth + 1 < BFS_MAX_DEPTH {
                queue.push_back((path, depth + 1));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

async fn bfs_binaries() -> Vec<PathBuf> {
    let roots = tokio::task::spawn_blocking(bfs_roots)
        .await
        .unwrap_or_default();
    let found = futures::stream::iter(roots)
        .map(|root| tokio::task::spawn_blocking(move || bfs_scan(&root)))
        .buffer_unordered(BFS_CONCURRENCY)
        .filter_map(|result| async move { result.ok() })
        .collect::<Vec<_>>()
        .await;
    found.into_iter().flatten().collect()
}

async fn quick_paths(files: &FileManager, explicit: Option<&str>) -> Vec<String> {
    let files = files.clone();
    let explicit = explicit.map(str::to_string);
    tokio::task::spawn_blocking(move || quick_paths_blocking(&files, explicit.as_deref()))
        .await
        .unwrap_or_default()
}

fn quick_paths_blocking(files: &FileManager, explicit: Option<&str>) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    if let Some(path) = explicit {
        paths.push(path.to_string());
    }
    for variable in ["JAVA_HOME", "JDK_HOME"] {
        if let Ok(home) = std::env::var(variable) {
            let home = home.trim().trim_matches('"').trim();
            if home.is_empty() {
                continue;
            }
            for relative in ["bin", "jre/bin"] {
                paths.push(
                    PathBuf::from(home)
                        .join(relative)
                        .join(java_binary())
                        .display()
                        .to_string(),
                );
            }
        }
    }
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let bin = dir.join(java_binary());
            if bin.is_file() {
                paths.push(bin.display().to_string());
            }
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
        runtime_binaries_in(files, &files.paths().runtimes())
            .into_iter()
            .map(|path| path.display().to_string()),
    );
    for root in install_roots() {
        paths.extend(
            runtime_binaries_in(files, &root)
                .into_iter()
                .map(|path| path.display().to_string()),
        );
    }
    paths.extend(
        official_runtime_binaries()
            .into_iter()
            .map(|path| path.display().to_string()),
    );
    paths.extend(
        registry_binaries()
            .into_iter()
            .map(|path| path.display().to_string()),
    );
    paths
}

async fn probe_paths(files: &FileManager, paths: Vec<String>) -> Vec<JavaInfo> {
    let mut seen = HashSet::new();
    let unique: Vec<String> = paths
        .into_iter()
        .filter(|path| {
            let key = files
                .canonicalize_external(path)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| path.clone());
            seen.insert(key)
        })
        .collect();
    futures::stream::iter(unique)
        .map(|path| async move { probe(&path).await })
        .buffer_unordered(PROBE_CONCURRENCY)
        .filter_map(|info| async move { info })
        .collect()
        .await
}

async fn candidates(files: &FileManager, explicit: Option<&str>, full: bool) -> Vec<JavaInfo> {
    let root = files.paths().root.clone();
    if explicit.is_none() && !full {
        if let Some(cached) = load_java_cache(&root) {
            return cached;
        }
    }
    let mut paths = quick_paths(files, explicit).await;
    if full {
        paths.extend(
            bfs_binaries()
                .await
                .into_iter()
                .map(|path| path.display().to_string()),
        );
    }
    let mut found = probe_paths(files, paths).await;
    tracing::debug!(count = found.len(), full, "probed java runtimes");
    sort_javas(&mut found);
    if explicit.is_none() {
        if !full {
            // 合并旧缓存，避免后台全量扫描的结果被快速扫描覆盖
            if let Some(cached) = load_java_cache(&root) {
                let mut seen: HashSet<String> =
                    found.iter().map(|java| java.path.clone()).collect();
                for info in cached {
                    if seen.insert(info.path.clone()) {
                        found.push(info);
                    }
                }
                sort_javas(&mut found);
            }
        }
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
            !java.usable(),
            preferred.unwrap_or(usize::MAX),
            (java.major as i64 - 21).abs(),
        )
    });
}

fn dedupe(files: &FileManager, list: Vec<JavaInfo>) -> Vec<JavaInfo> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for mut info in list {
        let canonical = files
            .canonicalize_external(&info.path)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| info.path.clone());
        if seen.insert(canonical.clone()) {
            info.path = canonical;
            result.push(info);
        }
    }
    sort_javas(&mut result);
    result
}

/// 启动后后台补一次全盘扫描，不阻塞首屏
fn schedule_full_scan(files: FileManager) {
    if FULL_SCAN_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        let _guard = FULL_SCAN_LOCK.lock().await;
        if FULL_SCAN_DONE.load(Ordering::SeqCst) {
            return;
        }
        let found = candidates(&files, None, true).await;
        *FULL_SCAN_RESULT.lock().unwrap() = found.clone();
        FULL_SCAN_DONE.store(true, Ordering::SeqCst);
        tracing::debug!(count = found.len(), "java full scan finished");
    });
}

/// 快速扫描没找到时，等待一次全量扫描
async fn ensure_full_scan(files: &FileManager) -> Option<Vec<JavaInfo>> {
    if FULL_SCAN_DONE.load(Ordering::SeqCst) {
        let cached = FULL_SCAN_RESULT.lock().unwrap().clone();
        return (!cached.is_empty()).then_some(cached);
    }
    FULL_SCAN_STARTED.store(true, Ordering::SeqCst);
    let _guard = FULL_SCAN_LOCK.lock().await;
    if FULL_SCAN_DONE.load(Ordering::SeqCst) {
        let cached = FULL_SCAN_RESULT.lock().unwrap().clone();
        return (!cached.is_empty()).then_some(cached);
    }
    let found = candidates(files, None, true).await;
    *FULL_SCAN_RESULT.lock().unwrap() = found.clone();
    FULL_SCAN_DONE.store(true, Ordering::SeqCst);
    Some(found)
}

pub async fn list_all(files: &FileManager) -> Vec<JavaInfo> {
    let mut found = candidates(files, None, false).await;
    if FULL_SCAN_DONE.load(Ordering::SeqCst) {
        let full = FULL_SCAN_RESULT.lock().unwrap().clone();
        let mut seen: HashSet<String> = found.iter().map(|java| java.path.clone()).collect();
        for info in full {
            if seen.insert(info.path.clone()) {
                found.push(info);
            }
        }
        sort_javas(&mut found);
    }
    schedule_full_scan(files.clone());
    dedupe(files, found)
}

/// 手动重新检测：清缓存并做一次全量扫描
pub async fn rescan(files: &FileManager) -> Vec<JavaInfo> {
    invalidate_cache(&files.paths().root);
    FULL_SCAN_STARTED.store(true, Ordering::SeqCst);
    let _guard = FULL_SCAN_LOCK.lock().await;
    let found = candidates(files, None, true).await;
    *FULL_SCAN_RESULT.lock().unwrap() = found.clone();
    FULL_SCAN_DONE.store(true, Ordering::SeqCst);
    dedupe(files, found)
}

pub fn pick_range(found: &[JavaInfo], range: &JavaRange) -> Option<JavaInfo> {
    found
        .iter()
        .find(|java| java.usable() && range.contains(&java.version))
        .cloned()
}

pub fn pick(found: &[JavaInfo], required: u32) -> Option<JavaInfo> {
    pick_range(found, &JavaRange::at_least(JavaVersion::from_major(required))).or_else(|| {
        found
            .iter()
            .filter(|java| java.usable())
            .max_by_key(|java| java.major)
            .cloned()
    })
}

pub async fn find_for_major(
    files: &FileManager,
    required: u32,
    explicit: Option<&str>,
) -> Option<JavaInfo> {
    if let Some(path) = explicit.map(str::trim).filter(|p| !p.is_empty()) {
        match probe(path).await {
            Some(info) if info.usable() => {
                tracing::info!(
                    path,
                    major = info.major,
                    required,
                    "using the pinned java runtime"
                );
                return Some(info);
            }
            Some(info) => tracing::warn!(
                path,
                issue = info.issue.as_deref().unwrap_or_default(),
                "the pinned java runtime cannot be used, falling back to detection"
            ),
            None => tracing::warn!(
                path,
                "the pinned java runtime could not be run, falling back to detection"
            ),
        }
    }

    let found = candidates(files, None, false).await;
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
    if !java.usable() {
        tracing::warn!(
            path = %java.path,
            issue = java.issue.as_deref().unwrap_or_default(),
            "the pinned java runtime is not usable"
        );
        return None;
    }
    tracing::info!(path = %java.path, major = java.major, "using the pinned java runtime");
    Some(java)
}

pub async fn find_in_folder(files: &FileManager, folder: &Path) -> Option<JavaInfo> {
    for path in runtime_binaries_in(files, folder) {
        if let Some(java) = probe(&path.display().to_string()).await {
            if java.usable() {
                return Some(java);
            }
        }
    }
    None
}

pub async fn find_for_range(files: &FileManager, range: &JavaRange) -> Option<JavaInfo> {
    let found = candidates(files, None, false).await;
    if let Some(java) = pick_range(&found, range) {
        return Some(java);
    }
    invalidate_cache(&files.paths().root);
    let refreshed = candidates(files, None, false).await;
    if let Some(java) = pick_range(&refreshed, range) {
        tracing::info!(range = %range.label(), major = java.major, path = %java.path, "java selected");
        return Some(java);
    }
    if let Some(deep) = ensure_full_scan(files).await {
        if let Some(java) = pick_range(&deep, range) {
            tracing::info!(range = %range.label(), major = java.major, path = %java.path, "java selected after full scan");
            return Some(java);
        }
    }
    tracing::warn!(range = %range.label(), "no java runtime in the required range");
    None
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
    let min = range.min.map(|min| min.major);
    let max = range.max.map(|max| max.major);
    if min.is_none() && max.is_none() {
        return 21;
    }
    let min = min.unwrap_or(8);
    MANAGED_MAJORS
        .iter()
        .copied()
        .find(|&major| major >= min && max.is_none_or(|max| major < max))
        .or_else(|| {
            max.and_then(|max| {
                MANAGED_MAJORS
                    .iter()
                    .copied()
                    .rev()
                    .find(|&major| major < max)
            })
        })
        .unwrap_or(21)
}

#[cfg(test)]
mod tests {
    use super::{
        bfs_scan, install_major_for, install_roots, issue_for, java_binary, normalize_arch,
        parse_major, pick, pick_range, probe_paths, property_value, release_info,
        runtime_binaries_in, JavaInfo, JavaRange, JavaVersion,
    };
    use crate::{files::FileManager, paths::Paths};

    fn java(major: u32) -> JavaInfo {
        JavaInfo {
            path: format!(r"C:\Program Files\Java\java-{major}\bin\java.exe"),
            major,
            version: JavaVersion::from_major(major),
            ..Default::default()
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

    #[test]
    fn reads_jvm_properties_and_flags_32_bit_runtimes() {
        let text = "    java.version = 21.0.1\n    os.arch = amd64\n";
        assert_eq!(property_value(text, "java.version"), Some("21.0.1"));
        assert_eq!(normalize_arch("x86_64"), "amd64");
        assert_eq!(normalize_arch("i386"), "x86");
        assert!(issue_for(Some("x86")).is_some());
        assert!(issue_for(Some("amd64")).is_none());
    }

    #[test]
    fn release_file_identifies_a_runtime_without_running_it() {
        let root = std::env::temp_dir().join(format!("mccsjs-jvm-release-{}", uuid::Uuid::new_v4()));
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(java_binary()), b"").unwrap();
        std::fs::write(
            root.join("release"),
            "IMPLEMENTOR=\"Eclipse Adoptium\"\nJAVA_VERSION=\"21.0.1\"\nOS_ARCH=\"x86_64\"\n",
        )
        .unwrap();

        let info = release_info(&bin.join(java_binary())).unwrap();
        assert_eq!(info.version.major, 21);
        assert_eq!(info.arch.as_deref(), Some("amd64"));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn bfs_reaches_runtimes_below_a_keyword_directory() {
        let root = std::env::temp_dir().join(format!("mccsjs-jvm-bfs-{}", uuid::Uuid::new_v4()));
        for relative in ["jdk-21/bin", "jdk-21/runtime/bin", "tools/bin"] {
            let dir = root.join(relative);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(java_binary()), b"").unwrap();
        }

        let found = bfs_scan(&root);
        assert_eq!(found.len(), 2, "found: {found:?}");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn unusable_runtimes_are_never_selected() {
        let mut broken = java(21);
        broken.issue = Some("仅 32 位".to_string());
        let found = vec![broken, java(17)];
        assert_eq!(pick(&found, 21).unwrap().major, 17);
        assert!(pick_range(&found[..1], &JavaRange::all()).is_none());
    }

    #[test]
    fn auto_install_picks_supported_managed_majors() {
        let version = JavaVersion::from_major;
        assert_eq!(install_major_for(&JavaRange::at_least(version(16))), 17);
        assert_eq!(install_major_for(&JavaRange::less_than(version(9))), 8);
        assert_eq!(install_major_for(&JavaRange::at_least(version(22))), 25);
        assert_eq!(install_major_for(&JavaRange::all()), 21);
        assert_eq!(
            install_major_for(&JavaRange {
                min: Some(version(12)),
                max: Some(version(16)),
            }),
            8
        );
    }

    #[tokio::test]
    async fn probing_a_missing_path_returns_no_runtime() {
        let dir = std::env::temp_dir().join(format!("mccsjs-jvm-paths-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = FileManager::new(Paths::plain(dir.clone())).unwrap();
        let missing = dir.join("missing").join(java_binary());
        let probed = probe_paths(&files, vec![missing.display().to_string()]).await;
        assert!(probed.is_empty());
        std::fs::remove_dir_all(dir).ok();
    }
}
