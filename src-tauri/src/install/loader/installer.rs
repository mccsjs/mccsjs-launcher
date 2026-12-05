//! 安装器共用逻辑

use crate::install::manifest::{Library, VersionDetails};
use crate::install::download::DownloadTask;
use crate::model::DownloadSources;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::ZipArchive;

#[derive(Deserialize)]
struct MavenMetadata {
    versioning: Versioning,
}

#[derive(Deserialize)]
struct Versioning {
    versions: Versions,
}

#[derive(Deserialize)]
struct Versions {
    #[serde(rename = "version", default)]
    list: Vec<String>,
}

fn canonical_url(url: &str) -> String {
    if let Some(tail) = url.strip_prefix("https://maven.neoforged.net/releases/") {
        return format!("https://neoforged.forgecdn.net/releases/{tail}");
    }
    url.to_string()
}

pub fn fetch_text(url: &str) -> Result<String, String> {
    let response = futures_executor::block_on(async {
        crate::download_source::get(
            crate::download_source::candidates(url, "auto", "loader"),
            &[],
            &[],
        )
        .await
    })?;
    let bytes = futures_executor::block_on(async {
        response
            .bytes()
            .await
            .map_err(|e| format!("读取失败：{e}"))
    })?;
    String::from_utf8(bytes.to_vec()).map_err(|e| format!("内容无法解析：{e}"))
}

pub async fn fetch_json(url: &str) -> Result<serde_json::Value, String> {
    let response = crate::download_source::get(
        crate::download_source::candidates(url, "auto", "loader"),
        &[],
        &[],
    )
    .await?;
    response
        .json()
        .await
        .map_err(|e| format!("加载器元数据无法解析：{e}"))
}

pub fn parse_versions(text: &str) -> Result<Vec<String>, String> {
    let meta: MavenMetadata =
        quick_xml::de::from_str(text).map_err(|e| format!("元数据无法解析：{e}"))?;
    Ok(meta.versioning.versions.list)
}

pub fn stable(value: &str) -> bool {
    !value.contains('-') && !value.contains('+')
}

pub fn maven_path(name: &str) -> Option<String> {
    let name = name.split('@').next().unwrap_or(name);
    let parts: Vec<&str> = name.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let file = if parts.len() >= 4 {
        format!("{artifact}-{version}-{}.jar", parts[3])
    } else {
        format!("{artifact}-{version}.jar")
    };
    Some(format!("{group}/{artifact}/{version}/{file}"))
}

#[derive(Clone, Deserialize)]
pub struct Processor {
    pub jar: String,
    #[serde(default)]
    pub classpath: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub sides: Vec<String>,
    #[serde(default)]
    pub outputs: HashMap<String, String>,
}

#[derive(Clone, Deserialize)]
pub struct DataValue {
    #[serde(default)]
    pub client: String,
}

#[derive(Clone, Deserialize)]
pub struct LibraryArtifact {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<LibraryArtifact>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum LibraryRef {
    Simple(String),
    Detailed {
        name: String,
        #[serde(default)]
        downloads: Option<LibraryDownloads>,
    },
}

impl LibraryRef {
    pub fn name(&self) -> &str {
        match self {
            LibraryRef::Simple(value) => value,
            LibraryRef::Detailed { name, .. } => name,
        }
    }

    pub fn artifact(&self) -> Option<&LibraryArtifact> {
        match self {
            LibraryRef::Simple(_) => None,
            LibraryRef::Detailed { downloads, .. } => {
                downloads.as_ref().and_then(|value| value.artifact.as_ref())
            }
        }
    }
}

#[derive(Clone, Deserialize)]
pub struct InstallProfile {
    #[serde(default)]
    pub json: String,
    #[serde(default)]
    pub libraries: Vec<LibraryRef>,
    #[serde(default)]
    pub processors: Vec<Processor>,
    #[serde(default)]
    pub data: HashMap<String, DataValue>,
    #[serde(default)]
    pub version_info: Option<serde_json::Value>,
}

fn extract_entry<R: Read + std::io::Seek>(archive: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>, String> {
    let mut file = archive
        .by_name(name)
        .map_err(|_| format!("安装器缺少 {name}"))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|e| format!("读取安装器条目失败：{e}"))?;
    Ok(bytes)
}

pub fn extract_maven(archive: &mut ZipArchive<Cursor<Vec<u8>>>, libraries_root: &Path) -> Result<(), String> {
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    for name in names {
        if !name.starts_with("maven/") || !name.ends_with(".jar") {
            continue;
        }
        let relative = &name["maven/".len()..];
        if relative.contains("..") || relative.starts_with('/') {
            continue;
        }
        let target = libraries_root.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("无法创建库目录：{e}"))?;
        }
        let mut file = archive
            .by_name(&name)
            .map_err(|e| format!("读取库条目失败：{e}"))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|e| format!("读取库内容失败：{e}"))?;
        std::fs::write(&target, bytes).map_err(|e| format!("无法保存库文件：{e}"))?;
    }
    Ok(())
}

pub fn main_class(jar: &Path) -> Result<String, String> {
    let file = std::fs::File::open(jar).map_err(|e| format!("无法打开处理器 JAR：{e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("处理器 JAR 无法读取：{e}"))?;
    let bytes = extract_entry(&mut archive, "META-INF/MANIFEST.MF")?;
    let text = String::from_utf8_lossy(&bytes);
    let mut result = String::new();
    for line in text.lines() {
        if line.starts_with(' ') {
            result.push_str(line.trim_start());
        } else if let Some(value) = line.strip_prefix("Main-Class:") {
            result = value.trim().to_string();
        }
    }
    if result.is_empty() {
        Err("处理器 JAR 缺少主类".to_string())
    } else {
        Ok(result)
    }
}

pub fn find_java() -> Result<PathBuf, String> {
    if let Ok(path) = std::env::var("JAVA_HOME") {
        let candidate = Path::new(&path).join("bin").join("java.exe");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Ok(PathBuf::from("java"))
}

pub fn resolve_data(
    value: &str,
    data: &HashMap<String, String>,
    libraries_root: &Path,
    work_dir: &Path,
    installer: &Path,
    root: &Path,
    game_jar: &Path,
    game_version: &str,
    side: &str,
) -> Result<String, String> {
    let trimmed = value.trim();
    if let Some(inner) = trimmed.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return Ok(inner.to_string());
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        let name = &trimmed[1..trimmed.len() - 1];
        let relative = maven_path(name).ok_or_else(|| format!("依赖坐标无效：{name}"))?;
        return Ok(libraries_root.join(relative).to_string_lossy().into_owned());
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        let key = &trimmed[1..trimmed.len() - 1];
        let builtin = match key {
            "SIDE" => Some(side.to_string()),
            "MINECRAFT_JAR" => Some(game_jar.to_string_lossy().into_owned()),
            "MINECRAFT_VERSION" => Some(game_version.to_string()),
            "INSTALLER" => Some(installer.to_string_lossy().into_owned()),
            "LIBRARY_DIR" => Some(libraries_root.to_string_lossy().into_owned()),
            "ROOT" => Some(root.to_string_lossy().into_owned()),
            _ => None,
        };
        if let Some(value) = builtin {
            return Ok(value);
        }
        return data
            .get(key)
            .cloned()
            .ok_or_else(|| format!("未知的数据占位符：{key}"));
    }
    let target = work_dir.join("data").join(trimmed.trim_start_matches('/'));
    if target.is_file() {
        return Ok(target.to_string_lossy().into_owned());
    }
    Ok(trimmed.to_string())
}

pub fn parse_args(
    args: &[String],
    data: &HashMap<String, String>,
    libraries_root: &Path,
    work_dir: &Path,
    installer: &Path,
    root: &Path,
    game_jar: &Path,
    game_version: &str,
    side: &str,
) -> Result<Vec<String>, String> {
    let mut result = Vec::new();
    for arg in args {
        let mut current = String::new();
        let chars: Vec<char> = arg.chars().collect();
        let mut index = 0;
        while index < chars.len() {
            match chars[index] {
                '\\' => {
                    index += 1;
                    if index >= chars.len() {
                        return Err("参数转义不完整".to_string());
                    }
                    current.push(chars[index]);
                }
                '[' | '{' => {
                    let close = if chars[index] == '[' { ']' } else { '}' };
                    let mut end = index + 1;
                    while end < chars.len() && chars[end] != close {
                        end += 1;
                    }
                    if end >= chars.len() {
                        return Err("参数占位符未闭合".to_string());
                    }
                    let token: String = chars[index..=end].iter().collect();
                    let value = resolve_data(
                        &token,
                        data,
                        libraries_root,
                        work_dir,
                        installer,
                        root,
                        game_jar,
                        game_version,
                        side,
                    )?;
                    current.push_str(&value);
                    index = end + 1;
                }
                other => {
                    current.push(other);
                    index += 1;
                }
            }
        }
        result.push(current);
    }
    Ok(result)
}

pub fn sha1_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, &bytes);
    Some(
        digest
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

pub fn run_processors(
    profile: &InstallProfile,
    data: &HashMap<String, String>,
    libraries_root: &Path,
    work_dir: &Path,
    installer: &Path,
    root: &Path,
    game_jar: &Path,
    game_version: &str,
) -> Result<(), String> {
    let java = find_java()?;
    for (index, processor) in profile.processors.iter().enumerate() {
        if !processor.sides.is_empty() && !processor.sides.iter().any(|side| side == "client") {
            continue;
        }
        let jar_relative = maven_path(&processor.jar)
            .ok_or_else(|| format!("处理器坐标无效：{}", processor.jar))?;
        let jar = libraries_root.join(&jar_relative);
        if !jar.is_file() {
            return Err(format!("缺少处理器 JAR：{}", processor.jar));
        }
        let mut classpath = vec![jar.clone()];
        for item in &processor.classpath {
            let relative = maven_path(item).ok_or_else(|| format!("处理器依赖无效：{item}"))?;
            let path = libraries_root.join(relative);
            if !path.is_file() {
                return Err(format!("缺少处理器依赖：{item}"));
            }
            classpath.push(path);
        }
        let joined = std::env::join_paths(classpath)
            .map_err(|e| format!("处理器类路径无效：{e}"))?;
        let args = parse_args(
            &processor.args,
            data,
            libraries_root,
            work_dir,
            installer,
            root,
            game_jar,
            game_version,
            "client",
        )?;
        let main = main_class(&jar)?;
        let output = Command::new(&java)
            .arg("-cp")
            .arg(joined)
            .arg(main)
            .args(&args)
            .current_dir(work_dir)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("无法启动处理器：{e}"))?;
        if !output.status.success() {
            let tail = String::from_utf8_lossy(&output.stderr)
                .lines()
                .rev()
                .take(20)
                .collect::<Vec<_>>()
                .join("\n");
            let code = output.status.code().unwrap_or(-1);
            return Err(format!("处理器 {index} 失败 退出码 {code}\n{tail}"));
        }
        for (path, expected) in &processor.outputs {
            let expanded = parse_args(
                &[path.clone()],
                data,
                libraries_root,
                work_dir,
                installer,
                root,
                game_jar,
                game_version,
                "client",
            )?;
            let target = PathBuf::from(&expanded[0]);
            if !target.is_file() {
                return Err(format!("处理器产物缺失：{}", target.display()));
            }
            let actual = sha1_file(&target).unwrap_or_default();
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                return Err(format!("处理器产物校验失败：{}", target.display()));
            }
        }
    }
    Ok(())
}

pub fn merge_version(base: &VersionDetails, partial: &serde_json::Value, id: &str) -> Result<VersionDetails, String> {
    let mut merged = base.clone();
    merged.id = id.to_string();
    if let Some(value) = partial.get("mainClass").and_then(|v| v.as_str()) {
        merged.main_class = Some(value.to_string());
    }
    if let Some(value) = partial.get("type").and_then(|v| v.as_str()) {
        merged.kind = value.to_string();
    }
    if let Some(value) = partial.get("inheritsFrom").and_then(|v| v.as_str()) {
        merged.asset_index = merged.asset_index.clone();
        let _ = value;
    }
    if let Some(list) = partial.get("libraries").and_then(|v| v.as_array()) {
        for value in list {
            let Ok(item) = serde_json::from_value::<Library>(value.clone()) else { continue };
            if merged.libraries.iter().any(|existing| existing.name == item.name) {
                continue;
            }
            merged.libraries.push(item);
        }
    }
    if let Some(arguments) = partial.get("arguments") {
        if let Ok(value) = serde_json::to_value(&merged) {
            let mut map = value.as_object().cloned().unwrap_or_default();
            map.insert("arguments".to_string(), arguments.clone());
            merged = serde_json::from_value(serde_json::Value::Object(map))
                .map_err(|e| format!("版本参数合并失败：{e}"))?;
        }
    }
    Ok(merged)
}

pub fn download_installer(url: &str, path: &Path, sources: &DownloadSources) -> Result<Vec<u8>, String> {
    let task = DownloadTask {
        urls: crate::download_source::file(url, sources),
        path: path.to_path_buf(),
        sha1: None,
        size: None,
    };
    futures_executor::block_on(async {
        crate::install::download::download_file(task).await?;
        std::fs::read(path).map_err(|e| format!("无法读取安装器：{e}"))
    })
}


fn maven_root(group: &str) -> &'static str {
    if group.starts_with("net.neoforged") {
        "https://neoforged.forgecdn.net/releases"
    } else if group.starts_with("net.minecraftforge") || group.starts_with("cpw.mods") {
        "https://maven.minecraftforge.net"
    } else if group.starts_with("net.fabricmc") {
        "https://maven.fabricmc.net"
    } else if group.starts_with("org.quiltmc") {
        "https://maven.quiltmc.org/repository/release"
    } else {
        "https://libraries.minecraft.net"
    }
}

fn library_url(name: &str) -> Option<String> {
    let relative = maven_path(name)?;
    let group = name.split(':').next().unwrap_or("");
    Some(format!("{}/{}", maven_root(group), relative))
}

/// 从安装器地址安装
pub fn install_from_url(
    installer_name: &str,
    installer_url: &str,
    game_version: &str,
    game_directory: &Path,
    sources: &DownloadSources,
) -> Result<String, String> {
    let work_dir = game_directory.join(".install-work").join(installer_name);
    std::fs::create_dir_all(&work_dir).map_err(|e| format!("无法创建工作目录：{e}"))?;
    let installer_path = work_dir.join(installer_name);
    let bytes = download_installer(installer_url, &installer_path, sources)?;

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("安装器 JAR 无法读取：{e}"))?;
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    let profile_name = names
        .iter()
        .find(|name| name.ends_with("install_profile.json"))
        .cloned()
        .ok_or_else(|| "安装器缺少 install_profile.json".to_string())?;
    let profile_bytes = extract_entry(&mut archive, &profile_name)?;
    let profile: InstallProfile = serde_json::from_slice(&profile_bytes)
        .map_err(|e| format!("安装配置无法解析：{e}"))?;

    let libraries_root = game_directory.join("libraries");
    std::fs::create_dir_all(&libraries_root)
        .map_err(|e| format!("无法创建库目录：{e}"))?;
    extract_maven(&mut archive, &libraries_root)?;

    let data_dir = work_dir.join("data");
    std::fs::create_dir_all(&data_dir).map_err(|e| format!("无法创建数据目录：{e}"))?;
    for value in profile.data.values() {
        let entry = value.client.trim();
        if entry.starts_with('[') || entry.starts_with('\'') {
            continue;
        }
        let clean = entry.trim_start_matches('/');
        if !names.iter().any(|name| name == clean) {
            continue;
        }
        let data = extract_entry(&mut archive, clean)?;
        let target = data_dir.join(clean);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("无法创建数据目录：{e}"))?;
        }
        std::fs::write(&target, data).map_err(|e| format!("无法保存数据文件：{e}"))?;
    }

    let json_name = profile.json.trim_start_matches('/');
    let partial_bytes = if json_name.is_empty() {
        serde_json::to_vec(&profile.version_info.clone().unwrap_or(serde_json::Value::Null))
            .map_err(|e| format!("版本信息无法编码：{e}"))?
    } else {
        extract_entry(&mut archive, json_name)?
    };
    let partial: serde_json::Value = serde_json::from_slice(&partial_bytes)
        .map_err(|e| format!("内嵌版本信息无法解析：{e}"))?;
    drop(archive);

    let version_id = partial
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or(installer_name)
        .to_string();

    for library in &profile.libraries {
        let name = library.name();
        let relative = library
            .artifact()
            .and_then(|artifact| artifact.path.clone())
            .or_else(|| maven_path(name))
            .ok_or_else(|| format!("库坐标无效：{name}"))?;
        let target = libraries_root.join(&relative);
        if target.is_file() {
            continue;
        }
        let declared = library
            .artifact()
            .and_then(|artifact| artifact.url.clone())
            .filter(|url| !url.is_empty())
            .map(|url| canonical_url(&url));
        let url = declared
            .map(|value| crate::download_source::file(&value, sources))
            .unwrap_or_else(|| crate::download_source::file(&library_url(name).unwrap_or_default(), sources));
        let task = DownloadTask {
            urls: url,
            path: target,
            sha1: library.artifact().and_then(|artifact| artifact.sha1.clone()),
            size: library.artifact().and_then(|artifact| artifact.size),
        };
        futures_executor::block_on(crate::install::download::download_file(task))?;
    }

    let mut data = HashMap::new();
    for (key, value) in &profile.data {
        let entry = value.client.trim();
        if entry.starts_with('[') {
            if let Some(relative) = maven_path(entry.trim_matches(&['[', ']'][..])) {
                data.insert(key.clone(), libraries_root.join(relative).to_string_lossy().into_owned());
            }
        } else if let Some(inner) = entry.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
            data.insert(key.clone(), inner.to_string());
        } else {
            let target = data_dir.join(entry.trim_start_matches('/'));
            data.insert(key.clone(), target.to_string_lossy().into_owned());
        }
    }

    let base_path = game_directory
        .join("versions")
        .join(game_version)
        .join(format!("{game_version}.json"));
    let base_bytes = std::fs::read(&base_path)
        .map_err(|e| format!("找不到原版版本信息：{e}"))?;
    let base: VersionDetails = serde_json::from_slice(&base_bytes)
        .map_err(|e| format!("原版版本信息无法解析：{e}"))?;
    let game_jar = game_directory
        .join("versions")
        .join(game_version)
        .join(format!("{game_version}.jar"));

    run_processors(
        &profile,
        &data,
        &libraries_root,
        &work_dir,
        &installer_path,
        game_directory,
        &game_jar,
        game_version,
    )?;

    let merged = merge_version(&base, &partial, &version_id)?;
    let version_root = game_directory.join("versions").join(&version_id);
    std::fs::create_dir_all(&version_root).map_err(|e| format!("无法创建版本目录：{e}"))?;
    let bytes = serde_json::to_vec_pretty(&merged)
        .map_err(|e| format!("版本信息无法保存：{e}"))?;
    std::fs::write(version_root.join(format!("{version_id}.json")), bytes)
        .map_err(|e| format!("无法保存版本信息：{e}"))?;

    let _ = std::fs::remove_dir_all(&work_dir);
    Ok(version_id)
}
