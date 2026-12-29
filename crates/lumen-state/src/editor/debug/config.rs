//! Launch configurations and tasks: `.lumen/launch.json` / `.vscode/launch.json` (compounds and
//! `preLaunchTask`) and `.lumen/tasks.json` (JSON with comments and trailing commas), with the
//! `${...}` variables editors substitute.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Workspace config folders searched in order (Lumen first, then VS Code).
const CONFIG_DIRS: [&str; 2] = [".lumen", ".vscode"];
/// Debug launch configuration file name.
const LAUNCH_FILE: &str = "launch.json";
/// Task configuration file name.
const TASKS_FILE: &str = "tasks.json";

/// One entry of `configurations`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Config {
    pub(crate) name: String,
    /// The `type` (`lldb-dap`, `python`, `go`, `pwa-node`, …) that picks the adapter.
    pub(crate) kind: String,
    /// `launch` or `attach`.
    pub(crate) request: String,
    /// The whole configuration after variable substitution; it is the request's arguments.
    pub(crate) body: Value,
}

/// One entry of `compounds`: several configurations started under one name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Compound {
    pub(crate) name: String,
    /// Names of the configurations to start together.
    pub(crate) configurations: Vec<String>,
    pub(crate) pre_launch_task: Option<String>,
}

/// Everything a launch file offers.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Launch {
    pub(crate) configs: Vec<Config>,
    pub(crate) compounds: Vec<Compound>,
}

use super::shell_line::Dialect;

/// A task from `tasks.json`, ready to run in a shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Task {
    pub(crate) label: String,
    folder: String,
    command: String,
    /// A `process` task names a program; a `shell` task's command is already shell text.
    process: bool,
    args: Vec<String>,
}

impl Task {
    /// The command line that runs the task in its folder, for the shell that reads it.
    pub(crate) fn line(&self, dialect: Dialect) -> String {
        let mut words = vec![if self.process {
            dialect.quote(&self.command)
        } else {
            self.command.clone()
        }];
        words.extend(self.args.iter().map(|arg| dialect.quote(arg)));
        format!("{}{}", dialect.enter(&self.folder), dialect.invoke(&words))
    }
}

/// Quote one word for a POSIX-style shell (fish and zsh read it the same way).
pub(crate) fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./=:@%+,".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// What `${...}` stands for.
#[derive(Clone, Debug)]
pub(crate) struct Variables {
    pub(crate) workspace: PathBuf,
    /// Absolute path of the open file, when there is one.
    pub(crate) file: Option<PathBuf>,
}

/// Drop `//` and `/* */` comments and trailing commas outside strings.
pub(crate) fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match (c, chars.get(i + 1)) {
            ('"', _) => {
                in_string = true;
                out.push(c);
                i += 1;
            }
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
            }
            (',', _) => {
                // A comma followed (past whitespace and comments) by a closer is dropped.
                let mut j = i + 1;
                loop {
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    match (chars.get(j), chars.get(j + 1)) {
                        (Some('/'), Some('/')) => {
                            while j < chars.len() && chars[j] != '\n' {
                                j += 1;
                            }
                        }
                        (Some('/'), Some('*')) => {
                            j += 2;
                            while j + 1 < chars.len() && !(chars[j] == '*' && chars[j + 1] == '/') {
                                j += 1;
                            }
                            j += 2;
                        }
                        _ => break,
                    }
                }
                if !matches!(chars.get(j), Some('}' | ']')) {
                    out.push(',');
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn home() -> String {
    lumen_core::proc::home_dir()
        .map(|home| home.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Replace `${name}` and `${env:NAME}` in `text`; unknown names stay as written.
pub(crate) fn substitute(text: &str, vars: &Variables) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after[..end];
        match resolve(name, vars) {
            Some(value) => out.push_str(&value),
            None => {
                out.push_str("${");
                out.push_str(name);
                out.push('}');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn resolve(name: &str, vars: &Variables) -> Option<String> {
    if let Some(env) = name.strip_prefix("env:") {
        return Some(lumen_common::proc::login_env::var(env).unwrap_or_default());
    }
    let workspace = vars.workspace.to_string_lossy().into_owned();
    let file = vars.file.as_deref();
    let part = |f: &dyn Fn(&Path) -> Option<String>| file.and_then(f);
    match name {
        "workspaceFolder" | "cwd" => Some(workspace),
        "workspaceFolderBasename" => vars
            .workspace
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        "userHome" => Some(home()),
        "pathSeparator" | "/" => Some(std::path::MAIN_SEPARATOR.to_string()),
        "file" => part(&|f| Some(f.to_string_lossy().into_owned())),
        "fileBasename" => part(&|f| f.file_name().map(|n| n.to_string_lossy().into_owned())),
        "fileBasenameNoExtension" => {
            part(&|f| f.file_stem().map(|n| n.to_string_lossy().into_owned()))
        }
        "fileExtname" => part(&|f| {
            f.extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .or_else(|| Some(String::new()))
        }),
        "fileDirname" => part(&|f| f.parent().map(|n| n.to_string_lossy().into_owned())),
        "relativeFile" => part(&|f| {
            Some(
                f.strip_prefix(&vars.workspace)
                    .unwrap_or(f)
                    .to_string_lossy()
                    .into_owned(),
            )
        }),
        _ => None,
    }
}

fn substitute_value(value: &mut Value, vars: &Variables) {
    match value {
        Value::String(text) => {
            if text.contains("${") {
                *text = substitute(text, vars);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| substitute_value(v, vars)),
        Value::Object(map) => map.values_mut().for_each(|v| substitute_value(v, vars)),
        _ => {}
    }
}

/// The platform key a configuration may use to override fields (`osx`, `linux`, `windows`).
const fn platform_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "osx"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn parse_config(raw: &Value, vars: &Variables) -> Option<Config> {
    let mut map: Map<String, Value> = raw.as_object()?.clone();
    if let Some(Value::Object(over)) = map.remove(platform_key()) {
        map.extend(over);
    }
    for other in ["osx", "linux", "windows"] {
        map.remove(other);
    }
    let text = |key: &str| {
        map.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|s| !s.is_empty())
    };
    let kind = text("type")?;
    let name = text("name").unwrap_or_else(|| kind.clone());
    let request = text("request").unwrap_or_else(|| "launch".to_owned());
    let mut body = Value::Object(map);
    substitute_value(&mut body, vars);
    Some(Config {
        name,
        kind,
        request,
        body,
    })
}

fn parse_compound(raw: &Value) -> Option<Compound> {
    let map = raw.as_object()?;
    let name = map
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())?
        .to_owned();
    let configurations: Vec<String> = map
        .get("configurations")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if configurations.is_empty() {
        return None;
    }
    let pre_launch_task = map
        .get("preLaunchTask")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(Compound {
        name,
        configurations,
        pre_launch_task,
    })
}

fn parse_document(text: &str, vars: &Variables) -> Result<Launch, String> {
    let value: Value = serde_json::from_str(&strip_jsonc(text)).map_err(|err| {
        crate::i18n::tr_with("korean.msg.launch_json_is_not_valid_json", &[("err", &err)])
    })?;
    let configs = value
        .get("configurations")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|raw| parse_config(raw, vars))
                .collect()
        })
        .unwrap_or_default();
    let compounds = value
        .get("compounds")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(parse_compound).collect())
        .unwrap_or_default();
    Ok(Launch { configs, compounds })
}

/// Parse the text of one `launch.json`.
#[cfg(test)]
pub(crate) fn parse_launch_json(text: &str, vars: &Variables) -> Result<Vec<Config>, String> {
    parse_document(text, vars).map(|doc| doc.configs)
}

/// The configurations and compounds of the workspace: `.lumen/launch.json` first, then
/// `.vscode/launch.json` (a name already taken is not listed twice). A file that does not parse
/// is an error.
pub(crate) fn load_launch(vars: &Variables) -> Result<Launch, String> {
    let mut all = Launch::default();
    for dir in CONFIG_DIRS {
        let path = vars.workspace.join(dir).join(LAUNCH_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let found = parse_document(&text, vars).map_err(|err| format!("{dir}: {err}"))?;
        for config in found.configs {
            if !all.configs.iter().any(|c| c.name == config.name) {
                all.configs.push(config);
            }
        }
        for compound in found.compounds {
            if !all.compounds.iter().any(|c| c.name == compound.name) {
                all.compounds.push(compound);
            }
        }
    }
    Ok(all)
}

/// Parse one task entry into the shell line that runs it in `workspace`.
fn parse_task(raw: &Value, workspace: &Path) -> Option<Task> {
    let map = raw.as_object()?;
    let label = map
        .get("label")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())?
        .to_owned();
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("shell");
    let command = map.get("command").and_then(Value::as_str)?.to_owned();
    if command.is_empty() {
        return None;
    }
    let mut folder = map
        .get("options")
        .and_then(|o| o.get("cwd"))
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
        .map_or_else(|| workspace.to_path_buf(), |cwd| workspace.join(cwd));
    if !folder.is_absolute() {
        folder = workspace.join(folder);
    }
    let args: Vec<String> = map
        .get("args")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(Task {
        label,
        folder: folder.to_string_lossy().into_owned(),
        command,
        process: kind == "process",
        args,
    })
}

fn parse_tasks(text: &str, vars: &Variables) -> Result<Vec<Task>, String> {
    let mut value: Value = serde_json::from_str(&strip_jsonc(text)).map_err(|err| {
        crate::i18n::tr_with("korean.msg.tasks_json_is_not_valid_json", &[("err", &err)])
    })?;
    substitute_value(&mut value, vars);
    Ok(value
        .get("tasks")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|raw| parse_task(raw, &vars.workspace))
                .collect()
        })
        .unwrap_or_default())
}

/// The task named `label` from `.lumen/tasks.json` or `.vscode/tasks.json`.
pub(crate) fn load_task(vars: &Variables, label: &str) -> Result<Task, String> {
    let mut labels: Vec<String> = Vec::new();
    for dir in CONFIG_DIRS {
        let path = vars.workspace.join(dir).join(TASKS_FILE);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let tasks = parse_tasks(&text, vars).map_err(|err| format!("{dir}: {err}"))?;
        for task in tasks {
            if task.label == label {
                return Ok(task);
            }
            if !labels.contains(&task.label) {
                labels.push(task.label);
            }
        }
    }
    Err(if labels.is_empty() {
        crate::i18n::tr_with(
            "korean.msg.no_task_named_add_tasks_to_lumen_tasks_j",
            &[("label", &label)],
        )
    } else {
        crate::i18n::tr_with(
            "korean.msg.no_task_named_available",
            &[("label", &label), ("a1", &(labels.join(", ")))],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Variables {
        Variables {
            workspace: PathBuf::from("/work/app"),
            file: Some(PathBuf::from("/work/app/src/main.py")),
        }
    }

    #[test]
    fn comments_and_trailing_commas_go_but_strings_stay() {
        let text = "{ // line\n \"a\": \"http://x/*y*/,}\", /* block */ \"b\": [1, 2, ], }";
        let value: Value = serde_json::from_str(&strip_jsonc(text)).expect("valid");
        assert_eq!(value["a"], "http://x/*y*/,}");
        assert_eq!(value["b"], serde_json::json!([1, 2]));
    }

    #[test]
    fn variables_are_substituted_and_unknown_ones_stay() {
        let v = vars();
        assert_eq!(
            substitute(
                "${workspaceFolder}/t/${fileBasenameNoExtension}${fileExtname}",
                &v
            ),
            "/work/app/t/main.py"
        );
        assert_eq!(substitute("${relativeFile}", &v), "src/main.py");
        assert_eq!(
            substitute("${nope} ${workspaceFolderBasename}", &v),
            "${nope} app"
        );
        assert_eq!(substitute("${env:LUMEN_NO_SUCH_VARIABLE}x", &v), "x");
        assert_eq!(substitute("open ${", &v), "open ${");
    }

    #[test]
    fn compounds_and_tasks_are_read_with_quotes() {
        let text = r#"{
            "configurations": [{"name": "A", "type": "python", "program": "a.py"}],
            "compounds": [
                {"name": "Both", "configurations": ["A", "B"], "preLaunchTask": "build"},
                {"name": "Empty", "configurations": []},
            ],
        }"#;
        let doc = parse_document(text, &vars()).expect("parse");
        assert_eq!(doc.compounds.len(), 1);
        assert_eq!(doc.compounds[0].name, "Both");
        assert_eq!(doc.compounds[0].configurations, vec!["A", "B"]);
        assert_eq!(doc.compounds[0].pre_launch_task.as_deref(), Some("build"));
        assert_eq!(quote("two words"), "'two words'");
        assert_eq!(quote("plain-1"), "plain-1");
        assert_eq!(quote("it's"), "'it'\\''s'");

        let mut vars = vars();
        vars.workspace = PathBuf::from("/work/my app");
        let tasks = parse_tasks(
            r#"{"tasks": [
                {"label": "build", "type": "shell", "command": "cargo build", "args": ["two words"]},
                {"label": "run", "type": "process", "command": "/bin/echo", "args": ["hi"],
                 "options": {"cwd": "sub"}},
            ]}"#,
            &vars,
        )
        .expect("tasks");
        assert_eq!(tasks.len(), 2);
        assert_eq!(
            tasks[0].line(Dialect::Posix),
            "cd '/work/my app' && cargo build 'two words'"
        );
        // A relative `cwd` is joined with the platform's separator.
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            tasks[1].line(Dialect::Posix),
            format!("cd '/work/my app{sep}sub' && /bin/echo hi")
        );
        assert_eq!(
            tasks[0].line(Dialect::Cmd),
            "cd /d \"/work/my app\" && cargo build \"two words\""
        );
    }

    #[test]
    fn configurations_are_read_with_platform_overrides() {
        let text = r#"{
            "version": "0.2.0",
            "configurations": [
                // the native one
                {"name": "Run", "type": "lldb", "request": "launch",
                 "program": "${workspaceFolder}/target/app", "args": ["-v"],
                 "osx": {"args": ["--mac"]}, "linux": {"args": ["--linux"]}, "windows": {"args": ["--win"]}},
                {"name": "Attach", "type": "python", "request": "attach", "connect": {"port": 5678}},
                {"nonsense": true},
            ]
        }"#;
        let configs = parse_launch_json(text, &vars()).expect("parse");
        assert_eq!(configs.len(), 2);
        assert_eq!(configs[0].name, "Run");
        assert_eq!(configs[0].body["program"], "/work/app/target/app");
        let expected = match platform_key() {
            "osx" => "--mac",
            "linux" => "--linux",
            _ => "--win",
        };
        assert_eq!(configs[0].body["args"], serde_json::json!([expected]));
        assert!(configs[0].body.get("osx").is_none());
        assert_eq!(configs[1].request, "attach");
        assert!(parse_launch_json("{ nope", &vars()).is_err());
    }
}
