use serde::{Deserialize, Serialize};

pub const REPO_URL: &str = "https://github.com/MegalithOfficial/basalt-launcher";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdatePolicy {
    SelfManaged,
    PackageManaged,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallSource {
    pub id: String,
    pub label: String,
    pub policy: UpdatePolicy,
    pub update_hint: String,
}

fn source(id: &str, label: &str, policy: UpdatePolicy, update_hint: &str) -> InstallSource {
    InstallSource {
        id: id.to_string(),
        label: label.to_string(),
        policy,
        update_hint: update_hint.to_string(),
    }
}

pub fn install_source() -> InstallSource {
    source(
        "windows",
        "Windows installer",
        UpdatePolicy::SelfManaged,
        "Updates are managed outside Basalt.",
    )
}
