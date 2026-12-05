use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn main() {
    let runtime = tokio::runtime::Runtime::new().expect("运行时失败");
    runtime.block_on(async {
        let client = mcl_core::auth::http_client();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut last = std::time::Instant::now();
        let result = mcl_core::loader::install_loader(
            &client,
            "fabric",
            "1.21.4",
            "0.20.1",
            8,
            cancel,
            move |progress| {
                if last.elapsed().as_secs() >= 1 {
                    last = std::time::Instant::now();
                    println!("{}/{}", progress.done, progress.total);
                }
            },
        )
        .await;
        match result {
            Ok(instance) => {
                println!("loader installed: {instance}");
                let dir = mcl_core::paths::game_dir().join("versions").join(&instance);
                println!(
                    "json exists: {}",
                    dir.join(format!("{instance}.json")).is_file()
                );
            }
            Err(err) => println!("error: {} {}", err.code, err.message),
        }
    });
}
