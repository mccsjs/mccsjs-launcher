use crate::{error::Error, network::NetworkManager, state::AppState};

const META_URL: &str = "https://dl.liteloader.com/versions/versions.json";
const MIRROR_URL: &str =
    "https://bmclapi2.bangbang93.com/maven/com/mumfrey/liteloader/versions.json";
const LIBRARY_URL: &str = "https://dl.liteloader.com/versions/";

pub fn supports_version(game_version: &str) -> bool {
    !game_version.starts_with("1.5") && !game_version.starts_with("1.6")
}

async fn fetch_metadata(client: &NetworkManager) -> crate::error::Result<serde_json::Value> {
    for url in [META_URL, MIRROR_URL] {
        if let Ok(response) = client.send_once(client.get(url)).await {
            if response.status().is_success() {
                if let Ok(bytes) = response.bytes().await {
                    if let Ok(json) = serde_json::from_slice(&bytes) {
                        return Ok(json);
                    }
                }
            }
        }
    }
    Err(Error::other("无法获取 LiteLoader 版本信息"))
}

/// 列出指定游戏版本可用的 LiteLoader 版本。
pub async fn list_versions(
    client: &NetworkManager,
    game_version: &str,
) -> crate::error::Result<Vec<String>> {
    if !supports_version(game_version) {
        return Ok(Vec::new());
    }
    let metadata = match fetch_metadata(client).await {
        Ok(metadata) => metadata,
        Err(_) => return Ok(Vec::new()),
    };
    let entry = metadata
        .get("versions")
        .and_then(|versions| versions.get(game_version))
        .and_then(|game| game.get("artefacts").or_else(|| game.get("snapshots")))
        .and_then(|artefacts| artefacts.get("com.mumfrey:liteloader"))
        .and_then(|loader| loader.get("latest"));
    let version = entry
        .and_then(|value| value.get("version"))
        .and_then(|value| value.as_str());
    Ok(version.map(|value| value.to_string()).into_iter().collect())
}

/// 构造 LiteLoader 的附加版本 json，继承指定的主加载器版本。
pub async fn build_profile(
    state: &AppState,
    game_version: &str,
    loader_version: &str,
    parent_id: &str,
) -> crate::error::Result<String> {
    let metadata = fetch_metadata(&state.network).await?;
    let game = metadata
        .get("versions")
        .and_then(|versions| versions.get(game_version))
        .ok_or_else(|| Error::other("LiteLoader 不支持该游戏版本"))?;
    let entry = game
        .get("artefacts")
        .or_else(|| game.get("snapshots"))
        .and_then(|artefacts| artefacts.get("com.mumfrey:liteloader"))
        .and_then(|loader| loader.get("latest"))
        .ok_or_else(|| Error::other("LiteLoader 元数据缺少可用版本"))?;
    let actual = entry
        .get("version")
        .and_then(|value| value.as_str())
        .ok_or_else(|| Error::other("LiteLoader 元数据缺少版本号"))?;
    if actual != loader_version {
        return Err(Error::other(format!(
            "LiteLoader {loader_version} 不适用于 {game_version}"
        )));
    }
    let tweak_class = entry
        .get("tweakClass")
        .and_then(|value| value.as_str())
        .unwrap_or("com.mumfrey.liteloader.launch.LiteLoaderTweaker");

    let mut libraries: Vec<serde_json::Value> = entry
        .get("libraries")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    libraries.push(serde_json::json!({
        "name": format!("com.mumfrey:liteloader:{actual}"),
        "url": LIBRARY_URL,
    }));

    let id = format!("{parent_id}-LiteLoader");
    let profile = serde_json::json!({
        "id": id,
        "inheritsFrom": parent_id,
        "mainClass": "net.minecraft.launchwrapper.Launch",
        "type": "release",
        "libraries": libraries,
        "arguments": {
            "game": ["--tweakClass", tweak_class]
        },
        "javaVersion": {
            "component": "jre-legacy",
            "majorVersion": 8
        }
    });
    state
        .files
        .write_atomic_async(
            state.paths.version_json(&id),
            serde_json::to_vec_pretty(&profile)?,
        )
        .await?;
    tracing::info!(version_id = %id, "liteloader profile written");
    Ok(id)
}
