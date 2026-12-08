use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde::Serialize;

use crate::process;

pub const AUTO_MARKER: &str = "@mccsjs:gc:auto";

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PRUNE_ROUNDS: usize = 8;
const MAX_PROBES: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Auto,
    G1gcMojang,
    Pcl,
    Shenandoah,
    Zgc,
}

impl Preset {
    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::G1gcMojang => "g1gc-mojang",
            Self::Pcl => "pcl",
            Self::Shenandoah => "shenandoah",
            Self::Zgc => "zgc",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GcContext {
    pub java_major: Option<u32>,
    pub allocated_mb: u32,
    pub physical_cores: usize,
    pub logical_processors: usize,
    pub mod_count: usize,
    pub loader: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GcPreview {
    pub resolved: String,
    pub resolved_args: Vec<String>,
    pub reason_chain: Vec<String>,
    pub context: GcContext,
}

#[derive(Debug, Clone, Serialize)]
pub struct GcLaunchReport {
    pub active_preset: String,
    pub preferred_strategy: String,
    pub chosen_strategy: String,
    pub chosen_args: Vec<String>,
    pub pruned_args: Vec<String>,
    pub reason_chain: Vec<String>,
    pub fell_back: bool,
}

struct GcResolution {
    resolved: Preset,
    reason_chain: Vec<String>,
}

struct Candidate {
    id: &'static str,
    args: Vec<String>,
}

struct Selection {
    chosen_args: Vec<String>,
    chosen: &'static str,
    pruned: Vec<String>,
    reasons: Vec<String>,
}

struct PresetMatch {
    preset: Preset,
    tokens: Vec<String>,
    first: usize,
    last: usize,
}

static PROBE_CACHE: LazyLock<Mutex<HashMap<(String, Vec<String>), bool>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn g1gc_mojang_args() -> Vec<String> {
    [
        "-XX:+UseG1GC",
        "-XX:+ParallelRefProcEnabled",
        "-XX:MaxGCPauseMillis=200",
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:+DisableExplicitGC",
        "-XX:+AlwaysPreTouch",
        "-XX:G1NewSizePercent=30",
        "-XX:G1MaxNewSizePercent=40",
        "-XX:G1HeapRegionSize=8M",
        "-XX:G1ReservePercent=15",
        "-XX:G1HeapWastePercent=5",
        "-XX:G1MixedGCCountTarget=4",
        "-XX:InitiatingHeapOccupancyPercent=15",
        "-XX:G1MixedGCLiveThresholdPercent=90",
        "-XX:G1RSetUpdatingPauseTimePercent=5",
        "-XX:SurvivorRatio=8",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

fn pcl_args() -> Vec<String> {
    [
        "-XX:+UseShenandoahGC",
        "-XX:ShenandoahGCHeuristics=adaptive",
        "-XX:+AlwaysPreTouch",
        "-XX:+DisableExplicitGC",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

fn shenandoah_args() -> Vec<String> {
    [
        "-XX:+UseShenandoahGC",
        "-XX:ShenandoahGCHeuristics=adaptive",
        "-XX:+AlwaysPreTouch",
        "-XX:+UseLargePages",
        "-XX:+DisableExplicitGC",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

fn zgc_args(java_major: Option<u32>) -> Vec<String> {
    let mut args = vec!["-XX:+UseZGC".to_string()];
    if java_major.is_some_and(|major| major >= 21) {
        args.push("-XX:+ZGenerational".to_string());
    }
    args.push("-XX:+AlwaysPreTouch".to_string());
    args.push("-XX:-ZUncommit".to_string());
    args
}

fn preset_args(preset: Preset, java_major: Option<u32>) -> Vec<String> {
    match preset {
        Preset::Auto => vec![AUTO_MARKER.to_string()],
        Preset::G1gcMojang => g1gc_mojang_args(),
        Preset::Pcl => pcl_args(),
        Preset::Shenandoah => shenandoah_args(),
        Preset::Zgc => zgc_args(java_major),
    }
}

pub fn context(
    java_major: Option<u32>,
    allocated_mb: u32,
    loader: Option<&str>,
    mod_count: usize,
) -> GcContext {
    let mut system = match sysinfo::System::new() {
        Ok(system) => system,
        Err(_) => {
            return GcContext {
                java_major,
                allocated_mb,
                physical_cores: 1,
                logical_processors: 1,
                mod_count,
                loader: loader.map(str::to_string),
            };
        }
    };
    system.refresh_cpu_all();
    let logical = system.cpus().len().max(1);
    let physical = sysinfo::System::physical_core_count()
        .unwrap_or(logical)
        .max(1);
    GcContext {
        java_major,
        allocated_mb,
        physical_cores: physical,
        logical_processors: logical,
        mod_count,
        loader: loader.map(str::to_string),
    }
}

fn resolve_auto(context: &GcContext) -> GcResolution {
    let mut reasons = Vec::new();
    match context.java_major {
        Some(major) => reasons.push(format!("Java {major}")),
        None => reasons.push("Java 版本未知".to_string()),
    }

    let java_major = context.java_major.unwrap_or(0);
    if java_major < 15 {
        reasons.push("Java 版本过旧，Shenandoah/ZGC 不可靠".to_string());
        return GcResolution {
            resolved: Preset::G1gcMojang,
            reason_chain: reasons,
        };
    }

    let memory_gb = context.allocated_mb as f64 / 1024.0;
    if context.allocated_mb < 4096 {
        reasons.push(format!("分配内存不足（{memory_gb:.1} GB < 4 GB）"));
        return GcResolution {
            resolved: Preset::G1gcMojang,
            reason_chain: reasons,
        };
    }

    if context.physical_cores <= 4 && context.logical_processors <= 8 {
        reasons.push(format!(
            "CPU 资源不足（{} 核 / {} 线程）",
            context.physical_cores, context.logical_processors
        ));
        return GcResolution {
            resolved: Preset::G1gcMojang,
            reason_chain: reasons,
        };
    }

    if context.mod_count >= 200 && context.allocated_mb < 8192 {
        reasons.push(format!(
            "大型整合包（{} 个模组）但内存不足（{memory_gb:.1} GB < 8 GB）",
            context.mod_count
        ));
        return GcResolution {
            resolved: Preset::G1gcMojang,
            reason_chain: reasons,
        };
    }

    let loader = context.loader.as_deref().unwrap_or("vanilla");
    let lightweight = matches!(loader, "vanilla" | "fabric" | "quilt") && context.mod_count < 30;
    if lightweight {
        reasons.push(format!(
            "轻量实例（{loader}，{} 个模组）",
            context.mod_count
        ));
        return GcResolution {
            resolved: Preset::G1gcMojang,
            reason_chain: reasons,
        };
    }

    reasons.push(format!(
        "重型实例（{loader}，{} 个模组）",
        context.mod_count
    ));

    let low = context.allocated_mb < 6144 || context.physical_cores <= 6;
    let medium =
        !low && context.allocated_mb < 10240 && context.physical_cores <= 12;
    if low {
        reasons.push(format!(
            "资源较低（{memory_gb:.1} GB，{} 核）",
            context.physical_cores
        ));
        return GcResolution {
            resolved: Preset::G1gcMojang,
            reason_chain: reasons,
        };
    }

    if medium {
        reasons.push(format!(
            "资源中等（{memory_gb:.1} GB，{} 核）",
            context.physical_cores
        ));
        reasons.push("→ Shenandoah".to_string());
        return GcResolution {
            resolved: Preset::Shenandoah,
            reason_chain: reasons,
        };
    }

    reasons.push(format!(
        "资源充足（{memory_gb:.1} GB，{} 核）",
        context.physical_cores
    ));
    if java_major < 21 {
        reasons.push("Java < 21，非分代 ZGC 性能不佳".to_string());
        reasons.push("→ Shenandoah".to_string());
        return GcResolution {
            resolved: Preset::Shenandoah,
            reason_chain: reasons,
        };
    }

    if context.allocated_mb >= 10240 && context.physical_cores > 12 {
        reasons.push("内存与 CPU 核心充足".to_string());
        reasons.push("→ ZGC".to_string());
        return GcResolution {
            resolved: Preset::Zgc,
            reason_chain: reasons,
        };
    }

    reasons.push("资源未达到 ZGC 推荐配置".to_string());
    reasons.push("→ Shenandoah".to_string());
    GcResolution {
        resolved: Preset::Shenandoah,
        reason_chain: reasons,
    }
}

pub fn resolve_auto_args(context: &GcContext) -> Vec<String> {
    let resolution = resolve_auto(context);
    preset_args(resolution.resolved, context.java_major)
}

fn build_candidates(context: &GcContext, preferred: Preset) -> Vec<Candidate> {
    const ORDER: [Preset; 4] = [
        Preset::G1gcMojang,
        Preset::Pcl,
        Preset::Shenandoah,
        Preset::Zgc,
    ];
    let index = ORDER.iter().position(|preset| *preset == preferred);
    let mut presets = Vec::new();
    if let Some(index) = index {
        presets.push(preferred);
        for lower in (0..index).rev() {
            presets.push(ORDER[lower]);
        }
    } else {
        presets.push(Preset::G1gcMojang);
    }
    let mut candidates: Vec<Candidate> = presets
        .into_iter()
        .map(|preset| Candidate {
            id: preset.id(),
            args: preset_args(preset, context.java_major),
        })
        .collect();
    candidates.push(Candidate {
        id: "minimal-g1",
        args: vec!["-XX:+UseG1GC".to_string()],
    });
    candidates
}

fn detect_matches(args: &[String]) -> Vec<PresetMatch> {
    let mut matches = Vec::new();
    if let Some(index) = args.iter().position(|arg| arg == AUTO_MARKER) {
        matches.push(PresetMatch {
            preset: Preset::Auto,
            tokens: vec![AUTO_MARKER.to_string()],
            first: index,
            last: index,
        });
    }

    for preset in [
        Preset::G1gcMojang,
        Preset::Pcl,
        Preset::Shenandoah,
        Preset::Zgc,
    ] {
        let tokens = preset_args(preset, None);
        let mut indices = Vec::with_capacity(tokens.len());
        let mut found = true;
        for token in &tokens {
            match args.iter().position(|arg| arg == token) {
                Some(index) => indices.push(index),
                None => {
                    found = false;
                    break;
                }
            }
        }
        if found {
            let first = *indices.iter().min().unwrap_or(&0);
            let last = *indices.iter().max().unwrap_or(&0);
            matches.push(PresetMatch {
                preset,
                tokens,
                first,
                last,
            });
        }
    }
    matches
}

fn normalize_option_key(arg: &str) -> String {
    let trimmed = arg.trim_start_matches('-');
    let trimmed = trimmed.strip_prefix("XX:").unwrap_or(trimmed);
    let trimmed = trimmed.trim_start_matches(['+', '-']);
    trimmed.split('=').next().unwrap_or(trimmed).to_string()
}

fn is_gc_selector(arg: &str) -> bool {
    matches!(
        normalize_option_key(arg).as_str(),
        "UseG1GC"
            | "UseShenandoahGC"
            | "UseZGC"
            | "UseSerialGC"
            | "UseParallelGC"
            | "UseConcMarkSweepGC"
            | "UseEpsilonGC"
    )
}

fn find_offending_arg(text: &str, args: &[String]) -> Option<usize> {
    let mut rest = text;
    while let Some(start) = rest.find('\'') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('\'') else {
            break;
        };
        let quoted = after[..end].trim();
        if quoted.len() >= 2 {
            let key = normalize_option_key(quoted);
            if !key.is_empty() {
                if let Some(index) = args
                    .iter()
                    .position(|arg| normalize_option_key(arg) == key)
                {
                    return Some(index);
                }
            }
        }
        rest = &after[end + 1..];
    }
    None
}

async fn probe_jvm_arguments(java: &Path, args: &[String]) -> (bool, String) {
    let key = (java.to_string_lossy().into_owned(), args.to_vec());
    if let Some(supported) = PROBE_CACHE.lock().unwrap().get(&key).copied() {
        return (supported, String::new());
    }

    let mut command = tokio::process::Command::new(java);
    process::hide_window(&mut command);
    command.args(args).arg("-version").kill_on_drop(true);
    let outcome = match tokio::time::timeout(PROBE_TIMEOUT, command.output()).await {
        Ok(Ok(output)) => {
            let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stdout));
            (output.status.success(), text)
        }
        _ => (false, String::new()),
    };
    PROBE_CACHE.lock().unwrap().insert(key, outcome.0);
    outcome
}

async fn select_best_candidate(java: &Path, candidates: Vec<Candidate>) -> Selection {
    let mut reasons = Vec::new();
    let mut probes = 0usize;

    for (index, candidate) in candidates.iter().enumerate() {
        if index > 0 {
            reasons.push(format!(
                "{} 不可用，尝试 {}",
                candidates[index - 1].id,
                candidate.id
            ));
        }
        let mut current = candidate.args.clone();
        let mut pruned = Vec::new();
        let mut rounds = 0usize;

        loop {
            if probes >= MAX_PROBES {
                reasons.push("探测次数已达上限，使用 JVM 默认 GC".to_string());
                return Selection {
                    chosen_args: Vec::new(),
                    chosen: "jvm-default",
                    pruned,
                    reasons,
                };
            }
            probes += 1;

            let (supported, stderr) = probe_jvm_arguments(java, &current).await;
            if supported {
                if !pruned.is_empty() {
                    reasons.push(format!("裁剪 {} 个不支持的参数", pruned.len()));
                }
                return Selection {
                    chosen_args: current,
                    chosen: candidate.id,
                    pruned,
                    reasons,
                };
            }

            if rounds >= MAX_PRUNE_ROUNDS {
                break;
            }
            rounds += 1;

            match find_offending_arg(&stderr, &current) {
                Some(index) if !is_gc_selector(&current[index]) => {
                    pruned.push(current.remove(index));
                }
                _ => break,
            }
        }

        reasons.push(format!("{} 在此 JVM 上不可用", candidate.id));
    }

    reasons.push("没有可用的 GC 策略，使用 JVM 默认 GC".to_string());
    Selection {
        chosen_args: Vec::new(),
        chosen: "jvm-default",
        pruned: Vec::new(),
        reasons,
    }
}

pub async fn apply(
    java: &Path,
    args: &mut Vec<String>,
    context: &GcContext,
) -> Option<GcLaunchReport> {
    let matches = detect_matches(args);
    if matches.is_empty() {
        return None;
    }
    let active = matches.iter().max_by_key(|entry| entry.last)?;
    let (preferred, mut reasons) = if active.preset == Preset::Auto {
        let resolution = resolve_auto(context);
        (resolution.resolved, resolution.reason_chain)
    } else {
        (active.preset, Vec::new())
    };

    let candidates = build_candidates(context, preferred);
    let selection = select_best_candidate(java, candidates).await;
    reasons.extend(selection.reasons);

    let mut remove: HashSet<&str> = matches
        .iter()
        .flat_map(|entry| entry.tokens.iter().map(String::as_str))
        .collect();
    remove.insert("-XX:+ZGenerational");
    let insert_at = active.first;
    let mut out = Vec::with_capacity(args.len() + selection.chosen_args.len());
    for (index, arg) in args.iter().enumerate() {
        if index == insert_at {
            out.extend(selection.chosen_args.iter().cloned());
        }
        if remove.contains(arg.as_str()) {
            continue;
        }
        out.push(arg.clone());
    }
    if insert_at >= args.len() {
        out.extend(selection.chosen_args.iter().cloned());
    }
    *args = out;

    let mut report = GcLaunchReport {
        active_preset: active.preset.id().to_string(),
        preferred_strategy: preferred.id().to_string(),
        chosen_strategy: selection.chosen.to_string(),
        chosen_args: selection.chosen_args,
        pruned_args: selection.pruned,
        reason_chain: reasons,
        fell_back: false,
    };
    report.fell_back = report.chosen_strategy != report.preferred_strategy
        || !report.pruned_args.is_empty();
    Some(report)
}

pub async fn preview(
    state: &crate::state::AppState,
    instance_id: Option<&str>,
) -> crate::error::Result<GcPreview> {
    let settings = state.db.load_settings()?;
    let (explicit, allocated_mb, loader, mod_count, required) = if let Some(id) = instance_id {
        let instance = crate::commands::find_instance(state, id)?;
        let version_id = instance
            .launch_version_id
            .clone()
            .unwrap_or_else(|| instance.version_id.clone());
        let required = crate::install::load_merged_version(state, &version_id)
            .await
            .map(|version| version.required_java_major())
            .unwrap_or(21);
        (
            instance.java_path.clone().or(settings.java_path.clone()),
            instance.effective_memory_limits(&settings)?.max_mb,
            instance.loader.clone(),
            crate::config::memory::count_mods(Path::new(&instance.dir)),
            required,
        )
    } else {
        (
            settings.java_path.clone(),
            settings.max_memory_mb,
            None,
            0,
            21,
        )
    };
    let java_major = crate::java::find_for_major(&state.files, required, explicit.as_deref())
        .await
        .map(|java| java.major);
    let context = context(java_major, allocated_mb, loader.as_deref(), mod_count);
    let resolution = resolve_auto(&context);
    Ok(GcPreview {
        resolved: resolution.resolved.id().to_string(),
        resolved_args: preset_args(resolution.resolved, java_major),
        reason_chain: resolution.reason_chain,
        context,
    })
}
