use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use chrono::{DateTime, FixedOffset};
use tracing::{Metadata, Level};
use tracing_subscriber::fmt::MakeWriter;

const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const WARN_ERROR_BYTES: u64 = 30 * 1024 * 1024;
const MAX_FILES: usize = 5;
const MAX_AGE: Duration = Duration::from_secs(3 * 24 * 60 * 60);
const FULL_FIDELITY: Duration = Duration::from_secs(30 * 60);
const DEBUG_FIDELITY: Duration = Duration::from_secs(2 * 60 * 60);

fn level_ordinal(token: &str) -> Option<u8> {
    match token {
        "TRACE" => Some(0),
        "DEBUG" => Some(1),
        "INFO" => Some(2),
        "WARN" => Some(3),
        "ERROR" => Some(4),
        _ => None,
    }
}

fn fidelity_ordinal(age: Duration) -> u8 {
    if age <= FULL_FIDELITY {
        0
    } else if age <= DEBUG_FIDELITY {
        1
    } else {
        2
    }
}

fn entry_ordinal(line: &str) -> Option<(DateTime<FixedOffset>, u8)> {
    let (stamp, rest) = line.split_once(char::is_whitespace)?;
    let stamp = DateTime::parse_from_rfc3339(stamp).ok()?;
    let level = rest.split_whitespace().next()?;
    Some((stamp, level_ordinal(level)?))
}

fn filter_entries<F>(contents: &[u8], keep: F) -> Option<Vec<u8>>
where
    F: Fn(DateTime<FixedOffset>, u8) -> bool,
{
    let mut kept = Vec::with_capacity(contents.len());
    let mut changed = false;
    let mut keep_entry = true;
    for line in contents.split_inclusive(|b| *b == b'\n') {
        match entry_ordinal(&String::from_utf8_lossy(line)) {
            Some((stamp, ordinal)) => keep_entry = keep(stamp, ordinal),
            None => {}
        }
        if keep_entry {
            kept.extend_from_slice(line);
        } else {
            changed = true;
        }
    }
    changed.then_some(kept)
}

fn prune_entries(contents: &[u8]) -> Option<Vec<u8>> {
    let now = chrono::Local::now().fixed_offset();
    filter_entries(contents, |stamp: DateTime<FixedOffset>, ordinal: u8| {
        let age = now.signed_duration_since(stamp).to_std().unwrap_or_default();
        ordinal >= fidelity_ordinal(age)
    })
}

fn write_durably(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

struct RotateState {
    dir: PathBuf,
    stamp: String,
    segment: u32,
    file: File,
    bytes: u64,
}

impl RotateState {
    fn new(dir: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let stamp = today_stamp();
        let path = segment_path(&dir, &stamp, 0);
        let file = open_log(&path)?;
        let bytes = file.metadata()?.len();
        Ok(Self {
            dir,
            stamp,
            segment: 0,
            file,
            bytes,
        })
    }

    fn write_event(&mut self, buffer: &[u8], max: u64) -> io::Result<()> {
        let today = today_stamp();
        if self.stamp != today {
            self.rotate_to(today, 0)?;
        }
        if self.bytes + buffer.len() as u64 > max.max(1) {
            self.rotate_to(self.stamp.clone(), self.segment + 1)?;
        }
        self.file.write_all(buffer)?;
        self.bytes += buffer.len() as u64;
        Ok(())
    }

    fn rotate_to(&mut self, stamp: String, segment: u32) -> io::Result<()> {
        self.file.sync_all()?;
        self.file = open_log(&segment_path(&self.dir, &stamp, segment))?;
        self.stamp = stamp;
        self.segment = segment;
        self.bytes = self.file.metadata()?.len();
        Ok(())
    }

    fn prune(&mut self) -> io::Result<()> {
        let paths = self.log_paths();
        let active = segment_path(&self.dir, &self.stamp, self.segment);
        let now = SystemTime::now();
        for path in &paths {
            if path.as_path() == active.as_path() {
                self.prune_active(path)?;
            } else {
                prune_inactive(path)?;
                if let Ok(meta) = std::fs::metadata(path) {
                    if meta.modified().ok().is_some_and(|m| m + MAX_AGE < now) {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
        }
        let mut keep = paths
            .iter()
            .filter(|path| path.as_path() != active.as_path())
            .filter(|path| std::fs::metadata(path).map(|m| m.modified().ok().is_some_and(|m| m + MAX_AGE >= now)).unwrap_or(false))
            .collect::<Vec<_>>();
        keep.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        while keep.len() + 1 > MAX_FILES {
            let victim = keep.remove(0);
            let _ = std::fs::remove_file(victim);
        }
        Ok(())
    }

    fn prune_active(&mut self, path: &Path) -> io::Result<()> {
        let contents = std::fs::read(path)?;
        let Some(pruned) = prune_entries(&contents) else {
            return Ok(());
        };
        let temp = temp_path(path);
        write_durably(&temp, &pruned)?;
        std::fs::rename(&temp, path)?;
        self.file = open_log(path)?;
        self.bytes = pruned.len() as u64;
        Ok(())
    }

    fn log_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return paths;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("mccsjs.") || !name.ends_with(".log") {
                continue;
            }
            if entry.metadata().map(|m| m.is_file()).unwrap_or(false) {
                paths.push(entry.path());
            }
        }
        paths.sort();
        paths
    }
}

fn prune_inactive(path: &Path) -> io::Result<()> {
    let contents = std::fs::read(path)?;
    let Some(pruned) = prune_entries(&contents) else {
        return Ok(());
    };
    let temp = temp_path(path);
    write_durably(&temp, &pruned)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

fn temp_path(path: &Path) -> PathBuf {
    path.with_extension("log.pruning")
}

fn open_log(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

fn segment_path(dir: &Path, stamp: &str, segment: u32) -> PathBuf {
    if segment == 0 {
        dir.join(format!("mccsjs.{stamp}.log"))
    } else {
        dir.join(format!("mccsjs.{stamp}.{segment:03}.log"))
    }
}

fn today_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub struct RotateWriter {
    state: Arc<Mutex<RotateState>>,
}

impl Clone for RotateWriter {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}

pub struct EventWriter {
    writer: RotateWriter,
    buffer: Vec<u8>,
    max: u64,
}

impl EventWriter {
    fn commit(&mut self) -> io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }
        self.writer.write_event(&self.buffer, self.max)?;
        self.buffer.clear();
        Ok(())
    }
}

impl Write for EventWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.commit()?;
        Ok(())
    }
}

impl Drop for EventWriter {
    fn drop(&mut self) {
        let _ = self.commit();
    }
}

impl<'a> MakeWriter<'a> for RotateWriter {
    type Writer = EventWriter;

    fn make_writer(&self) -> Self::Writer {
        self.event_writer(MAX_FILE_BYTES)
    }

    fn make_writer_for(&self, metadata: &Metadata<'_>) -> Self::Writer {
        let max = match *metadata.level() {
            Level::WARN | Level::ERROR => WARN_ERROR_BYTES,
            _ => MAX_FILE_BYTES,
        };
        self.event_writer(max)
    }
}

impl RotateWriter {
    pub fn new(dir: PathBuf) -> io::Result<Self> {
        Ok(Self {
            state: Arc::new(Mutex::new(RotateState::new(dir)?)),
        })
    }

    fn event_writer(&self, max: u64) -> EventWriter {
        EventWriter {
            writer: self.clone(),
            buffer: Vec::new(),
            max,
        }
    }

    fn write_event(&self, buffer: &[u8], max: u64) -> io::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.write_event(buffer, max)
    }

    pub fn prune(&self) {
        if let Ok(mut state) = self.state.lock() {
            let _ = state.prune();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder_keeps_hot_trace_and_prunes_verbose_old_lines() {
        let now = chrono::Local::now().fixed_offset();
        let row = |age: chrono::Duration, level: &str, tag: &str| {
            let stamp = (now - age).to_rfc3339();
            format!("{stamp} {level} target: {tag}\n")
        };
        let contents = [
            row(chrono::Duration::minutes(1), "TRACE", "hot-trace"),
            row(chrono::Duration::minutes(45), "TRACE", "warm-trace"),
            row(chrono::Duration::minutes(45), "DEBUG", "warm-debug"),
            row(chrono::Duration::hours(3), "DEBUG", "cold-debug"),
            row(chrono::Duration::hours(3), "INFO", "cold-info"),
            row(chrono::Duration::hours(3), "ERROR", "cold-error"),
        ]
        .concat();
        let pruned = prune_entries(contents.as_bytes()).unwrap();
        let text = String::from_utf8(pruned).unwrap();
        assert!(text.contains("hot-trace"), "1 分钟内 TRACE 保留");
        assert!(!text.contains("warm-trace"), "45 分钟 TRACE 精简");
        assert!(text.contains("warm-debug"), "45 分钟 DEBUG 保留");
        assert!(!text.contains("cold-debug"), "3 小时 DEBUG 精简");
        assert!(text.contains("cold-info"), "3 小时 INFO 保留");
        assert!(text.contains("cold-error"), "3 小时 ERROR 保留");
    }

    #[test]
    fn continuation_lines_follow_their_header() {
        let now = chrono::Local::now().fixed_offset();
        let stale = (now - chrono::Duration::hours(3)).to_rfc3339();
        let contents = format!(
            "{stale} DEBUG target: header\ncontinuation\n{stale} INFO target: keep\nalso keep\n"
        );
        let pruned = String::from_utf8(prune_entries(contents.as_bytes()).unwrap()).unwrap();
        assert!(!pruned.contains("header"));
        assert!(!pruned.contains("continuation"));
        assert!(pruned.contains("keep"));
    }
}
