use crate::{config::Instance, java::{JavaRange, JavaVersion}, meta::version::VersionJson};

fn tuple(text: &str) -> Vec<u64> {
    text.trim()
        .trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()
        .unwrap_or_default()
        .split('.')
        .filter_map(|part| part.parse().ok())
        .collect()
}

fn compare(left: &str, right: &str) -> std::cmp::Ordering {
    let left = tuple(left);
    let right = tuple(right);
    for index in 0..left.len().max(right.len()) {
        let a = left.get(index).copied().unwrap_or(0);
        let b = right.get(index).copied().unwrap_or(0);
        match a.cmp(&b) {
            std::cmp::Ordering::Equal => {}
            order => return order,
        }
    }
    std::cmp::Ordering::Equal
}

fn vanilla(id: &str) -> Option<(u32, u32)> {
    let id = id.trim();
    if let Some(rest) = id.strip_prefix("1.") {
        let mut parts = rest.split('.');
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next().and_then(|value| value.parse().ok()).unwrap_or(0);
        return Some((minor, patch));
    }
    let mut parts = id.split('.');
    let major = parts.next()?.parse().ok()?;
    if major >= 20 {
        return Some((major, parts.next().and_then(|value| value.parse().ok()).unwrap_or(0)));
    }
    None
}

fn snapshot_year(id: &str) -> Option<u32> {
    let year = id.get(..2)?.parse::<u32>().ok()?;
    id.get(2..3).is_some_and(|c| c == "w").then_some(year)
}

fn base_version(instance: &Instance, version: &VersionJson) -> String {
    version
        .base_id
        .clone()
        .or_else(|| {
            let mut current = version.inherits_from.clone();
            for _ in 0..8 {
                match current.as_deref() {
                    Some(id) if id.starts_with("1.") || id.starts_with("2") => return current,
                    Some(id) => current = Some(id.to_string()),
                    None => break,
                }
            }
            None
        })
        .unwrap_or_else(|| instance.version_id.clone())
}

fn adjunct(instance: &Instance, kind: &str) -> Option<String> {
    let raw = instance.adjunct_loaders.as_deref()?;
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    value.get(kind)?.as_str().map(str::to_string)
}

pub fn for_instance(instance: &Instance, version: &VersionJson) -> JavaRange {
    let mut range = JavaRange::all();
    let mut add = |constraint: JavaRange| {
        range.intersect(constraint.clone());
        if range.is_empty() {
            tracing::warn!(range = %constraint.label(), "java constraints conflict; keeping the latest one");
            range = constraint;
        }
    };

    let base = base_version(instance, version);
    let parsed = vanilla(&base);
    if let Some(year) = snapshot_year(&base) {
        if year >= 24 {
            add(JavaRange::at_least(JavaVersion::from_major(21)));
        } else if year >= 22 {
            add(JavaRange::at_least(JavaVersion::from_major(17)));
        } else if year >= 21 {
            add(JavaRange::at_least(JavaVersion::from_major(16)));
        }
    } else if let Some((major, minor)) = parsed {
        if major >= 20 || (major == 1 && minor >= 20) {
            add(JavaRange::at_least(JavaVersion::from_major(21)));
        } else if major == 1 && minor >= 18 {
            add(JavaRange::at_least(JavaVersion::from_major(17)));
        } else if major == 1 && minor >= 17 {
            add(JavaRange::at_least(JavaVersion::from_major(16)));
        } else if major == 1 && minor >= 12 {
            add(JavaRange::at_least(JavaVersion::from_major(8)));
        } else if major == 1 && minor <= 5 {
            add(JavaRange::less_than(JavaVersion::from_major(9)));
        }
    }

    if let Some(major) = version
        .java_version
        .as_ref()
        .map(|value| value.major_version)
        .filter(|major| *major >= 22)
    {
        add(JavaRange::at_least(JavaVersion::from_major(major)));
    }

    let optifine = instance.loader.as_deref() == Some("optifine") || adjunct(instance, "optifine").is_some();
    let liteloader = instance.loader.as_deref() == Some("liteloader") || adjunct(instance, "liteloader").is_some();
    let vanilla_pair = parsed.filter(|_| !base.starts_with("2") && base.starts_with("1."));

    if optifine {
        match vanilla_pair {
            Some((1, minor)) if minor < 7 => add(JavaRange::less_than(JavaVersion::from_major(9))),
            Some((1, minor)) if (8..12).contains(&minor) => add(JavaRange::exact(8)),
            Some((1, 12)) => add(JavaRange::less_than(JavaVersion::from_major(9))),
            _ => {}
        }
    }
    if liteloader {
        add(JavaRange::less_than(JavaVersion::from_major(9)));
    }

    let loader = instance.loader.as_deref().unwrap_or_default();
    let loader_version = instance.loader_version.as_deref().unwrap_or_default();
    match loader {
        "forge" => {
            match vanilla_pair {
                Some((1, minor)) if minor <= 12 => add(JavaRange::less_than(JavaVersion::from_major(9))),
                Some((1, 13 | 14)) => add(JavaRange {
                    min: Some(JavaVersion::from_major(8)),
                    max: Some(JavaVersion::from_major(11)),
                }),
                Some((1, 15)) => add(JavaRange {
                    min: Some(JavaVersion::from_major(8)),
                    max: Some(JavaVersion::from_major(16)),
                }),
                _ => {}
            }
            if compare(loader_version, "34.0.0") != std::cmp::Ordering::Less
                && compare(loader_version, "36.2.25") != std::cmp::Ordering::Greater
            {
                add(JavaRange::less_than(JavaVersion {
                    major: 8,
                    minor: 0,
                    build: 321,
                    revision: 0,
                }));
            } else if compare(loader_version, "36.2.26") != std::cmp::Ordering::Less
                && compare(loader_version, "37.0.0") == std::cmp::Ordering::Less
            {
                add(JavaRange::less_than(JavaVersion::from_major(24)));
            } else if compare(loader_version, "37.0.0") != std::cmp::Ordering::Less
                && compare(loader_version, "37.0.79") != std::cmp::Ordering::Greater
            {
                add(JavaRange::less_than(JavaVersion::from_major(17)));
            } else if compare(loader_version, "45.0.21") != std::cmp::Ordering::Less
                && compare(loader_version, "45.0.65") != std::cmp::Ordering::Greater
            {
                add(JavaRange::less_than(JavaVersion::from_major(20)));
            } else if compare(loader_version, "45.0.66") != std::cmp::Ordering::Less
                && compare(loader_version, "47.4.8") != std::cmp::Ordering::Greater
            {
                add(JavaRange::less_than(JavaVersion::from_major(22)));
            }
        }
        "neoforge" => {
            if vanilla_pair == Some((1, 20))
                || (compare(loader_version, "20.2.62-beta") == std::cmp::Ordering::Less)
            {
                add(JavaRange::less_than(JavaVersion::from_major(22)));
            }
        }
        "fabric" | "legacyfabric" | "babric" => {
            match vanilla_pair {
                Some((1, minor)) if (15..=16).contains(&minor) => {
                    add(JavaRange::at_least(JavaVersion::from_major(8)))
                }
                Some((1, minor)) if minor >= 18 => add(JavaRange::at_least(JavaVersion::from_major(17))),
                _ => {}
            }
            if !loader_version.is_empty() && compare(loader_version, "0.17.0") == std::cmp::Ordering::Less {
                add(JavaRange::less_than(JavaVersion::from_major(25)));
            }
        }
        "cleanroom" => add(JavaRange::at_least(JavaVersion::from_major(21))),
        _ => {}
    }
    range
}

#[cfg(test)]
mod tests {
    use super::*;

    fn java(major: u32) -> JavaVersion {
        JavaVersion::from_major(major)
    }

    #[test]
    fn vanilla_version_rules() {
        assert_eq!(super::vanilla("1.20.1"), Some((20, 1)));
        assert_eq!(super::vanilla("26.4"), Some((26, 4)));
        assert_eq!(super::snapshot_year("24w14a"), Some(24));
    }

    #[test]
    fn java_range_intersects_bounds() {
        let mut range = JavaRange::at_least(java(8));
        range.intersect(JavaRange::less_than(java(9)));
        assert!(range.contains(&JavaVersion { major: 8, minor: 0, build: 320, revision: 0 }));
        assert!(!range.contains(&java(17)));
    }
}
