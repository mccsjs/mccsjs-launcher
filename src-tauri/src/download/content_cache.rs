use std::{io::Read, path::PathBuf};

use sha1_smol::Sha1;

use crate::{download::DownloadSpec, files::FileManager, paths::Paths};

const STORE_CAP_BYTES: u64 = 3 * 1024 * 1024 * 1024;

fn store_dir(paths: &Paths) -> PathBuf {
    paths.cache().join("content-store")
}

pub fn cache_path(paths: &Paths, sha1: &str) -> Option<PathBuf> {
    let sha1 = sha1.trim().to_ascii_lowercase();
    if sha1.len() != 40 || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(store_dir(paths).join(&sha1[..2]).join(&sha1))
}

/// 流式校验文件 SHA-1，避免整文件读入内存
fn verify_sha1(path: &std::path::Path, expected: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut hasher = Sha1::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => hasher.update(&buffer[..read]),
            Err(_) => return false,
        }
    }
    hasher.digest().to_string().eq_ignore_ascii_case(expected)
}

/// 命中共享缓存时直接落盘，返回 true
pub fn seed(files: &FileManager, paths: &Paths, spec: &DownloadSpec) -> bool {
    let Some(sha1) = spec.sha1.as_deref() else {
        return false;
    };
    let Some(cache) = cache_path(paths, sha1) else {
        return false;
    };
    if files.exists(&spec.dest).unwrap_or(false) {
        return false;
    }
    let Ok(metadata) = std::fs::metadata(&cache) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    if let Some(size) = spec.size {
        if metadata.len() != size {
            return false;
        }
    }
    // 先校验缓存本身，损坏条目直接跳过
    if !verify_sha1(&cache, sha1) {
        tracing::warn!(path = %cache.display(), "content cache entry failed verification");
        return false;
    }
    if let Some(parent) = spec.dest.parent() {
        if files.ensure_dir(parent).is_err() {
            return false;
        }
    }
    if std::fs::hard_link(&cache, &spec.dest).is_err() && std::fs::copy(&cache, &spec.dest).is_err()
    {
        let _ = std::fs::remove_file(&spec.dest);
        return false;
    }
    tracing::debug!(
        sha1 = %sha1,
        bytes = metadata.len(),
        dest = %spec.dest.display(),
        "content cache hit"
    );
    true
}

/// 下载成功后写入共享缓存，每个哈希一份
pub fn store(files: &FileManager, paths: &Paths, spec: &DownloadSpec) {
    let Some(sha1) = spec.sha1.as_deref() else {
        return;
    };
    let Some(cache) = cache_path(paths, sha1) else {
        return;
    };
    if cache.exists() {
        return;
    }
    if !files.is_file(&spec.dest).unwrap_or(false) {
        return;
    }
    let Some(parent) = cache.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let temp = cache.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    if std::fs::copy(&spec.dest, &temp).is_err() {
        let _ = std::fs::remove_file(&temp);
        return;
    }
    let _ = std::fs::rename(&temp, &cache);
}

/// 超出上限时按修改时间淘汰最旧的文件
pub fn prune(paths: &Paths) {
    let dir = store_dir(paths);
    let Ok(shards) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, Option<std::time::SystemTime>)> = Vec::new();
    let mut total = 0_u64;
    for shard in shards.flatten() {
        let Ok(entries) = std::fs::read_dir(shard.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            total += metadata.len();
            files.push((entry.path(), metadata.len(), metadata.modified().ok()));
        }
    }
    if total <= STORE_CAP_BYTES {
        return;
    }
    files.sort_by_key(|(_, _, modified)| *modified);
    for (path, size, _) in files {
        if total <= STORE_CAP_BYTES {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    fn temp_paths() -> (std::path::PathBuf, FileManager) {
        let root = std::env::temp_dir().join(format!("mccsjs-cache-{}", uuid::Uuid::new_v4()));
        let files = FileManager::new(Paths::plain(root.clone())).unwrap();
        (root, files)
    }

    #[test]
    fn seed_restores_a_cached_file_and_verifies_it() {
        let (root, files) = temp_paths();
        let paths = files.paths().clone();
        let source = paths.cache().join("src.jar");
        files.ensure_dir(source.parent().unwrap()).unwrap();
        files.write_atomic(&source, b"cached").unwrap();
        let sha1 = crate::download::sha1_hex(b"cached");
        let spec = DownloadSpec {
            url: "https://example.invalid/cached.jar".into(),
            dest: paths.cache().join("store").join("mods").join("cached.jar"),
            sha1: Some(sha1),
            sha256: None,
            size: Some(6),
        };
        store(&files, &paths, &DownloadSpec {
            dest: source.clone(),
            ..spec.clone()
        });
        assert!(seed(&files, &paths, &spec));
        assert_eq!(std::fs::read(&spec.dest).unwrap(), b"cached");
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn seed_rejects_a_size_mismatch() {
        let (root, files) = temp_paths();
        let paths = files.paths().clone();
        let source = paths.cache().join("src.jar");
        files.ensure_dir(source.parent().unwrap()).unwrap();
        files.write_atomic(&source, b"cached").unwrap();
        let sha1 = crate::download::sha1_hex(b"cached");
        let mut spec = DownloadSpec {
            url: "https://example.invalid/cached.jar".into(),
            dest: paths.cache().join("missing").join("cached.jar"),
            sha1: Some(sha1),
            sha256: None,
            size: Some(7),
        };
        store(&files, &paths, &DownloadSpec {
            dest: source.clone(),
            ..spec.clone()
        });
        assert!(!seed(&files, &paths, &spec));
        assert!(!spec.dest.exists());
        spec.size = Some(6);
        assert!(seed(&files, &paths, &spec));
        std::fs::remove_dir_all(root).ok();
    }
}
