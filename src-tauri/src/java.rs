//! Java 运行时发现

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const MAX_DEPTH: usize = 5;
const KEYWORDS: [&str; 12] = [
    "java", "jdk", "jre", "zulu", "temurin", "adoptium", "corretto", "microsoft", "bellsoft", "graalvm",
    "semeru", "minecraft",
];
const EXCLUDED: [&str; 12] = [
    "node_modules", "assets", "libraries", "mods", "versions", ".git", "javapath", "java8path", "netease",
    ".installing", "target", "cache",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntime {
    pub path: String,
    pub major: u32,
    pub version: String,
    pub architecture: String,
    pub vendor: String,
    #[serde(default)]
    pub manual: bool,
}

fn executable() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

fn javaw() -> &'static str {
    if cfg!(windows) { "javaw.exe" } else { "java" }
}

const VENDORS: [&str; 11] = [
    "Java", "Eclipse Adoptium", "Eclipse Foundation", "Zulu", "Microsoft", "BellSoft",
    "Amazon Corretto", "Semeru", "Semeru Runtimes", "Liberica", "GraalVM",
];

fn program_files_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for key in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(value) = std::env::var_os(key) {
            roots.push(PathBuf::from(value));
        }
    }
    roots
}

fn registry_homes() -> Vec<PathBuf> {
    let mut homes = Vec::new();
    #[cfg(windows)]
    {
        use std::process::Command;
        let keys = [
            r"HKLM\SOFTWARE\JavaSoft\Java Development Kit",
            r"HKLM\SOFTWARE\JavaSoft\Java Runtime Environment",
            r"HKLM\SOFTWARE\JavaSoft\JDK",
            r"HKLM\SOFTWARE\JavaSoft\JRE",
            r"HKLM\SOFTWARE\Eclipse Foundation\JDK",
            r"HKLM\SOFTWARE\Eclipse Adoptium\JDK",
            r"HKLM\SOFTWARE\Eclipse Adoptium\JRE",
            r"HKLM\SOFTWARE\Microsoft\JDK",
            r"HKLM\SOFTWARE\Azul Systems\Zulu",
            r"HKLM\SOFTWARE\BellSoft\Liberica",
            r"HKLM\SOFTWARE\WOW6432Node\JavaSoft\Java Development Kit",
            r"HKLM\SOFTWARE\WOW6432Node\JavaSoft\Java Runtime Environment",
        ];
        for key in keys {
            let output = Command::new("reg")
                .args(["query", key, "/s", "/v", "JavaHome"])
                .output();
            if let Ok(output) = output {
                let text = String::from_utf8_lossy(&output.stdout);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if let Some(rest) = trimmed.strip_prefix("JavaHome") {
                        let value = rest.trim().trim_start_matches("REG_SZ").trim();
                        if Path::new(value).is_absolute() {
                            homes.push(PathBuf::from(value));
                        }
                    }
                }
            }
        }
    }
    homes
}

fn candidate_homes() -> Vec<PathBuf> {
    let mut homes = Vec::new();

    if let Some(home) = std::env::var_os("JAVA_HOME") {
        homes.push(PathBuf::from(home));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for item in std::env::split_paths(&path) {
            if item.file_name().is_some_and(|name| name.eq_ignore_ascii_case("bin")) {
                if let Some(parent) = item.parent() {
                    homes.push(parent.to_path_buf());
                }
            }
        }
    }

    for pf in program_files_roots() {
        for vendor in VENDORS {
            let base = pf.join(vendor);
            if let Ok(entries) = fs::read_dir(&base) {
                for entry in entries.flatten() {
                    if entry.path().is_dir() {
                        homes.push(entry.path());
                    }
                }
            }
        }
    }

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let programs = Path::new(&local).join("Programs");
        if let Ok(entries) = fs::read_dir(&programs) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    homes.push(entry.path());
                }
            }
        }
        let runtime = Path::new(&local).join("Packages");
        if runtime.exists() {
            homes.push(runtime);
        }
    }

    if let Ok(appdata) = std::env::var("APPDATA") {
        let runtime = Path::new(&appdata).join(".minecraft").join("runtime");
        if let Ok(components) = fs::read_dir(&runtime) {
            for component in components.flatten() {
                if let Ok(platforms) = fs::read_dir(component.path()) {
                    for platform in platforms.flatten() {
                        if let Ok(installs) = fs::read_dir(platform.path()) {
                            for install in installs.flatten() {
                                homes.push(install.path().join("bin").parent().unwrap().to_path_buf());
                            }
                        }
                    }
                }
            }
        }
    }

    homes.extend(registry_homes());

    homes.push(PathBuf::from("/usr/lib/jvm"));
    homes.push(PathBuf::from("/usr/java"));
    homes.push(PathBuf::from("/opt/java"));
    homes.push(PathBuf::from("/opt/jdk"));
    homes.push(PathBuf::from("/Library/Java/JavaVirtualMachines"));

    homes
}

fn home_candidates(home: &Path) -> Vec<PathBuf> {
    vec![
        home.to_path_buf(),
        home.join("jre"),
        home.join("Contents").join("Home"),
        home.join("jre.bundle").join("Contents").join("Home"),
    ]
}

fn release_info(home: &Path) -> Option<(String, String, String)> {
    let text = fs::read_to_string(home.join("release")).ok()?;
    let mut version = String::new();
    let mut arch = String::new();
    let mut vendor = String::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim().trim_matches('"');
        match key {
            "JAVA_VERSION" => version = value.to_string(),
            "OS_ARCH" => arch = value.to_string(),
            "IMPLEMENTOR" => vendor = value.to_string(),
            _ => {}
        }
    }
    if version.is_empty() {
        return None;
    }
    Some((version, arch, vendor))
}

fn major_version(value: &str) -> Option<u32> {
    let first = value.split(['-', '+']).next().unwrap_or(value);
    let parts: Vec<&str> = first.split('.').collect();
    let major = parts.first()?.parse::<u32>().ok()?;
    if major == 1 {
        return parts.get(1)?.parse::<u32>().ok();
    }
    Some(major)
}

fn probe(path: &Path) -> Option<JavaRuntime> {
    let home = path.parent()?.parent()?;
    let (version, arch, vendor) = match release_info(home) {
        Some(value) => value,
        None => {
            let output = Command::new(path)
                .arg("-XshowSettings:properties")
                .arg("-version")
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&output.stderr);
            let mut version = String::new();
            let mut arch = String::new();
            for line in text.lines() {
                let value = line.trim();
                if let Some(rest) = value.strip_prefix("java.version = ") {
                    version = rest.trim().to_string();
                }
                if let Some(rest) = value.strip_prefix("os.arch = ") {
                    arch = rest.trim().to_string();
                }
            }
            (version, arch, String::new())
        }
    };
    let major = major_version(&version)?;
    let architecture = match arch.to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" => "x64".to_string(),
        "x86" | "i386" => "x86".to_string(),
        "aarch64" | "arm64" => "arm64".to_string(),
        value if value.is_empty() => "未知".to_string(),
        value => value.to_string(),
    };
    let vendor = vendor
        .trim_matches('"')
        .split_whitespace()
        .next()
        .unwrap_or("Unknown")
        .to_string();
    let javaw_path = home.join("bin").join(javaw());
    let final_path = if javaw_path.is_file() { javaw_path } else { path.to_path_buf() };
    Some(JavaRuntime {
        path: final_path.to_string_lossy().into_owned(),
        major,
        version,
        architecture,
        vendor,
        manual: false,
    })
}

fn walk(root: &Path, found: &mut HashSet<PathBuf>, visited: &mut HashSet<PathBuf>, depth: usize) {
    if depth > MAX_DEPTH || visited.len() > 10000 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if EXCLUDED.iter().any(|item| name.contains(item)) {
            continue;
        }
        if path.is_file() {
            if name == executable() {
                found.insert(path.clone());
            }
            continue;
        }
        if !path.is_dir() || !visited.insert(path.clone()) {
            continue;
        }
        let named = KEYWORDS.iter().any(|item| name.contains(item));
        if named || depth == 0 {
            walk(&path, found, visited, depth + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn major_from_legacy() {
        assert_eq!(major_version("1.8.0_402"), Some(8));
        assert_eq!(major_version("17.0.21"), Some(17));
        assert_eq!(major_version("21.0.5+11"), Some(21));
    }

    #[test]
    fn find_local_java() {
        let list = discover(false);
        assert!(!list.is_empty(), "应能发现本机 Java");
        assert!(list.iter().all(|item| item.major >= 8));
        let majors: Vec<u32> = list.iter().map(|item| item.major).collect();
        assert!(majors.contains(&25), "应能发现 Java 25 当前：{majors:?}");
    }
}

/// 扫描 Java 运行时
pub fn discover(deep: bool) -> Vec<JavaRuntime> {
    let mut found = HashSet::new();

    for home in candidate_homes() {
        for candidate in home_candidates(&home) {
            let exe = candidate.join("bin").join(executable());
            if exe.is_file() {
                found.insert(exe);
            }
        }
    }

    if deep {
        let mut visited = HashSet::new();
        for root in candidate_homes() {
            walk(&root, &mut found, &mut visited, 0);
        }
    }

    let mut list: Vec<JavaRuntime> = found.iter().filter_map(|path| probe(path)).collect();
    list.sort_by(|a, b| b.major.cmp(&a.major).then(a.path.cmp(&b.path)));
    list.dedup_by(|a, b| a.path == b.path);
    list
}

/// 手动添加 Java
pub fn add(path: &str) -> Result<JavaRuntime, String> {
    let candidate = PathBuf::from(path);
    let executable_path = if candidate.file_name().is_some_and(|name| name == executable()) {
        candidate
    } else {
        candidate.join("bin").join(executable())
    };
    if !executable_path.is_file() {
        return Err("找不到 Java 可执行文件".to_string());
    }
    probe(&executable_path).ok_or_else(|| "无法读取 Java 版本".to_string())
}

/// 测试 Java 是否可用
pub fn validate(path: &str) -> Result<u32, String> {
    let candidate = PathBuf::from(path);
    if !candidate.is_file() {
        return Err("Java 文件不存在".to_string());
    }
    let output = Command::new(&candidate)
        .arg("-version")
        .output()
        .map_err(|e| format!("无法启动 Java：{e}"))?;
    let text = String::from_utf8_lossy(&output.stderr);
    major_version(&text).ok_or_else(|| "无法解析 Java 版本".to_string())
}
