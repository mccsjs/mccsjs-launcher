pub mod ai;
pub mod evidence;
pub mod mods;
pub mod redact;
mod rules;

use serde::Serialize;

use evidence::{Evidence, Input};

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
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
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
    pub evidence_list: Vec<Evidence>,
    pub mods: Vec<String>,
    pub confidence: Confidence,
    pub fix: Fix,
}

pub struct Context {
    pub memory: crate::config::MemoryLimits,
    pub total_memory_mb: u64,
    pub recent_mods: Vec<String>,
    pub mods: Vec<mods::ModEntry>,
    pub mod_changes: Vec<mods::ModChange>,
}

pub struct Sources<'a> {
    pub crash_report: Option<&'a str>,
    pub log: Option<&'a str>,
    pub hs_err: Option<&'a str>,
    pub crashed: bool,
}

pub fn analyze(sources: &Sources, context: &Context) -> Vec<Diagnosis> {
    let parsed = evidence::parse(&Input {
        crash_report: sources.crash_report,
        log: sources.log,
        hs_err: sources.hs_err,
        crashed: sources.crashed,
    });
    rules::analyze(&parsed, context)
}

/// 首要诊断
pub fn primary(found: &[Diagnosis]) -> Option<&Diagnosis> {
    found
        .iter()
        .find(|item| {
            item.kind != Kind::Hint
                && item.id != "recent-mods"
                && item.id != "mod-changes"
        })
        .or_else(|| found.first())
}

#[cfg(test)]
mod tests {
    use super::mods::{ModChange, ModEntry};
    use super::*;

    fn context() -> Context {
        Context {
            memory: crate::config::MemoryLimits::new(512, 4096).unwrap(),
            total_memory_mb: 16_384,
            recent_mods: Vec::new(),
            mods: Vec::new(),
            mod_changes: Vec::new(),
        }
    }

    fn run(log: &str, context: &Context) -> Vec<Diagnosis> {
        analyze(
            &Sources {
                crash_report: None,
                log: Some(log),
                hs_err: None,
                crashed: true,
            },
            context,
        )
    }

    #[test]
    fn names_the_mod_that_appears_twice() {
        let found = run("[main/ERROR]: Duplicate mod ID: sodium", &context());
        assert_eq!(found[0].id, "duplicate-mod");
        assert_eq!(found[0].kind, Kind::Conflict);
        assert_eq!(found[0].subjects, vec!["sodium".to_string()]);
        assert_eq!(found[0].fix, Fix::OpenModsFolder);
    }

    #[test]
    fn reads_the_required_java_release_from_the_class_version() {
        let line = "java.lang.UnsupportedClassVersionError: net/example/Mod has been compiled by a more recent version of the Java Runtime (class file version 65.0), this version of the Java Runtime only recognizes class file versions up to 61.0";
        let found = run(line, &context());
        assert_eq!(found[0].id, "java-version");
        assert_eq!(found[0].kind, Kind::Java);
        assert_eq!(found[0].title, "此整合包需要 Java 21");
        assert!(found[0].detail.contains("Java 17"));
        assert_eq!(found[0].fix, Fix::InstallJava { major: 21 });
    }

    #[test]
    fn picks_the_dependency_out_of_a_fabric_message() {
        let line = "Mod 'Sodium' (sodium) 0.5.3 requires version 0.90.0 or later of fabric-api, which is missing!";
        let found = run(line, &context());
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
        let found = run("java.lang.OutOfMemoryError: Java heap space", &context());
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
            mods: Vec::new(),
            mod_changes: Vec::new(),
        };
        let found = run("java.lang.OutOfMemoryError: Java heap space", &context);
        assert_eq!(found[0].fix, Fix::RaiseMemory { megabytes: 6144 });
    }

    #[test]
    fn points_at_a_bad_custom_jvm_option() {
        let found = run(
            "Unrecognized option: -XX:+UseZGC\nCould not create the Java Virtual Machine.",
            &context(),
        );
        assert_eq!(found[0].id, "jvm-arguments");
        assert_eq!(found[0].subjects, vec!["-XX:+UseZGC".to_string()]);
        assert_eq!(found[0].fix, Fix::ResetJvmArgs);
    }

    #[test]
    fn recognizes_java_that_is_too_new() {
        let found = run("java.lang.NoSuchFieldException: ucp", &context());
        assert_eq!(found[0].id, "java-too-new");
        assert_eq!(found[0].fix, Fix::None);
    }

    #[test]
    fn recognizes_compatibility_level_too_high() {
        let text = "Caused by: java.lang.IllegalArgumentException: The requested compatibility level JAVA_25 could not be set. Level is not supported by the active JRE or ASM version (Java 21.0, ASM 9.9 (ASM10_EXPERIMENTAL))";
        let found = run(text, &context());
        assert_eq!(found[0].id, "java-too-old");
        assert_eq!(found[0].fix, Fix::InstallJava { major: 25 });
        assert!(found[0].detail.contains("Java 21"));
        assert!(found[0].detail.contains("Java 25"));
        assert_eq!(found[0].subjects, vec!["当前 Java 21", "需要 Java 25"]);
    }

    #[test]
    fn recognizes_an_opengl_rejection() {
        let found = run("Pixel format not accelerated", &context());
        assert_eq!(found[0].id, "graphics");
        assert_eq!(found[0].kind, Kind::Graphics);
    }

    #[test]
    fn names_the_native_component_from_an_hs_err_file() {
        let sources = Sources {
            crash_report: None,
            log: None,
            hs_err: Some("# Problematic frame:\nC  [ig7icd64.dll+0x1234]\n"),
            crashed: true,
        };
        let found = analyze(&sources, &context());
        assert_eq!(found[0].id, "native-crash");
        assert_eq!(found[0].kind, Kind::Native);
        assert_eq!(found[0].subjects, vec!["Intel 显卡驱动".to_string()]);
    }

    #[test]
    fn primary_skips_hints_and_returns_actionable_cause() {
        let mut context = context();
        context.recent_mods = vec!["create-1.20.1.jar".to_string()];
        let found = run("java.lang.OutOfMemoryError: Java heap space", &context);
        let chosen = primary(&found).expect("expected a primary cause");
        assert_eq!(chosen.id, "out-of-memory");
        assert_eq!(chosen.kind, Kind::Memory);
    }

    #[test]
    fn lists_recent_mods_only_next_to_another_cause() {
        let mut context = context();
        context.recent_mods = vec!["create-1.20.1.jar".to_string()];
        let found = run("java.lang.OutOfMemoryError: Java heap space", &context);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].id, "recent-mods");
        assert_eq!(found[1].kind, Kind::Hint);
        let clean = Sources {
            crash_report: None,
            log: Some("[main/INFO]: Loading 12 mods"),
            hs_err: None,
            crashed: false,
        };
        assert!(analyze(&clean, &context).is_empty());
    }

    #[test]
    fn reports_the_mod_behind_a_failed_mixin() {
        let line = "Mixin apply failed sodium.mixins.json:MixinWorldRenderer -> net.minecraft.Foo";
        let found = run(line, &context());
        assert_eq!(found[0].id, "mixin-failure");
        assert_eq!(found[0].subjects, vec!["sodium".to_string()]);
    }

    #[test]
    fn a_clean_log_produces_nothing() {
        let log = "[main/INFO]: Loading 120 mods\n[main/INFO]: Stopping worker threads";
        let sources = Sources {
            crash_report: None,
            log: Some(log),
            hs_err: None,
            crashed: false,
        };
        assert!(analyze(&sources, &context()).is_empty());
    }

    #[test]
    fn ignores_jvm_class_load_noise() {
        let log = "[Loaded java.lang.OutOfMemoryError from C:\\jdk\\lib\\modules]\n[0.5s][info][class,load] java.util.zip.ZipException source: jrt:/java.base";
        let sources = Sources {
            crash_report: None,
            log: Some(log),
            hs_err: None,
            crashed: false,
        };
        assert!(analyze(&sources, &context()).is_empty());
    }

    #[test]
    fn keeps_the_evidence_line() {
        let line = "java.lang.UnsupportedClassVersionError: net/example/Mod has been compiled by a more recent version of the Java Runtime (class file version 65.0)";
        let found = run(line, &context());
        assert_eq!(found[0].evidence.as_deref(), Some(line));
    }

    #[test]
    fn spots_a_corrupt_jar_name() {
        let found = run(
            "java.util.zip.ZipException: zip END header not found\n\tat ...\nError opening zip file mods/create-1.20.1.jar",
            &context(),
        );
        assert_eq!(found[0].id, "corrupt-files");
        assert_eq!(found[0].kind, Kind::Files);
        assert_eq!(found[0].subjects, vec!["create-1.20.1.jar".to_string()]);
    }

    #[test]
    fn manual_debug_crash_dominates_other_rules() {
        let log = "Manually triggered debug crash\njava.lang.OutOfMemoryError: Java heap space";
        let found = run(log, &context());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "manual-debug-crash");
    }

    #[test]
    fn heap_reservation_suppresses_memory_size_evidence() {
        let log = "Could not reserve enough space for 1048576KB object heap\njava.lang.OutOfMemoryError: Java heap space";
        let found = run(log, &context());
        assert_eq!(found[0].id, "heap-reservation");
        for item in found.iter().filter(|item| item.id == "out-of-memory") {
            assert!(item
                .evidence_list
                .iter()
                .all(|evidence| !evidence.text.contains("Could not reserve enough space")));
        }
    }

    #[test]
    fn structured_crash_report_marks_terminal_cause() {
        let report = "---- Minecraft Crash Report ----\nDescription: Ticking entity\n\njava.lang.RuntimeException: boom\n\tat net.minecraft.Foo.bar(Foo.java:1)\nCaused by: java.lang.OutOfMemoryError: Java heap space\n\tat com.example.mod.Main.run(Main.java:2)\nSuspected Mods: examplemod\n";
        let sources = Sources {
            crash_report: Some(report),
            log: None,
            hs_err: None,
            crashed: true,
        };
        let found = analyze(&sources, &context());
        assert_eq!(found[0].id, "out-of-memory");
        assert_eq!(found[0].evidence_list[0].source, evidence::Source::CrashTerminal);
        assert!(found[0].evidence_list[0].text.contains("OutOfMemoryError"));
    }

    #[test]
    fn unrecognized_crash_reports_terminal_and_suspected_mods() {
        let report = "---- Minecraft Crash Report ----\nDescription: Ticking entity\n\njava.lang.IllegalStateException: weird\n\tat net.minecraft.Foo.bar(Foo.java:1)\nSuspected Mods: examplemod\n";
        let sources = Sources {
            crash_report: Some(report),
            log: None,
            hs_err: None,
            crashed: true,
        };
        let found = analyze(&sources, &context());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "unrecognized");
        assert_eq!(found[0].kind, Kind::Unknown);
        assert_eq!(found[0].subjects, vec!["examplemod".to_string()]);
        assert_eq!(found[0].confidence, Confidence::Low);
        assert!(found[0].evidence.as_deref().unwrap().contains("IllegalStateException"));
    }

    #[test]
    fn mod_changes_are_reported_as_hint() {
        let context = Context {
            memory: crate::config::MemoryLimits::new(512, 4096).unwrap(),
            total_memory_mb: 16_384,
            recent_mods: Vec::new(),
            mods: Vec::new(),
            mod_changes: vec![ModChange {
                kind: "added".to_string(),
                file: "newmod.jar".to_string(),
            }],
        };
        let found = run("java.lang.OutOfMemoryError: Java heap space", &context);
        let hint = found.iter().find(|item| item.id == "mod-changes").unwrap();
        assert_eq!(hint.subjects, vec!["新增 newmod.jar".to_string()]);
    }

    #[test]
    fn assigns_matching_mods_from_metadata() {
        let context = Context {
            memory: crate::config::MemoryLimits::new(512, 4096).unwrap(),
            total_memory_mb: 16_384,
            recent_mods: Vec::new(),
            mods: vec![ModEntry {
                file: "sodium.jar".to_string(),
                id: "sodium".to_string(),
                name: "Sodium".to_string(),
                mixins: vec!["sodium.mixins.json".to_string()],
            }],
            mod_changes: Vec::new(),
        };
        let found = run(
            "Mixin apply failed sodium.mixins.json:MixinWorldRenderer -> net.minecraft.Foo",
            &context,
        );
        assert_eq!(found[0].mods, vec!["Sodium".to_string()]);
    }
}
