use std::path::Path;

use crate::error::{Error, Result};

use super::{Instance, LauncherSettings};

pub const DEFAULT_MIN_MEMORY_MB: u32 = 1024;
pub const DEFAULT_MAX_MEMORY_MB: u32 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryLimits {
    pub min_mb: u32,
    pub max_mb: u32,
}

impl MemoryLimits {
    pub fn new(min_mb: u32, max_mb: u32) -> Result<Self> {
        if min_mb == 0 {
            return Err(Error::other("Minimum memory must be greater than zero."));
        }
        if max_mb == 0 {
            return Err(Error::other("Maximum memory must be greater than zero."));
        }
        if min_mb > max_mb {
            return Err(Error::other(
                "Minimum memory cannot be greater than maximum memory.",
            ));
        }
        Ok(Self { min_mb, max_mb })
    }

    pub fn resolve(
        defaults: &LauncherSettings,
        min_override: Option<u32>,
        max_override: Option<u32>,
    ) -> Result<Self> {
        Self::new(
            min_override.unwrap_or(defaults.min_memory_mb),
            max_override.unwrap_or(defaults.max_memory_mb),
        )
    }

    pub fn suggested_max_after_oom(self, total_memory_mb: u64) -> Option<u32> {
        let installed = u32::try_from(total_memory_mb).unwrap_or(u32::MAX);
        let suggested = self.max_mb.saturating_mul(2).min(installed);
        (suggested > self.max_mb).then_some(suggested)
    }
}

/// 按可用内存与模组数计算堆上限
pub fn automatic_memory_max_mb(available_mb: u64, mod_count: usize, modded: bool) -> u32 {
    let mut available_gib = ((available_mb as f64 / 1024.0) * 10.0).round_ties_even() / 10.0;
    let (minimum, target1, target2, target3) = if modded {
        (
            0.5 + mod_count as f64 / 150.0,
            1.5 + mod_count as f64 / 90.0,
            2.7 + mod_count as f64 / 50.0,
            4.5 + mod_count as f64 / 25.0,
        )
    } else {
        (0.5, 1.5, 2.5, 4.0)
    };

    let mut allocated = 0.0;
    for (delta, ratio) in [
        (target1, 1.0),
        (target2 - target1, 0.7),
        (target3 - target2, 0.4),
        (target3, 0.15),
    ] {
        allocated += (available_gib * ratio).min(delta);
        available_gib -= delta / ratio;
        if available_gib < 0.1 {
            break;
        }
    }

    let gib = (allocated.max(minimum) * 10.0).round_ties_even() / 10.0;
    (gib * 1024.0).floor().max(512.0) as u32
}

/// 当前系统可用内存
pub fn system_available_mb() -> u64 {
    let Ok(mut system) = sysinfo::System::new() else {
        return 0;
    };
    system.refresh_memory();
    system.available_memory() / (1024 * 1024)
}

/// 统计实例模组文件
pub fn count_mods(game_dir: &Path) -> usize {
    std::fs::read_dir(game_dir.join("mods"))
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| {
            entry
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "jar" | "zip" | "litemod"
                    )
                })
        })
        .count()
}

impl LauncherSettings {
    pub fn memory_limits(&self) -> Result<MemoryLimits> {
        MemoryLimits::new(self.min_memory_mb, self.max_memory_mb)
    }
}

impl Instance {
    pub fn memory_limits(&self, defaults: &LauncherSettings) -> Result<MemoryLimits> {
        MemoryLimits::resolve(defaults, self.min_memory_mb, self.max_memory_mb)
    }

    pub fn effective_memory_limits(&self, defaults: &LauncherSettings) -> Result<MemoryLimits> {
        if defaults.auto_memory && self.max_memory_mb.is_none() {
            let max_mb = automatic_memory_max_mb(
                system_available_mb(),
                count_mods(Path::new(&self.dir)),
                self.loader.is_some(),
            );
            let min_mb = self
                .min_memory_mb
                .unwrap_or(defaults.min_memory_mb)
                .min(max_mb);
            return MemoryLimits::new(min_mb, max_mb);
        }
        self.memory_limits(defaults)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_overrides_resolve_independently() {
        let defaults = LauncherSettings::default();
        assert_eq!(
            MemoryLimits::resolve(&defaults, Some(1536), None).unwrap(),
            MemoryLimits {
                min_mb: 1536,
                max_mb: DEFAULT_MAX_MEMORY_MB,
            }
        );
        assert_eq!(
            MemoryLimits::resolve(&defaults, None, Some(6144)).unwrap(),
            MemoryLimits {
                min_mb: DEFAULT_MIN_MEMORY_MB,
                max_mb: 6144,
            }
        );
    }

    #[test]
    fn invalid_ranges_are_rejected() {
        assert!(MemoryLimits::new(0, 2048).is_err());
        assert!(MemoryLimits::new(512, 0).is_err());
        assert!(MemoryLimits::new(4096, 2048).is_err());
    }

    #[test]
    fn oom_suggestions_do_not_exceed_installed_memory() {
        let limits = MemoryLimits::new(512, 4096).unwrap();
        assert_eq!(limits.suggested_max_after_oom(16_384), Some(8192));
        assert_eq!(limits.suggested_max_after_oom(6144), Some(6144));
        assert_eq!(limits.suggested_max_after_oom(4096), None);
    }

    #[test]
    fn automatic_memory_grows_with_mods() {
        let plain = automatic_memory_max_mb(8192, 0, false);
        let modded = automatic_memory_max_mb(8192, 100, true);
        assert!(modded > plain);
        assert!(plain >= 512);
    }

    #[test]
    fn automatic_memory_floors_at_half_gib() {
        assert_eq!(automatic_memory_max_mb(0, 0, false), 512);
    }
}
