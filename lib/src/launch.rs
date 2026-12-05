use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::meta::{library_allowed, maven_path, ArgumentEntry, StringOrList, VersionJson};
use crate::paths;
use crate::{AppError, AppResult};

pub struct LaunchOptions {
    pub version_id: String,
    pub base_version: String,
    pub java: std::path::PathBuf,
    pub memory_mb: u32,
    pub player_name: String,
    pub uuid: String,
    pub access_token: String,
    pub user_type: String,
}

pub struct LaunchHandle {
    pub pid: u32,
}

pub fn launch<F>(
    version: &VersionJson,
    options: &LaunchOptions,
    on_exit: F,
) -> AppResult<LaunchHandle>
where
    F: FnOnce(i32) + Send + 'static,
{
    let root = paths::game_dir();
    let version_dir = root.join("versions").join(&options.version_id);
    let natives_dir = version_dir.join("natives");
    let libraries_dir = root.join("libraries");
    let assets_dir = root.join("assets");

    std::fs::create_dir_all(&natives_dir)?;
    std::fs::create_dir_all(version_dir.join("logs"))?;

    let mut classpath: Vec<String> = Vec::new();
    let own_jar = version_dir.join(format!("{}.jar", options.version_id));
    if own_jar.is_file() {
        classpath.push(own_jar.display().to_string());
    }
    if options.base_version != options.version_id {
        let base_jar = root
            .join("versions")
            .join(&options.base_version)
            .join(format!("{}.jar", options.base_version));
        if base_jar.is_file() {
            classpath.push(base_jar.display().to_string());
        }
    }
    for library in version.libraries.iter().filter(|l| library_allowed(l)) {
        let has_artifact = library
            .downloads
            .as_ref()
            .and_then(|d| d.artifact.as_ref())
            .is_some();
        if has_artifact || library.url.is_some() {
            classpath.push(
                libraries_dir
                    .join(maven_path(&library.name))
                    .display()
                    .to_string(),
            );
        }
    }
    let classpath = classpath.join(";");

    let log_config = version
        .logging
        .as_ref()
        .and_then(|l| l.client.as_ref())
        .and_then(|c| c.file.as_ref())
        .and_then(|f| f.url.rsplit('/').next())
        .map(|name| {
            assets_dir
                .join("log_configs")
                .join(name)
                .display()
                .to_string()
        });

    let mut vars: HashMap<&'static str, String> = HashMap::new();
    vars.insert("auth_player_name", options.player_name.clone());
    vars.insert("version_name", options.version_id.clone());
    vars.insert("game_directory", display(&version_dir));
    vars.insert("assets_root", display(&assets_dir));
    vars.insert(
        "game_assets",
        display(&assets_dir.join("virtual").join("legacy")),
    );
    vars.insert(
        "assets_index_name",
        version
            .asset_index
            .as_ref()
            .map(|index| index.id.clone())
            .unwrap_or_else(|| version.assets.clone()),
    );
    vars.insert("auth_uuid", options.uuid.replace('-', ""));
    vars.insert("auth_access_token", options.access_token.clone());
    vars.insert(
        "auth_session",
        format!("{}:{}", options.access_token, options.uuid.replace('-', "")),
    );
    vars.insert("user_type", options.user_type.clone());
    vars.insert("version_type", version.version_type.clone());
    vars.insert("natives_directory", display(&natives_dir));
    vars.insert("launcher_name", "mcl".into());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").into());
    vars.insert("classpath", classpath.clone());
    vars.insert("library_directory", display(&libraries_dir));
    vars.insert("classpath_separator", ";".into());
    vars.insert("clientid", String::new());
    vars.insert("auth_xuid", String::new());
    vars.insert("user_properties", "{}".into());
    vars.insert("path", log_config.clone().unwrap_or_default());

    let mut jvm_args: Vec<String> = vec![format!("-Xmx{}M", options.memory_mb)];
    let mut game_args: Vec<String> = Vec::new();

    match &version.arguments {
        Some(arguments) => {
            for entry in &arguments.jvm {
                push_arg(entry, &vars, &mut jvm_args);
            }
            for entry in &arguments.game {
                push_arg(entry, &vars, &mut game_args);
            }
        }
        None => {
            jvm_args.push(format!("-Djava.library.path={}", display(&natives_dir)));
            if let Some(log) = &log_config {
                jvm_args.push(format!("-Dlog4j.configurationFile={log}"));
            }
            jvm_args.push("-cp".into());
            jvm_args.push(classpath);
            if let Some(legacy) = &version.minecraft_arguments {
                for token in legacy.split_whitespace() {
                    game_args.push(substitute(token, &vars));
                }
            }
        }
    }

    let mut command = Command::new(&options.java);
    command.current_dir(&version_dir);
    command.args(&jvm_args);
    command.arg(&version.main_class);
    command.args(&game_args);

    let log_file = std::fs::File::create(version_dir.join("logs").join("game.log"))?;
    let log_err = log_file.try_clone()?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err));

    let mut child = command
        .spawn()
        .map_err(|e| AppError::new("launch", format!("启动 Java 失败: {e}")))?;
    let pid = child.id();
    std::thread::spawn(move || {
        let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
        on_exit(code);
    });
    Ok(LaunchHandle { pid })
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

fn push_arg(entry: &ArgumentEntry, vars: &HashMap<&str, String>, out: &mut Vec<String>) {
    match entry {
        ArgumentEntry::Plain(value) => out.push(substitute(value, vars)),
        ArgumentEntry::Conditional(cond) => {
            if crate::meta::rules_allow(&cond.rules) {
                match &cond.value {
                    StringOrList::One(value) => out.push(substitute(value, vars)),
                    StringOrList::Many(values) => {
                        out.extend(values.iter().map(|value| substitute(value, vars)))
                    }
                }
            }
        }
    }
}

fn substitute(input: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = input.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("${{{key}}}"), value);
    }
    out
}
