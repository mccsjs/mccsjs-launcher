use super::evidence::{Evidence, Parsed, Source};
use super::{Confidence, Context, Diagnosis, Fix, Kind};

pub struct Candidate {
    pub diagnosis: Diagnosis,
    pub rank: u8,
    pub priority: u8,
}

enum FixKind {
    None,
    OpenMods,
}

struct Rule {
    id: &'static str,
    kind: Kind,
    title: &'static str,
    detail: &'static str,
    any: &'static [&'static str],
    requires: &'static [&'static str],
    requires_any: &'static [&'static str],
    excludes: &'static [&'static str],
    priority: u8,
    confidence: Confidence,
    fix: FixKind,
}

const RULES: &[Rule] = &[
    Rule {
        id: "openj9",
        kind: Kind::Java,
        title: "不支持 OpenJ9 虚拟机",
        detail: "部分模组或加载器与 OpenJ9 不兼容，请改用 HotSpot 版 Java（如 Temurin、Microsoft OpenJDK）。",
        any: &["openj9", "open j9 is not supported", ".j9vminternals."],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 40,
        confidence: Confidence::High,
        fix: FixKind::None,
    },
    Rule {
        id: "graphics",
        kind: Kind::Graphics,
        title: "显卡驱动不支持 OpenGL",
        detail: "更新显卡驱动后重试。如果在远程桌面或虚拟机里运行，请改在本机运行，或切换到独立显卡。",
        any: &[
            "the driver does not appear to support opengl",
            "couldn't set pixel format",
            "failed to set pixel format",
            "pixel format not accelerated",
            "wgl: the driver does not appear to support opengl",
            "glfw error 65542",
            "failed to create window",
            "glfw: failed to initialize",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 80,
        confidence: Confidence::High,
        fix: FixKind::None,
    },
    Rule {
        id: "incompatible-mods",
        kind: Kind::Conflict,
        title: "模组之间不兼容",
        detail: "加载器检测到多个模组互相冲突，或模组不兼容当前游戏版本。请按日志中的模组列表更新或移除冲突项。",
        any: &[
            "incompatible mods found",
            "some of your mods are incompatible with the game or each other",
            "mod resolution encountered an incompatible mod set",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &["which is missing"],
        priority: 85,
        confidence: Confidence::High,
        fix: FixKind::OpenMods,
    },
    Rule {
        id: "forge-incomplete",
        kind: Kind::Files,
        title: "Forge 安装不完整",
        detail: "看不到 Forge 的启动目标或核心文件，请重新安装该版本的 Forge/NeoForge。",
        any: &[
            "cannot find launch target fmlclient",
            "cannot find launch target",
            "invalid paths argument",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 85,
        confidence: Confidence::High,
        fix: FixKind::None,
    },
    Rule {
        id: "main-class",
        kind: Kind::Files,
        title: "游戏核心文件缺失",
        detail: "启动所需的客户端 jar 或加载器文件不完整，请重新下载该版本或重装加载器。",
        any: &[
            "could not find or load main class",
            "unable to access jarfile",
            "classnotfoundexception: net.fabricmc.loader.impl.launch.knot.knotclient",
            "classnotfoundexception: net.minecraftforge",
            "classnotfoundexception: cpw.mods.bootstraplauncher",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 85,
        confidence: Confidence::High,
        fix: FixKind::None,
    },
    Rule {
        id: "mod-config",
        kind: Kind::Files,
        title: "模组配置文件错误",
        detail: "某个模组的配置文件无法解析，通常因手动编辑出错或与模组版本不匹配。检查最近修改过的配置文件。",
        any: &[
            "fatal error trying to load config",
            "failed loading config",
            "could not load config",
            "error loading config",
            "failed to load config",
            "invalid config file",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 60,
        confidence: Confidence::Medium,
        fix: FixKind::None,
    },
    Rule {
        id: "nightconfig-bug",
        kind: Kind::Files,
        title: "配置文件解析失败",
        detail: "NightConfig 在读取配置文件时抛出异常，多为配置文件被截断或写入了非法内容。删除对应配置文件后重新启动会重置为默认值。",
        any: &["com.electronwill.nightconfig", "tomatartwork", "nightconfig"],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 55,
        confidence: Confidence::Medium,
        fix: FixKind::None,
    },
    Rule {
        id: "datapack",
        kind: Kind::Files,
        title: "数据包解析失败",
        detail: "世界或存档中的数据包不是当前游戏版本支持的格式，移除最近加入的数据包后重试。",
        any: &[
            "couldn't parse data file",
            "failed to load datapack",
            "error loading datapack",
            "unable to parse data pack",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 45,
        confidence: Confidence::Medium,
        fix: FixKind::None,
    },
    Rule {
        id: "auth",
        kind: Kind::Hint,
        title: "账号登录验证失败",
        detail: "登录令牌可能已过期，或网络无法连接认证服务器。请在账号页重新登录后再试。",
        any: &[
            "invalid session",
            "failed to login",
            "authenticationexception",
            "failed to authenticate",
            "user not authenticated",
            "session has expired",
            "multiplayer.disconnect.authservers_down",
            "invalid token",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 30,
        confidence: Confidence::Medium,
        fix: FixKind::None,
    },
    Rule {
        id: "mixin-tweaker",
        kind: Kind::Conflict,
        title: "MixinTweaker 初始化失败",
        detail: "旧版 Mixin 引导在启动早期失败，常见于加载器版本与模组不匹配。更新加载器或移除使用 MixinTweaker 的旧模组。",
        any: &["mixintweaker"],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 78,
        confidence: Confidence::High,
        fix: FixKind::OpenMods,
    },
    Rule {
        id: "api-mismatch",
        kind: Kind::Conflict,
        title: "模组与游戏版本不匹配",
        detail: "模组调用了当前游戏版本中不存在的方法或字段，通常是模组不支持该 Minecraft 版本。更新或移除相关模组。",
        any: &[
            "nosuchmethoderror",
            "nosuchfielderror",
            "abstractmethoderror",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &["nosuchfieldexception: ucp"],
        priority: 65,
        confidence: Confidence::Medium,
        fix: FixKind::OpenMods,
    },
    Rule {
        id: "native-lib",
        kind: Kind::Native,
        title: "本地库加载失败",
        detail: "游戏无法加载某个本地动态库（.dll / .so），常见于系统缺少运行库、架构不匹配或文件被安全软件拦截。",
        any: &["unsatisfiedlinkerror", "can't load library", "could not load library"],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 60,
        confidence: Confidence::Medium,
        fix: FixKind::None,
    },
    Rule {
        id: "java-too-new",
        kind: Kind::Java,
        title: "Java 版本过高",
        detail: "这个游戏版本或加载器是在旧版 Java 上构建的，当前 Java 太新。请改用对应版本的 Java（1.16 及以下通常用 Java 8，1.17–1.20 用 Java 17）。",
        any: &[
            "because module java.base does not export",
            "module java.base does not open",
            "nosuchfieldexception: ucp",
            "nashornscriptenginefactory",
            "classnotfoundexception: java.lang.invoke.lambdametafactory",
            "unable to make protected final",
            "inaccessibleobjectexception",
        ],
        requires: &[],
        requires_any: &[],
        excludes: &[],
        priority: 80,
        confidence: Confidence::High,
        fix: FixKind::None,
    },
];

const MANUAL_MARKER: &str = "manually triggered debug crash";
const IGNORED_STACK_PREFIXES: &[&str] = &[
    "java.",
    "javax.",
    "jdk.",
    "sun.",
    "com.sun.",
    "net.minecraft.",
    "com.mojang.",
    "org.lwjgl.",
    "cpw.mods.",
    "net.minecraftforge.",
    "net.neoforged.",
    "net.fabricmc.loader.",
    "org.spongepowered.",
    "org.apache.",
    "it.unimi.dsi.",
    "com.google.",
    "io.netty.",
];

fn clip(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= 400 {
        trimmed.to_string()
    } else {
        format!("{}…", trimmed.chars().take(400).collect::<String>())
    }
}

fn dedupe(values: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = value.trim().to_string();
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

fn until<'a>(text: &'a str, stop: &[char]) -> &'a str {
    let text = text.trim_start();
    let end = text.find(stop).unwrap_or(text.len());
    text[..end].trim()
}

fn after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    text.find(marker).map(|at| &text[at + marker.len()..])
}

fn candidate(
    id: &'static str,
    kind: Kind,
    title: String,
    detail: String,
    subjects: Vec<String>,
    fix: Fix,
    priority: u8,
    confidence: Confidence,
    items: Vec<&Evidence>,
) -> Candidate {
    let rank = items
        .iter()
        .map(|item| item.source.rank())
        .max()
        .unwrap_or(0);
    let evidence_list: Vec<Evidence> = items.into_iter().take(4).cloned().collect();
    let evidence = evidence_list.first().map(|item| clip(&item.text));
    Candidate {
        diagnosis: Diagnosis {
            id,
            kind,
            title,
            detail,
            subjects: dedupe(subjects),
            evidence,
            evidence_list,
            mods: Vec::new(),
            confidence,
            fix,
        },
        rank,
        priority,
    }
}

struct Pass<'a> {
    usable: Vec<&'a Evidence>,
    combined: String,
    context: &'a Context,
}

impl<'a> Pass<'a> {
    fn new(parsed: &'a Parsed, context: &'a Context) -> Self {
        let usable: Vec<&Evidence> = parsed
            .evidence
            .iter()
            .filter(|item| item.source != Source::LogInfo)
            .collect();
        let combined = usable
            .iter()
            .map(|item| item.text.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            usable,
            combined,
            context,
        }
    }

    fn hits(&self, markers: &[&str]) -> Vec<&'a Evidence> {
        self.usable
            .iter()
            .copied()
            .filter(|item| {
                let lower = item.text.to_ascii_lowercase();
                markers.iter().any(|marker| lower.contains(marker))
            })
            .collect()
    }

    fn hits_where<F: Fn(&str) -> bool>(&self, check: F) -> Vec<&'a Evidence> {
        self.usable
            .iter()
            .copied()
            .filter(|item| check(&item.text.to_ascii_lowercase()))
            .collect()
    }

    fn static_rules(&self) -> Vec<Candidate> {
        let mut out = Vec::new();
        for rule in RULES {
            if !rule
                .requires
                .iter()
                .all(|marker| self.combined.contains(marker))
            {
                continue;
            }
            if !rule.requires_any.is_empty()
                && !rule
                    .requires_any
                    .iter()
                    .any(|marker| self.combined.contains(marker))
            {
                continue;
            }
            let items: Vec<&Evidence> = self
                .hits(rule.any)
                .into_iter()
                .filter(|item| {
                    let lower = item.text.to_ascii_lowercase();
                    !rule.excludes.iter().any(|marker| lower.contains(marker))
                })
                .take(4)
                .collect();
            if items.is_empty() {
                continue;
            }
            let fix = match rule.fix {
                FixKind::None => Fix::None,
                FixKind::OpenMods => Fix::OpenModsFolder,
            };
            out.push(candidate(
                rule.id,
                rule.kind,
                rule.title.to_string(),
                rule.detail.to_string(),
                Vec::new(),
                fix,
                rule.priority,
                rule.confidence.clone(),
                items,
            ));
        }
        out
    }

    fn manual(&self) -> Option<Candidate> {
        let items = self.hits(&[MANUAL_MARKER]);
        if items.is_empty() {
            return None;
        }
        Some(candidate(
            "manual-debug-crash",
            Kind::Hint,
            "手动触发的调试崩溃".to_string(),
            "这是按 F3+C 手动触发的调试崩溃，不是真正的故障，忽略即可。".to_string(),
            Vec::new(),
            Fix::None,
            100,
            Confidence::High,
            items,
        ))
    }

    fn out_of_memory(&self) -> Option<Candidate> {
        let items = self.hits_where(|lower| {
            lower.contains("java.lang.outofmemoryerror")
                || lower.contains("out of memory error")
                || lower.contains("the system is out of physical ram")
                || lower.contains("insufficient memory for the java runtime environment")
                || lower.contains("native memory allocation (malloc) failed")
                || lower.contains("outofmemoryerror:")
        });
        if items.is_empty() {
            return None;
        }
        let reason = items
            .iter()
            .find_map(|item| {
                after(&item.text, "OutOfMemoryError:")
                    .or_else(|| after(&item.text, "OutOfMemoryError :"))
                    .map(|rest| until(rest, &['\r', '\n']).to_string())
            })
            .unwrap_or_else(|| "内存不足".to_string());
        let suggested = self
            .context
            .memory
            .suggested_max_after_oom(self.context.total_memory_mb);
        let detail = format!(
            "Java 分配内存时失败（{reason}）。此实例的内存上限为 {} MB。",
            self.context.memory.max_mb
        );
        Some(candidate(
            "out-of-memory",
            Kind::Memory,
            "游戏内存不足".to_string(),
            detail,
            Vec::new(),
            suggested
                .map(|megabytes| Fix::RaiseMemory { megabytes })
                .unwrap_or(Fix::None),
            90,
            Confidence::High,
            items,
        ))
    }

    fn heap_reservation(&self) -> Option<Candidate> {
        let items = self.hits(&[
            "could not reserve enough space for",
            "invalid maximum heap size",
            "maximum heap size is too large",
            "initial heap size set to a larger value than the maximum heap size",
            "invalid initial heap size",
        ]);
        if items.is_empty() {
            return None;
        }
        let reserve = items.iter().any(|item| {
            item.text
                .to_ascii_lowercase()
                .contains("could not reserve enough space")
        });
        let detail = if reserve {
            "Java 无法为堆预留所设内存，常见于内存上限设得过大或使用了 32 位 Java。调低实例内存上限并确认使用 64 位 Java。".to_string()
        } else {
            "JVM 不接受这个堆内存参数（初始值大于上限，或数值超出范围）。检查内存设置与自定义 JVM 参数。".to_string()
        };
        Some(candidate(
            "heap-reservation",
            Kind::Memory,
            "内存分配设置无效".to_string(),
            detail,
            Vec::new(),
            Fix::None,
            85,
            Confidence::High,
            items,
        ))
    }

    fn java_version(&self) -> Option<Candidate> {
        let items = self.hits(&["unsupportedclassversionerror"]);
        let item = *items.first()?;
        let line = &item.text;
        let needs = after(line, "class file version ")
            .or_else(|| after(line, "class file major version "))
            .and_then(java_from_class_version);
        let has = after(line, "class file versions up to ").and_then(java_from_class_version);
        if let Some(needs) = needs {
            let subject = after(line, "UnsupportedClassVersionError:")
                .map(|rest| until(rest, &[' ']).replace('/', "."))
                .filter(|value| !value.is_empty());
            let detail = match has {
                Some(has) => format!("实例使用 Java {has} 启动，但加载的模组是用 Java {needs} 构建的。"),
                None => format!("加载的模组是用 Java {needs} 构建的，需要更高版本的 Java。"),
            };
            return Some(candidate(
                "java-version",
                Kind::Java,
                format!("此整合包需要 Java {needs}"),
                detail,
                subject.into_iter().collect(),
                Fix::InstallJava { major: needs },
                90,
                Confidence::High,
                items,
            ));
        }
        let detail = "当前 Java 版本无法加载模组，请改用更高的 Java 版本。".to_string();
        Some(candidate(
            "java-version",
            Kind::Java,
            "Java 版本过低".to_string(),
            detail,
            Vec::new(),
            Fix::None,
            80,
            Confidence::High,
            items,
        ))
    }

    fn java_compat_old(&self) -> Option<Candidate> {
        let items = self.hits(&[
            "compatibility level java_",
            "not supported by the active jre",
        ]);
        let item = *items.first()?;
        let line = &item.text;
        let needed = line
            .split("JAVA_")
            .nth(1)
            .and_then(|rest| {
                rest.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u32>()
                    .ok()
            });
        let actual = line
            .split("(Java ")
            .nth(1)
            .and_then(|rest| {
                rest.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u32>()
                    .ok()
            });
        let detail = match (needed, actual) {
            (Some(need), Some(have)) => format!(
                "当前使用的 Java {have} 过旧，加载器或模组需要 Java {need}。请在实例设置中切换到 Java {need} 或更高版本。"
            ),
            (Some(need), None) => format!(
                "加载器或模组需要 Java {need}，当前 Java 版本过低。请在实例设置中切换到 Java {need} 或更高版本。"
            ),
            _ => "加载器或模组需要更高版本的 Java。请安装后在实例设置中选择它。".to_string(),
        };
        let subjects = match (needed, actual) {
            (Some(need), Some(have)) => vec![format!("当前 Java {have}"), format!("需要 Java {need}")],
            (Some(need), None) => vec![format!("需要 Java {need}")],
            _ => Vec::new(),
        };
        Some(candidate(
            "java-too-old",
            Kind::Java,
            "Java 版本过低".to_string(),
            detail,
            subjects,
            needed.map_or(Fix::None, |major| Fix::InstallJava { major }),
            88,
            Confidence::High,
            items,
        ))
    }

    fn jvm_options(&self) -> Option<Candidate> {
        let items = self.hits(&[
            "unrecognized option:",
            "unrecognized vm option",
            "could not create the java virtual machine",
        ]);
        if items.is_empty() {
            return None;
        }
        let mut subjects = Vec::new();
        for item in &items {
            let line = &item.text;
            if let Some(rest) = after(line, "Unrecognized option:") {
                subjects.push(until(rest, &[' ', ',', '\r']).to_string());
            }
            if let Some(rest) = after(line, "Unrecognized VM option '") {
                subjects.push(until(rest, &['\'']).to_string());
            }
        }
        Some(candidate(
            "jvm-arguments",
            Kind::Java,
            "自定义 JVM 参数有误".to_string(),
            "Java 无法识别实例附加的 JVM 参数（拼写错误或当前 Java 不支持）。清空自定义 JVM 参数后重试通常就能启动。".to_string(),
            subjects,
            Fix::ResetJvmArgs,
            95,
            Confidence::High,
            items,
        ))
    }

    fn duplicate_mods(&self) -> Option<Candidate> {
        let items = self.hits(&["duplicate mod id", "duplicate mod", "found duplicate"]);
        if items.is_empty() {
            return None;
        }
        let mut subjects = Vec::new();
        for item in &items {
            let line = &item.text;
            let lower = line.to_ascii_lowercase();
            if let Some(rest) = after(&lower, "duplicate mod id:") {
                let index = line.len() - rest.len();
                subjects.push(until(&line[index..], &[',', ' ', ')']).to_string());
            } else if let Some(name) = quoted(line) {
                subjects.push(name);
            }
        }
        Some(candidate(
            "duplicate-mod",
            Kind::Conflict,
            "同一个模组安装了两次".to_string(),
            "模组文件夹里存在同一个模组的两个副本，通常是旧文件没有删除。Minecraft 需要移除其中一个才能启动。".to_string(),
            subjects,
            Fix::OpenModsFolder,
            95,
            Confidence::High,
            items,
        ))
    }

    fn missing_dependency(&self) -> Option<Candidate> {
        let items = self.hits(&[
            "which is missing",
            "missing or unsupported mandatory",
            "requires version",
            "requires mod",
        ]);
        if items.is_empty() {
            return None;
        }
        let mut subjects = Vec::new();
        for item in &items {
            let line = &item.text;
            let lower = line.to_ascii_lowercase();
            if lower.contains("which is missing") || lower.contains("requires version") {
                if let Some(rest) = after(&lower, " of ") {
                    let index = line.len() - rest.len();
                    let name = until(&line[index..], &[',', '!']).to_string();
                    if !name.is_empty() && name.len() <= 120 {
                        subjects.push(name);
                    }
                }
            }
        }
        let dependency = items.iter().any(|item| {
            item.text
                .to_ascii_lowercase()
                .contains("missing or unsupported mandatory")
        });
        if subjects.is_empty() && !dependency {
            return None;
        }
        let query = subjects.first().cloned();
        let title = if subjects.len() == 1 {
            format!("{} 缺失", subjects[0])
        } else if !subjects.is_empty() {
            format!("缺少 {} 个必需模组", subjects.len())
        } else {
            "缺少必需依赖".to_string()
        };
        let detail = if dependency {
            "模组声明了必需的依赖，但依赖没有安装或版本不对。按日志中的依赖名称安装对应模组即可。".to_string()
        } else {
            "某个模组依赖另一个尚未安装的模组。安装它通常就能解决崩溃。".to_string()
        };
        Some(candidate(
            "missing-dependency",
            Kind::Dependency,
            title,
            detail,
            subjects,
            query.map_or(Fix::None, |query| Fix::FindContent { query }),
            90,
            Confidence::High,
            items,
        ))
    }

    fn mixin_failure(&self) -> Option<Candidate> {
        let items = self.hits(&[
            "mixinapplyerror",
            "mixin apply failed",
            "mixintransformerror",
            "mixinprepareerror",
            "mixin.injection.throwables",
            "invalidmixinexception",
            "failed during",
            "mixin config",
        ]);
        if items.is_empty() {
            return None;
        }
        let mut subjects = Vec::new();
        for item in &items {
            let line = &item.text;
            let lower = line.to_ascii_lowercase();
            let config = after(&lower, "mixin apply failed ")
                .or_else(|| after(&lower, "mixin prepare failed "))
                .or_else(|| after(&lower, "mixin config "))
                .map(|rest| {
                    let index = line.len() - rest.len();
                    until(&line[index..], &[' ', '-', ']'])
                });
            if let Some(config) = config {
                let name = config
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(config)
                    .split('.')
                    .next()
                    .unwrap_or(config);
                subjects.push(name.to_string());
            }
        }
        Some(candidate(
            "mixin-failure",
            Kind::Conflict,
            "有模组无法修改游戏代码".to_string(),
            "一个模组尝试修改已被其他模组修改、或当前 Minecraft 版本中不存在的代码。更新或移除下方列出的模组通常可以解决。".to_string(),
            subjects,
            Fix::None,
            75,
            Confidence::High,
            items,
        ))
    }

    fn corrupt_files(&self) -> Option<Candidate> {
        let items = self.hits(&[
            "invalid or corrupt jarfile",
            "zip end header not found",
            "zip end header",
            "error opening zip file",
            "java.util.zip.zipexception",
            "zip file closed",
        ]);
        if items.is_empty() {
            return None;
        }
        let mut subjects = Vec::new();
        for item in &items {
            if let Some(jar) = jar_in(&item.text) {
                subjects.push(jar);
            }
        }
        Some(candidate(
            "corrupt-files",
            Kind::Files,
            "有 jar 文件损坏".to_string(),
            "游戏读取 jar 压缩包时发现内容损坏或被截断，通常是下载不完整。重新下载下方列出的文件，或清理模组文件夹里对应的旧文件。".to_string(),
            subjects,
            Fix::OpenModsFolder,
            85,
            Confidence::High,
            items,
        ))
    }

    fn native_crash(&self) -> Option<Candidate> {
        const MARKERS: &[(&str, &str)] = &[
            ("alilibalccleanup", "OpenAL 音频组件"),
            ("libopenal.so", "OpenAL 音频组件"),
            ("glfw.dll", "GLFW 窗口组件"),
            ("libglfw.so", "GLFW 窗口组件"),
            ("ig7icd64.dll", "Intel 显卡驱动"),
            ("ig75icd64.dll", "Intel 显卡驱动"),
            ("ig9icd64.dll", "Intel 显卡驱动"),
            ("ig7icd32.dll", "Intel 显卡驱动"),
            ("nvoglv64.dll", "NVIDIA 显卡驱动"),
            ("nvoglv32.dll", "NVIDIA 显卡驱动"),
            ("nvd3dum.dll", "NVIDIA 显卡驱动"),
            ("atio6axx.dll", "AMD 显卡驱动"),
            ("atioglxx.dll", "AMD 显卡驱动"),
            ("amdxx64.dll", "AMD 显卡驱动"),
            ("amdxx32.dll", "AMD 显卡驱动"),
            ("atiumd64.dll", "AMD 显卡驱动"),
            ("libglprogrammability.dylib", "macOS OpenGL"),
            ("~stubroutines::safefetch32", "Apple JDK"),
            ("jvm.dll", "JVM 虚拟机"),
            ("libjvm.so", "JVM 虚拟机"),
        ];
        let mut subjects = Vec::new();
        let mut items: Vec<&Evidence> = Vec::new();
        for item in &self.usable {
            let lower = item.text.to_ascii_lowercase();
            for (marker, subject) in MARKERS {
                if lower.contains(marker) {
                    if !subjects.iter().any(|value: &String| value == subject) {
                        subjects.push((*subject).to_string());
                    }
                    if !items.iter().any(|existing| existing.text == item.text) && items.len() < 4 {
                        items.push(*item);
                    }
                }
            }
        }
        if items.is_empty() {
            return None;
        }
        let priority = if subjects
            .iter()
            .any(|subject| subject.contains("驱动") || subject.contains("OpenAL") || subject.contains("GLFW"))
        {
            85
        } else {
            60
        };
        Some(candidate(
            "native-crash",
            Kind::Native,
            "原生组件崩溃".to_string(),
            "崩溃发生在 Java 之外的本地组件里（常见于显卡驱动、音频或窗口库）。更新显卡与声卡驱动，或关闭 Discord / Steam 的游戏内覆盖后再试。".to_string(),
            subjects,
            Fix::None,
            priority,
            Confidence::High,
            items,
        ))
    }

    fn mod_crash(&self) -> Option<Candidate> {
        let items = self.hits(&[
            "caught exception from ",
            "loaderexceptionmodcrash",
            "-- mod ",
            "multiple entries with same key",
            "modloadingexception",
        ]);
        if items.is_empty() {
            return None;
        }
        let mut subjects = Vec::new();
        for item in &items {
            let line = &item.text;
            let lower = line.to_ascii_lowercase();
            if let Some(rest) = after(line, "Caught exception from ") {
                let name = until(rest, &[' ', '\t', '\r']).to_string();
                if !name.is_empty() {
                    subjects.push(name);
                }
            } else if lower.contains("-- mod ") {
                if let Some(rest) = after(line, "-- MOD ") {
                    let name = until(rest, &[' ', '\r']).to_string();
                    if !name.is_empty() {
                        subjects.push(name);
                    }
                }
            }
        }
        Some(candidate(
            "mod-crash",
            Kind::Conflict,
            "模组导致崩溃".to_string(),
            "某个模组在加载或运行时抛出异常，导致游戏退出。更新或暂时移除相关模组后重试。".to_string(),
            subjects,
            Fix::None,
            70,
            Confidence::Medium,
            items,
        ))
    }

    fn no_class_def(&self) -> Option<Candidate> {
        let items = self.hits(&["noclassdeffounderror", "classnotfoundexception"]);
        if items.is_empty() {
            return None;
        }
        let mut subjects = Vec::new();
        for item in &items {
            if let Some(rest) = after(&item.text, "NoClassDefFoundError: ")
                .or_else(|| after(&item.text, "ClassNotFoundException: "))
            {
                let name = until(rest, &[' ', '\r', ':', '\n']).replace('/', ".");
                if !name.is_empty() {
                    subjects.push(name);
                }
            }
        }
        Some(candidate(
            "no-class-def",
            Kind::Dependency,
            "缺少运行库或依赖文件".to_string(),
            "游戏运行时找不到某个类，通常是依赖库缺失、模组文件损坏或下载不完整。尝试重新下载该版本或相关模组。".to_string(),
            subjects,
            Fix::None,
            55,
            Confidence::Medium,
            items,
        ))
    }

    fn optifine(&self) -> Option<Candidate> {
        if !self.combined.contains("optifine") {
            return None;
        }
        let trouble = self.hits(&[
            "incompatible",
            "has mods that were not found",
            "conflict",
            "not compatible",
            "failed to",
        ]);
        if trouble.is_empty() {
            return None;
        }
        Some(candidate(
            "optifine-conflict",
            Kind::Conflict,
            "OptiFine 与其他模组冲突".to_string(),
            "OptiFine 与当前加载器或模组不兼容。尝试移除 OptiFine，或改用同类优化模组。".to_string(),
            Vec::new(),
            Fix::None,
            50,
            Confidence::Medium,
            trouble,
        ))
    }

    fn native_access_violation(&self) -> Option<Candidate> {
        let items = self.hits(&["exception_access_violation", "a fatal exception has occurred"]);
        if items.is_empty() {
            return None;
        }
        Some(candidate(
            "native-access-violation",
            Kind::Native,
            "原生代码崩溃（访问冲突）".to_string(),
            "Java 之外的本地代码发生访问冲突，常与显卡或音频驱动有关。更新显卡/声卡驱动，关闭覆盖层软件后再试。".to_string(),
            Vec::new(),
            Fix::None,
            40,
            Confidence::Medium,
            items,
        ))
    }

    fn stack_fallback(&self, parsed: &Parsed) -> Option<Candidate> {
        let markers = ["fabric", "forge", "neoforge", "quilt", "modlauncher"];
        if !markers.iter().any(|marker| self.combined.contains(marker)) {
            return None;
        }
        let mut classes: Vec<String> = Vec::new();
        for class in parsed.report.stack_classes() {
            if IGNORED_STACK_PREFIXES.iter().any(|p| class.starts_with(p)) {
                continue;
            }
            if !classes.contains(&class) {
                classes.push(class);
            }
            if classes.len() >= 3 {
                break;
            }
        }
        let items: Vec<&Evidence> = parsed
            .evidence
            .iter()
            .filter(|item| {
                item.text.trim_start().starts_with("at ")
                    && !IGNORED_STACK_PREFIXES
                        .iter()
                        .any(|p| item.text.trim_start()[3..].starts_with(p))
            })
            .take(3)
            .collect();
        if classes.is_empty() && items.is_empty() {
            return None;
        }
        Some(candidate(
            "stack-analysis",
            Kind::Conflict,
            "疑似模组引发异常".to_string(),
            "崩溃堆栈包含模组包中的类。根据堆栈中的类名排查对应模组，或先禁用最近更新/新增的模组。".to_string(),
            classes,
            Fix::None,
            20,
            Confidence::Medium,
            items,
        ))
    }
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

fn quoted(text: &str) -> Option<String> {
    let start = text.find('\'')?;
    let rest = &text[start + 1..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

fn jar_in(line: &str) -> Option<String> {
    let at = line.find(".jar")?;
    let bytes = line.as_bytes();
    let mut start = at;
    while start > 0 {
        let character = bytes[start - 1];
        if character.is_ascii_alphanumeric()
            || matches!(character, b'_' | b'-' | b'.' | b'/' | b'\\')
        {
            start -= 1;
        } else {
            break;
        }
    }
    let name = line[start..at + 4].rsplit(['/', '\\']).next().unwrap_or("");
    (!name.is_empty()).then(|| name.to_string())
}

pub fn analyze(parsed: &Parsed, context: &Context) -> Vec<Diagnosis> {
    let pass = Pass::new(parsed, context);
    if let Some(manual) = pass.manual() {
        let mut list = vec![manual.diagnosis];
        super::mods::assign_mods(&mut list, &context.mods);
        return list;
    }
    let specials = [
        pass.out_of_memory(),
        pass.heap_reservation(),
        pass.java_version(),
        pass.java_compat_old(),
        pass.jvm_options(),
        pass.duplicate_mods(),
        pass.missing_dependency(),
        pass.mixin_failure(),
        pass.corrupt_files(),
        pass.native_crash(),
        pass.mod_crash(),
        pass.no_class_def(),
        pass.optifine(),
        pass.native_access_violation(),
    ];
    let mut candidates: Vec<Candidate> = specials.into_iter().flatten().collect();
    candidates.extend(pass.static_rules());
    if candidates.is_empty() {
        if let Some(fallback) = pass.stack_fallback(parsed) {
            candidates.push(fallback);
        }
    }

    suppress(&mut candidates);

    candidates.sort_by(|a, b| {
        b.rank
            .cmp(&a.rank)
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| a.diagnosis.id.cmp(b.diagnosis.id))
    });

    let mut found: Vec<Diagnosis> = Vec::new();
    let mut kept_ids: Vec<&'static str> = Vec::new();
    let total = candidates.len();
    for (index, item) in candidates.into_iter().enumerate() {
        if kept_ids.contains(&item.diagnosis.id) {
            continue;
        }
        if index > 0 && found.len() >= 6 {
            break;
        }
        if index > 0 && item.rank < 3 && item.priority < 60 {
            continue;
        }
        kept_ids.push(item.diagnosis.id);
        found.push(item.diagnosis);
    }
    let _ = total;

    super::mods::assign_mods(&mut found, &context.mods);

    if found.is_empty() {
        if parsed.has_crash {
            return unrecognized(parsed, context);
        }
        return Vec::new();
    }

    if !context.mod_changes.is_empty() {
        let subjects: Vec<String> = context
            .mod_changes
            .iter()
            .map(|change| {
                let tag = match change.kind.as_str() {
                    "added" => "新增",
                    "removed" => "移除",
                    _ => "修改",
                };
                format!("{tag} {}", change.file)
            })
            .collect();
        found.push(Diagnosis {
            id: "mod-changes",
            kind: Kind::Hint,
            title: format!("与上次正常启动相比有 {} 项模组变动", context.mod_changes.len()),
            detail: "下面列出模组文件夹的变动，新增或修改的模组最可疑，可以优先排查或暂时禁用。".to_string(),
            subjects,
            evidence: None,
            evidence_list: Vec::new(),
            mods: Vec::new(),
            confidence: Confidence::Medium,
            fix: Fix::None,
        });
    }
    if !context.recent_mods.is_empty() {
        found.push(Diagnosis {
            id: "recent-mods",
            kind: Kind::Hint,
            title: format!("最近改动过 {} 个模组", context.recent_mods.len()),
            detail: "崩溃前 24 小时内安装或更新过以下模组，可以先禁用它们再逐个排查。".to_string(),
            subjects: context.recent_mods.clone(),
            evidence: None,
            evidence_list: Vec::new(),
            mods: Vec::new(),
            confidence: Confidence::Medium,
            fix: Fix::None,
        });
    }
    found
}

fn suppress(candidates: &mut Vec<Candidate>) {
    let has_heap = candidates
        .iter()
        .any(|item| item.diagnosis.id == "heap-reservation");
    let has_mod_config = candidates
        .iter()
        .any(|item| item.diagnosis.id == "mod-config");
    if has_mod_config {
        candidates.retain(|item| item.diagnosis.id != "nightconfig-bug");
    }
    if has_heap {
        for item in candidates.iter_mut() {
            if item.diagnosis.id != "out-of-memory" {
                continue;
            }
            item.diagnosis.evidence_list.retain(|evidence| {
                !evidence
                    .text
                    .to_ascii_lowercase()
                    .contains("could not reserve enough space")
            });
            item.diagnosis.evidence = item
                .diagnosis
                .evidence_list
                .first()
                .map(|evidence| clip(&evidence.text));
        }
        candidates.retain(|item| {
            item.diagnosis.id != "out-of-memory" || !item.diagnosis.evidence_list.is_empty()
        });
    }
    let has_native = candidates
        .iter()
        .any(|item| item.diagnosis.id == "native-crash");
    if has_native {
        candidates.retain(|item| item.diagnosis.id != "native-access-violation");
    }
    let has_dependency = candidates
        .iter()
        .any(|item| item.diagnosis.id == "missing-dependency");
    if has_dependency {
        candidates.retain(|item| item.diagnosis.id != "incompatible-mods");
    }
}

fn unrecognized(parsed: &Parsed, context: &Context) -> Vec<Diagnosis> {
    let terminal = parsed.report.terminal().map(|throwable| {
        format!("{}: {}", throwable.class, throwable.message)
    });
    let mut subjects = parsed.report.suspected_mods.clone();
    if subjects.is_empty() {
        if let Some(throwable) = parsed.report.terminal() {
            if !throwable.class.is_empty() {
                subjects.push(throwable.class.clone());
            }
        }
    }
    let detail = if parsed.report.suspected_mods.is_empty() {
        "日志中出现了崩溃信号，但没有匹配到已知的问题特征。请查看完整日志，或使用下方的 AI 深度分析。".to_string()
    } else {
        format!(
            "日志中出现了崩溃信号，但没有匹配到已知特征。游戏报告的疑似模组：{}。",
            parsed.report.suspected_mods.join("、")
        )
    };
    let evidence_list: Vec<Evidence> = terminal
        .as_ref()
        .map(|text| Evidence {
            source: Source::CrashTerminal,
            line: parsed.report.terminal().map(|t| t.line).unwrap_or(0),
            text: text.clone(),
        })
        .into_iter()
        .collect();
    let mut list = vec![Diagnosis {
        id: "unrecognized",
        kind: Kind::Unknown,
        title: "崩溃原因未能自动识别".to_string(),
        detail,
        subjects,
        evidence: terminal,
        evidence_list,
        mods: Vec::new(),
        confidence: Confidence::Low,
        fix: Fix::None,
    }];
    super::mods::assign_mods(&mut list, &context.mods);
    list
}
