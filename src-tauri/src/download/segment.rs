use std::path::{Path, PathBuf};

use tokio::io::AsyncWriteExt;

use crate::{error::Result, files::FileManager};

const THRESHOLD: u64 = 8 * 1024 * 1024;
const MIN_SIZE: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Segment {
    pub index: usize,
    pub start: u64,
    pub end: u64,
}

pub fn plan(size: u64, concurrency: usize) -> Vec<Segment> {
    if size < THRESHOLD || concurrency <= 1 {
        return Vec::new();
    }
    let count = (size / MIN_SIZE).clamp(1, concurrency as u64) as usize;
    let chunk = size / count as u64;
    (0..count)
        .map(|index| {
            let start = index as u64 * chunk;
            let end = if index + 1 == count {
                size
            } else {
                start + chunk
            };
            Segment { index, start, end }
        })
        .collect()
}

pub fn path(partial: &Path, index: usize) -> PathBuf {
    let mut name = partial.as_os_str().to_os_string();
    name.push(format!(".seg{index}"));
    PathBuf::from(name)
}

pub fn downloaded(files: &FileManager, partial: &Path, index: usize) -> u64 {
    files
        .metadata(&path(partial, index))
        .map(|meta| meta.len())
        .unwrap_or(0)
}

pub async fn merge(files: &FileManager, partial: &Path, segments: &[Segment]) -> Result<u64> {
    let mut output = files.open_download_part(partial, false).await?;
    let mut total = 0;
    for segment in segments {
        let bytes = files.read_async(&path(partial, segment.index)).await?;
        output.write_all(&bytes).await?;
        total += bytes.len() as u64;
        files.remove_file_if_exists(&path(partial, segment.index))?;
    }
    output.flush().await?;
    output.sync_all().await?;
    Ok(total)
}
