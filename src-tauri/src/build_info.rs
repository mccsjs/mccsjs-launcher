pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CHANNEL: &str = env!("MCL_BUILD_CHANNEL");
pub const DEV_BUILD: &str = env!("MCL_DEV_BUILD");
const CURSEFORGE_API_KEY: &str = env!("MCL_CURSEFORGE_API_KEY");

pub fn bundled_curseforge_key() -> Option<&'static str> {
    Some(CURSEFORGE_API_KEY.trim()).filter(|key| !key.is_empty())
}

pub fn display_version() -> String {
    if CHANNEL == "dev" {
        format!("{VERSION}-dev.{DEV_BUILD}")
    } else {
        VERSION.to_string()
    }
}
