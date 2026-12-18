pub mod autocover;
pub mod capture;
pub mod identity;
mod language;
pub mod process;
pub mod tools;

use std::{collections::HashMap, path::PathBuf, time::Duration};

use tauri::{AppHandle, Emitter};

use crate::{
    auth::{account::Account, agent, microsoft},
    config::{Instance, MemoryLimits},
    error::{Error, Result},
    install, java,
    meta::version::{rules_allow, Arg, ArgValue, VersionJson},
    state::AppState,
    tasks::{TaskKind, TaskSpec},
};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[tracing::instrument(skip_all, err)]
pub(crate) async fn ensure_account(state: &AppState) -> Result<Account> {
    let account = active_account(state)?;

    if account.account_type != crate::auth::account::AccountType::Microsoft {
        return Ok(account);
    }

    if account.expires_at > now() + 60 {
        tracing::debug!(account = %account.name, "using cached session token");
        return Ok(account);
    }

    refresh_account(state, account).await
}

fn active_account(state: &AppState) -> Result<Account> {
    state
        .db
        .load_active_account(&state.credentials)?
        .ok_or_else(|| Error::other("尚未登录账户。请先添加账户。"))
}

async fn refresh_account(state: &AppState, account: Account) -> Result<Account> {
    tracing::info!(account = %account.name, "session expired, refreshing with microsoft");

    let refreshed = microsoft::refresh(&state.network, &account.refresh_token).await?;
    let refreshed_credentials = Account {
        refresh_token: refreshed.refresh_token.clone(),
        ..account.clone()
    };
    state
        .db
        .save_account(&state.credentials, &refreshed_credentials, true)?;

    let mc = microsoft::authenticate_minecraft(&state.network, &refreshed.access_token).await?;
    let updated = Account {
        account_type: account.account_type,
        api_root: account.api_root.clone(),
        id: account.id,
        name: mc.name,
        mc_access_token: mc.access_token,
        refresh_token: refreshed.refresh_token,
        expires_at: now() + mc.expires_in,
    };
    state.db.save_account(&state.credentials, &updated, true)?;
    tracing::info!(account = %updated.name, "session refreshed");
    Ok(updated)
}

fn can_launch_offline(error: &Error) -> bool {
    match error {
        Error::Http(error) => error.is_connect() || error.is_timeout() || error.is_body(),
        Error::HttpStatus(status) | Error::HttpResponse { status, .. } => {
            *status == reqwest::StatusCode::REQUEST_TIMEOUT
                || *status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status.is_server_error()
        }
        _ => false,
    }
}

struct LaunchAccount {
    account: Account,
    offline: bool,
}

async fn ensure_launch_account(state: &AppState) -> Result<LaunchAccount> {
    let account = active_account(state)?;
    let non_microsoft = account.account_type != crate::auth::account::AccountType::Microsoft;
    if non_microsoft || account.expires_at > now() + 60 {
        tracing::debug!(account = %account.name, "using cached session token");
        return Ok(LaunchAccount {
            account,
            offline: false,
        });
    }

    resolve_expired_launch_account(account.clone(), refresh_account(state, account)).await
}

async fn resolve_expired_launch_account(
    account: Account,
    refresh: impl std::future::Future<Output = Result<Account>>,
) -> Result<LaunchAccount> {
    match tokio::time::timeout(Duration::from_secs(15), refresh).await {
        Ok(Ok(account)) => Ok(LaunchAccount {
            account,
            offline: false,
        }),
        Ok(Err(error)) if can_launch_offline(&error) => {
            tracing::warn!(
                account = %account.name,
                %error,
                "microsoft services are unavailable; launching with the cached profile"
            );
            Ok(LaunchAccount {
                account,
                offline: true,
            })
        }
        Ok(Err(error)) => Err(error),
        Err(_) => {
            tracing::warn!(
                account = %account.name,
                "microsoft session refresh timed out; launching with the cached profile"
            );
            Ok(LaunchAccount {
                account,
                offline: true,
            })
        }
    }
}

#[derive(Clone, serde::Serialize)]
struct OfflineLaunchEvent {
    instance_id: String,
    account_name: String,
}

fn substitute(token: &str, subs: &HashMap<&str, String>) -> String {
    let mut result = token.to_string();
    for (key, value) in subs {
        result = result.replace(&format!("${{{key}}}"), value);
    }
    result
}

fn collect_arg(arg: &Arg, subs: &HashMap<&str, String>, out: &mut Vec<String>) {
    match arg {
        Arg::Plain(value) => out.push(substitute(value, subs)),
        Arg::Conditional { rules, value } => {
            if !rules_allow(rules) {
                return;
            }
            match value {
                ArgValue::Single(v) => out.push(substitute(v, subs)),
                ArgValue::Many(values) => {
                    for v in values {
                        out.push(substitute(v, subs));
                    }
                }
            }
        }
    }
}

pub const PLACEHOLDERS: [&str; 8] = [
    "min_ram",
    "max_ram",
    "natives_directory",
    "game_dir",
    "instance_name",
    "version",
    "launcher_name",
    "launcher_version",
];

#[derive(Debug, Clone, serde::Serialize)]
pub struct LaunchPreview {
    pub java: String,
    pub pinned: bool,
    pub jvm: Vec<String>,
    pub game: Vec<String>,
}

fn sample_placeholders(
    paths: &crate::paths::Paths,
    memory: MemoryLimits,
) -> HashMap<&'static str, String> {
    HashMap::from([
        ("min_ram", memory.min_mb.to_string()),
        ("max_ram", memory.max_mb.to_string()),
        (
            "natives_directory",
            paths.natives_dir("1.21.4").display().to_string(),
        ),
        (
            "game_dir",
            paths.versions().join("example").display().to_string(),
        ),
        ("instance_name", "Example instance".to_string()),
        ("version", "1.21.4".to_string()),
        ("launcher_name", "mccsjs".to_string()),
        ("launcher_version", env!("CARGO_PKG_VERSION").to_string()),
    ])
}

fn replaces_defaults(mode: Option<&str>) -> bool {
    matches!(mode, Some("replace"))
}

fn instance_jvm_template(
    settings: &crate::config::LauncherSettings,
    instance: &crate::config::Instance,
) -> String {
    let base = if settings.jvm_args.trim().is_empty() {
        crate::config::DEFAULT_JVM_ARGS
    } else {
        settings.jvm_args.as_str()
    };
    let extra = instance.jvm_args.as_deref().unwrap_or("").trim();
    if extra.is_empty() {
        return base.to_string();
    }
    if replaces_defaults(instance.jvm_args_mode.as_deref()) {
        extra.to_string()
    } else {
        format!("{base} {extra}")
    }
}

/// 解析环境变量
fn parse_env_text(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| line.trim().split_once('='))
        .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
        .filter(|(key, _)| !key.is_empty())
        .collect()
}

fn instance_env(
    settings: &crate::config::LauncherSettings,
    instance: &crate::config::Instance,
) -> Vec<(String, String)> {
    let own = parse_env_text(instance.env_vars.as_deref().unwrap_or(""));
    if replaces_defaults(instance.env_vars_mode.as_deref()) {
        return own;
    }
    let mut merged: Vec<(String, String)> = settings
        .env_vars
        .iter()
        .filter(|v| !v.key.trim().is_empty())
        .map(|v| (v.key.trim().to_string(), v.value.clone()))
        .collect();
    for (key, value) in own {
        match merged.iter_mut().find(|(name, _)| name == &key) {
            Some(slot) => slot.1 = value,
            None => merged.push((key, value)),
        }
    }
    merged
}

pub fn preview(
    paths: &crate::paths::Paths,
    settings: &crate::config::LauncherSettings,
) -> Result<LaunchPreview> {
    let values = sample_placeholders(paths, settings.memory_limits()?);
    let template = if settings.jvm_args.trim().is_empty() {
        crate::config::DEFAULT_JVM_ARGS
    } else {
        settings.jvm_args.as_str()
    };

    let mut game = Vec::new();
    if settings.fullscreen {
        game.push("--fullscreen".to_string());
    } else if settings.window_width > 0 && settings.window_height > 0 {
        game.push("--width".to_string());
        game.push(settings.window_width.to_string());
        game.push("--height".to_string());
        game.push(settings.window_height.to_string());
    }
    game.extend(split_args(&render_placeholders(
        &settings.game_args,
        &values,
    )));

    let pinned = settings
        .java_path
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());

    let mut jvm = split_args(&render_placeholders(template, &values));
    if jvm.iter().any(|arg| arg == crate::gc::AUTO_MARKER) {
        jvm.retain(|arg| arg != crate::gc::AUTO_MARKER);
        let context = crate::gc::context(None, settings.max_memory_mb, None, 0);
        let mut resolved = crate::gc::resolve_auto_args(&context);
        resolved.extend(jvm);
        jvm = resolved;
    }

    Ok(LaunchPreview {
        java: pinned.unwrap_or("java").to_string(),
        pinned: pinned.is_some(),
        jvm,
        game,
    })
}

pub fn render_placeholders(raw: &str, values: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;

    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        match after.find("}}") {
            Some(close) => {
                let name = after[..close].trim();
                match values.get(name) {
                    Some(value) => out.push_str(value),
                    None => {
                        tracing::warn!(placeholder = name, "unknown placeholder left as written");
                        out.push_str(&rest[open..open + 2 + close + 2]);
                    }
                }
                rest = &after[close + 2..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn split_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;

    for ch in raw.chars() {
        match quote {
            Some(active) if ch == active => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                started = true;
            }
            None if ch.is_whitespace() => {
                if started || !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            None => current.push(ch),
        }
    }
    if started || !current.is_empty() {
        out.push(current);
    }
    out
}

fn classpath_separator() -> &'static str {
    if cfg!(windows) {
        ";"
    } else {
        ":"
    }
}

#[tracing::instrument(
    skip_all,
    fields(instance_id = %instance.id, name = %instance.name, version_id = %instance.version_id),
    err
)]
pub async fn launch_instance(
    app: &AppHandle,
    state: &AppState,
    instance: &Instance,
) -> Result<String> {
    let launch_version_id = instance
        .launch_version_id
        .clone()
        .unwrap_or_else(|| instance.version_id.clone());
    let shared_roots = state.paths.version_roots();
    let link = state.db.instance_link(&instance.id)?;
    let roots = match &link {
        Some(link) => crate::paths::VersionRoots::linked(
            std::path::Path::new(&link.root),
            &shared_roots,
        ),
        None => shared_roots.clone(),
    };
    let version: VersionJson = if link.is_some() {
        install::load_merged_version_from(state, &roots, &launch_version_id).await?
    } else {
        install::load_merged_version(state, &launch_version_id).await?
    };
    // 加载器用它匹配 ignoreList
    let launch_jar = if link.is_some() {
        let alias = roots.version_jar(version.launch_jar_id());
        if alias.is_file() {
            alias
        } else {
            let client = roots.version_jar(version.client_jar_id());
            if client.is_file() {
                client
            } else {
                let shared = shared_roots.version_jar(version.client_jar_id());
                if shared.is_file() {
                    shared
                } else {
                    return Err(Error::other(format!(
                        "缺少客户端 jar：{}",
                        client.display()
                    )));
                }
            }
        }
    } else {
        install::ensure_launch_jar(state, &version).await?
    };
    let launch_account = ensure_launch_account(state).await?;
    let account = &launch_account.account;

    let settings = state.db.load_settings()?;
    let mut choice = java::select_for_instance(&state.files, instance, &version, &settings).await;
    let mode = java::instance_mode(&settings, instance);
    if choice.java.is_none() && matches!(mode, java::JavaMode::Auto | java::JavaMode::Range) {
        let major = java::install_major_for(&choice.range);
        let task = state.tasks.start(
            &app,
            TaskKind::JavaInstall,
            TaskSpec {
                title: format!("Java {major}"),
                subtitle: Some("自动安装缺失的运行时".to_string()),
                ..Default::default()
            },
        )?;
        let result = java::managed::install(&state.network, &state.files, major, &task).await;
        task.finish(&result);
        let installed = result?;
        tracing::info!(major, path = %installed.path, "auto-installed java for launch");
        java::invalidate_cache(&state.paths.root);
        choice = java::select_for_instance(&state.files, instance, &version, &settings).await;
    }
    let range = choice.range.label();
    let java = choice.java.ok_or_else(|| {
        Error::other(format!(
            "未找到合适的 Java。Minecraft {} 要求 {range}。",
            version.id
        ))
    })?;
    tracing::info!(
        launch_version_id = %launch_version_id,
        required_java = %range,
        java_major = java.major,
        java_path = %java.path,
        "resolved runtime for launch"
    );
    if !choice.range.contains(&java.version) && settings.ignore_java_checks {
        tracing::warn!(
            required = %range,
            found = java.major,
            "java version check skipped because ignore_java_checks is on"
        );
    } else if !choice.range.contains(&java.version) {
        return Err(Error::other(format!(
            "Minecraft {} 要求 {range}，但找到的 Java 是 {}（{}）。",
            version.id, java.major, java.path
        )));
    }

    let resolved = version.resolve_libraries(&roots);
    let mut classpath: Vec<String> = resolved
        .classpath
        .iter()
        .map(|spec| spec.dest.display().to_string())
        .collect();
    classpath.extend(
        resolved
            .natives
            .iter()
            .map(|native| native.spec.dest.display().to_string()),
    );
    classpath.push(launch_jar.display().to_string());
    let classpath = classpath.join(classpath_separator());

    let natives_dir = if link.is_some() {
        state.paths.cache().join("natives").join(&instance.id)
    } else {
        state.paths.natives_dir(&install::natives_key(&version))
    };
    state.files.ensure_dir(&natives_dir)?;
    let needs_extract = link.is_some()
        || state
            .files
            .read_dir(&natives_dir)
            .map(|entries| entries.is_empty())
            .unwrap_or(true);
    if needs_extract {
        let files = state.files.clone();
        let natives = resolved.natives.clone();
        let dest = natives_dir.clone();
        tokio::task::spawn_blocking(move || crate::install::extract_natives(&files, &natives, &dest))
            .await
            .map_err(|error| Error::other(format!("解压本地库任务失败：{error}")))??;
    }
    let game_dir = PathBuf::from(&instance.dir);
    state.files.ensure_dir(&game_dir)?;
    if let Err(error) = language::apply_default_language(&version, &game_dir) {
        tracing::warn!(%error, "apply default game language failed");
    }

    if account.account_type == crate::auth::account::AccountType::Offline {
        crate::skin::offline_pack::apply_offline_skin(state, &game_dir, &account.id)?;
    }

    let memory = instance.effective_memory_limits(&settings)?;
    let min_mb = memory.min_mb;
    let max_mb = memory.max_mb;

    let mut subs: HashMap<&str, String> = HashMap::new();
    subs.insert("natives_directory", natives_dir.display().to_string());
    subs.insert("launcher_name", "mccsjs".to_string());
    subs.insert("launcher_version", env!("CARGO_PKG_VERSION").to_string());
    subs.insert("classpath", classpath.clone());
    subs.insert("classpath_separator", classpath_separator().to_string());
    subs.insert(
        "library_directory",
        roots.libraries.display().to_string(),
    );
    subs.insert("auth_player_name", account.name.clone());
    subs.insert("version_name", version.id.clone());
    subs.insert("game_directory", game_dir.display().to_string());
    subs.insert("assets_root", roots.assets.display().to_string());
    subs.insert("assets_index_name", version.assets_name());
    subs.insert("auth_uuid", account.id.clone());
    subs.insert("auth_access_token", account.mc_access_token.clone());
    subs.insert("clientid", microsoft::CLIENT_ID.to_string());
    subs.insert("auth_xuid", String::new());
    subs.insert("user_type", "msa".to_string());
    subs.insert("version_type", version.kind.clone());

    let mut placeholders: HashMap<&str, String> = HashMap::new();
    placeholders.insert("min_ram", min_mb.to_string());
    placeholders.insert("max_ram", max_mb.to_string());
    placeholders.insert("natives_directory", natives_dir.display().to_string());
    placeholders.insert("game_dir", game_dir.display().to_string());
    placeholders.insert("instance_name", instance.name.clone());
    placeholders.insert("version", version.id.clone());
    placeholders.insert("launcher_name", "mccsjs".to_string());
    placeholders.insert("launcher_version", env!("CARGO_PKG_VERSION").to_string());

    let tools = tools::resolve(&settings, instance, &placeholders);
    let env = instance_env(&settings, instance);
    tools::run_hook("pre-launch", &tools.pre_launch, &game_dir, &env).await?;

    let template = instance_jvm_template(&settings, instance);
    let mut args: Vec<String> = split_args(&render_placeholders(&template, &placeholders));
    let running_id = uuid::Uuid::new_v4().to_string();

    if let Some(arguments) = &version.arguments {
        for arg in &arguments.jvm {
            collect_arg(arg, &subs, &mut args);
        }
    } else {
        args.push(format!("-Djava.library.path={}", natives_dir.display()));
        args.push("-cp".to_string());
        args.push(classpath.clone());
    }

    args.extend(crate::auth::mojang_proxy::java_args());

    if account.account_type == crate::auth::account::AccountType::Yggdrasil {
        if let Some(api_root) = &account.api_root {
            let agent_path = agent::ensure_agent(state).await?;
            args.push(format!("-javaagent:{}={}", agent_path.display(), api_root));
            args.push("-Dauthlibinjector.side=client".to_string());
        }
    }

    let gc_context = crate::gc::context(
        Some(java.major),
        max_mb,
        instance.loader.as_deref(),
        crate::config::memory::count_mods(&game_dir),
    );
    if let Some(report) =
        crate::gc::apply(std::path::Path::new(&java.path), &mut args, &gc_context).await
    {
        tracing::info!(
            active_preset = %report.active_preset,
            preferred = %report.preferred_strategy,
            chosen = %report.chosen_strategy,
            pruned = report.pruned_args.len(),
            "gc arguments resolved"
        );
        *state.gc_report.lock().unwrap() = Some(report);
    }

    args.push(identity::run_marker(&running_id));
    args.push(version.main_class.clone());

    if let Some(arguments) = &version.arguments {
        for arg in &arguments.game {
            collect_arg(arg, &subs, &mut args);
        }
    } else if let Some(legacy) = &version.minecraft_arguments {
        for token in legacy.split(' ').filter(|t| !t.is_empty()) {
            args.push(substitute(token, &subs));
        }
    }

    if settings.fullscreen {
        args.push("--fullscreen".to_string());
    } else if settings.window_width > 0 && settings.window_height > 0 {
        args.push("--width".to_string());
        args.push(settings.window_width.to_string());
        args.push("--height".to_string());
        args.push(settings.window_height.to_string());
    }

    let extra_game = split_args(&render_placeholders(&settings.game_args, &placeholders));
    args.extend(extra_game.iter().cloned());

    let wrapper = split_args(&tools.wrapper);
    let (program, prefix) = match wrapper.split_first() {
        Some((first, rest)) => (first.clone(), rest.to_vec()),
        None => (java.path.clone(), Vec::new()),
    };
    if !wrapper.is_empty() {
        let mut wrapped = prefix;
        wrapped.push(java.path.clone());
        wrapped.extend(args);
        args = wrapped;
    }

    tracing::info!(
        main_class = %version.main_class,
        classpath_entries = resolved.classpath.len() + resolved.natives.len() + 1,
        args = args.len(),
        min_memory_mb = min_mb,
        max_memory_mb = max_mb,
        game_dir = %game_dir.display(),
        jvm_args = args.len(),
        game_args = extra_game.len(),
        env_vars = env.len(),
        fullscreen = settings.fullscreen,
        wrapper = %tools.wrapper,
        "launching minecraft"
    );

    if settings.optimize_before_launch && crate::memory::optimization_supported() {
        match tokio::time::timeout(std::time::Duration::from_secs(8), crate::memory::optimize())
            .await
        {
            Ok(Ok(result)) => tracing::info!(
                reclaimed_mb = result.reclaimed_bytes / (1024 * 1024),
                "memory optimized before launch"
            ),
            Ok(Err(error)) => {
                tracing::warn!(%error, "memory optimization failed before launch")
            }
            Err(_) => tracing::warn!("memory optimization timed out before launch"),
        }
    }

    let started_at = now();
    process::spawn_process(
        app,
        &state.running,
        state.files.clone(),
        state.db.clone(),
        process::ProcessLaunch {
            instance_id: &instance.id,
            running_id: &running_id,
            started_at,
            program: &program,
            args,
            cwd: &game_dir,
            env,
            post_exit: (!tools.post_exit.trim().is_empty()).then(|| tools.post_exit.clone()),
        },
    )?;

    if launch_account.offline {
        let _ = app.emit(
            "launch:offline",
            OfflineLaunchEvent {
                instance_id: instance.id.clone(),
                account_name: account.name.clone(),
            },
        );
    }

    Ok(running_id)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        can_launch_offline, render_placeholders, resolve_expired_launch_account, split_args,
    };

    fn values() -> HashMap<&'static str, String> {
        HashMap::from([
            ("min_ram", "512".to_string()),
            ("max_ram", "4096".to_string()),
        ])
    }

    #[test]
    fn fills_the_default_template() {
        let rendered = render_placeholders(crate::config::DEFAULT_JVM_ARGS, &values());
        assert_eq!(rendered, "-Xms512M -Xmx4096M @mccsjs:gc:auto");
        assert_eq!(
            split_args(&rendered),
            vec!["-Xms512M", "-Xmx4096M", "@mccsjs:gc:auto"]
        );
    }

    #[test]
    fn tolerates_spacing_and_unknown_placeholders() {
        assert_eq!(
            render_placeholders("-Xmx{{ max_ram }}M", &values()),
            "-Xmx4096M"
        );
        assert_eq!(
            render_placeholders("-Xmx{{max_ram}}M {{nope}}", &values()),
            "-Xmx4096M {{nope}}"
        );
        assert_eq!(
            render_placeholders("-Xmx{{max_ram", &values()),
            "-Xmx{{max_ram"
        );
        assert_eq!(
            render_placeholders("no placeholders", &values()),
            "no placeholders"
        );
    }

    #[test]
    fn splits_on_whitespace() {
        assert_eq!(
            split_args("-XX:+UseG1GC -XX:G1NewSizePercent=20"),
            vec!["-XX:+UseG1GC", "-XX:G1NewSizePercent=20"]
        );
        assert!(split_args("   ").is_empty());
        assert!(split_args("").is_empty());
    }

    #[test]
    fn keeps_quoted_values_together() {
        assert_eq!(
            split_args("-Dname=\"mccsjs Launcher\" -Xmx4G"),
            vec!["-Dname=mccsjs Launcher", "-Xmx4G"]
        );
        assert_eq!(split_args("'single quoted arg'"), vec!["single quoted arg"]);
        assert_eq!(split_args("--flag \"\""), vec!["--flag", ""]);
    }

    #[test]
    fn collapses_newlines_and_repeated_spaces() {
        assert_eq!(
            split_args("-XX:+UnlockExperimentalVMOptions\n  -XX:+UseG1GC\t-Xss2M"),
            vec!["-XX:+UnlockExperimentalVMOptions", "-XX:+UseG1GC", "-Xss2M"]
        );
    }

    #[test]
    fn offline_launch_only_accepts_temporary_service_failures() {
        assert!(can_launch_offline(&crate::error::Error::HttpStatus(
            reqwest::StatusCode::SERVICE_UNAVAILABLE
        )));
        assert!(can_launch_offline(&crate::error::Error::HttpStatus(
            reqwest::StatusCode::TOO_MANY_REQUESTS
        )));
        assert!(!can_launch_offline(&crate::error::Error::HttpStatus(
            reqwest::StatusCode::UNAUTHORIZED
        )));
        assert!(!can_launch_offline(&crate::error::Error::other(
            "This account does not own Minecraft"
        )));
    }

    #[tokio::test]
    async fn expired_accounts_fall_back_to_the_cached_profile_during_an_outage() {
        let account = crate::auth::account::Account {
            id: "uuid".to_string(),
            name: "Player".to_string(),
            mc_access_token: "cached-token".to_string(),
            refresh_token: "refresh-token".to_string(),
            expires_at: 0,
            account_type: crate::auth::account::AccountType::Microsoft,
            api_root: None,
        };
        let session = resolve_expired_launch_account(account, async {
            Err(crate::error::Error::HttpStatus(
                reqwest::StatusCode::SERVICE_UNAVAILABLE,
            ))
        })
        .await
        .unwrap();

        assert!(session.offline);
        assert_eq!(session.account.id, "uuid");
        assert_eq!(session.account.name, "Player");
        assert_eq!(session.account.mc_access_token, "cached-token");
    }

    #[tokio::test]
    async fn expired_accounts_do_not_hide_authentication_failures() {
        let account = crate::auth::account::Account {
            id: "uuid".to_string(),
            name: "Player".to_string(),
            mc_access_token: "cached-token".to_string(),
            refresh_token: "refresh-token".to_string(),
            expires_at: 0,
            account_type: crate::auth::account::AccountType::Microsoft,
            api_root: None,
        };
        let result = resolve_expired_launch_account(account, async {
            Err(crate::error::Error::HttpStatus(
                reqwest::StatusCode::UNAUTHORIZED,
            ))
        })
        .await;

        assert!(matches!(
            result,
            Err(crate::error::Error::HttpStatus(
                reqwest::StatusCode::UNAUTHORIZED
            ))
        ));
    }
}
