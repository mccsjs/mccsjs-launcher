use std::path::{Path, PathBuf};

use tokio::io::AsyncWriteExt;

use crate::{error::Result, files::FileManager};

pub const THRESHOLD: u64 = 1024 * 1024;
const MIN_SIZE: u64 = 256 * 1024;
pub const MAX_SEGMENTS: u64 = 512;
pub const ASSET_MAX_SEGMENTS: u64 = 8;

#[derive(Clone, Debug)]
pub struct Segment {
    pub index: usize,
    pub start: u64,
    pub end: u64,
}

pub fn plan(size: u64, concurrency: usize) -> Vec<Segment> {
    plan_limited(size, concurrency, MAX_SEGMENTS)
}

pub fn plan_limited(size: u64, concurrency: usize, max_segments: u64) -> Vec<Segment> {
    if size < THRESHOLD || concurrency <= 1 {
        return Vec::new();
    }
    let count = (size / MIN_SIZE)
        .clamp(1, concurrency as u64)
        .min(max_segments) as usize;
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

pub fn tail_path(partial: &Path, index: usize, candidate: usize) -> PathBuf {
    let mut name = partial.as_os_str().to_os_string();
    name.push(format!(".seg{index}.tail{candidate}"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_splits_large_files_finely() {
        let size = 23_028_853;
        let segments = plan(size, 64);
        assert_eq!(segments.len(), 64);
        assert_eq!(segments[0].start, 0);
        assert_eq!(segments.last().unwrap().end, size);
        for pair in segments.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        assert!(segments.iter().all(|seg| seg.end - seg.start >= MIN_SIZE));
    }

    #[test]
    fn plan_skips_small_files_and_single_connection() {
        assert!(plan(THRESHOLD - 1, 64).is_empty());
        assert!(plan(64 * 1024 * 1024, 1).is_empty());
    }

    #[test]
    fn plan_segments_mod_sized_files() {
        let segments = plan(1_915_377, 64);
        assert_eq!(segments.len(), 7);
        assert_eq!(segments.last().unwrap().end, 1_915_377);
    }

    #[test]
    fn plan_caps_segment_count() {
        let segments = plan(64 * 1024 * 1024 * 1024, 4096);
        assert_eq!(segments.len(), MAX_SEGMENTS as usize);
    }

    #[test]
    fn plan_limited_caps_assets_to_eight_segments() {
        let segments = plan_limited(17_469_590, 64, ASSET_MAX_SEGMENTS);
        assert_eq!(segments.len(), ASSET_MAX_SEGMENTS as usize);
        assert_eq!(segments.last().unwrap().end, 17_469_590);
    }
}
