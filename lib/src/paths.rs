use std::path::{Path, PathBuf};

/// 数据根目录
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MCL_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let root = parent.join("mcl");
            if writable(&root) {
                return root;
            }
        }
    }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("mcl")
}

fn writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe");
    let ok = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

pub fn accounts_file() -> PathBuf {
    data_dir().join("accounts.json")
}

pub fn config_file() -> PathBuf {
    data_dir().join("config.json")
}

pub fn caches_dir() -> PathBuf {
    data_dir().join("caches")
}

pub fn logs_dir() -> PathBuf {
    data_dir().join("launcher_logs")
}

pub fn game_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(".minecraft")
}
