pub mod redact;

use serde::Serialize;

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
    pub title: String,
    pub detail: String,
    pub subjects: Vec<String>,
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

fn duplicate_mods(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = after(&lower, "duplicate mod id:") {
            let index = line.len() - rest.len();
            subjects.push(until(&line[index..], &[',', ' ', ')']).to_string());
        } else if lower.contains("duplicate mod") || lower.contains("found duplicate") {
            if let Some(name) = quoted(line) {
                subjects.push(name);
            }
        }
    }
    let subjects = dedupe(subjects.into_iter().filter(|v| !v.is_empty()).collect());
    if subjects.is_empty() {
        return None;
    }
    Some(Diagnosis {
        id: "duplicate-mod",
        title: "同一个模组安装了两次".to_string(),
        detail:
            "模组文件夹里存在同一个模组的两个副本，通常是旧文件没有删除。Minecraft 需要移除其中一个才能启动。"
                .to_string(),
        subjects,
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
            title: format!("此整合包需要 Java {needs}"),
            detail: match has {
                Some(has) => {
                    format!("实例使用 Java {has} 启动，但其模组是用 Java {needs} 构建的。")
                }
                None => format!("其模组是用 Java {needs} 构建的。"),
            },
            subjects: subject.into_iter().collect(),
            fix: Fix::InstallJava { major: needs },
        });
    }
    None
}

fn missing_dependency(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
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
        title: if subjects.len() == 1 {
            format!("{query} 缺失")
        } else {
            format!("缺少 {} 个必需模组", subjects.len())
        },
        detail: "某个模组依赖另一个尚未安装的模组。安装它通常就能解决崩溃。".to_string(),
        subjects,
        fix: Fix::FindContent { query },
    })
}

fn mixin_failure(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
    let mut hit = false;
    for line in lines {
        if line.contains("MixinApplyError")
            || line.contains("Mixin apply failed")
            || line.contains("mixin.injection.throwables")
        {
            hit = true;
            if let Some(rest) = after(line, "Mixin apply failed ") {
                let config = until(rest, &[' ', '-']).to_string();
                let name = config.split('.').next().unwrap_or(&config).to_string();
                if !name.is_empty() {
                    subjects.push(name);
                }
            }
        }
    }
    if !hit {
        return None;
    }
    Some(Diagnosis {
        id: "mixin-failure",
        title: "有模组无法修改游戏代码".to_string(),
        detail:
            "一个模组尝试修改已被其他模组修改、或当前 Minecraft 版本已不存在的代码。更新或移除下方列出的模组通常可以解决。"
                .to_string(),
        subjects: dedupe(subjects),
        fix: Fix::None,
    })
}

fn out_of_memory(lines: &[&str], context: &Context) -> Option<Diagnosis> {
    let reason = lines.iter().find_map(|line| {
        after(line, "OutOfMemoryError: ").map(|rest| until(rest, &['\r']).to_string())
    })?;
    let suggested = context
        .memory
        .suggested_max_after_oom(context.total_memory_mb);
    Some(Diagnosis {
        id: "out-of-memory",
        title: "游戏内存不足".to_string(),
        detail: format!(
            "Java 分配内存时失败（{reason}）。此实例的内存上限为 {} MB。",
            context.memory.max_mb
        ),
        subjects: Vec::new(),
        fix: suggested
            .map(|megabytes| Fix::RaiseMemory { megabytes })
            .unwrap_or(Fix::None),
    })
}

fn jvm_options(lines: &[&str]) -> Option<Diagnosis> {
    let mut subjects = Vec::new();
    let mut hit = false;
    for line in lines {
        if let Some(rest) = after(line, "Unrecognized option:") {
            hit = true;
            let option = until(rest, &[' ', ',', '\r']).to_string();
            if !option.is_empty() {
                subjects.push(option);
            }
        } else if line.contains("Could not create the Java Virtual Machine") {
            hit = true;
        }
    }
    if !hit {
        return None;
    }
    Some(Diagnosis {
        id: "jvm-arguments",
        title: "自定义 JVM 参数有误".to_string(),
        detail: "Java 无法识别实例附加的 JVM 参数（拼写错误或当前 Java 不支持）。清空自定义 JVM 参数后重试通常就能启动。".to_string(),
        subjects: dedupe(subjects),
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

fn java_too_new(lines: &[&str]) -> Option<Diagnosis> {
    let hit = lines.iter().any(|line| {
        JAVA_TOO_NEW_MARKERS
            .iter()
            .any(|marker| line.contains(marker))
    });
    if !hit {
        return None;
    }
    Some(Diagnosis {
        id: "java-too-new",
        title: "Java 版本过高".to_string(),
        detail: "这个游戏版本或加载器是在旧版 Java 上构建的，当前 Java 太新。请改用对应版本的 Java（1.16 及以下通常用 Java 8，1.17–1.20 用 Java 17）。".to_string(),
        subjects: Vec::new(),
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
        .any(|line| GRAPHICS_MARKERS.iter().any(|marker| line.contains(marker)));
    if !hit {
        return None;
    }
    Some(Diagnosis {
        id: "graphics",
        title: "显卡驱动不支持 OpenGL".to_string(),
        detail: "更新显卡驱动后重试。如果在远程桌面或虚拟机里运行，请改在本机运行，或切换到独立显卡。".to_string(),
        subjects: Vec::new(),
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
    for line in lines {
        for (marker, subject) in NATIVE_MARKERS {
            if line.contains(marker) && !subjects.iter().any(|item| item == subject) {
                subjects.push((*subject).to_string());
            }
        }
    }
    if subjects.is_empty() {
        return None;
    }
    Some(Diagnosis {
        id: "native-crash",
        title: "原生组件崩溃".to_string(),
        detail: "崩溃发生在 Java 之外的本地组件里（常见于显卡驱动、音频或窗口库）。更新显卡与声卡驱动，或关闭 Discord / Steam 的游戏内覆盖后再试。".to_string(),
        subjects,
        fix: Fix::None,
    })
}

fn recent_mods(context: &Context) -> Diagnosis {
    Diagnosis {
        id: "recent-mods",
        title: format!("最近改动过 {} 个模组", context.recent_mods.len()),
        detail: "崩溃前 24 小时内安装或更新过以下模组，可以先禁用它们再逐个排查。".to_string(),
        subjects: context.recent_mods.clone(),
        fix: Fix::None,
    }
}

pub fn analyze(text: &str, context: &Context) -> Vec<Diagnosis> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found: Vec<Diagnosis> = [
        duplicate_mods(&lines),
        java_mismatch(&lines),
        missing_dependency(&lines),
        out_of_memory(&lines, context),
        mixin_failure(&lines),
        jvm_options(&lines),
        java_too_new(&lines),
        graphics(&lines),
        native_crash(&lines),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !found.is_empty() && !context.recent_mods.is_empty() {
        found.push(recent_mods(context));
    }
    found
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
        assert_eq!(found[0].subjects, vec!["sodium".to_string()]);
        assert_eq!(found[0].fix, Fix::OpenModsFolder);
    }

    #[test]
    fn reads_the_required_java_release_from_the_class_version() {
        let line = "java.lang.UnsupportedClassVersionError: net/example/Mod has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0";
        let found = analyze(line, &context());
        assert_eq!(found[0].id, "java-version");
        assert_eq!(found[0].title, "此整合包需要 Java 21");
        assert!(found[0].detail.contains("Java 17"));
        assert_eq!(found[0].fix, Fix::InstallJava { major: 21 });
    }

    #[test]
    fn picks_the_dependency_out_of_a_fabric_message() {
        let line = "Mod 'Sodium' (sodium) 0.5.3 requires version 0.90.0 or later of fabric-api, which is missing!";
        let found = analyze(line, &context());
        assert_eq!(found[0].id, "missing-dependency");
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
        let found = analyze(
            "java.lang.NoSuchFieldException: ucp",
            &context(),
        );
        assert_eq!(found[0].id, "java-too-new");
        assert_eq!(found[0].fix, Fix::None);
    }

    #[test]
    fn recognizes_an_opengl_rejection() {
        let found = analyze("Pixel format not accelerated", &context());
        assert_eq!(found[0].id, "graphics");
    }

    #[test]
    fn names_the_native_component_from_an_hs_err_file() {
        let found = analyze(
            "# Problematic frame:\nC  [ig7icd64.dll+0x1234]",
            &context(),
        );
        assert_eq!(found[0].id, "native-crash");
        assert_eq!(found[0].subjects, vec!["Intel 显卡驱动".to_string()]);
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
}
