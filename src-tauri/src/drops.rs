use std::{
    io::Read,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    config::Instance,
    db::Db,
    error::{Error, Result},
    files::FileManager,
    migrate::ImportMode,
    tasks::TaskHandle,
};

const SKIP_DIRS: [&str; 10] = [
    "libraries",
    "assets",
    "natives",
    "cache",
    "downloads",
    "logs",
    "crash-reports",
    ".cache",
    "versions",
    "__MACOSX",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DropKind {
    Pack,
    Launcher,
    Instance,
    Content,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct DropLauncher {
    pub kind: String,
    pub label: String,
    pub root: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DropInstance {
    pub source: String,
    pub archive: bool,
    pub name: String,
    pub version_id: String,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    pub mod_count: usize,
    pub file_count: usize,
    pub total_bytes: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DropNested {
    pub outer: String,
    pub entry: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DroppedPath {
    pub path: String,
    pub name: String,
    pub kind: DropKind,
    pub pack_format: Option<String>,
    pub launcher: Option<DropLauncher>,
    pub instance: Option<DropInstance>,
    pub content_kind: Option<String>,
    pub content_candidates: Vec<String>,
    pub content_folder: bool,
    pub nested: Option<DropNested>,
    pub message: Option<String>,
}

impl DroppedPath {
    fn new(path: &Path) -> Self {
        Self {
            path: path.display().to_string(),
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            kind: DropKind::Unknown,
            pack_format: None,
            launcher: None,
            instance: None,
            content_kind: None,
            content_candidates: Vec::new(),
            content_folder: false,
            nested: None,
            message: None,
        }
    }

    fn unknown(mut self, message: impl Into<String>) -> Self {
        self.kind = DropKind::Unknown;
        self.message = Some(message.into());
        self
    }
}

#[derive(Default)]
struct InstanceMeta {
    name: Option<String>,
    version_id: String,
    loader: Option<String>,
    loader_version: Option<String>,
    warnings: Vec<String>,
}

const MAX_DEPTH: u32 = 5;
const MAX_ITEMS: usize = 64;
const MAX_ZIP_ENTRIES: usize = 100_000;
const NOISE_DIRS: [&str; 4] = ["__MACOSX", ".git", ".svn", "node_modules"];

pub fn inspect_paths(files: &FileManager, paths: &[String]) -> Vec<DroppedPath> {
    let mut out = Vec::new();
    for path in paths {
        let mut budget = 20_000usize;
        out.extend(inspect_path_at(files, Path::new(path), 0, &mut budget));
        if out.len() >= MAX_ITEMS {
            break;
        }
    }
    out
}

fn inspect_path_at(
    files: &FileManager,
    path: &Path,
    depth: u32,
    budget: &mut usize,
) -> Vec<DroppedPath> {
    let entry = DroppedPath::new(path);
    let Ok(meta) = std::fs::metadata(path) else {
        return vec![entry.unknown("路径不存在或无法读取。")];
    };
    if depth < MAX_DEPTH {
        if let Some(target) = resolve_shortcut(path) {
            if target != path {
                return inspect_path_at(files, &target, depth + 1, budget);
            }
        }
    }
    if meta.is_dir() {
        return inspect_dir(files, entry, path, depth, budget);
    }
    inspect_file(files, entry, path)
}

fn resolve_shortcut(path: &Path) -> Option<PathBuf> {
    if let Ok(target) = std::fs::read_link(path) {
        let target = if target.is_absolute() {
            target
        } else {
            path.parent()?.join(target)
        };
        return Some(target);
    }
    #[cfg(windows)]
    {
        resolve_lnk(path)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn resolve_lnk(path: &Path) -> Option<PathBuf> {
    if !path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("lnk"))
    {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 0x4C || u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?) != 0x4C {
        return None;
    }
    let flags = u32::from_le_bytes(bytes.get(20..24)?.try_into().ok()?);
    let mut offset = 0x4Cusize;
    if flags & 0x1 != 0 {
        let size = u16::from_le_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?) as usize;
        offset = offset.checked_add(2 + size)?;
    }
    if flags & 0x2 == 0 {
        return None;
    }
    let info = offset;
    let info_size = u32::from_le_bytes(bytes.get(info..info + 4)?.try_into().ok()?) as usize;
    if info_size < 0x1C || info.checked_add(info_size)? > bytes.len() {
        return None;
    }
    let header = u32::from_le_bytes(bytes.get(info + 4..info + 8)?.try_into().ok()?);
    let info_flags = u32::from_le_bytes(bytes.get(info + 8..info + 12)?.try_into().ok()?);
    if info_flags & 0x1 == 0 {
        return None;
    }
    let ansi_base = u32::from_le_bytes(bytes.get(info + 16..info + 20)?.try_into().ok()?) as usize;
    let ansi_suffix =
        u32::from_le_bytes(bytes.get(info + 24..info + 28)?.try_into().ok()?) as usize;
    let unicode = header >= 0x24;
    let unicode_base = if unicode {
        u32::from_le_bytes(bytes.get(info + 28..info + 32)?.try_into().ok()?) as usize
    } else {
        0
    };
    let unicode_suffix = if unicode {
        u32::from_le_bytes(bytes.get(info + 32..info + 36)?.try_into().ok()?) as usize
    } else {
        0
    };
    let base = if unicode && unicode_base != 0 {
        read_utf16(&bytes, info.checked_add(unicode_base)?)?
    } else {
        read_ansi(&bytes, info.checked_add(ansi_base)?)?
    };
    let suffix = if unicode && unicode_suffix != 0 {
        read_utf16(&bytes, info.checked_add(unicode_suffix)?).unwrap_or_default()
    } else {
        read_ansi(&bytes, info.checked_add(ansi_suffix)?).unwrap_or_default()
    };
    let mut full = PathBuf::from(base);
    let suffix = suffix.trim_start_matches('\\');
    if !suffix.is_empty() {
        full.push(suffix);
    }
    Some(full)
}

#[cfg(windows)]
fn read_utf16(bytes: &[u8], start: usize) -> Option<String> {
    let mut units = Vec::new();
    let mut offset = start;
    loop {
        let pair = bytes.get(offset..offset + 2)?;
        let unit = u16::from_le_bytes(pair.try_into().ok()?);
        if unit == 0 {
            break;
        }
        units.push(unit);
        offset += 2;
    }
    String::from_utf16(&units).ok()
}

#[cfg(windows)]
fn read_ansi(bytes: &[u8], start: usize) -> Option<String> {
    let rest = bytes.get(start..)?;
    let end = rest.iter().position(|byte| *byte == 0)?;
    let value = String::from_utf8_lossy(&rest[..end]).trim().to_string();
    (!value.is_empty()).then_some(value)
}

fn inspect_file(files: &FileManager, entry: DroppedPath, path: &Path) -> Vec<DroppedPath> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension == "disabled" {
        let inner = path
            .file_stem()
            .and_then(|stem| Path::new(stem).extension())
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if inner == "jar" {
            return vec![DroppedPath {
                kind: DropKind::Content,
                content_kind: Some("mods".to_string()),
                ..entry
            }];
        }
    }
    match extension.as_str() {
        "mrpack" => vec![DroppedPath {
            kind: DropKind::Pack,
            pack_format: Some("mrpack".to_string()),
            ..entry
        }],
        "zip" => inspect_zip(files, entry, path),
        "jar" => vec![DroppedPath {
            kind: DropKind::Content,
            content_kind: Some("mods".to_string()),
            ..entry
        }],
        "exe" => inspect_exe(entry, path),
        "litematic" | "schematic" => vec![DroppedPath {
            kind: DropKind::Content,
            content_kind: Some("schematics".to_string()),
            ..entry
        }],
        "rar" | "7z" => vec![entry.unknown("暂不支持 RAR / 7z，请重新打包为 zip。")],
        _ => vec![entry.unknown(format!("不支持的文件类型：{extension}"))],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetectedPack {
    Mrpack,
    Curseforge,
    Mcbbs,
    Hmcl,
    Mmc,
}

fn detect_pack(names: &[String], base: &str) -> Option<DetectedPack> {
    if has(names, base, "modrinth.index.json") {
        return Some(DetectedPack::Mrpack);
    }
    if has(names, base, "mcbbs.packmeta") {
        return Some(DetectedPack::Mcbbs);
    }
    if has(names, base, "modpack.json") {
        return Some(DetectedPack::Hmcl);
    }
    if has(names, base, "mmc-pack.json") {
        return Some(DetectedPack::Mmc);
    }
    if has(names, base, "manifest.json") {
        return Some(DetectedPack::Curseforge);
    }
    None
}

fn inspect_exe(entry: DroppedPath, path: &Path) -> Vec<DroppedPath> {
    let Some(kind) = exe_kind(path) else {
        return vec![entry.unknown("不支持的可执行文件，请改拖启动器文件夹。")];
    };
    let parent = match path.parent() {
        Some(parent) => parent.to_path_buf(),
        None => return vec![entry.unknown("找不到可执行文件所在目录。")],
    };
    let root = if parent.join(".minecraft").is_dir() {
        parent.join(".minecraft")
    } else {
        parent
    };
    let label = crate::migrate::LauncherKind::parse(kind)
        .map(|entry| entry.label().to_string())
        .unwrap_or_else(|_| kind.to_string());
    vec![DroppedPath {
        kind: DropKind::Launcher,
        launcher: Some(DropLauncher {
            kind: kind.to_string(),
            label,
            root: root.display().to_string(),
        }),
        ..entry
    }]
}

fn exe_kind(path: &Path) -> Option<&'static str> {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if stem.starts_with("pcl") {
        return Some("pcl2");
    }
    if stem.contains("hmcl") {
        return Some("hmcl");
    }
    let Ok(bytes) = std::fs::read(path) else {
        return None;
    };
    if bytes.len() > 16 * 1024 * 1024 {
        return None;
    }
    if contains_utf16le(&bytes, "Plain Craft Launcher") {
        return Some("pcl2");
    }
    if contains_utf16le(&bytes, "Hello Minecraft! Launcher") {
        return Some("hmcl");
    }
    None
}

fn contains_utf16le(bytes: &[u8], needle: &str) -> bool {
    let mut wide = Vec::with_capacity(needle.len() * 2);
    for ch in needle.chars() {
        let unit = ch as u32;
        if unit > 0xFFFF {
            continue;
        }
        wide.extend_from_slice(&((unit as u16).to_le_bytes()));
    }
    bytes.windows(wide.len()).any(|window| window == wide)
}

fn inspect_zip(files: &FileManager, entry: DroppedPath, path: &Path) -> Vec<DroppedPath> {
    let names = match zip_names(files, path) {
        Ok(names) => names,
        Err(error) => return vec![entry.unknown(error.to_string())],
    };
    let mut base = single_base(&names);
    if base.is_empty() && detect_pack(&names, "").is_none() {
        base = manifest_base(&names);
    }

    if let Some(detected) = detect_pack(&names, &base) {
        match detected {
            DetectedPack::Mrpack | DetectedPack::Curseforge | DetectedPack::Mcbbs => {
                let format = match detected {
                    DetectedPack::Mrpack => "mrpack",
                    DetectedPack::Curseforge => "curseforge",
                    _ => "mcbbs",
                };
                return vec![DroppedPath {
                    kind: DropKind::Pack,
                    pack_format: Some(format.to_string()),
                    ..entry
                }];
            }
            DetectedPack::Hmcl | DetectedPack::Mmc => {
                let prefix = if detected == DetectedPack::Hmcl {
                    if has_dir(&names, &base, "minecraft") {
                        format!("{base}minecraft/")
                    } else {
                        base.clone()
                    }
                } else {
                    data_prefix(&names, &base)
                };
                return vec![instance_zip_entry(
                    files, entry, path, &names, &base, &prefix,
                )];
            }
        }
    }

    let prefix = data_prefix(&names, &base);
    if looks_like_instance(&names, &base, &prefix) {
        return vec![instance_zip_entry(
            files, entry, path, &names, &base, &prefix,
        )];
    }

    if has(&names, &prefix, "level.dat") {
        return vec![DroppedPath {
            kind: DropKind::Content,
            content_kind: Some("worlds".to_string()),
            ..entry
        }];
    }
    if has(&names, &prefix, "pack.mcmeta") {
        let mut candidates = Vec::new();
        if has_dir(&names, &prefix, "assets") {
            candidates.push("resourcepacks".to_string());
        }
        if has_dir(&names, &prefix, "data") {
            candidates.push("datapacks".to_string());
        }
        if !candidates.is_empty() {
            return vec![DroppedPath {
                kind: DropKind::Content,
                content_kind: Some(candidates[0].clone()),
                content_candidates: candidates,
                ..entry
            }];
        }
    }
    if has_dir(&names, &prefix, "shaders")
        || names.iter().any(|name| {
            name.starts_with(&prefix)
                && (name.ends_with(".vsh") || name.ends_with(".fsh") || name.ends_with(".glsl"))
        })
    {
        return vec![DroppedPath {
            kind: DropKind::Content,
            content_kind: Some("shaderpacks".to_string()),
            ..entry
        }];
    }
    if let Some((_format, nested_entry, size)) = nested_pack(files, path, &names, &base) {
        return vec![DroppedPath {
            kind: DropKind::Pack,
            pack_format: None,
            nested: Some(DropNested {
                outer: entry.path.clone(),
                entry: nested_entry,
                size,
            }),
            ..entry
        }];
    }
    vec![entry.unknown("无法识别的压缩包。支持整合包、实例文件夹和世界存档。")]
}

fn instance_zip_entry(
    files: &FileManager,
    entry: DroppedPath,
    path: &Path,
    names: &[String],
    base: &str,
    prefix: &str,
) -> DroppedPath {
    let mut meta = meta_from_zip(files, path, base, prefix).unwrap_or_default();
    if meta.version_id.is_empty() || meta.loader.is_none() {
        if let Some(dependencies) = zip_dependencies(files, path, base, prefix) {
            apply_dependencies(&mut meta, dependencies);
        }
    }
    let (file_count, total_bytes) = zip_usage(files, path, prefix).unwrap_or((0, 0));
    let mods = count_dir_files(names, prefix, "mods");
    let name = meta
        .name
        .clone()
        .or_else(|| folder_name(base))
        .or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "导入的实例".to_string());
    let mut warnings = meta.warnings;
    if meta.version_id.is_empty() {
        warnings.push("未能识别 Minecraft 版本，导入后需在实例设置中选择。".to_string());
    }
    DroppedPath {
        kind: DropKind::Instance,
        instance: Some(DropInstance {
            source: entry.path.clone(),
            archive: true,
            name,
            version_id: meta.version_id,
            loader: meta.loader,
            loader_version: meta.loader_version,
            mod_count: mods,
            file_count,
            total_bytes,
            warnings,
        }),
        ..entry
    }
}

fn nested_pack(
    files: &FileManager,
    path: &Path,
    names: &[String],
    base: &str,
) -> Option<(&'static str, String, u64)> {
    let mut candidates = Vec::new();
    for name in names {
        if name.ends_with('/') || !name.starts_with(base) || candidates.len() >= 8 {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".mrpack") || lower.ends_with(".zip") {
            candidates.push(name.clone());
        }
    }
    for candidate in candidates {
        let size = nested_entry_size(files, path, &candidate);
        if candidate.to_ascii_lowercase().ends_with(".mrpack") {
            return Some(("mrpack", candidate, size));
        }
        return Some(("zip", candidate, size));
    }
    None
}

fn nested_entry_size(files: &FileManager, path: &Path, entry_name: &str) -> u64 {
    let Ok(file) = files.open_external(path) else {
        return 0;
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return 0;
    };
    let Some(index) = find_entry_index(&mut archive, entry_name) else {
        return 0;
    };
    archive
        .by_index(index)
        .map(|entry| entry.size())
        .unwrap_or(0)
}

fn inspect_dir(
    files: &FileManager,
    entry: DroppedPath,
    dir: &Path,
    depth: u32,
    budget: &mut usize,
) -> Vec<DroppedPath> {
    if let Some(content) = content_folder(dir) {
        return vec![DroppedPath {
            content_folder: true,
            ..content
        }];
    }
    if let Some((kind, root)) = launcher_root(files, dir) {
        let label = crate::migrate::LauncherKind::parse(kind)
            .map(|entry| entry.label().to_string())
            .unwrap_or_else(|_| kind.to_string());
        return vec![DroppedPath {
            kind: DropKind::Launcher,
            launcher: Some(DropLauncher {
                kind: kind.to_string(),
                label,
                root: root.display().to_string(),
            }),
            ..entry
        }];
    }
    if is_instance_dir(files, dir) {
        let (data, meta) = instance_meta_from_dir(files, dir);
        let (file_count, total_bytes) = walk_usage(files, &data);
        let mut warnings = meta.warnings;
        if meta.version_id.is_empty() {
            warnings.push("未能识别 Minecraft 版本，导入后需在实例设置中选择。".to_string());
        }
        return vec![DroppedPath {
            kind: DropKind::Instance,
            instance: Some(DropInstance {
                source: entry.path.clone(),
                archive: false,
                name: meta.name.clone().unwrap_or_else(|| entry.name.clone()),
                version_id: meta.version_id,
                loader: meta.loader,
                loader_version: meta.loader_version,
                mod_count: mod_count(files, &data),
                file_count,
                total_bytes,
                warnings,
            }),
            ..entry
        }];
    }

    if depth < MAX_DEPTH {
        let mut found = Vec::new();
        if let Ok(mut entries) = files.read_external_dir(dir) {
            entries.sort();
            for child in entries {
                if found.len() >= MAX_ITEMS || *budget == 0 {
                    break;
                }
                *budget -= 1;
                let Some(name) = child.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if files.is_external_dir(&child) {
                    if NOISE_DIRS.contains(&name) {
                        continue;
                    }
                    found.extend(inspect_dir(
                        files,
                        DroppedPath::new(&child),
                        &child,
                        depth + 1,
                        budget,
                    ));
                } else if files.is_external_file(&child) {
                    found.extend(inspect_file(files, DroppedPath::new(&child), &child));
                }
            }
        }
        if found.iter().any(|item| item.kind != DropKind::Unknown) {
            found.retain(|item| item.kind != DropKind::Unknown);
            return found;
        }
    }

    vec![entry.unknown("未识别为整合包或实例文件夹。可拖入 .mrpack、.zip、.minecraft 或实例目录。")]
}

fn content_folder(dir: &Path) -> Option<DroppedPath> {
    let entry = DroppedPath::new(dir);
    if dir.join("level.dat").is_file() {
        return Some(DroppedPath {
            kind: DropKind::Content,
            content_kind: Some("worlds".to_string()),
            ..entry
        });
    }
    if dir.join("pack.mcmeta").is_file() {
        let mut candidates = Vec::new();
        if dir.join("assets").is_dir() {
            candidates.push("resourcepacks".to_string());
        }
        if dir.join("data").is_dir() {
            candidates.push("datapacks".to_string());
        }
        if !candidates.is_empty() {
            return Some(DroppedPath {
                kind: DropKind::Content,
                content_kind: Some(candidates[0].clone()),
                content_candidates: candidates,
                ..entry
            });
        }
    }
    let shaders = dir.join("shaders");
    if shaders.is_dir()
        && std::fs::read_dir(&shaders)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false)
    {
        return Some(DroppedPath {
            kind: DropKind::Content,
            content_kind: Some("shaderpacks".to_string()),
            ..entry
        });
    }
    None
}

fn launcher_root(files: &FileManager, dir: &Path) -> Option<(&'static str, PathBuf)> {
    if has_instance_manifest(files, dir) {
        return None;
    }
    let instances = dir.join("instances");
    if files.is_external_dir(&instances) {
        if files.is_external_file(dir.join("prismlauncher.cfg"))
            || files.is_external_file(dir.join("multimc.cfg"))
            || files.is_external_file(dir.join("polymc.cfg"))
            || has_instance_marker(files, &instances)
        {
            return Some(("prism", dir.to_path_buf()));
        }
        if has_direct_axolotl_config(files, &instances) {
            return Some(("axolotl", instances.clone()));
        }
        if files.is_external_file(dir.join("config.json")) {
            return Some(("gdlauncher", instances.clone()));
        }
        if files.is_external_dir(dir.join("configs")) {
            return Some(("atlauncher", dir.to_path_buf()));
        }
    }
    if files.is_external_file(dir.join("app.db")) && files.is_external_dir(dir.join("profiles")) {
        return Some(("modrinth", dir.to_path_buf()));
    }
    if files.is_external_dir(dir.join("Instances")) {
        return Some(("curseforge", dir.to_path_buf()));
    }
    if files.is_external_dir(dir.join("versions")) {
        return Some(("generic", dir.to_path_buf()));
    }
    if files.is_external_dir(dir.join(".minecraft").join("versions")) {
        return Some(("generic", dir.join(".minecraft")));
    }
    let hmcl = dir
        .join(".hmcl")
        .join("config")
        .join("launcher-settings.json");
    if files.is_external_file(&hmcl) {
        let data = if files.is_external_dir(dir.join(".minecraft")) {
            dir.join(".minecraft")
        } else {
            dir.to_path_buf()
        };
        return Some(("hmcl", data));
    }
    if files.is_external_dir(dir.join(".minecraft")) && has_pcl_exe(files, dir) {
        return Some(("pcl2", dir.join(".minecraft")));
    }
    None
}

fn has_direct_axolotl_config(files: &FileManager, instances: &Path) -> bool {
    let Ok(entries) = files.read_external_dir(instances) else {
        return false;
    };
    entries.iter().take(8).any(|path| {
        path.join("axolotl_config.json").is_file() || path.join("mcl_config.json").is_file()
    })
}

fn has_pcl_exe(files: &FileManager, dir: &Path) -> bool {
    let Ok(entries) = files.read_external_dir(dir) else {
        return false;
    };
    entries.iter().any(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| {
                let lower = name.to_ascii_lowercase();
                lower.starts_with("pcl") && lower.ends_with(".exe")
            })
    })
}

fn has_instance_marker(files: &FileManager, instances: &Path) -> bool {
    let Ok(entries) = files.read_external_dir(instances) else {
        return false;
    };
    entries
        .iter()
        .take(8)
        .any(|path| path.join("mmc-pack.json").is_file() || path.join("instance.cfg").is_file())
}

fn is_instance_dir(files: &FileManager, dir: &Path) -> bool {
    has_instance_manifest(files, dir)
        || files.is_external_dir(dir.join(".minecraft"))
        || has_mods_jar_dir(files, dir)
        || has_version_json_dir(files, dir)
        || has_direct_version_json_dir(files, dir)
        || has_root_jar_and_json_dir(files, dir)
}

fn has_mods_jar_dir(files: &FileManager, dir: &Path) -> bool {
    files
        .read_external_dir(dir.join("mods"))
        .map(|entries| {
            entries.iter().any(|path| {
                path.extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|value| value.eq_ignore_ascii_case("jar"))
            })
        })
        .unwrap_or(false)
}

fn has_version_json_dir(files: &FileManager, dir: &Path) -> bool {
    let Ok(entries) = files.read_external_dir(dir.join("versions")) else {
        return false;
    };
    entries.iter().any(|path| {
        let Some(id) = path.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        files.is_external_file(path.join(format!("{id}.json")))
    })
}

fn has_direct_version_json_dir(files: &FileManager, dir: &Path) -> bool {
    let Ok(entries) = files.read_external_dir(dir) else {
        return false;
    };
    let mut matching = Vec::new();
    for path in &entries {
        let Some(id) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if files.is_external_file(path.join(format!("{id}.json"))) {
            matching.push((path, id));
        }
    }
    if matching.len() >= 2 {
        return true;
    }
    matching
        .iter()
        .any(|(path, id)| files.is_external_file(path.join(format!("{id}.jar"))))
}

fn has_root_jar_and_json_dir(files: &FileManager, dir: &Path) -> bool {
    let Ok(entries) = files.read_external_dir(dir) else {
        return false;
    };
    let mut has_jar = false;
    let mut has_json = false;
    for path in entries {
        if !files.is_external_file(&path) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        has_jar |= lower.ends_with(".jar");
        has_json |= lower.ends_with(".json");
    }
    has_jar && has_json
}

fn has_instance_manifest(files: &FileManager, dir: &Path) -> bool {
    for marker in [
        "mmc-pack.json",
        "instance.cfg",
        "minecraftinstance.json",
        "profile.json",
        "instance.json",
        "modpack.json",
    ] {
        if files.is_external_file(dir.join(marker)) {
            return true;
        }
    }
    false
}

fn instance_meta_from_dir(files: &FileManager, dir: &Path) -> (PathBuf, InstanceMeta) {
    let data = if files.is_external_dir(dir.join("minecraft")) {
        dir.join("minecraft")
    } else if files.is_external_dir(dir.join(".minecraft")) {
        dir.join(".minecraft")
    } else {
        dir.to_path_buf()
    };

    let mut meta = if let Some(found) = meta_curseforge(files, dir) {
        found
    } else if let Some(found) = meta_prism(files, dir) {
        found
    } else if let Some(found) = meta_modrinth(files, dir) {
        found
    } else if let Some(found) = meta_atlauncher(files, dir) {
        found
    } else if let Some(found) = meta_hmcl(files, dir) {
        found
    } else {
        InstanceMeta::default()
    };

    if meta.version_id.is_empty() || meta.loader.is_none() {
        meta_index(files, dir, &mut meta);
    }
    if meta.version_id.is_empty() {
        meta_versions(files, &data, &mut meta);
    }
    (data, meta)
}

fn meta_index(files: &FileManager, dir: &Path, meta: &mut InstanceMeta) {
    let Ok(bytes) = files.read_external(dir.join("modrinth.index.json")) else {
        return;
    };
    #[derive(Default, Deserialize)]
    struct Doc {
        #[serde(default)]
        dependencies: std::collections::HashMap<String, String>,
    }
    let Ok(doc) = serde_json::from_slice::<Doc>(&bytes) else {
        return;
    };
    apply_dependencies(meta, doc.dependencies);
}

fn apply_dependencies(
    meta: &mut InstanceMeta,
    dependencies: std::collections::HashMap<String, String>,
) {
    if meta.version_id.is_empty() {
        if let Some(version) = dependencies.get("minecraft") {
            meta.version_id = version.clone();
        }
    }
    if meta.loader.is_none() {
        if let Ok(Some((loader, version))) = crate::modpack::loader_from_dependencies(&dependencies)
        {
            meta.loader = Some(loader);
            meta.loader_version = Some(version);
        }
    }
}

fn meta_curseforge(files: &FileManager, dir: &Path) -> Option<InstanceMeta> {
    let bytes = files
        .read_external(dir.join("minecraftinstance.json"))
        .ok()?;
    #[derive(Default, Deserialize)]
    struct Doc {
        #[serde(default)]
        name: Option<String>,
        #[serde(rename = "gameVersion", default)]
        game_version: String,
        #[serde(rename = "loaderVersion", default)]
        loader_version: Option<Loader>,
        #[serde(rename = "baseModLoader", default)]
        base_loader: Option<Loader>,
    }
    #[derive(Default, Deserialize)]
    struct Loader {
        #[serde(default)]
        name: String,
        #[serde(default)]
        version: Option<String>,
    }
    let doc: Doc = serde_json::from_slice(&bytes).ok()?;
    let mut meta = InstanceMeta {
        name: doc.name,
        version_id: doc.game_version,
        ..Default::default()
    };
    if let Some(loader) = doc.base_loader.or(doc.loader_version) {
        meta.loader = loader_name(&loader.name).map(str::to_string);
        meta.loader_version = loader.version.or_else(|| digits_version(&loader.name));
    }
    Some(meta)
}

fn meta_prism(files: &FileManager, dir: &Path) -> Option<InstanceMeta> {
    let bytes = files.read_external(dir.join("mmc-pack.json")).ok()?;
    #[derive(Default, Deserialize)]
    struct Pack {
        #[serde(default)]
        components: Vec<Component>,
    }
    #[derive(Default, Deserialize)]
    struct Component {
        #[serde(default)]
        uid: String,
        #[serde(default)]
        version: Option<String>,
    }
    let pack: Pack = serde_json::from_slice(&bytes).ok()?;
    let mut meta = InstanceMeta {
        name: prism_name(files, dir),
        ..Default::default()
    };
    for component in pack.components {
        if component.uid == "net.minecraft" {
            meta.version_id = component.version.unwrap_or_default();
        } else if let Some(loader) = prism_loader(&component.uid) {
            meta.loader = Some(loader.to_string());
            meta.loader_version = component.version;
        }
    }
    Some(meta)
}

fn prism_name(files: &FileManager, dir: &Path) -> Option<String> {
    let text = files.read_external(dir.join("instance.cfg")).ok()?;
    let text = String::from_utf8_lossy(&text);
    text.lines()
        .find_map(|line| line.strip_prefix("name="))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn prism_loader(uid: &str) -> Option<&'static str> {
    match uid {
        "net.fabricmc.fabric-loader" => Some("fabric"),
        "org.quiltmc.quilt-loader" => Some("quilt"),
        "net.minecraftforge" => Some("forge"),
        "net.neoforged" => Some("neoforge"),
        _ => None,
    }
}

fn meta_modrinth(files: &FileManager, dir: &Path) -> Option<InstanceMeta> {
    let bytes = files.read_external(dir.join("profile.json")).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let text = |key: &str| {
        value
            .get(key)
            .and_then(|entry| entry.as_str())
            .map(str::to_string)
            .filter(|entry| !entry.is_empty())
    };
    Some(InstanceMeta {
        name: text("name"),
        version_id: text("game_version")
            .or_else(|| text("gameVersion"))
            .unwrap_or_default(),
        loader: text("loader")
            .as_deref()
            .and_then(loader_name)
            .map(str::to_string),
        loader_version: text("loader_version").or_else(|| text("loaderVersion")),
        ..Default::default()
    })
}

fn meta_atlauncher(files: &FileManager, dir: &Path) -> Option<InstanceMeta> {
    let bytes = files.read_external(dir.join("instance.json")).ok()?;
    #[derive(Default, Deserialize)]
    struct Doc {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        launcher: Launcher,
    }
    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Launcher {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        loader_version: Option<Loader>,
    }
    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Loader {
        #[serde(default)]
        version: Option<String>,
        #[serde(default, rename = "type")]
        kind: Option<String>,
    }
    let doc: Doc = serde_json::from_slice(&bytes).ok()?;
    let mut meta = InstanceMeta {
        name: doc.launcher.name,
        version_id: doc.id.unwrap_or_default(),
        ..Default::default()
    };
    if let Some(loader) = doc.launcher.loader_version {
        meta.loader = loader
            .kind
            .as_deref()
            .and_then(loader_name)
            .map(str::to_string);
        meta.loader_version = loader.version;
    }
    Some(meta)
}

fn meta_hmcl(files: &FileManager, dir: &Path) -> Option<InstanceMeta> {
    let bytes = files.read_external(dir.join("modpack.json")).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let mut meta = InstanceMeta {
        name: value
            .get("name")
            .and_then(|entry| entry.as_str())
            .map(str::to_string),
        version_id: value
            .get("gameVersion")
            .or_else(|| value.get("game_version"))
            .and_then(|entry| entry.as_str())
            .unwrap_or_default()
            .to_string(),
        ..Default::default()
    };
    apply_addons(&mut meta, &value);
    Some(meta)
}

fn apply_addons(meta: &mut InstanceMeta, value: &serde_json::Value) {
    let Some(addons) = value.get("addons").and_then(|entry| entry.as_array()) else {
        return;
    };
    for addon in addons {
        let Some(id) = addon.get("id").and_then(|entry| entry.as_str()) else {
            continue;
        };
        let version = addon
            .get("version")
            .and_then(|entry| entry.as_str())
            .unwrap_or_default()
            .to_string();
        match id.to_ascii_lowercase().as_str() {
            "game" => {
                if meta.version_id.is_empty() && !version.is_empty() {
                    meta.version_id = version;
                }
            }
            "forge" | "neoforge" | "fabric" | "quilt" => {
                meta.loader = Some(id.to_ascii_lowercase());
                meta.loader_version = (!version.is_empty()).then_some(version);
            }
            "optifine" | "liteloader" | "lite_loader" => {}
            other => meta
                .warnings
                .push(format!("不支持的加载器组件 {other}，已忽略。")),
        }
    }
}

fn meta_versions(files: &FileManager, data: &Path, meta: &mut InstanceMeta) {
    let versions = data.join("versions");
    let Ok(entries) = files.read_external_dir(&versions) else {
        return;
    };
    let mut found = Vec::new();
    for dir in entries {
        let Some(raw) = dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let json = dir.join(format!("{raw}.json"));
        let Ok(bytes) = files.read_external(&json) else {
            continue;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        found.push((raw.to_string(), value));
    }
    found.sort_by(|left, right| left.0.cmp(&right.0));
    let Some((raw, value)) = found.into_iter().next() else {
        return;
    };
    let text = |key: &str| value.get(key).and_then(|entry| entry.as_str());
    meta.version_id = text("clientVersion")
        .map(str::to_string)
        .or_else(|| text("inheritsFrom").map(str::to_string))
        .unwrap_or_else(|| raw.clone());
    if let Some(libraries) = value.get("libraries").and_then(|entry| entry.as_array()) {
        for library in libraries {
            let Some(name) = library.get("name").and_then(|entry| entry.as_str()) else {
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
                    meta.loader = Some(loader.to_string());
                    meta.loader_version = digits_version(tail);
                    return;
                }
            }
        }
    }
    if meta.version_id.is_empty() {
        meta.version_id = raw;
    }
}

fn loader_name(raw: &str) -> Option<&'static str> {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("neo") {
        Some("neoforge")
    } else if lower.contains("forge") {
        Some("forge")
    } else if lower.contains("fabric") {
        Some("fabric")
    } else if lower.contains("quilt") {
        Some("quilt")
    } else {
        None
    }
}

fn digits_version(raw: &str) -> Option<String> {
    let start = raw.find(|character: char| character.is_ascii_digit())?;
    let rest = &raw[start..];
    let end = rest
        .find(|character: char| {
            !(character.is_ascii_digit() || character == '.' || character == '-')
        })
        .unwrap_or(rest.len());
    let value = rest[..end].trim_matches('-');
    (!value.is_empty()).then(|| value.to_string())
}

fn zip_dependencies(
    files: &FileManager,
    path: &Path,
    base: &str,
    prefix: &str,
) -> Option<std::collections::HashMap<String, String>> {
    let mut archive = zip::ZipArchive::new(files.open_external(path).ok()?).ok()?;
    for candidate in [prefix, base, ""] {
        let Ok(bytes) = read_entry_bytes(&mut archive, &format!("{candidate}modrinth.index.json"))
        else {
            continue;
        };
        #[derive(Default, Deserialize)]
        struct Doc {
            #[serde(default)]
            dependencies: std::collections::HashMap<String, String>,
        }
        if let Ok(doc) = serde_json::from_slice::<Doc>(&bytes) {
            return Some(doc.dependencies);
        }
    }
    None
}

fn read_entry_bytes<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> std::io::Result<Vec<u8>> {
    let index = find_entry_index(archive, name).ok_or(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "entry not found",
    ))?;
    let mut entry = archive.by_index(index)?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn decode_zip_name(raw: &[u8]) -> String {
    match std::str::from_utf8(raw) {
        Ok(name) => name.replace('\\', "/"),
        Err(_) => {
            let (decoded, _, _) = encoding_rs::GB18030.decode(raw);
            decoded.replace('\\', "/")
        }
    }
}

pub(crate) fn find_entry_index<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    wanted: &str,
) -> Option<usize> {
    for index in 0..archive.len() {
        let Ok(item) = archive.by_index_raw(index) else {
            continue;
        };
        if decode_zip_name(item.name_raw()) == wanted {
            return Some(index);
        }
    }
    None
}

fn zip_names(files: &FileManager, path: &Path) -> Result<Vec<String>> {
    let mut archive = zip::ZipArchive::new(files.open_external(path)?)
        .map_err(|error| Error::other(format!("无法读取压缩包：{error}")))?;
    let mut names = Vec::with_capacity(archive.len().min(20_000));
    for index in 0..archive.len() {
        if names.len() >= MAX_ZIP_ENTRIES {
            break;
        }
        let Ok(entry) = archive.by_index_raw(index) else {
            continue;
        };
        if entry.encrypted() {
            return Err(Error::other("压缩包已加密，暂不支持。"));
        }
        names.push(decode_zip_name(entry.name_raw()));
    }
    Ok(names)
}

fn zip_usage(files: &FileManager, path: &Path, prefix: &str) -> Result<(usize, u64)> {
    let mut archive = zip::ZipArchive::new(files.open_external(path)?)
        .map_err(|error| Error::other(format!("无法读取压缩包：{error}")))?;
    let mut files_count = 0usize;
    let mut bytes = 0u64;
    for index in 0..archive.len() {
        if index >= MAX_ZIP_ENTRIES {
            break;
        }
        let Ok(entry) = archive.by_index_raw(index) else {
            continue;
        };
        let name = decode_zip_name(entry.name_raw());
        if name.ends_with('/') || !name.starts_with(prefix) {
            continue;
        }
        let relative = &name[prefix.len()..];
        if !prefix.is_empty() && relative.is_empty() {
            continue;
        }
        if top_skipped(relative) {
            continue;
        }
        files_count += 1;
        bytes += entry.size();
    }
    Ok((files_count, bytes))
}

fn top_skipped(relative: &str) -> bool {
    relative
        .split('/')
        .next()
        .is_some_and(|name| SKIP_DIRS.contains(&name))
}

fn single_base(names: &[String]) -> String {
    let mut base: Option<&str> = None;
    for name in names {
        if name.is_empty() || name.starts_with("__MACOSX/") {
            continue;
        }
        let Some((first, _)) = name.split_once('/') else {
            return String::new();
        };
        match base {
            Some(existing) if existing != first => return String::new(),
            None => base = Some(first),
            _ => {}
        }
    }
    base.map(|name| format!("{name}/")).unwrap_or_default()
}

fn manifest_base(names: &[String]) -> String {
    const MANIFESTS: [&str; 5] = [
        "modrinth.index.json",
        "mcbbs.packmeta",
        "modpack.json",
        "mmc-pack.json",
        "manifest.json",
    ];
    let mut dirs: Vec<&str> = Vec::new();
    for name in names {
        let Some((dir, rest)) = name.split_once('/') else {
            continue;
        };
        if rest.contains('/') || !MANIFESTS.contains(&rest) {
            continue;
        }
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if dirs.len() == 1 {
        format!("{}/", dirs[0])
    } else {
        String::new()
    }
}

fn data_prefix(names: &[String], base: &str) -> String {
    let nested = format!("{base}.minecraft/");
    if names.iter().any(|name| name.starts_with(&nested)) {
        nested
    } else {
        base.to_string()
    }
}

fn looks_like_instance(names: &[String], base: &str, prefix: &str) -> bool {
    let markers = [
        "mmc-pack.json",
        "instance.cfg",
        "minecraftinstance.json",
        "profile.json",
        "instance.json",
        "modpack.json",
    ];
    markers
        .iter()
        .any(|name| has(names, base, name) || has(names, prefix, name))
        || has_dir(names, prefix, ".minecraft")
        || has_version_json(names, prefix)
        || has_direct_version_json(names, prefix)
        || has_mods_jar(names, prefix)
        || has_root_jar_and_json(names, prefix)
}

fn relative<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = name.strip_prefix(prefix)?;
    (!rest.is_empty() && !rest.ends_with('/')).then_some(rest)
}

fn has_version_json(names: &[String], prefix: &str) -> bool {
    names.iter().any(|name| {
        let Some(rest) = relative(name, prefix) else {
            return false;
        };
        let parts: Vec<&str> = rest.split('/').collect();
        parts.len() == 3
            && parts[0] == "versions"
            && !parts[1].is_empty()
            && parts[2].strip_suffix(".json") == Some(parts[1])
    })
}

fn has_direct_version_json(names: &[String], prefix: &str) -> bool {
    let mut matching = Vec::new();
    for name in names {
        let Some(rest) = relative(name, prefix) else {
            continue;
        };
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() == 2
            && !parts[0].is_empty()
            && parts[1].strip_suffix(".json") == Some(parts[0])
        {
            matching.push(parts[0]);
        }
    }
    if matching.len() >= 2 {
        return true;
    }
    matching.iter().any(|child| {
        names
            .iter()
            .any(|name| name == &format!("{prefix}{child}/{child}.jar"))
    })
}

fn has_mods_jar(names: &[String], prefix: &str) -> bool {
    names.iter().any(|name| {
        let Some(rest) = relative(name, prefix) else {
            return false;
        };
        let parts: Vec<&str> = rest.split('/').collect();
        parts.len() == 2 && parts[0] == "mods" && parts[1].to_ascii_lowercase().ends_with(".jar")
    })
}

fn has_root_jar_and_json(names: &[String], prefix: &str) -> bool {
    let mut has_jar = false;
    let mut has_json = false;
    for name in names {
        let Some(rest) = relative(name, prefix) else {
            continue;
        };
        if rest.contains('/') {
            continue;
        }
        let lower = rest.to_ascii_lowercase();
        has_jar |= lower.ends_with(".jar");
        has_json |= lower.ends_with(".json");
    }
    has_jar && has_json
}

fn has(names: &[String], prefix: &str, name: &str) -> bool {
    let wanted = format!("{prefix}{name}");
    names.iter().any(|entry| entry == &wanted)
}

fn has_dir(names: &[String], prefix: &str, name: &str) -> bool {
    let wanted = format!("{prefix}{name}/");
    names.iter().any(|entry| entry.starts_with(&wanted))
}

fn count_dir_files(names: &[String], prefix: &str, name: &str) -> usize {
    let wanted = format!("{prefix}{name}/");
    names
        .iter()
        .filter(|entry| entry.starts_with(&wanted) && !entry.ends_with('/'))
        .count()
}

fn folder_name(base: &str) -> Option<String> {
    base.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn meta_from_zip(
    files: &FileManager,
    path: &Path,
    base: &str,
    prefix: &str,
) -> Option<InstanceMeta> {
    let mut archive = zip::ZipArchive::new(files.open_external(path).ok()?).ok()?;
    let mut prefixes: Vec<&str> = vec![prefix, base, ""];
    prefixes.dedup();
    let read_meta = |archive: &mut zip::ZipArchive<std::fs::File>, name: &str| -> Option<Vec<u8>> {
        for candidate in &prefixes {
            if let Ok(bytes) = read_entry_bytes(archive, &format!("{candidate}{name}")) {
                return Some(bytes);
            }
        }
        None
    };

    if let Some(bytes) = read_meta(&mut archive, "modpack.json") {
        if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            let mut meta = InstanceMeta {
                name: doc
                    .get("name")
                    .and_then(|entry| entry.as_str())
                    .map(str::to_string),
                version_id: doc
                    .get("gameVersion")
                    .or_else(|| doc.get("game_version"))
                    .and_then(|entry| entry.as_str())
                    .unwrap_or_default()
                    .to_string(),
                ..Default::default()
            };
            apply_addons(&mut meta, &doc);
            return Some(meta);
        }
    }

    if let Some(bytes) = read_meta(&mut archive, "minecraftinstance.json") {
        if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            let mut meta = InstanceMeta {
                name: doc
                    .get("name")
                    .and_then(|entry| entry.as_str())
                    .map(str::to_string),
                version_id: doc
                    .get("gameVersion")
                    .and_then(|entry| entry.as_str())
                    .unwrap_or_default()
                    .to_string(),
                ..Default::default()
            };
            if let Some(loader) = doc
                .get("baseModLoader")
                .or_else(|| doc.get("loaderVersion"))
            {
                let name = loader
                    .get("name")
                    .and_then(|entry| entry.as_str())
                    .unwrap_or("");
                meta.loader = loader_name(name).map(str::to_string);
                meta.loader_version = loader
                    .get("version")
                    .and_then(|entry| entry.as_str())
                    .map(str::to_string)
                    .or_else(|| digits_version(name));
            }
            return Some(meta);
        }
    }

    if let Some(bytes) = read_meta(&mut archive, "mmc-pack.json") {
        if let Ok(pack) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            let mut meta = InstanceMeta::default();
            if let Some(components) = pack.get("components").and_then(|entry| entry.as_array()) {
                for component in components {
                    let uid = component.get("uid").and_then(|entry| entry.as_str());
                    let version = component
                        .get("version")
                        .and_then(|entry| entry.as_str())
                        .map(str::to_string);
                    match uid {
                        Some("net.minecraft") => {
                            meta.version_id = version.unwrap_or_default();
                        }
                        Some(uid) => {
                            if let Some(loader) = prism_loader(uid) {
                                meta.loader = Some(loader.to_string());
                                meta.loader_version = version;
                            }
                        }
                        None => {}
                    }
                }
            }
            return Some(meta);
        }
    }

    if let Some(bytes) = read_meta(&mut archive, "profile.json") {
        if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            return Some(InstanceMeta {
                name: doc
                    .get("name")
                    .and_then(|entry| entry.as_str())
                    .map(str::to_string),
                version_id: doc
                    .get("game_version")
                    .or_else(|| doc.get("gameVersion"))
                    .and_then(|entry| entry.as_str())
                    .unwrap_or_default()
                    .to_string(),
                loader: doc
                    .get("loader")
                    .and_then(|entry| entry.as_str())
                    .and_then(loader_name)
                    .map(str::to_string),
                loader_version: doc
                    .get("loader_version")
                    .or_else(|| doc.get("loaderVersion"))
                    .and_then(|entry| entry.as_str())
                    .map(str::to_string),
                ..Default::default()
            });
        }
    }

    if let Some(bytes) = read_meta(&mut archive, "instance.json") {
        if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            let launcher = doc.get("launcher");
            let loader = launcher
                .and_then(|entry| entry.get("loaderVersion"))
                .and_then(|entry| entry.get("type"))
                .and_then(|entry| entry.as_str())
                .and_then(loader_name)
                .map(str::to_string);
            let loader_version = launcher
                .and_then(|entry| entry.get("loaderVersion"))
                .and_then(|entry| entry.get("version"))
                .and_then(|entry| entry.as_str())
                .map(str::to_string);
            return Some(InstanceMeta {
                name: launcher
                    .and_then(|entry| entry.get("name"))
                    .and_then(|entry| entry.as_str())
                    .map(str::to_string),
                version_id: doc
                    .get("id")
                    .and_then(|entry| entry.as_str())
                    .unwrap_or_default()
                    .to_string(),
                loader,
                loader_version,
                ..Default::default()
            });
        }
    }

    None
}

fn walk_usage(files: &FileManager, root: &Path) -> (usize, u64) {
    let mut stack = vec![root.to_path_buf()];
    let mut count = 0usize;
    let mut bytes = 0u64;
    while let Some(directory) = stack.pop() {
        let Ok(entries) = files.read_external_dir(&directory) else {
            continue;
        };
        for path in entries {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if directory == root && SKIP_DIRS.contains(&name) {
                continue;
            }
            let Ok(meta) = files.external_symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                count += 1;
                bytes += meta.len();
            }
        }
    }
    (count, bytes)
}

fn mod_count(files: &FileManager, data: &Path) -> usize {
    files
        .read_external_dir(data.join("mods"))
        .map(|entries| {
            entries
                .iter()
                .filter(|path| files.is_external_file(path))
                .count()
        })
        .unwrap_or(0)
}

pub fn import_instance(
    files: &FileManager,
    db: &Db,
    path: &Path,
    name_override: Option<String>,
    mode: ImportMode,
    archive: bool,
    task: &TaskHandle,
) -> Result<Instance> {
    if !archive {
        return import_folder(files, db, path, None, name_override, mode, task);
    }
    let staging = files
        .paths()
        .cache()
        .join("tmp")
        .join("drop-instance")
        .join(uuid::Uuid::new_v4().to_string());
    files.ensure_dir(&staging)?;
    let fallback = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned());
    let result = (|| {
        extract_zip(files, path, &staging)?;
        let root = unwrap_root(files, &staging);
        import_folder(
            files,
            db,
            &root,
            fallback,
            name_override,
            ImportMode::Copy,
            task,
        )
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

struct DetectedLink {
    root: PathBuf,
    version_id: String,
    version_json: PathBuf,
}

fn version_json_in(files: &FileManager, folder: &Path) -> Option<(String, PathBuf)> {
    let name = folder.file_name()?.to_str()?.to_string();
    let json = folder.join(format!("{name}.json"));
    files.is_external_file(&json).then_some((name, json))
}

fn version_parent_root(version_dir: &Path) -> PathBuf {
    if let Some(versions) = version_dir.parent() {
        if versions.file_name().is_some_and(|name| name == "versions") {
            if let Some(root) = versions.parent() {
                return root.to_path_buf();
            }
        }
    }
    version_dir.to_path_buf()
}

fn score_version_json(text: &str, meta: &InstanceMeta) -> i32 {
    let mut score = 0;
    if !meta.version_id.is_empty() && text.contains(&meta.version_id) {
        score += 2;
    }
    if let Some(loader) = meta.loader.as_deref() {
        let hint = match loader {
            "forge" => "forge",
            "neoforge" => "neoforge",
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            other => other,
        };
        if text.contains(hint) {
            score += 3;
        }
    }
    if let Some(version) = meta.loader_version.as_deref() {
        if text.contains(version) {
            score += 2;
        }
    }
    score
}

fn detect_instance_link(
    files: &FileManager,
    dir: &Path,
    data: &Path,
    meta: &InstanceMeta,
) -> Option<DetectedLink> {
    for folder in [dir, data] {
        if let Some((version_id, version_json)) = version_json_in(files, folder) {
            return Some(DetectedLink {
                root: version_parent_root(folder),
                version_id,
                version_json,
            });
        }
    }

    let versions = data.join("versions");
    let entries = files.read_external_dir(&versions).ok()?;
    let mut best: Option<(i32, String, PathBuf)> = None;
    for path in entries {
        if !files.is_external_dir(&path) {
            continue;
        }
        let Some((version_id, version_json)) = version_json_in(files, &path) else {
            continue;
        };
        let score = std::fs::read_to_string(&version_json)
            .map(|text| score_version_json(&text, meta))
            .unwrap_or(-1);
        if best.as_ref().map(|(seen, _, _)| score > *seen).unwrap_or(true) {
            best = Some((score, version_id, version_json));
        }
    }
    best.map(|(_, version_id, version_json)| DetectedLink {
        root: data.to_path_buf(),
        version_id,
        version_json,
    })
}

fn import_folder(
    files: &FileManager,
    db: &Db,
    path: &Path,
    fallback_name: Option<String>,
    name_override: Option<String>,
    mode: ImportMode,
    task: &TaskHandle,
) -> Result<Instance> {
    let (data, meta) = instance_meta_from_dir(files, path);
    let detected_link = (mode == ImportMode::Symlink)
        .then(|| detect_instance_link(files, path, &data, &meta))
        .flatten();
    if !files.is_external_dir(&data) {
        return Err(Error::other("实例文件夹不存在。"));
    }
    let name = name_override
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .or(meta.name)
        .or(fallback_name)
        .unwrap_or_else(|| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "导入的实例".to_string())
        });

    task.stage("copying");
    let instance_id = uuid::Uuid::new_v4().to_string();
    let linked = mode == ImportMode::Symlink;
    let managed = if linked {
        data.clone()
    } else {
        files.paths().new_instance_dir(&name)
    };

    let result = (|| -> Result<Instance> {
        if !linked {
            files.ensure_dir(&managed)?;
            let entries = walk_data(files, &data);
            let total: u64 = entries.iter().map(|(_, size)| *size).sum();
            let mut done = 0u64;
            for (source, size) in &entries {
                if task.token().is_cancelled() {
                    return Err(Error::Cancelled);
                }
                let Some(relative) = source.strip_prefix(&data).ok() else {
                    continue;
                };
                let target = managed.join(relative);
                if let Some(parent) = target.parent() {
                    files.ensure_dir(parent)?;
                }
                files.copy_external_into_sync(source, &target)?;
                done += size;
                task.progress(done, total, done, total);
            }
            for dir in ["mods", "saves", "config", "resourcepacks", "shaderpacks"] {
                files.ensure_dir(&managed.join(dir))?;
            }
            copy_version_metadata(files, &data, &managed, &meta.version_id)?;
        }

        let game_dir = managed.clone();
        let version_id = if meta.version_id.is_empty() {
            detected_link
                .as_ref()
                .and_then(|link| link.version_json.file_stem())
                .and_then(|stem| stem.to_str())
                .map(str::to_string)
                .unwrap_or_default()
        } else {
            meta.version_id.clone()
        };
        let instance = Instance {
            id: instance_id.clone(),
            name: name.clone(),
            version_id,
            created_at: chrono::Utc::now(),
            min_memory_mb: None,
            max_memory_mb: None,
            java_path: None,
            last_played_at: None,
            playtime_secs: 0,
            dir: game_dir.display().to_string(),
            dir_override: Some(game_dir.display().to_string()),
            logo: None,
            loader: meta.loader.clone(),
            loader_version: meta.loader_version.clone(),
            launch_version_id: detected_link.as_ref().map(|link| link.version_id.clone()),
            pack_provider: None,
            pack_project_id: None,
            pack_version_id: None,
            import_source: Some("drop".to_string()),
            import_source_id: Some(path.display().to_string()),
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
        if let Some(link) = &detected_link {
            let _ = db.set_instance_link(
                &instance.id,
                &crate::db::InstanceLink {
                    root: link.root.to_string_lossy().into_owned(),
                    version_id: link.version_id.clone(),
                    version_json: link.version_json.to_string_lossy().into_owned(),
                },
            );
        }
        let mut extras = files.paths().extra_roots();
        if linked {
            extras.push(managed.clone());
        }
        if let Some(link) = &detected_link {
            extras.push(link.root.clone());
        }
        if linked || detected_link.is_some() {
            files.paths().adopt_extras(extras);
            files.reopen()?;
        }
        Ok(instance)
    })();

    match result {
        Ok(instance) => {
            tracing::info!(instance = %instance_id, source = %path.display(), linked, "dropped instance imported");
            task.stage("done");
            Ok(instance)
        }
        Err(error) => {
            if !linked {
                let _ = files.remove_instance_path(&managed);
            }
            let _ = db.delete_instance(&instance_id);
            Err(error)
        }
    }
}

fn walk_data(files: &FileManager, root: &Path) -> Vec<(PathBuf, u64)> {
    let mut stack = vec![root.to_path_buf()];
    let mut out = Vec::new();
    while let Some(directory) = stack.pop() {
        let Ok(entries) = files.read_external_dir(&directory) else {
            continue;
        };
        for path in entries {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if directory == root && SKIP_DIRS.contains(&name) {
                continue;
            }
            let Ok(meta) = files.external_symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                out.push((path, meta.len()));
            }
        }
    }
    out
}

fn copy_version_metadata(
    files: &FileManager,
    data: &Path,
    managed: &Path,
    version_id: &str,
) -> Result<()> {
    if version_id.is_empty() {
        return Ok(());
    }
    let source = data.join("versions").join(version_id);
    if !files.is_external_dir(&source) {
        return Ok(());
    }
    let target = managed.join("versions").join(version_id);
    files.ensure_dir(&target)?;
    for name in [format!("{version_id}.json"), format!("{version_id}.jar")] {
        let from = source.join(&name);
        if files.is_external_file(&from) {
            files.copy_external_into_sync(&from, target.join(&name))?;
        }
    }
    Ok(())
}

fn extract_zip(files: &FileManager, archive: &Path, staging: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(files.open_external(archive)?)
        .map_err(|error| Error::other(format!("无法读取压缩包：{error}")))?;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|error| Error::other(format!("读取压缩包失败：{error}")))?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        if relative
            .components()
            .next()
            .is_some_and(|part| part.as_os_str() == "__MACOSX")
        {
            continue;
        }
        let destination = staging.join(&relative);
        if entry.is_dir() {
            files.ensure_dir(&destination)?;
            continue;
        }
        if entry.is_symlink() {
            continue;
        }
        let mut output = files.create(&destination)?;
        std::io::copy(&mut entry, &mut output)?;
    }
    Ok(())
}

fn unwrap_root(files: &FileManager, staging: &Path) -> PathBuf {
    let Ok(entries) = files.read_external_dir(staging) else {
        return staging.to_path_buf();
    };
    let dirs: Vec<PathBuf> = entries
        .iter()
        .filter(|path| files.is_external_dir(path))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_none_or(|name| name != "__MACOSX")
        })
        .cloned()
        .collect();
    let has_file = entries.iter().any(|path| files.is_external_file(path));
    if dirs.len() == 1 && !has_file {
        let only = &dirs[0];
        if is_instance_dir(files, only) || files.is_external_dir(only.join("versions")) {
            return only.clone();
        }
    }
    staging.to_path_buf()
}

pub fn clean_temp(cache: &Path) {
    let root = cache.join("tmp").join("drops");
    let packs = cache.join("modpacks");
    std::thread::spawn(move || {
        if let Err(error) = std::fs::remove_dir_all(&root) {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(%error, "清理拖入临时文件失败");
            }
        }
        if let Ok(entries) = std::fs::read_dir(&packs) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("drop-") && name.ends_with(".zip") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    });
}

pub fn materialize_entry(
    files: &FileManager,
    cache: &Path,
    outer: &Path,
    entry: &str,
) -> Result<String> {
    let mut archive = zip::ZipArchive::new(files.open_external(outer)?)
        .map_err(|error| Error::other(format!("打开压缩包失败：{error}")))?;
    let index = find_entry_index(&mut archive, entry)
        .ok_or_else(|| Error::other("压缩包内找不到该文件。"))?;
    let mut item = archive
        .by_index(index)
        .map_err(|error| Error::other(format!("读取压缩包条目失败：{error}")))?;
    let name = Path::new(entry)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && !name.contains(".."))
        .unwrap_or("pack.zip")
        .to_string();
    let dir = cache
        .join("tmp")
        .join("drops")
        .join(uuid::Uuid::new_v4().to_string());
    files.ensure_dir(&dir)?;
    let destination = dir.join(&name);
    let mut output = files.create(&destination)?;
    std::io::copy(&mut item, &mut output)?;
    Ok(destination.display().to_string())
}

pub fn release_temp(cache: &Path, path: &Path) -> Result<()> {
    let root = std::fs::canonicalize(cache.join("tmp").join("drops"))
        .unwrap_or_else(|_| cache.join("tmp").join("drops"));
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !target.starts_with(&root) {
        return Err(Error::other("不是拖入产生的临时文件。"));
    }
    if let Some(parent) = target.parent() {
        if parent.starts_with(&root) {
            let _ = std::fs::remove_dir_all(parent);
        }
    }
    Ok(())
}

pub fn copy_dir(files: &FileManager, source: &Path, target: &Path) -> Result<()> {
    files.ensure_dir(target)?;
    for entry in files.read_external_dir(source)? {
        let Some(name) = entry.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.contains("..") {
            continue;
        }
        let destination = target.join(name);
        if files.is_external_dir(&entry) {
            copy_dir(files, &entry, &destination)?;
        } else if files.is_external_file(&entry) {
            files.copy_external_into_sync(&entry, &destination)?;
        }
    }
    Ok(())
}
