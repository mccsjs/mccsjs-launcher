use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AccountType {
    #[default]
    Microsoft,
    Offline,
    Yggdrasil,
}

impl AccountType {
    pub fn as_str(self) -> &'static str {
        match self {
            AccountType::Microsoft => "microsoft",
            AccountType::Offline => "offline",
            AccountType::Yggdrasil => "yggdrasil",
        }
    }
}

#[derive(Clone)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub account_type: AccountType,
    pub mc_access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
    pub api_root: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountView {
    pub id: String,
    pub name: String,
    pub account_type: AccountType,
    pub active: bool,
}

pub fn uuid_for_name(name: &str) -> String {
    let hash = sha1_smol::Sha1::from(name.as_bytes()).digest().to_string();
    format!(
        "{}-{}-4{}-a{}-{}",
        &hash[0..8],
        &hash[8..12],
        &hash[13..16],
        &hash[17..20],
        &hash[20..32]
    )
}

pub fn offline_token(name: &str) -> String {
    format!("offline-{}", uuid_for_name(name))
}
