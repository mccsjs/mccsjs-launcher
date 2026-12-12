use std::sync::{Arc, Mutex};

use rusqlite::Connection;

#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

mod accounts;
mod banners;
mod cache;
mod content;
mod core;
mod datapacks;
mod groups;
mod instances;
mod launch_records;
mod links;
mod migrations;
mod models;
mod operations;
mod runs;
mod settings;
mod skins;
mod stats;
mod tasks;

pub use datapacks::DatapackRecord;
pub use links::InstanceLink;
pub use models::{
    ActiveRun, BannerRecord, CachedResponse, ContentFile, ContentUpdate, DayBucket, InstanceGroup,
    InstanceOrganization, InstancePlacement, InstancePlayStat, LaunchRecord, LoaderPlayStat,
    PendingOperation, PlaySession, PlayStats, SkinRecord,
};

use migrations::{migrate, SCHEMA_VERSION};
