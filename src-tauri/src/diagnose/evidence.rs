use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    CrashTerminal,
    CrashCause,
    CrashDetail,
    HsErrFrame,
    HsErrInfo,
    JvmStderr,
    LogError,
    LogInfo,
}

impl Source {
    /// 证据可信度排序
    pub fn rank(self) -> u8 {
        match self {
            Source::CrashTerminal => 6,
            Source::HsErrFrame => 5,
            Source::JvmStderr => 4,
            Source::CrashCause | Source::CrashDetail | Source::HsErrInfo => 3,
            Source::LogError => 1,
            Source::LogInfo => 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Evidence {
    pub source: Source,
    pub line: usize,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Throwable {
    pub class: String,
    pub message: String,
    pub line: usize,
    pub frames: Vec<String>,
}

#[derive(Debug, Default)]
pub struct CrashReport {
    pub description: Option<String>,
    pub top: Option<Throwable>,
    pub causes: Vec<Throwable>,
    pub details: Vec<(usize, String)>,
    pub suspected_mods: Vec<String>,
    pub java: Option<String>,
    pub version: Option<String>,
}

impl CrashReport {
    pub fn parse(text: &str) -> Self {
        let mut report = Self::default();
        for (index, raw) in text.lines().enumerate() {
            parse_line(&mut report, index + 1, raw);
        }
        report
    }

    pub fn terminal(&self) -> Option<&Throwable> {
        self.causes.last().or(self.top.as_ref())
    }

    pub fn is_crash(&self) -> bool {
        self.top.is_some() || self.description.is_some() || !self.details.is_empty()
    }

    pub fn stack_classes(&self) -> Vec<String> {
        let mut out = Vec::new();
        for throwable in self.top.iter().chain(self.causes.iter()) {
            for frame in &throwable.frames {
                if let Some(class) = frame_class(frame) {
                    out.push(class);
                }
            }
        }
        out
    }
}

fn parse_line(report: &mut CrashReport, line: usize, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    for prefix in [
        "Block location:",
        "Entity's Exact location:",
        "Failure message:",
        "Java Version:",
        "Minecraft Version:",
        "Graphics card #0 name:",
        "Memory:",
        "OS:",
    ] {
        if let Some(value) = trimmed.strip_prefix(prefix) {
            report.details.push((line, clip(trimmed)));
            if prefix == "Java Version:" {
                report.java = Some(value.trim().to_string());
            } else if prefix == "Minecraft Version:" {
                report.version = Some(value.trim().to_string());
            }
            return;
        }
    }
    if let Some(value) = trimmed.strip_prefix("Description:") {
        report.description = Some(value.trim().to_string());
        report.details.push((line, clip(trimmed)));
        return;
    }
    if let Some(value) = trimmed.strip_prefix("Suspected Mods:") {
        report.details.push((line, clip(trimmed)));
        for name in value.split(',') {
            let name = name.trim();
            if !name.is_empty() && !name.eq_ignore_ascii_case("none") {
                report.suspected_mods.push(name.to_string());
            }
        }
        return;
    }
    if let Some(value) = trimmed.strip_prefix("Caused by:") {
        let value = value.trim();
        if let Some(throwable) = parse_throwable(value, line) {
            report.causes.push(throwable);
        }
        return;
    }
    if let Some(rest) = trimmed.strip_prefix("at ") {
        if let Some(throwable) = report.causes.last_mut().or(report.top.as_mut()) {
            if throwable.frames.len() < 128 {
                throwable.frames.push(rest.trim().to_string());
            }
        }
        return;
    }
    if report.top.is_none() {
        if let Some(throwable) = parse_throwable(trimmed, line) {
            report.top = Some(throwable);
        }
    }
}

fn parse_throwable(text: &str, line: usize) -> Option<Throwable> {
    let (class, message) = text.split_once(':').unwrap_or((text, ""));
    let class = class.trim();
    let message = message.trim();
    let head = class.split_whitespace().last().unwrap_or(class);
    if !head.contains('.') || head.contains(char::is_whitespace) {
        return None;
    }
    if !["Exception", "Error", "Throwable"]
        .iter()
        .any(|suffix| head.ends_with(suffix))
    {
        return None;
    }
    Some(Throwable {
        class: head.to_string(),
        message: message.chars().take(2000).collect(),
        line,
        frames: Vec::new(),
    })
}

fn frame_class(frame: &str) -> Option<String> {
    let head = frame.split('(').next()?.trim();
    let class = head.rsplit_once('.')?.0;
    if class.is_empty() {
        return None;
    }
    Some(class.to_string())
}

fn clip(text: &str) -> String {
    text.chars().take(500).collect()
}

pub struct Input<'a> {
    pub crash_report: Option<&'a str>,
    pub log: Option<&'a str>,
    pub hs_err: Option<&'a str>,
    pub crashed: bool,
}

pub struct Parsed {
    pub report: CrashReport,
    pub evidence: Vec<Evidence>,
    pub has_crash: bool,
}

const MAX_EVIDENCE: usize = 8000;
const MAX_LOG_LINES: usize = 6000;
const MAX_HS_LINES: usize = 220;

pub fn parse(input: &Input) -> Parsed {
    let report = input
        .crash_report
        .map(CrashReport::parse)
        .unwrap_or_default();
    let mut evidence = Vec::new();
    let mut has_crash = input.crashed || report.is_crash();

    if let Some(throwable) = report.terminal() {
        push(
            &mut evidence,
            Source::CrashTerminal,
            throwable.line,
            format!("{}: {}", throwable.class, throwable.message),
        );
    }
    for throwable in report.top.iter().chain(report.causes.iter()) {
        push(
            &mut evidence,
            Source::CrashCause,
            throwable.line,
            format!("{}: {}", throwable.class, throwable.message),
        );
    }
    for (line, detail) in &report.details {
        push(&mut evidence, Source::CrashDetail, *line, detail.clone());
    }

    if let Some(text) = input.hs_err {
        let mut frame_found = false;
        let mut lines = text.lines().enumerate().peekable();
        let mut hs_taken = 0usize;
        while let Some((index, raw)) = lines.next() {
            let trimmed = raw.trim();
            if trimmed.contains("Problematic frame:") {
                if let Some((offset, next)) = lines.peek() {
                    if !next.trim().is_empty() {
                        push(
                            &mut evidence,
                            Source::HsErrFrame,
                            index + 2,
                            clip(next.trim()),
                        );
                        frame_found = true;
                        let _ = offset;
                    }
                }
                continue;
            }
            if trimmed.starts_with("#  ") && hs_taken < 40 {
                hs_taken += 1;
                push(
                    &mut evidence,
                    Source::HsErrInfo,
                    index + 1,
                    clip(trimmed),
                );
                continue;
            }
            if trimmed.contains("EXCEPTION_ACCESS_VIOLATION")
                || trimmed.contains("EXCEPTION_STACK_OVERFLOW")
                || trimmed.contains("Native memory allocation")
                || trimmed.contains("insufficient memory")
                || trimmed.contains("Out of Memory")
            {
                push(
                    &mut evidence,
                    Source::HsErrInfo,
                    index + 1,
                    clip(trimmed),
                );
            }
            if index + 1 >= MAX_HS_LINES && frame_found {
                break;
            }
        }
        if frame_found {
            has_crash = true;
        }
    }

    if let Some(text) = input.log {
        let mut taken = 0usize;
        for (index, raw) in text.lines().enumerate() {
            if taken >= MAX_LOG_LINES {
                break;
            }
            if is_noise(raw) {
                continue;
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let lower = trimmed.to_ascii_lowercase();
            let source = if looks_like_jvm_stderr(&lower) {
                has_crash = true;
                Source::JvmStderr
            } else if looks_like_log_error(&lower, trimmed) {
                has_crash = true;
                Source::LogError
            } else {
                Source::LogInfo
            };
            if source == Source::LogInfo && trimmed.starts_with("at ") {
                continue;
            }
            taken += 1;
            push(&mut evidence, source, index + 1, clip(trimmed));
        }
    }

    Parsed {
        report,
        evidence,
        has_crash,
    }
}

fn push(evidence: &mut Vec<Evidence>, source: Source, line: usize, text: String) {
    if evidence.len() >= MAX_EVIDENCE || text.is_empty() {
        return;
    }
    evidence.push(Evidence {
        source,
        line,
        text,
    });
}

fn is_noise(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("[Loaded ") && trimmed.ends_with(']') && trimmed.contains(" from ") {
        return true;
    }
    trimmed.starts_with('[') && trimmed.contains("][class,load]")
}

fn looks_like_jvm_stderr(lower: &str) -> bool {
    lower.starts_with("unrecognized option:")
        || lower.starts_with("could not create the java virtual machine")
        || lower.starts_with("error: could not create the java virtual machine")
        || lower.starts_with("error occurred during initialization of vm")
        || lower.starts_with("invalid maximum heap size")
        || lower.starts_with("could not reserve enough space")
        || lower.starts_with("openjdk warning")
        || lower.starts_with("jvm warning")
}

fn looks_like_log_error(lower: &str, raw: &str) -> bool {
    let trimmed = raw.trim_start();
    if lower.contains("/error]") || lower.contains("/fatal]") || lower.contains("] error") {
        return true;
    }
    if lower.starts_with("error:") || lower.starts_with("fatal:") {
        return true;
    }
    if trimmed.starts_with("Caused by:") || trimmed.starts_with("Exception in thread") {
        return true;
    }
    if lower.contains("/info]")
        || lower.contains("/warn]")
        || lower.contains("/debug]")
        || lower.contains("/trace]")
    {
        return false;
    }
    true
}
