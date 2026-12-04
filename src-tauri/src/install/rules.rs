//! 库规则判定

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 一条库规则
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rule {
    pub action: String,
    #[serde(default)]
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OsRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

/// 当前宿主环境
pub struct Host {
    pub os: &'static str,
    pub arch: &'static str,
}

pub fn current_host() -> Host {
    Host {
        os: if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "osx"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            "unknown"
        },
        arch: if cfg!(target_arch = "x86_64") {
            "x64"
        } else if cfg!(target_arch = "x86") {
            "x86"
        } else if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "unknown"
        },
    }
}

fn os_matches(rule: &OsRule, host: &Host) -> bool {
    if let Some(name) = &rule.name {
        if name != host.os {
            return false;
        }
    }
    if let Some(arch) = &rule.arch {
        if arch != host.arch {
            return false;
        }
    }
    // 只做子串匹配
    if let Some(version) = &rule.version {
        if !version.is_empty() && !host.os.contains(version.as_str()) {
            return false;
        }
    }
    true
}

fn rule_matches(rule: &Rule, host: &Host) -> bool {
    if let Some(os) = &rule.os {
        if !os_matches(os, host) {
            return false;
        }
    }
    if let Some(features) = &rule.features {
        // 特性按false处理
        for enabled in features.values() {
            if *enabled {
                return false;
            }
        }
    }
    true
}

/// 判定是否允许
pub fn allows(rules: &Option<Vec<Rule>>, host: &Host) -> bool {
    let Some(rules) = rules else {
        return true;
    };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        if rule_matches(rule, host) {
            allowed = rule.action == "allow";
        }
    }
    allowed
}
