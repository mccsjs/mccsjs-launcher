use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use serde::{Deserialize, Serialize};

use crate::{error::{Error, Result}, network::NetworkManager, paths::Paths};

const TERRACOTTA_VERSION: &str = "0.4.2";
const TERRACOTTA_PLATFORM: &str = "windows-x86_64";

// 国内可达性优先：Gitee → GitHub 镜像代理 → 官方 Releases 兜底
const DOWNLOAD_URLS: &[&str] = &[
    "https://gitee.com/burningtnt/Terracotta/releases/download/v{version}/terracotta-{version}-{platform}-pkg.tar.gz",
    "https://ghfast.top/https://github.com/burningtnt/Terracotta/releases/download/v{version}/terracotta-{version}-{platform}-pkg.tar.gz",
    "https://gh-proxy.com/https://github.com/burningtnt/Terracotta/releases/download/v{version}/terracotta-{version}-{platform}-pkg.tar.gz",
    "https://github.com/burningtnt/Terracotta/releases/download/v{version}/terracotta-{version}-{platform}-pkg.tar.gz",
];

const NODE_LIST_URL: &str = "https://terracotta.glavo.site/nodes";
const EXE_NAMES: &[&str] = &["Terracotta.exe", "terracotta.exe"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MultiplayerPhase {
    Idle,
    HostScanning,
    HostStarting,
    HostReady,
    GuestConnecting,
    GuestEntering,
    GuestReady,
    Failed,
}

/// 房间成员。陶瓦 0.4.x 的 profiles 元素，0.3.x 只有名字。
#[derive(Debug, Clone, Serialize)]
pub struct MultiplayerProfile {
    /// 陶瓦给的身份：HOST（房主）/ GUEST（房客）/ LOCAL（自己），未知为 None
    pub kind: Option<String>,
    pub machine_id: Option<String>,
    pub name: String,
    pub vendor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MultiplayerSnapshot {
    pub phase: MultiplayerPhase,
    pub room: Option<String>,
    pub address: Option<String>,
    /// 房间成员，只有 host-ok / guest-ok 才有值
    pub profiles: Option<Vec<MultiplayerProfile>>,
    /// 陶瓦的状态事件序号，用来判断成员是否变化过
    pub index: Option<u32>,
    pub error: Option<String>,
}

impl Default for MultiplayerSnapshot {
    fn default() -> Self {
        Self {
            phase: MultiplayerPhase::Idle,
            room: None,
            address: None,
            profiles: None,
            index: None,
            error: None,
        }
    }
}

fn phase_from_state(value: &str) -> MultiplayerPhase {
    match value {
        "host-scanning" => MultiplayerPhase::HostScanning,
        "host-starting" => MultiplayerPhase::HostStarting,
        "host-ok" => MultiplayerPhase::HostReady,
        "guest-connecting" => MultiplayerPhase::GuestConnecting,
        "guest-starting" => MultiplayerPhase::GuestEntering,
        "guest-ok" => MultiplayerPhase::GuestReady,
        "exception" => MultiplayerPhase::Failed,
        _ => MultiplayerPhase::Idle,
    }
}

fn error_from_type(value: &str) -> String {
    match value {
        "0" => "无法连接房主（P2P 打洞失败）".to_string(),
        "1" => "与房主的连接被重置".to_string(),
        "2" => "联机核心（客户端侧）异常退出".to_string(),
        "3" => "联机核心（房主侧）异常退出".to_string(),
        "4" => "与服务器的连接被重置".to_string(),
        "5" => "联机服务端响应无效".to_string(),
        other => format!("联机异常（{other}）"),
    }
}

pub fn core_dir(paths: &Paths) -> PathBuf {
    paths.root.join("terracotta").join("core")
}

pub fn run_dir(paths: &Paths) -> PathBuf {
    paths.root.join("terracotta").join("run")
}

pub fn installed(paths: &Paths) -> bool {
    std::fs::read_to_string(core_dir(paths).join("version.txt"))
            .map(|text| text.trim() == TERRACOTTA_VERSION)
            .unwrap_or(false)
}

/// 下载并解压陶瓦联机核心，返回可执行文件路径
pub async fn install(client: &NetworkManager, paths: &Paths) -> Result<PathBuf> {
    if let Some(exe) = find(paths) {
        return Ok(exe);
    }
    let dir = core_dir(paths);
    std::fs::create_dir_all(&dir)?;
    let archive_name = format!(
        "terracotta-{}-{}.tar.gz",
        TERRACOTTA_VERSION, TERRACOTTA_PLATFORM
    );
    let archive = dir.join(&archive_name);

    let mut last_error = None;
    for template in DOWNLOAD_URLS {
        let url = template
            .replace("{version}", TERRACOTTA_VERSION)
            .replace("{platform}", TERRACOTTA_PLATFORM);
        match client.get(&url).send().await {
            Ok(response) if response.status().is_success() => {
                let bytes = response.bytes().await?;
                if !is_tar_gz(&bytes) {
                    last_error = Some(Error::other("下载内容不是有效的压缩包（可能是登录页）"));
                    continue;
                }
                std::fs::write(&archive, &bytes)?;
                last_error = None;
                break;
            }
            Ok(response) => {
                last_error = Some(Error::other(format!("HTTP {}", response.status())));
            }
            Err(error) => {
                last_error = Some(Error::other(error.to_string()));
            }
        }
    }
    if let Some(error) = last_error {
        return Err(error);
    }
    extract_tar_gz(&archive, &dir)?;
    std::fs::write(dir.join("version.txt"), TERRACOTTA_VERSION)?;
    let executable = flatten_package(&dir).ok_or_else(|| Error::other("解压完成但未找到可执行文件"))?;
    Ok(executable)
}

/// 在核心目录及子目录中查找可执行文件
fn find(paths: &Paths) -> Option<PathBuf> {
    let dir = core_dir(paths);
    for name in EXE_NAMES {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// 若解压到了子目录或文件名带版本号，统一重命名为 Terracotta.exe
fn flatten_package(dir: &Path) -> Option<PathBuf> {
    for name in EXE_NAMES {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    // 递归查找任意 .exe
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    let mut found: Option<PathBuf> = None;
    'outer: while let Some(cur) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&cur) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                    found = Some(path);
                    break 'outer;
                }
            }
        }
    }
    let exe = found?;
    // 子目录内容提升到根目录
    if let Some(src) = exe.parent().map(|p| p.to_path_buf()) {
        if src != dir {
            if let Ok(entries) = std::fs::read_dir(&src) {
                for entry in entries.flatten() {
                    let from = entry.path();
                    let to = dir.join(entry.file_name());
                    let _ = std::fs::remove_file(&to);
                    let _ = std::fs::rename(&from, &to);
                }
            }
            let _ = std::fs::remove_dir_all(&src);
        }
    }
    let target = dir.join("Terracotta.exe");
    if !target.is_file() && target != exe {
        let _ = std::fs::rename(&exe, &target).or_else(|_| {
            let _ = std::fs::copy(&exe, &target);
            Ok::<(), std::io::Error>(())
        });
    }
    target.is_file().then_some(target)
}

/// 访问 127.0.0.1 的专用客户端：不继承代理设置。
/// 陶瓦监听本地回环，带系统代理（Clash）的请求会被代理接管返回错误页。
fn local_http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

fn snippet(text: &str) -> String {
    let s: String = text.trim().chars().take(120).collect();
    if s.is_empty() {
        "<空响应>".to_string()
    } else {
        s
    }
}

/// 陶瓦 0.3.x 的 profiles 元素是纯字符串，0.4.x 换成了对象，两种都得能解析。
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ProfileEntry {
    Detailed(ProfileInfo),
    Plain(String),
}

#[derive(Debug, Deserialize)]
struct ProfileInfo {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    machine_id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    vendor: Option<String>,
}

impl ProfileEntry {
    /// 统一成成员结构：0.4.x 带全字段，0.3.x 只有名字，其余留空。
    fn into_profile(self) -> MultiplayerProfile {
        match self {
            ProfileEntry::Detailed(info) => MultiplayerProfile {
                // 陶瓦给的是大写，这里再兜一层，避免小写值让前端认不出身份
                kind: info
                    .kind
                    .map(|kind| kind.trim().to_ascii_uppercase())
                    .filter(|kind| !kind.is_empty()),
                machine_id: info.machine_id,
                name: info.name,
                vendor: info.vendor,
            },
            ProfileEntry::Plain(name) => MultiplayerProfile {
                kind: None,
                machine_id: None,
                name,
                vendor: None,
            },
        }
    }
}

#[derive(Debug, Deserialize)]
struct StateResponse {
    #[serde(default)]
    state: String,
    #[serde(default)]
    room: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    index: Option<u32>,
    #[serde(default)]
    profiles: Option<Vec<ProfileEntry>>,
    #[serde(default)]
    #[serde(rename = "type")]
    error_type: Option<String>,
}

/// 向陶瓦本地服务发送 GET 并解析 JSON（带 HTML/空响应容错）
pub async fn fetch_state(_client: &NetworkManager, port: u16) -> Result<MultiplayerSnapshot> {
    let response = local_http()
        .get(format!("http://127.0.0.1:{port}/state/"))
        .send()
        .await
        .map_err(|e| Error::other(format!("请求陶瓦联机失败: {e}")))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| Error::other(format!("读取陶瓦联机响应失败: {e}")))?;
    if !status.is_success() {
        // 陶瓦用 Rocket，错误页是整页 HTML
        if text.trim_start().starts_with('<') {
            return Err(Error::other(format!(
                "陶瓦联机拒绝了这次操作（HTTP {}）：通常是当前状态不允许，比如还在房里就点加入",
                status.as_u16()
            )));
        }
        return Err(Error::other(format!(
            "陶瓦联机返回 HTTP {}: {}",
            status.as_u16(),
            snippet(&text)
        )));
    }
    // 空闲时可能返回空响应体，视为 null
    if text.trim().is_empty() {
        return Ok(MultiplayerSnapshot::default());
    }
    let body: StateResponse = match serde_json::from_str(&text) {
        Ok(body) => body,
        Err(error) => {
            // 陶瓦各版本字段类型会变（比如 0.4.x 的 profiles 变成了对象数组），
            // 解析失败不能当成联机失败：房间可能已经建好了，只是我们读不懂全部字段。
            tracing::warn!(
                error = %error,
                snippet = %snippet(&text),
                "解析陶瓦联机响应失败，退化为宽松解析"
            );
            tracing::debug!(body = %text, "陶瓦联机原始响应");
            return Ok(lenient_snapshot(&text));
        }
    };
    Ok(MultiplayerSnapshot {
        phase: phase_from_state(&body.state),
        room: body.room,
        address: body.url,
        profiles: body
            .profiles
            .map(|profiles| profiles.into_iter().map(ProfileEntry::into_profile).collect()),
        index: body.index,
        error: body.error_type.as_deref().map(error_from_type),
    })
}

/// 完整解析失败时的兜底：只从原始 JSON 里挑出 state / room / type，
/// 保证房间建好后邀请码仍然能显示在界面上。
fn lenient_snapshot(text: &str) -> MultiplayerSnapshot {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return MultiplayerSnapshot::default();
    };
    let field = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_string);
    MultiplayerSnapshot {
        phase: phase_from_state(field("state").as_deref().unwrap_or_default()),
        room: field("room"),
        address: field("url"),
        profiles: None,
        index: value
            .get("index")
            .and_then(serde_json::Value::as_u64)
            .and_then(|index| u32::try_from(index).ok()),
        error: field("type").as_deref().map(error_from_type),
    }
}

/// 建房前若在 guest 状态先退出（陶瓦状态机不允许房里再进房）
pub async fn idle(_client: &NetworkManager, port: u16) {
    let _ = local_http()
        .get(format!("http://127.0.0.1:{port}/state/ide"))
        .send()
        .await;
    tokio::time::sleep(Duration::from_millis(250)).await;
}

static NODE_CACHE: std::sync::OnceLock<Mutex<Option<Vec<String>>>> =
    std::sync::OnceLock::new();

pub async fn fetch_nodes(client: &NetworkManager, _region: &str) -> Result<Vec<String>> {
    if let Some(cache) = NODE_CACHE.get() {
        if let Ok(guard) = cache.lock() {
            if let Some(nodes) = guard.as_ref() {
                return Ok(nodes.clone());
            }
        }
    }
    let response = client.get(NODE_LIST_URL).send().await?;
    if !response.status().is_success() {
        return Ok(Vec::new());
    }
    let values: Vec<serde_json::Value> = response.json().await?;
    let mut nodes = Vec::new();
    for value in values {
        if let Some(url) = value.get("url").and_then(|u| u.as_str()) {
            nodes.push(url.to_string());
        }
    }
    if let Some(cache) = NODE_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            *guard = Some(nodes.clone());
        }
    }
    Ok(nodes)
}

pub fn start(
    executable: &Path,
    run_dir: &Path,
    port_file: &Path,
) -> Result<std::process::Child> {
    std::fs::create_dir_all(run_dir)?;
    let _ = std::fs::remove_file(port_file);
    let mut command = Command::new(executable);
    command
        .current_dir(run_dir)
        .arg("--hmcl")
        .arg(port_file);
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command.stdout(std::process::Stdio::null());
    command.stderr(std::process::Stdio::null());
    let child = command.spawn()?;
    Ok(child)
}

pub async fn wait_port(port_file: &Path, timeout: Duration) -> Result<u16> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Ok(content) = tokio::fs::read_to_string(port_file).await {
            if let Ok(pf) = serde_json::from_str::<PortFile>(&content) {
                if pf.port != 0 {
                    return Ok(pf.port);
                }
            }
        }
        if std::time::Instant::now() > deadline {
            return Err(Error::other("联机核心启动超时，未获取到本地端口"));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[derive(Debug, Deserialize)]
struct PortFile {
    port: u16,
}

fn is_tar_gz(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1f, 0x8b])
}

fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<()> {
    let bytes = std::fs::read(archive)?;
    let mut gz = flate2::read::GzDecoder::new(&bytes[..]);
    let mut tar = tar::Archive::new(&mut gz);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        if let Some(name) = file_name {
            if name.contains('.') {
                let mut buffer = Vec::new();
                use std::io::Read;
                entry.read_to_end(&mut buffer)?;
                let destination = dest.join(&name);
                std::fs::write(&destination, &buffer)?;
            }
        }
    }
    Ok(())
}
