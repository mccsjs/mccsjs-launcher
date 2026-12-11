use std::time::Duration;

use tauri::State;

use crate::{error::Result, state::AppState, terracotta};

pub struct Session {
    pub child: Option<std::process::Child>,
    pub port: Option<u16>,
    pub phase: terracotta::MultiplayerPhase,
}

impl Session {
    pub fn new() -> Self {
        Self {
            child: None,
            port: None,
            phase: terracotta::MultiplayerPhase::Idle,
        }
    }
}

#[derive(serde::Serialize)]
pub struct Status {
    pub installed: bool,
    pub running: bool,
    pub phase: &'static str,
    pub snapshot: Option<terracotta::MultiplayerSnapshot>,
}

fn phase_name(phase: terracotta::MultiplayerPhase) -> &'static str {
    match phase {
        terracotta::MultiplayerPhase::Idle => "idle",
        terracotta::MultiplayerPhase::HostScanning => "host_scanning",
        terracotta::MultiplayerPhase::HostStarting => "host_starting",
        terracotta::MultiplayerPhase::HostReady => "host_ready",
        terracotta::MultiplayerPhase::GuestConnecting => "guest_connecting",
        terracotta::MultiplayerPhase::GuestEntering => "guest_entering",
        terracotta::MultiplayerPhase::GuestReady => "guest_ready",
        terracotta::MultiplayerPhase::Failed => "failed",
    }
}

async fn ensure_session(state: &AppState) -> Result<u16> {
    let paths = state.paths.clone();
    let run_dir = terracotta::run_dir(&paths);
    let port_file = run_dir.join("http.json");
    let exe = terracotta::install(&state.network, &paths).await?;
    let child = terracotta::start(&exe, &run_dir, &port_file)?;
    let port = terracotta::wait_port(&port_file, Duration::from_secs(30)).await?;
    {
        let mut session = state.terracotta.lock().unwrap();
        session.child = Some(child);
        session.port = Some(port);
    }
    Ok(port)
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn install_terracotta(state: State<'_, AppState>) -> Result<bool> {
    terracotta::install(&state.network, &state.paths).await?;
    Ok(terracotta::installed(&state.paths))
}

#[tauri::command]
#[tracing::instrument(skip(state, player), err)]
pub async fn host_terracotta(state: State<'_, AppState>, player: String) -> Result<terracotta::MultiplayerSnapshot> {
    let port = ensure_session(&state).await?;
    {
        let mut session = state.terracotta.lock().unwrap();
        session.phase = terracotta::MultiplayerPhase::HostScanning;
    }
    let network = state.network.clone();
    let nodes = terracotta::fetch_nodes(&network, "auto").await?;
    let node_params: Vec<String> = nodes.iter().map(|n| format!("public_nodes={}", n)).collect();
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| crate::error::Error::other(e.to_string()))?
        .get(format!(
            "http://127.0.0.1:{}/state/scanning?player={}&{}",
            port,
            player,
            node_params.join("&")
        ))
        .send()
        .await
        .map_err(|e| crate::error::Error::other(format!("请求陶瓦联机失败: {e}")))?;
    if !response.status().is_success() {
        return Err(crate::error::Error::other(format!("建房失败：HTTP {}", response.status())));
    }
    terracotta::fetch_state(&network, port).await
}

#[tauri::command]
#[tracing::instrument(skip(state, player, room), err)]
pub async fn join_terracotta(
    state: State<'_, AppState>,
    player: String,
    room: String,
) -> Result<terracotta::MultiplayerSnapshot> {
    let port = ensure_session(&state).await?;
    {
        let mut session = state.terracotta.lock().unwrap();
        session.phase = terracotta::MultiplayerPhase::GuestConnecting;
    }
    let network = state.network.clone();
    terracotta::idle(&network, port).await;
    let nodes = terracotta::fetch_nodes(&network, "auto").await?;
    let node_params: Vec<String> = nodes.iter().map(|n| format!("public_nodes={}", n)).collect();
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| crate::error::Error::other(e.to_string()))?
        .get(format!(
            "http://127.0.0.1:{}/state/guesting?player={}&room={}&{}",
            port,
            player,
            room,
            node_params.join("&")
        ))
        .send()
        .await
        .map_err(|e| crate::error::Error::other(format!("请求陶瓦联机失败: {e}")))?;
    if !response.status().is_success() {
        return Err(crate::error::Error::other(format!("加入房间失败：HTTP {}", response.status())));
    }
    terracotta::fetch_state(&network, port).await
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn terracotta_status(state: State<'_, AppState>) -> Result<Status> {
    let (running, phase, port) = {
        let session = state.terracotta.lock().unwrap();
        (session.port.is_some(), session.phase, session.port)
    };
    let snapshot = if let Some(port) = port {
        let network = state.network.clone();
        match terracotta::fetch_state(&network, port).await {
            Ok(snapshot) => Some(snapshot),
            Err(error) => {
                // 轮询失败不打断界面，但要在日志里留痕，否则只能靠猜。
                tracing::warn!(port, %error, "轮询陶瓦联机状态失败");
                None
            }
        }
    } else {
        None
    };
    Ok(Status {
        installed: terracotta::installed(&state.paths),
        running,
        phase: phase_name(phase),
        snapshot,
    })
}

#[tauri::command]
#[tracing::instrument(skip(state), err)]
pub async fn stop_terracotta(state: State<'_, AppState>) -> Result<()> {
    let child = {
        let mut session = state.terracotta.lock().unwrap();
        let child = session.child.take();
        if child.is_some() {
            session.phase = terracotta::MultiplayerPhase::Idle;
        }
        session.port = None;
        child
    };
    if let Some(mut child) = child {
        let _ = child.kill();
    }
    Ok(())
}
