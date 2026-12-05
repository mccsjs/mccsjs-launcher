use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use mcl_core::mirror::{self, MirrorMode};

fn main() {
    if let Ok(mode) = std::env::var("MCL_MIRROR_MODE") {
        mirror::set_mode(MirrorMode::from_setting(&mode));
    } else {
        mirror::set_mode(MirrorMode::MirrorPreferred);
    }
    println!("mode: {:?}", mirror::mode());
    let runtime = tokio::runtime::Runtime::new().expect("运行时失败");
    runtime.block_on(async {
        let client = mcl_core::auth::http_client();
        match mcl_core::meta::fetch_manifest(&client).await {
            Ok(manifest) => println!(
                "manifest via mirror: {} versions, latest {}",
                manifest.versions.len(),
                manifest.latest.release
            ),
            Err(err) => println!("manifest error: {} {}", err.code, err.message),
        }
        match mcl_core::loader::loader_versions(&client, "fabric", "1.21.4").await {
            Ok(versions) => println!("fabric meta via mirror: {} versions", versions.len()),
            Err(err) => println!("fabric error: {} {}", err.code, err.message),
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let url = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
        let text = mcl_core::mirror::fetch_text(&client, url).await;
        match text {
            Ok(body) => println!("fetch_text ok: {} bytes", body.len()),
            Err(err) => println!("fetch_text error: {} {}", err.code, err.message),
        }
        let dest = mcl_core::paths::caches_dir().join("mirror-test.jar");
        let task = mcl_core::download::DownloadTask {
            url: "https://libraries.minecraft.net/org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1.jar".into(),
            dest: dest.clone(),
            sha1: None,
            size: None,
            label: "lwjgl-3.3.1.jar".into(),
        };
        match mcl_core::download::download_all(&client, vec![task], 1, cancel, |_| {}).await {
            Ok(()) => {
                let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
                println!("engine download ok: {size} bytes");
            }
            Err(err) => println!("engine download error: {} {}", err.code, err.message),
        }
    });
}
