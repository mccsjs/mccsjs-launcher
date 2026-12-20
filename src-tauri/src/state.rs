use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use crate::{
    commands::terracotta_commands::Session,
    config::LauncherSettings,
    credentials::CredentialStore,
    db::Db,
    files::FileManager,
    launch::process::RunningHandle,
    meta::media::{PatchNotes, VersionMedia},
    network::NetworkManager,
    paths::Paths,
    tasks::Tasks,
};

pub struct AppState {
    pub network: Arc<NetworkManager>,
    pub files: FileManager,
    pub paths: Paths,
    pub db: Db,
    pub credentials: CredentialStore,
    pub running: Arc<Mutex<HashMap<String, RunningHandle>>>,
    pub patch_notes: Mutex<Option<PatchNotes>>,
    pub media_cache: Mutex<HashMap<String, Option<VersionMedia>>>,
    pub gc_report: Mutex<Option<crate::gc::GcLaunchReport>>,
    pub tasks: std::sync::Arc<Tasks>,
    pub terracotta: Mutex<Session>,
}

impl AppState {
    pub fn new(files: FileManager, db: Db) -> Self {
        let paths = files.paths().clone();
        crate::loaders::init_meta_cache_dir(&paths);
        let credentials = CredentialStore::system();
        if !CredentialStore::available() {
            tracing::warn!("the operating system credential store is unavailable");
        }
        crate::download::health::load(&db);
        crate::download::health::init(&db);
        if let Err(error) = db.mark_running_launch_records_interrupted() {
            tracing::warn!(%error, "could not mark interrupted launch records");
        }
        let tasks = std::sync::Arc::new(Tasks::new(db.clone()));
        let network = NetworkManager::new();
        if let Ok(settings) = db.load_runtime_settings(&credentials) {
            if let Err(error) = network.reconfigure(&settings) {
                tracing::warn!(error = %error, "could not apply the saved network settings");
            }
        }
        Self {
            network: Arc::new(network),
            files,
            paths,
            db,
            credentials,
            running: Arc::new(Mutex::new(HashMap::new())),
            patch_notes: Mutex::new(None),
            media_cache: Mutex::new(HashMap::new()),
            gc_report: Mutex::new(None),
            tasks,
            terracotta: Mutex::new(Session::new()),
        }
    }

    pub fn runtime_settings(&self) -> crate::error::Result<LauncherSettings> {
        self.db.load_runtime_settings(&self.credentials)
    }
}
