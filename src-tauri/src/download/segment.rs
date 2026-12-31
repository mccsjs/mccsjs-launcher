use std::path::{Path, PathBuf};

use tokio::io::AsyncWriteExt;

use crate::{error::Result, files::FileManager};

pub const THRESHOLD: u64 = 1024 * 1024;
const MIN_SEGMENT_BYTES: u64 = 1024 * 1024;
const MAX_SEGMENT_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_SEGMENTS: u64 = 512;
pub const ASSET_MAX_SEGMENTS: u64 = 8;

#[derive(Clone, Debug)]
pub struct Segment {
    pub index: usize,
    pub start: u64,
    pub end: u64,
}

pub fn plan_limited(size: u64, concurrency: usize, max_segments: u64) -> Vec<Segment> {
    if size < THRESHOLD || concurrency <= 1 {
        return Vec::new();
    }
    let target = (size / (concurrency as u64 * 2).max(1))
        .clamp(MIN_SEGMENT_BYTES, MAX_SEGMENT_BYTES);
    let count = (size / target)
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

pub fn path(partial: &Path, seg: &Segment) -> PathBuf {
    let mut name = partial.as_os_str().to_os_string();
    name.push(format!(".seg{}_{}", seg.index, seg.start));
    PathBuf::from(name)
}

pub fn tail_path(partial: &Path, index: usize, candidate: usize) -> PathBuf {
    let mut name = partial.as_os_str().to_os_string();
    name.push(format!(".seg{index}.tail{candidate}"));
    PathBuf::from(name)
}

pub fn downloaded(files: &FileManager, partial: &Path, seg: &Segment) -> u64 {
    files
        .metadata(&path(partial, seg))
        .map(|meta| meta.len())
        .unwrap_or(0)
}

pub async fn merge(files: &FileManager, partial: &Path, segments: &[Segment]) -> Result<u64> {
    let mut output = files.open_download_part(partial, false).await?;
    let mut total = 0;
    for segment in segments {
        let bytes = files.read_async(&path(partial, segment)).await?;
        output.write_all(&bytes).await?;
        total += bytes.len() as u64;
        files.remove_file_if_exists(&path(partial, segment))?;
    }
    output.flush().await?;
    output.sync_all().await?;
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_splits_large_files_by_target_size() {
        let size = 23_028_853;
        let segments = plan_limited(size, 64, MAX_SEGMENTS);
        assert_eq!(segments.len(), (size / MIN_SEGMENT_BYTES) as usize);
        assert_eq!(segments[0].start, 0);
        assert_eq!(segments.last().unwrap().end, size);
        for pair in segments.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        assert!(segments
            .iter()
            .all(|seg| seg.end - seg.start >= MIN_SEGMENT_BYTES));
    }

    #[test]
    fn plan_skips_small_files_and_single_connection() {
        assert!(plan_limited(THRESHOLD - 1, 64, MAX_SEGMENTS).is_empty());
        assert!(plan_limited(64 * 1024 * 1024, 1, MAX_SEGMENTS).is_empty());
    }

    #[test]
    fn plan_segments_mod_sized_files() {
        let segments = plan_limited(5 * 1024 * 1024, 64, MAX_SEGMENTS);
        assert_eq!(segments.len(), 5);
        assert_eq!(segments.last().unwrap().end, 5 * 1024 * 1024);
        assert_eq!(plan_limited(2_300_000, 64, MAX_SEGMENTS).len(), 2);
        assert_eq!(plan_limited(1_915_377, 64, MAX_SEGMENTS).len(), 1);
    }

    #[test]
    fn plan_caps_segment_count() {
        let segments = plan_limited(64 * 1024 * 1024 * 1024, 4096, MAX_SEGMENTS);
        assert_eq!(segments.len(), MAX_SEGMENTS as usize);
    }

    #[test]
    fn segment_paths_encode_start_and_index() {
        let partial = Path::new("dir/a.mccsjs-part");
        let a = Segment { index: 0, start: 0, end: 100 };
        let shrunk = Segment { index: 0, start: 0, end: 50 };
        let b = Segment { index: 0, start: 100, end: 200 };
        assert_eq!(path(partial, &a), path(partial, &shrunk));
        assert_ne!(path(partial, &a), path(partial, &b));
    }

    #[test]
    fn plan_limited_caps_assets_to_eight_segments() {
        let segments = plan_limited(17_469_590, 64, ASSET_MAX_SEGMENTS);
        assert_eq!(segments.len(), ASSET_MAX_SEGMENTS as usize);
        assert_eq!(segments.last().unwrap().end, 17_469_590);
    }
}
