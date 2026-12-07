use std::io::{Cursor, Write};

use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

use crate::{error::Error, state::AppState};

const PACK_NAME: &str = "mccsjs-offline-skin.zip";

fn add_file(
    zip: &mut ZipWriter<Cursor<Vec<u8>>>,
    path: &str,
    texture: &[u8],
) -> crate::error::Result<()> {
    zip.start_file(
        path,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .map_err(|e| Error::other(format!("skin pack error: {e}")))?;
    zip.write_all(texture)?;
    Ok(())
}

pub fn ensure_offline_skin_pack(
    state: &AppState,
    instance_id: &str,
    account_id: &str,
) -> crate::error::Result<()> {
    let dir = state.paths.instance_dir(instance_id).join("resourcepacks");
    state.files.ensure_dir(&dir)?;
    let path = dir.join(PACK_NAME);

    let worn = crate::skin::worn_skin(state, account_id).ok().flatten();
    let skin_bytes = worn.as_ref().and_then(|entry| {
        let id = entry.id.as_str();
        state.db.find_skin(id).ok().flatten().and_then(|record| {
            state
                .files
                .read(state.paths.skins().join(&record.file_name))
                .ok()
        })
    });
    let default = include_bytes!("../../resources/default_skin.png").as_slice();
    let texture: &[u8] = skin_bytes.as_deref().unwrap_or(default);
    let meta = serde_json::json!({
        "pack": {
            "pack_format": 15,
            "description": "mccsjs offline skin"
        }
    });
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    add_file(&mut zip, "pack.mcmeta", &serde_json::to_vec(&meta)?)?;
    for path in [
        "assets/minecraft/textures/entity/steve.png",
        "assets/minecraft/textures/entity/alex.png",
    ] {
        add_file(&mut zip, path, texture)?;
    }
    for model in ["slim", "wide"] {
        for name in [
            "alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri",
        ] {
            add_file(
                &mut zip,
                &format!("assets/minecraft/textures/entity/player/{model}/{name}.png"),
                texture,
            )?;
        }
    }
    let bytes = zip
        .finish()
        .map_err(|e| Error::other(format!("skin pack finalize error: {e}")))?
        .into_inner();
    state.files.write_atomic(&path, &bytes)?;
    Ok(())
}

fn enable_in_options(options_path: &std::path::Path) -> crate::error::Result<()> {
    if !options_path.exists() {
        return Ok(());
    }
    let text = std::fs::read_to_string(options_path)?;
    let mut entries: Vec<String> = text
        .lines()
        .find_map(|line| line.strip_prefix("resourcePacks:"))
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    let id = format!("file/{PACK_NAME}");
    if entries.iter().any(|entry| entry == &id) {
        return Ok(());
    }
    entries.insert(0, id);
    let encoded = serde_json::to_string(&entries)?;
    let mut out = String::new();
    let mut replaced = false;
    for line in text.lines() {
        if line.starts_with("resourcePacks:") {
            out.push_str(&format!("resourcePacks:{encoded}\n"));
            replaced = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !replaced {
        out.push_str(&format!("resourcePacks:{encoded}\n"));
    }
    std::fs::write(options_path, out)?;
    Ok(())
}

pub fn apply_offline_skin(
    state: &AppState,
    instance_id: &str,
    account_id: &str,
) -> crate::error::Result<()> {
    ensure_offline_skin_pack(state, instance_id, account_id)?;
    let options = state.paths.instance_dir(instance_id).join("options.txt");
    enable_in_options(&options)
}
