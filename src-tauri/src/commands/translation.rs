use tauri::State;

use crate::{
    error::{Error, Result},
    state::AppState,
};

const CACHE_PREFIX: &str = "tr:";
const CACHE_TTL: i64 = 30 * 24 * 60 * 60;

#[derive(serde::Deserialize)]
struct TranslateBody {
    translated_text: String,
}

fn cache_key(text: &str, target: &str) -> String {
    format!("{CACHE_PREFIX}{target}:{text}")
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn translate_text(
    state: State<'_, AppState>,
    text: String,
    target: String,
) -> Result<String> {
    let key = cache_key(&text, &target);
    let now = chrono::Utc::now().timestamp();
    if let Some(cached) = state.db.cache_get(&key, now)? {
        if cached.fresh {
            return Ok(cached.body);
        }
    }

    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={target}&dt=t&q={}",
        urlencode(&text)
    );
    let response = state.network.get(&url).send().await?;
    let body = response.text().await?;
    let parsed: Vec<Vec<TranslateBody>> = serde_json::from_str(&body)
        .map_err(|e| Error::other(format!("translation parse failed: {e}")))?;
    let translated = parsed
        .first()
        .and_then(|segments| segments.first())
        .map(|segment| segment.translated_text.clone())
        .ok_or_else(|| Error::other("translation returned no text"))?;

    let _ = state.db.cache_put(&key, &translated, None, now, CACHE_TTL);
    Ok(translated)
}

fn urlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
