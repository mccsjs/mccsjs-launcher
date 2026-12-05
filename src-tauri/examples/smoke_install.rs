use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let version = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "1.7.10".to_string());
    let runtime = tokio::runtime::Runtime::new().expect("运行时失败");
    runtime.block_on(async {
        let client = mcl_core::auth::http_client();
        let cancel = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        let mut last = Instant::now();
        let result =
            mcl_core::install::install_version(&client, &version, 16, cancel, move |progress| {
                if last.elapsed().as_secs() >= 3 {
                    last = Instant::now();
                    println!(
                        "{}/{} {:.1}/{:.1} MB",
                        progress.done,
                        progress.total,
                        progress.bytes_done as f64 / 1_048_576.0,
                        progress.bytes_total as f64 / 1_048_576.0
                    );
                }
            })
            .await;
        match result {
            Ok(()) => println!("install ok in {:?}", start.elapsed()),
            Err(err) => println!("install error: {} {}", err.code, err.message),
        }
        let installed: Vec<String> = mcl_core::meta::installed_versions()
            .into_iter()
            .map(|v| v.id)
            .collect();
        println!("installed: {installed:?}");
    });
}
