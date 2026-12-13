fn read_env_file(key: &str) -> Option<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env");
    println!("cargo:rerun-if-changed={}", path.display());
    let content = std::fs::read_to_string(path).ok()?;
    content.lines().find_map(|line| {
        let line = line.trim();
        let (name, value) = line.split_once('=')?;
        if name.trim() != key {
            return None;
        }
        let value = value.trim().trim_matches('"').trim_matches('\'');
        (!value.is_empty()).then(|| value.to_string())
    })
}

fn main() {
    println!("cargo:rerun-if-env-changed=MCL_BUILD_CHANNEL");
    println!("cargo:rerun-if-env-changed=MCL_DEV_BUILD");
    println!("cargo:rerun-if-env-changed=MCL_CURSEFORGE_API_KEY");
    println!("cargo:rerun-if-env-changed=MCL_UPDATER_PUBKEY");
    println!("cargo:rerun-if-env-changed=AI_KEY");
    println!("cargo:rerun-if-env-changed=AI_NAME");
    println!("cargo:rerun-if-env-changed=AI_MODEL");
    println!("cargo:rerun-if-env-changed=AI_ENDPOINT");
    println!("cargo:rerun-if-env-changed=GITHUB_RUN_NUMBER");
    println!("cargo:rerun-if-env-changed=GITHUB_RUN_ATTEMPT");
    let channel = std::env::var("MCL_BUILD_CHANNEL").unwrap_or_else(|_| "dev".to_string());
    match channel.as_str() {
        "dev" | "release" => println!("cargo:rustc-env=MCL_BUILD_CHANNEL={channel}"),
        _ => panic!("MCL_BUILD_CHANNEL must be dev or release"),
    }
    let dev_build = std::env::var("MCL_DEV_BUILD").unwrap_or_else(|_| {
        let run = std::env::var("GITHUB_RUN_NUMBER").unwrap_or_else(|_| "0".to_string());
        let attempt = std::env::var("GITHUB_RUN_ATTEMPT").unwrap_or_else(|_| "0".to_string());
        format!("{run}.{attempt}")
    });
    println!("cargo:rustc-env=MCL_DEV_BUILD={dev_build}");
    let curseforge_api_key = std::env::var("MCL_CURSEFORGE_API_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| read_env_file("MCL_CURSEFORGE_API_KEY"))
        .unwrap_or_default();
    println!("cargo:rustc-env=MCL_CURSEFORGE_API_KEY={curseforge_api_key}");
    let updater_pubkey = std::env::var("MCL_UPDATER_PUBKEY")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| read_env_file("MCL_UPDATER_PUBKEY"))
        .unwrap_or_default();
    println!("cargo:rustc-env=MCL_UPDATER_PUBKEY={updater_pubkey}");
    let ai_key = std::env::var("AI_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| read_env_file("AI_KEY"))
        .unwrap_or_default();
    let ai_model = std::env::var("AI_MODEL")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| read_env_file("AI_MODEL"))
        .unwrap_or_else(|| "sensenova-6.8-flash-lite".into());
    let ai_endpoint = std::env::var("AI_ENDPOINT")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| read_env_file("AI_ENDPOINT"))
        .unwrap_or_else(|| "https://token.sensenova.cn/v1".into());
    let ai_name = std::env::var("AI_NAME")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| read_env_file("AI_NAME"))
        .unwrap_or_else(|| "商汤 SenseNova".into());
    println!("cargo:rustc-env=AI_KEY={ai_key}");
    println!("cargo:rustc-env=AI_MODEL={ai_model}");
    println!("cargo:rustc-env=AI_ENDPOINT={ai_endpoint}");
    println!("cargo:rustc-env=AI_NAME={ai_name}");
    tauri_build::build()
}
