//! 离线档案

use super::AuthOutcome;
use crate::model::{Account, AccountKind};
use crate::vault::SecretBundle;

const MIN_LEN: usize = 3;
const MAX_LEN: usize = 16;

/// 校验游戏名
pub fn validate_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    let len = name.chars().count();
    if len == 0 {
        return Err("请填写游戏名".to_string());
    }
    if !(MIN_LEN..=MAX_LEN).contains(&len) {
        return Err(format!("游戏名需要 {MIN_LEN}–{MAX_LEN} 个字符"));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err("游戏名只能使用英文字母、数字和下划线".to_string());
    }
    Ok(name.to_string())
}

/// 生成离线 UUID
pub fn offline_uuid(name: &str) -> String {
    let digest = md5::compute(format!("OfflinePlayer:{name}").as_bytes());
    let mut bytes = digest.0;
    // 版本位与变体位
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 创建离线档案
pub fn login(raw_name: &str) -> Result<AuthOutcome, String> {
    let name = validate_name(raw_name)?;
    let uuid = offline_uuid(&name);
    let account = Account::new(
        format!("offline-{uuid}"),
        AccountKind::Offline,
        name,
        uuid,
        None,
        false,
    );
    Ok(AuthOutcome {
        account,
        secret: SecretBundle::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_offline_uuid() {
        // 对照值
        assert_eq!(offline_uuid("Notch"), "b50ad385829d314182167e7d7539ba7f");
    }

    #[test]
    fn rejects_bad_names() {
        assert!(validate_name("ab").is_err());
        assert!(validate_name("含中文").is_err());
        assert!(validate_name("valid_name").is_ok());
    }
}
