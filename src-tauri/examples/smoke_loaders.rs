use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn main() {
    let runtime = tokio::runtime::Runtime::new().expect("运行时失败");
    runtime.block_on(async {
        let client = mcl_core::auth::http_client();
        for (kind, game) in [
            ("fabric", "1.21.4"),
            ("quilt", "1.21.4"),
            ("forge", "1.20.1"),
            ("neoforge", "1.21.1"),
            ("neoforge", "1.20.1"),
            ("neoforge", "26.3"),
        ] {
            match mcl_core::loader::loader_versions(&client, kind, game).await {
                Ok(versions) => {
                    let top = &versions[..versions.len().min(4)];
                    println!("{kind} {game}: {} versions, top {top:?}", versions.len());
                }
                Err(err) => println!("{kind} {game}: error {} {}", err.code, err.message),
            }
        }
        let cancel = Arc::new(AtomicBool::new(false));
        match mcl_core::loader::install_loader(
            &client,
            "forge",
            "1.20.1",
            "47.4.29",
            4,
            cancel,
            |_| {},
        )
        .await
        {
            Ok(id) => println!("forge installed unexpectedly: {id}"),
            Err(err) => println!("forge guard: {} {}", err.code, err.message),
        }
    });
}
