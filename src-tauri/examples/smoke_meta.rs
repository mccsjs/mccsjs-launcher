fn main() {
    let runtime = tokio::runtime::Runtime::new().expect("运行时失败");
    runtime.block_on(async {
        let client = mcl_core::auth::http_client();
        match mcl_core::meta::fetch_manifest(&client).await {
            Ok(manifest) => {
                println!("versions: {}", manifest.versions.len());
                println!("latest: {}", manifest.latest.release);
                if let Some(version) = manifest
                    .versions
                    .iter()
                    .find(|v| v.id == manifest.latest.release)
                {
                    match mcl_core::meta::fetch_version_json(&client, version).await {
                        Ok(json) => println!(
                            "mainClass: {}, libs: {}, assets: {}",
                            json.main_class,
                            json.libraries.len(),
                            json.assets
                        ),
                        Err(err) => println!("version json error: {err:?}"),
                    }
                }
            }
            Err(err) => println!("manifest error: {err:?}"),
        }
        println!("installed: {:?}", mcl_core::meta::installed_versions());
    });
}
