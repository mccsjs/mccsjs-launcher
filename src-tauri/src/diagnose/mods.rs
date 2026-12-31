use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use super::Diagnosis;

#[derive(Debug, Clone, Default)]
pub struct ModEntry {
    pub file: String,
    pub id: String,
    pub name: String,
    pub mixins: Vec<String>,
}

impl ModEntry {
    fn label(&self) -> String {
        if !self.name.is_empty() {
            self.name.clone()
        } else if !self.id.is_empty() {
            self.id.clone()
        } else {
            self.file.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModChange {
    pub kind: String,
    pub file: String,
}

const MAX_META_BYTES: u64 = 512 * 1024;

pub fn scan_mods(dir: &Path) -> Vec<ModEntry> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut mods = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let file = entry.file_name().to_string_lossy().to_string();
        if !file.to_ascii_lowercase().ends_with(".jar") || !path.is_file() {
            continue;
        }
        let mut meta = read_jar(&path, &file);
        meta.file = file;
        if !meta.id.is_empty() || !meta.name.is_empty() || !meta.mixins.is_empty() {
            mods.push(meta);
        }
    }
    mods
}

fn read_jar(path: &Path, file: &str) -> ModEntry {
    let mut meta = ModEntry {
        file: file.to_string(),
        ..ModEntry::default()
    };
    let Ok(handle) = fs::File::open(path) else {
        return meta;
    };
    let Ok(mut archive) = ZipArchive::new(handle) else {
        return meta;
    };
    if let Some(text) = read_member(&mut archive, "fabric.mod.json") {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            meta.id = value
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            meta.name = value
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            collect_mixins(&value, &mut meta.mixins);
        }
    }
    if meta.id.is_empty() {
        if let Some(text) = read_member(&mut archive, "quilt.mod.json") {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                let loader = value.get("quilt_loader");
                if let Some(id) = loader.and_then(|v| v.get("id")).and_then(|v| v.as_str()) {
                    meta.id = id.to_string();
                }
                if let Some(name) = loader
                    .and_then(|v| v.get("metadata"))
                    .and_then(|v| v.get("name"))
                    .and_then(|v| v.as_str())
                {
                    meta.name = name.to_string();
                }
                collect_mixins(&value, &mut meta.mixins);
            }
        }
    }
    for member in ["META-INF/mods.toml", "META-INF/neoforge.mods.toml"] {
        if meta.id.is_empty() || meta.mixins.is_empty() {
            if let Some(text) = read_member(&mut archive, member) {
                parse_mods_toml(&text, &mut meta);
            }
        }
    }
    meta
}

fn read_member(archive: &mut ZipArchive<fs::File>, name: &str) -> Option<String> {
    let mut file = archive.by_name(name).ok()?;
    if file.size() > MAX_META_BYTES {
        return None;
    }
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

fn collect_mixins(value: &serde_json::Value, out: &mut Vec<String>) {
    let Some(list) = value.get("mixins").and_then(|v| v.as_array()) else {
        return;
    };
    for item in list {
        match item {
            serde_json::Value::String(config) => out.push(config.clone()),
            serde_json::Value::Object(map) => {
                if let Some(config) = map.get("config").and_then(|v| v.as_str()) {
                    out.push(config.to_string());
                }
            }
            _ => {}
        }
    }
}

fn parse_mods_toml(text: &str, out: &mut ModEntry) {
    let Ok(value) = toml::from_str::<toml::Value>(text) else {
        return;
    };
    if let Some(list) = value.get("mods").and_then(|v| v.as_array()) {
        if let Some(first) = list.first() {
            if out.id.is_empty() {
                if let Some(id) = first.get("modId").and_then(|v| v.as_str()) {
                    out.id = id.to_string();
                }
            }
            if out.name.is_empty() {
                if let Some(name) = first.get("displayName").and_then(|v| v.as_str()) {
                    out.name = name.to_string();
                }
            }
        }
    }
    if let Some(list) = value.get("mixins").and_then(|v| v.as_array()) {
        for item in list {
            if let Some(config) = item.get("config").and_then(|v| v.as_str()) {
                out.mixins.push(config.to_string());
            }
        }
    }
}

pub fn assign_mods(found: &mut [Diagnosis], mods: &[ModEntry]) {
    if mods.is_empty() {
        return;
    }
    for diagnosis in found {
        let mut text = String::new();
        for item in &diagnosis.evidence_list {
            text.push_str(&item.text.to_ascii_lowercase());
            text.push('\n');
        }
        for subject in &diagnosis.subjects {
            text.push_str(&subject.to_ascii_lowercase());
            text.push('\n');
        }
        let mut matched = Vec::new();
        for entry in mods {
            if mod_matches(entry, &text) {
                let label = entry.label();
                if !label.is_empty() && !matched.contains(&label) {
                    matched.push(label);
                }
                if matched.len() >= 12 {
                    break;
                }
            }
        }
        diagnosis.mods = matched;
    }
}

fn mod_matches(entry: &ModEntry, text: &str) -> bool {
    let id = entry.id.to_ascii_lowercase();
    if !id.is_empty() {
        if text.contains(&format!("'{}'", id))
            || text.contains(&format!("({})", id))
            || text.contains(&format!("mod id: {}", id))
            || text.contains(&format!("modid: {}", id))
        {
            return true;
        }
        if id.len() >= 3 {
            let dotted = format!(".{id}.");
            let slashed = format!("/{id}/");
            if text.contains(&dotted) || text.contains(&slashed) {
                return true;
            }
        }
    }
    for config in &entry.mixins {
        let config = config.to_ascii_lowercase();
        if config.len() >= 4 && text.contains(&config) {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SnapshotEntry {
    file: String,
    size: u64,
    modified_ms: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Snapshot {
    entries: Vec<SnapshotEntry>,
}

fn scan_entries(dir: &Path) -> Vec<SnapshotEntry> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let file = entry.file_name().to_string_lossy().to_string();
        if !file.to_ascii_lowercase().ends_with(".jar") || !path.is_file() {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let modified_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        list.push(SnapshotEntry {
            file,
            size: metadata.len(),
            modified_ms,
        });
    }
    list.sort_by(|a, b| a.file.cmp(&b.file));
    list
}

pub fn snapshot_dir(cache: &Path) -> PathBuf {
    cache.join("mod-snapshots")
}

pub fn save_snapshot(cache: &Path, instance_id: &str, mods_dir: &Path) {
    if !mods_dir.is_dir() {
        return;
    }
    let dir = snapshot_dir(cache);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let snapshot = Snapshot {
        entries: scan_entries(mods_dir),
    };
    let Ok(bytes) = serde_json::to_vec(&snapshot) else {
        return;
    };
    let target = dir.join(format!("{instance_id}.json"));
    let temp = dir.join(format!("{instance_id}.json.tmp"));
    if fs::write(&temp, &bytes).is_ok() {
        let _ = fs::rename(&temp, &target);
    }
}

pub fn diff_snapshot(cache: &Path, instance_id: &str, mods_dir: &Path) -> Vec<ModChange> {
    let path = snapshot_dir(cache).join(format!("{instance_id}.json"));
    let Ok(bytes) = fs::read(&path) else {
        return Vec::new();
    };
    let Ok(snapshot) = serde_json::from_slice::<Snapshot>(&bytes) else {
        return Vec::new();
    };
    let previous: BTreeMap<String, SnapshotEntry> = snapshot
        .entries
        .into_iter()
        .map(|entry| (entry.file.clone(), entry))
        .collect();
    let current: BTreeMap<String, SnapshotEntry> = scan_entries(mods_dir)
        .into_iter()
        .map(|entry| (entry.file.clone(), entry))
        .collect();
    let mut changes = Vec::new();
    for (file, entry) in &current {
        match previous.get(file) {
            None => changes.push(ModChange {
                kind: "added".to_string(),
                file: file.clone(),
            }),
            Some(old) if old.size != entry.size || old.modified_ms != entry.modified_ms => {
                changes.push(ModChange {
                    kind: "modified".to_string(),
                    file: file.clone(),
                });
            }
            _ => {}
        }
    }
    for file in previous.keys() {
        if !current.contains_key(file) {
            changes.push(ModChange {
                kind: "removed".to_string(),
                file: file.clone(),
            });
        }
    }
    changes.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.file.cmp(&b.file)));
    changes.truncate(20);
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_diff_reports_added_modified_and_removed() {
        let base = std::env::temp_dir().join(format!(
            "mccsjs-snapshot-test-{}",
            std::process::id()
        ));
        let cache = base.join("cache");
        let mods = base.join("mods");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("keep.jar"), b"a").unwrap();
        fs::write(mods.join("old.jar"), b"b").unwrap();
        save_snapshot(&cache, "instance", &mods);
        fs::remove_file(mods.join("old.jar")).unwrap();
        fs::write(mods.join("keep.jar"), b"longer-content").unwrap();
        fs::write(mods.join("new.jar"), b"c").unwrap();
        let changes = diff_snapshot(&cache, "instance", &mods);
        assert!(changes
            .iter()
            .any(|change| change.kind == "added" && change.file == "new.jar"));
        assert!(changes
            .iter()
            .any(|change| change.kind == "modified" && change.file == "keep.jar"));
        assert!(changes
            .iter()
            .any(|change| change.kind == "removed" && change.file == "old.jar"));
        let _ = fs::remove_dir_all(&base);
    }
}
