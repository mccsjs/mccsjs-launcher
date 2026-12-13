pub mod ai;
pub mod redact;

use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Java,
    Memory,
    Dependency,
    Conflict,
    Files,
    Graphics,
    Native,
    Hint,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    None,
    OpenModsFolder,
    InstallJava { major: u32 },
    FindContent { query: String },
    RaiseMemory { megabytes: u32 },
    ResetJvmArgs,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Diagnosis {
    pub id: &'static str,
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub subjects: Vec<String>,
    pub evidence: Option<String>,
    pub fix: Fix,
}

pub struct Context {
    pub memory: crate::config::MemoryLimits,
    pub total_memory_mb: u64,
    pub recent_mods: Vec<String>,
}

fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.find(marker).map(|at| &line[at + marker.len()..])
}

fn until<'a>(text: &'a str, stop: &[char]) -> &'a str {
    let text = text.trim_start();
    let end = text.find(stop).unwrap_or(text.len());
    text[..end].trim()
}

fn quoted(text: &str) -> Option<String> {
    let start = text.find('\'')?;
    let rest = &text[start + 1..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

fn java_from_class_version(value: &str) -> Option<u32> {
    let digits: String = value
        .trim_start()
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    let major: u32 = digits.parse().ok()?;
    (major >= 45).then(|| major - 44)
}

fn dedupe(mut values: Vec<String>) -> Vec<String> {
    values.sort();
    values.dedup();
    values
}

fn clip(line: &str) -> String {
    const LIMIT: usize = 400;
    let trimmed = line.trim();
    if trimmed.chars().count() <= LIMIT {
        return trimmed.to_string();
    }
    let clipped: String = trimmed.chars().take(LIMIT).collect();
    format!("{clipped}…")
}

/// JVM 类加载跟踪行，参与规则匹配会误报
fn is_noise(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("[Loaded ") && trimmed.ends_with(']') && trimmed.contains(" from ") {
        return true;
    }
    trimmed.starts_with('[') && trimmed.contains("][class,load]")
}

fn fatal_anchor(lines: &[&str]) -> Option<usize> {
    const ANCHORS: &[&str] = &[
        "---- minecraft crash report ----",
        "a mod crashed on startup!",
        "a fatal error has been detected by the java runtime environment",
        "exception in thread \"main\"",
        "java.lang.outofmemoryerror",
        "unrecognized option:",
        "could not create the java virtual machine",
        "a fatal exception has occurred",
        "unrecoverable",
    ];
    lines.iter().position(|line| {
        let lower = line.to_ascii_lowercase();
        ANCHORS.iter().any(|anchor| lower.contains(anchor))
    })
}

fn jar_in(line: &str) -> Option<String> {
    let at = line.find(".jar")?;
    let bytes = line.as_bytes();
    let mut start = at;
    while start > 0 {
        let character = bytes[start - 1];
        if character.is_ascii_alphanumeric() || matches!(character, b'_' | b'-' | b'.' | b'/' | b'\\') {
            start -= 1;
        } else {
            break;
        }
    }
    let name = line[start..at + 4].rsplit(['/', '\\']).next().unwrap_or("");
    (!name.is_empty()).then(|| name.to_string())
}

fn duplicate_mods(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
    let mut evidence = None;
    for line in lines {
        let lower = line.to_ascii_lowercase();
        let mut hit = false;
        if let Some(rest) = after(&lower, "duplicate mod id:") {
            hit = true;
            let index = line.len() - rest.len();
            subjects.push(until(&line[index..], &[',', ' ', ')']).to_string());
        } else if lower.contains("duplicate mod") || lower.contains("found duplicate") {
            if let Some(name) = quoted(line) {
                hit = true;
                subjects.push(name);
            }
        }
        if hit && evidence.is_none() {
            evidence = Some(clip(line));
        }
    }
    let subjects = dedupe(subjects.into_iter().filter(|v| !v.is_empty()).collect());
    if subjects.is_empty() {
        return None;
    }
    Some(Diagnosis {
        id: "duplicate-mod",
        kind: Kind::Conflict,
        title: "同一个模组安装了两次".to_string(),
        detail:
            "模组文件夹里存在同一个模组的两个副本，通常是旧文件没有删除。Minecraft 需要移除其中一个才能启动。"
                .to_string(),
        subjects,
        evidence,
        fix: Fix::OpenModsFolder,
    })
}

fn java_mismatch(lines: &[&str]) -> Option<Diagnosis> {
    for line in lines {
        if !line.contains("UnsupportedClassVersionError") {
            continue;
        }
        let needs = after(line, "class file version ").and_then(java_from_class_version);
        let has = after(line, "class file versions up to ").and_then(java_from_class_version);
        let subject = after(line, "UnsupportedClassVersionError: ")
            .map(|rest| until(rest, &[' ']).replace('/', "."))
            .filter(|value| !value.is_empty());
        let Some(needs) = needs else { continue };
        return Some(Diagnosis {
            id: "java-version",
            kind: Kind::Java,
            title: format!("此整合包需要 Java {needs}"),
            detail: match has {
                Some(has) => {
                    format!("实例使用 Java {has} 启动，但其模组是用 Java {needs} 构建的。")
                }
                None => format!("其模组是用 Java {needs} 构建的。"),
            },
            subjects: subject.into_iter().collect(),
            evidence: Some(clip(line)),
            fix: Fix::InstallJava { major: needs },
        });
    }
    None
}

fn missing_dependency(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
    let mut evidence = None;
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if !(lower.contains("which is missing")
            || lower.contains("missing or unsupported mandatory"))
        {
            continue;
        }
        if let Some(rest) = after(&lower, " of ") {
            let index = line.len() - rest.len();
            let name = until(&line[index..], &[',', '!']).to_string();
            if !name.is_empty() {
                subjects.push(name);
                if evidence.is_none() {
                    evidence = Some(clip(line));
                }
            }
        }
    }
    let subjects = dedupe(subjects);
    if subjects.is_empty() {
        return None;
    }
    let query = subjects.first().cloned().unwrap_or_default();
    Some(Diagnosis {
        id: "missing-dependency",
        kind: Kind::Dependency,
        title: if subjects.len() == 1 {
            format!("{query} 缺失")
        } else {
            format!("缺少 {} 个必需模组", subjects.len())
        },
        detail: "某个模组依赖另一个尚未安装的模组。安装它通常就能解决崩溃。".to_string(),
        subjects,
        evidence,
        fix: Fix::FindContent { query },
    })
}

fn mixin_failure(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
    let mut evidence = None;
    for line in lines {
        if line.contains("MixinApplyError")
            || line.contains("Mixin apply failed")
            || line.contains("mixin.injection.throwables")
        {
            if evidence.is_none() {
                evidence = Some(clip(line));
            }
            if let Some(rest) = after(line, "Mixin apply failed ") {
                let config = until(rest, &[' ', '-']).to_string();
                let name = config.split('.').next().unwrap_or(&config).to_string();
                if !name.is_empty() {
                    subjects.push(name);
                }
            }
        }
    }
    if evidence.is_none() {
        return None;
    }
    Some(Diagnosis {
        id: "mixin-failure",
        kind: Kind::Conflict,
        title: "有模组无法修改游戏代码".to_string(),
        detail:
            "一个模组尝试修改已被其他模组修改、或当前 Minecraft 版本已不存在的代码。更新或移除下方列出的模组通常可以解决。"
                .to_string(),
        subjects: dedupe(subjects),
        evidence,
        fix: Fix::None,
    })
}

fn out_of_memory(lines: &[&str], context: &Context) -> Option<Diagnosis> {
    let hit = lines.iter().find_map(|line| {
        after(line, "OutOfMemoryError: ").map(|rest| (line, until(rest, &['\r']).to_string()))
    })?;
    let (line, reason) = hit;
    let suggested = context
        .memory
        .suggested_max_after_oom(context.total_memory_mb);
    Some(Diagnosis {
        id: "out-of-memory",
        kind: Kind::Memory,
        title: "游戏内存不足".to_string(),
        detail: format!(
            "Java 分配内存时失败（{reason}）。此实例的内存上限为 {} MB。",
            context.memory.max_mb
        ),
        subjects: Vec::new(),
        evidence: Some(clip(line)),
        fix: suggested
            .map(|megabytes| Fix::RaiseMemory { megabytes })
            .unwrap_or(Fix::None),
    })
}

fn jvm_options(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
    let mut evidence = None;
    for line in lines {
        let mut hit = false;
        if let Some(rest) = after(line, "Unrecognized option:") {
            hit = true;
            let option = until(rest, &[' ', ',', '\r']).to_string();
            if !option.is_empty() {
                subjects.push(option);
            }
        } else if line.contains("Could not create the Java Virtual Machine") {
            hit = true;
        }
        if hit && evidence.is_none() {
            evidence = Some(clip(line));
        }
    }
    if evidence.is_none() {
        return None;
    }
    Some(Diagnosis {
        id: "jvm-arguments",
        kind: Kind::Java,
        title: "自定义 JVM 参数有误".to_string(),
        detail: "Java 无法识别实例附加的 JVM 参数（拼写错误或当前 Java 不支持）。清空自定义 JVM 参数后重试通常就能启动。".to_string(),
        subjects: dedupe(subjects),
        evidence,
        fix: Fix::ResetJvmArgs,
    })
}

const JAVA_TOO_NEW_MARKERS: &[&str] = &[
    "because module java.base does not export",
    "NoSuchFieldException: ucp",
    "NashornScriptEngineFactory",
    "ClassNotFoundException: java.lang.invoke.LambdaMetafactory",
    "Unable to make protected final java.lang.Class java.lang.ClassLoader.defineClass",
];

fn java_too_old(lines: &[&str]) -> Option<Diagnosis> {
    let hit = lines.iter().find(|line| {
        let lower = line.to_ascii_lowercase();
        (lower.contains("compatibility level java_") && lower.contains("could not be set"))
            || lower.contains("not supported by the active jre")
    })?;
    let needed = hit
        .split("JAVA_")
        .nth(1)
        .and_then(|rest| rest.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().ok());
    // 报错行常带 `(Java 21.0, ASM ...)`，提取实际运行版本以便给出精准摘要
    let actual = hit
        .split("(Java ")
        .nth(1)
        .and_then(|rest| rest.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().ok());
    let detail = match (needed, actual) {
        (Some(need), Some(have)) => format!(
            "当前使用的 Java {have} 过旧，加载器或模组需要 Java {need} 才能运行。请在实例设置中切换到 Java {need} 或更高版本。"
        ),
        (Some(need), None) => format!(
            "加载器或模组需要 Java {need}，当前 Java 版本过低。请在实例设置中切换到 Java {need} 或更高版本。"
        ),
        _ => "加载器或模组需要更高版本的 Java，当前 Java 不满足。请安装对应版本后，在实例设置中选择它。".to_string(),
    };
    let subjects = match (needed, actual) {
        (Some(need), Some(have)) => vec![format!("当前 Java {have}"), format!("需要 Java {need}")],
        (Some(need), None) => vec![format!("需要 Java {need}")],
        _ => Vec::new(),
    };
    Some(Diagnosis {
        id: "java-too-old",
        kind: Kind::Java,
        title: "Java 版本过低".to_string(),
        detail,
        subjects,
        evidence: Some(clip(hit)),
        fix: needed.map_or(Fix::None, |major| Fix::InstallJava { major }),
    })
}

fn java_too_new(lines: &[&str]) -> Option<Diagnosis> {
    let hit = lines.iter().find(|line| {
        JAVA_TOO_NEW_MARKERS
            .iter()
            .any(|marker| line.contains(marker))
    })?;
    Some(Diagnosis {
        id: "java-too-new",
        kind: Kind::Java,
        title: "Java 版本过高".to_string(),
        detail: "这个游戏版本或加载器是在旧版 Java 上构建的，当前 Java 太新。请改用对应版本的 Java（1.16 及以下通常用 Java 8，1.17–1.20 用 Java 17）。".to_string(),
        subjects: Vec::new(),
        evidence: Some(clip(hit)),
        fix: Fix::None,
    })
}

const GRAPHICS_MARKERS: &[&str] = &[
    "The driver does not appear to support OpenGL",
    "Couldn't set pixel format",
    "Failed to set pixel format",
    "Pixel format not accelerated",
];

fn graphics(lines: &[&str]) -> Option<Diagnosis> {
    let hit = lines
        .iter()
        .find(|line| GRAPHICS_MARKERS.iter().any(|marker| line.contains(marker)))?;
    Some(Diagnosis {
        id: "graphics",
        kind: Kind::Graphics,
        title: "显卡驱动不支持 OpenGL".to_string(),
        detail: "更新显卡驱动后重试。如果在远程桌面或虚拟机里运行，请改在本机运行，或切换到独立显卡。".to_string(),
        subjects: Vec::new(),
        evidence: Some(clip(hit)),
        fix: Fix::None,
    })
}

const NATIVE_MARKERS: &[(&str, &str)] = &[
    ("AlLibAlcCleanup", "OpenAL 音频组件"),
    ("libopenal.so", "OpenAL 音频组件"),
    ("glfw.dll", "GLFW 窗口组件"),
    ("libglfw.so", "GLFW 窗口组件"),
    ("ig7icd64.dll", "Intel 显卡驱动"),
];

fn native_crash(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects: Vec<String> = Vec::new();
    let mut evidence = None;
    for line in lines {
        for (marker, subject) in NATIVE_MARKERS {
            if line.contains(marker) {
                if !subjects.iter().any(|item| item == subject) {
                    subjects.push((*subject).to_string());
                }
                if evidence.is_none() {
                    evidence = Some(clip(line));
                }
            }
        }
    }
    if subjects.is_empty() {
        return None;
    }
    Some(Diagnosis {
        id: "native-crash",
        kind: Kind::Native,
        title: "原生组件崩溃".to_string(),
        detail: "崩溃发生在 Java 之外的本地组件里（常见于显卡驱动、音频或窗口库）。更新显卡与声卡驱动，或关闭 Discord / Steam 的游戏内覆盖后再试。".to_string(),
        subjects,
        evidence,
        fix: Fix::None,
    })
}

const CORRUPT_MARKERS: &[&str] = &[
    "invalid or corrupt jarfile",
    "zip end header not found",
    "error opening zip file",
    "java.util.zip.zipexception",
];

fn corrupt_files(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects: Vec<String> = Vec::new();
    let mut evidence = None;
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if !CORRUPT_MARKERS.iter().any(|marker| lower.contains(marker)) {
            continue;
        }
        if evidence.is_none() {
            evidence = Some(clip(line));
        }
        if let Some(jar) = jar_in(line) {
            if !subjects.contains(&jar) {
                subjects.push(jar);
            }
        }
    }
    let evidence = evidence?;
    Some(Diagnosis {
        id: "corrupt-files",
        kind: Kind::Files,
        title: "有 jar 文件损坏".to_string(),
        detail: "游戏读取 jar 压缩包时发现内容损坏或被截断，通常是下载不完整。重新下载下方列出的文件，或清理模组文件夹里对应的旧文件。".to_string(),
        subjects,
        evidence: Some(evidence),
        fix: Fix::None,
    })
}

fn recent_mods(context: &Context) -> Diagnosis {
    Diagnosis {
        id: "recent-mods",
        kind: Kind::Hint,
        title: format!("最近改动过 {} 个模组", context.recent_mods.len()),
        detail: "崩溃前 24 小时内安装或更新过以下模组，可以先禁用它们再逐个排查。".to_string(),
        subjects: context.recent_mods.clone(),
        evidence: None,
        fix: Fix::None,
    }
}

fn analyze_lines(lines: &[&str], context: &Context) -> Vec<Diagnosis> {
    [
        duplicate_mods(lines),
        java_mismatch(lines),
        java_too_old(lines),
        missing_dependency(lines),
        out_of_memory(lines, context),
        mixin_failure(lines),
        jvm_options(lines),
        java_too_new(lines),
        graphics(lines),
        native_crash(lines),
        corrupt_files(lines),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn with_recent(mut found: Vec<Diagnosis>, context: &Context) -> Vec<Diagnosis> {
    if !found.is_empty() && !context.recent_mods.is_empty() {
        found.push(recent_mods(context));
    }
    found
}

pub fn analyze(text: &str, context: &Context) -> Vec<Diagnosis> {
    let lines: Vec<&str> = text.lines().filter(|line| !is_noise(line)).collect();
    if let Some(start) = fatal_anchor(&lines) {
        let anchored = analyze_lines(&lines[start..], context);
        if !anchored.is_empty() {
            return with_recent(anchored, context);
        }
    }
    with_recent(analyze_lines(&lines, context), context)
}

/// 选出首要可操作诊断，供启动失败弹窗展示
pub fn primary(found: &[Diagnosis]) -> Option<&Diagnosis> {
    found
        .iter()
        .find(|item| item.kind != Kind::Hint && item.id != "recent-mods" && item.fix != Fix::None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> Context {
        Context {
            memory: crate::config::MemoryLimits::new(512, 4096).unwrap(),
            total_memory_mb: 16_384,
            recent_mods: Vec::new(),
        }
    }

    #[test]
    fn names_the_mod_that_appears_twice() {
        let found = analyze("[main/ERROR]: Duplicate mod ID: sodium", &context());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "duplicate-mod");
        assert_eq!(found[0].kind, Kind::Conflict);
        assert_eq!(found[0].subjects, vec!["sodium".to_string()]);
        assert_eq!(found[0].fix, Fix::OpenModsFolder);
    }

    #[test]
    fn reads_the_required_java_release_from_the_class_version() {
        let line = "java.lang.UnsupportedClassVersionError: net/example/Mod has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0";
        let found = analyze(line, &context());
        assert_eq!(found[0].id, "java-version");
        assert_eq!(found[0].kind, Kind::Java);
        assert_eq!(found[0].title, "此整合包需要 Java 21");
        assert!(found[0].detail.contains("Java 17"));
        assert_eq!(found[0].fix, Fix::InstallJava { major: 21 });
    }

    #[test]
    fn picks_the_dependency_out_of_a_fabric_message() {
        let line = "Mod 'Sodium' (sodium) 0.5.3 requires version 0.90.0 or later of fabric-api, which is missing!";
        let found = analyze(line, &context());
        assert_eq!(found[0].id, "missing-dependency");
        assert_eq!(found[0].kind, Kind::Dependency);
        assert_eq!(found[0].subjects, vec!["fabric-api".to_string()]);
        assert_eq!(
            found[0].fix,
            Fix::FindContent {
                query: "fabric-api".to_string()
            }
        );
    }

    #[test]
    fn suggests_more_memory_than_the_instance_has() {
        let found = analyze("java.lang.OutOfMemoryError: Java heap space", &context());
        assert_eq!(found[0].id, "out-of-memory");
        assert_eq!(found[0].kind, Kind::Memory);
        assert!(found[0].detail.contains("4096 MB"));
        assert_eq!(found[0].fix, Fix::RaiseMemory { megabytes: 8192 });
    }

    #[test]
    fn does_not_suggest_more_memory_than_the_machine_has() {
        let context = Context {
            memory: crate::config::MemoryLimits::new(512, 4096).unwrap(),
            total_memory_mb: 6144,
            recent_mods: Vec::new(),
        };
        let found = analyze("java.lang.OutOfMemoryError: Java heap space", &context);
        assert_eq!(found[0].fix, Fix::RaiseMemory { megabytes: 6144 });
    }

    #[test]
    fn points_at_a_bad_custom_jvm_option() {
        let found = analyze(
            "Unrecognized option: -XX:+UseZGC\nCould not create the Java Virtual Machine.",
            &context(),
        );
        assert_eq!(found[0].id, "jvm-arguments");
        assert_eq!(found[0].subjects, vec!["-XX:+UseZGC".to_string()]);
        assert_eq!(found[0].fix, Fix::ResetJvmArgs);
    }

    #[test]
    fn recognizes_java_that_is_too_new() {
        let found = analyze("java.lang.NoSuchFieldException: ucp", &context());
        assert_eq!(found[0].id, "java-too-new");
        assert_eq!(found[0].fix, Fix::None);
    }

    #[test]
    fn recognizes_compatibility_level_too_high() {
        let text = "Caused by: java.lang.IllegalArgumentException: The requested compatibility level JAVA_25 could not be set. Level is not supported by the active JRE or ASM version (Java 21.0, ASM 9.9 (ASM10_EXPERIMENTAL))";
        let found = analyze(text, &context());
        assert_eq!(found[0].id, "java-too-old");
        assert_eq!(found[0].fix, Fix::InstallJava { major: 25 });
        assert!(found[0].detail.contains("Java 21"));
        assert!(found[0].detail.contains("Java 25"));
        assert_eq!(found[0].subjects, vec!["当前 Java 21", "需要 Java 25"]);
    }

    #[test]
    fn recognizes_an_opengl_rejection() {
        let found = analyze("Pixel format not accelerated", &context());
        assert_eq!(found[0].id, "graphics");
        assert_eq!(found[0].kind, Kind::Graphics);
    }

    #[test]
    fn names_the_native_component_from_an_hs_err_file() {
        let found = analyze(
            "# Problematic frame:\nC  [ig7icd64.dll+0x1234]",
            &context(),
        );
        assert_eq!(found[0].id, "native-crash");
        assert_eq!(found[0].kind, Kind::Native);
        assert_eq!(found[0].subjects, vec!["Intel 显卡驱动".to_string()]);
    }

    #[test]
    fn primary_skips_hints_and_returns_actionable_cause() {
        let context = Context {
            memory: crate::config::MemoryLimits::new(512, 4096).unwrap(),
            total_memory_mb: 16_384,
            recent_mods: vec!["create-1.20.1.jar".to_string()],
        };
        let found = analyze("java.lang.OutOfMemoryError: Java heap space", &context);
        let chosen = primary(&found).expect("expected a primary cause");
        assert_eq!(chosen.id, "out-of-memory");
        assert_eq!(chosen.kind, Kind::Memory);
    }

    #[test]
    fn lists_recent_mods_only_next_to_another_cause() {
        let context = Context {
            memory: crate::config::MemoryLimits::new(512, 4096).unwrap(),
            total_memory_mb: 16_384,
            recent_mods: vec!["create-1.20.1.jar".to_string()],
        };
        let found = analyze("java.lang.OutOfMemoryError: Java heap space", &context);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].id, "recent-mods");
        assert_eq!(found[1].kind, Kind::Hint);
        assert!(analyze("[main/INFO]: Loading 12 mods", &context).is_empty());
    }

    #[test]
    fn reports_the_mod_behind_a_failed_mixin() {
        let line = "Mixin apply failed sodium.mixins.json:MixinWorldRenderer -> net.minecraft.Foo";
        let found = analyze(line, &context());
        assert_eq!(found[0].id, "mixin-failure");
        assert_eq!(found[0].subjects, vec!["sodium".to_string()]);
    }

    #[test]
    fn a_clean_log_produces_nothing() {
        let log = "[main/INFO]: Loading 120 mods\n[main/INFO]: Stopping worker threads";
        assert!(analyze(log, &context()).is_empty());
    }

    #[test]
    fn ignores_jvm_class_load_noise() {
        let log = "[Loaded java.lang.OutOfMemoryError from C:\\jdk\\lib\\modules]\n[0.5s][info][class,load] java.util.zip.ZipException source: jrt:/java.base";
        assert!(analyze(log, &context()).is_empty());
    }

    #[test]
    fn anchors_on_the_last_fatal_section() {
        let log = "[main/WARN]: a mod handled java.lang.OutOfMemoryError internally\n\
                   ---- Minecraft Crash Report ----\n\
                   Mixin apply failed create.mixins.json:MixinFoo -> net.minecraft.Bar";
        let found = analyze(log, &context());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "mixin-failure");
    }

    #[test]
    fn keeps_the_evidence_line() {
        let line = "java.lang.UnsupportedClassVersionError: net/example/Mod has been compiled by a more recent version of the Java Runtime (class file version 65.0)";
        let found = analyze(line, &context());
        assert_eq!(found[0].evidence.as_deref(), Some(line));
    }

    #[test]
    fn spots_a_corrupt_jar_name() {
        let found = analyze(
            "java.util.zip.ZipException: zip END header not found\n\tat ...\nError opening zip file mods/create-1.20.1.jar",
            &context(),
        );
        assert_eq!(found[0].id, "corrupt-files");
        assert_eq!(found[0].kind, Kind::Files);
        assert_eq!(found[0].subjects, vec!["create-1.20.1.jar".to_string()]);
    }
}
