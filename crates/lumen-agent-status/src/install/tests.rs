use super::*;
use crate::agents::{AGENT_HOOKS, GateReply};

fn tempdir(tag: &str) -> lumen_common::testutil::TestDir {
    lumen_common::testutil::TestDir::with_prefix("lumen-hooks-install", tag)
}

#[test]
fn claude_install_is_idempotent_and_preserves_foreign_hooks() {
    let root = tempdir("claude");
    let home = root.join("home");
    let data = root.join("data");
    let config = home.join(".claude/settings.json");
    std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
    let original = "{\n  \"theme\": \"dark\",\n  \"hooks\": {\n    \"Stop\": [\n      {\"hooks\": [{\"type\": \"command\", \"command\": \"say done\"}]}\n    ]\n  }\n}\n";
    std::fs::write(&config, original).expect("write");
    let first = install("claude", &home, &data);
    assert_eq!(first.state, InstallState::Installed, "{first:?}");
    assert_eq!(first.installed_events, first.total_events);
    let after_first = std::fs::read_to_string(&config).expect("read");
    let value: Value = serde_json::from_str(&after_first).expect("json");
    assert_eq!(value["theme"], "dark");
    let stop = value["hooks"]["Stop"].as_array().expect("stop");
    assert!(stop.iter().any(|d| d.to_string().contains("say done")));
    let second = install("claude", &home, &data);
    assert_eq!(second.state, InstallState::Installed);
    let after_second = std::fs::read_to_string(&config).expect("read");
    let stop_after = serde_json::from_str::<Value>(&after_second).expect("json")["hooks"]["Stop"]
        .as_array()
        .expect("stop")
        .len();
    assert_eq!(
        stop_after, 2,
        "second install replaces the managed entry, not duplicates"
    );
    assert!(after_second.contains("say done"));

    let removed = remove("claude", &home, &data);
    assert_eq!(removed.state, InstallState::NotInstalled);
    assert_eq!(
        std::fs::read_to_string(&config).expect("restored"),
        original
    );
}

#[test]
fn a_blocking_agent_also_gets_a_gate_hook_and_loses_it_again() {
    let root = tempdir("gate");
    let home = root.join("home");
    let data = root.join("data");
    let lumen = root.join("lumen");
    for agent in MANAGED_AGENTS {
        let status = install_with(agent, &home, &data, Some(&lumen));
        assert_eq!(status.state, InstallState::Installed, "{agent}: {status:?}");
        // A second install replaces the entries instead of adding to them.
        install_with(agent, &home, &data, Some(&lumen));
        let config = home.join(installer_spec(agent).expect("spec").config_rel);
        let text = std::fs::read_to_string(&config).expect("config");
        let expected = usize::from(GATED_AGENTS.contains(&agent));
        // A gate is a script named for the agent, or (Claude Code on Windows) the Lumen
        // program started with `hook gate --agent <agent>` and no shell.
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let gates = text.matches(&format!("lumen-{agent}-gate")).count()
            + compact
                .matches(&format!("\"hook\",\"gate\",\"--agent\",\"{agent}\""))
                .count();
        assert_eq!(gates, expected, "{agent}: {text}");
        remove(agent, &home, &data);
        assert!(!config.exists(), "{agent}");
    }
    let gated = AGENT_HOOKS.iter().filter(|row| row.gate.is_some()).count();
    assert_eq!(gated, GATED_AGENTS.len(), "one list");
    assert!(
        GATED_AGENTS.iter().all(|id| gate_event(id).is_some()),
        "one list"
    );
    let managed: Vec<_> = AGENT_HOOKS
        .iter()
        .filter_map(|row| {
            row.install.as_ref().map(|spec| {
                assert_eq!(spec.id, row.id);
                row.id
            })
        })
        .collect();
    assert_eq!(managed, MANAGED_AGENTS);
}

#[cfg(unix)]
#[test]
fn the_gate_script_stays_out_of_the_way_outside_a_lumen_pane() {
    let root = tempdir("gate-script");
    let data = root.join("My Data's");
    // Stands in for Lumen: says what it was asked and refuses.
    let lumen = root.join("lumen");
    std::fs::write(&lumen, "#!/bin/sh\necho \"$@\"\n").expect("write");
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&lumen, std::fs::Permissions::from_mode(0o700)).expect("mode");
    }
    let script = write_gate_script(&data, "claude", &lumen).expect("script");
    let run = |pane: &str| {
        let out = lumen_common::proc::command("/bin/sh")
            .arg(&script)
            .env("LUMEN_PANE_KEY", pane)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("sh");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        )
    };
    assert_eq!(run(""), (Some(0), "{}".to_owned()));
    let (code, said) = run("tab-1");
    assert_eq!(code, Some(0));
    assert!(
        said.starts_with("hook gate --agent claude --data-dir"),
        "{said}"
    );
    // A gate that fails blocks; a Lumen that is gone does not.
    std::fs::write(&lumen, "#!/bin/sh\nexit 1\n").expect("write");
    assert_eq!(run("tab-1").0, Some(2));
    std::fs::remove_file(&lumen).expect("remove");
    assert_eq!(run("tab-1"), (Some(0), "{}".to_owned()));
}

#[test]
fn invalid_json_is_refused_untouched() {
    let root = tempdir("invalid");
    let home = root.join("home");
    let data = root.join("data");
    let config = home.join(".gemini/settings.json");
    std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
    let broken = "{ not json";
    std::fs::write(&config, broken).expect("write");
    let result = install("gemini", &home, &data);
    assert_eq!(result.state, InstallState::Error);
    assert_eq!(std::fs::read_to_string(&config).expect("read"), broken);
    assert_eq!(std::fs::read_to_string(config).expect("read"), broken);
}

#[test]
fn codex_and_kimi_toml_install_and_restore() {
    let root = tempdir("toml");
    let home = root.join("home");
    let data = root.join("data");
    let codex = home.join(".codex/config.toml");
    std::fs::create_dir_all(codex.parent().expect("parent")).expect("dir");
    let original_codex = "# user settings\nmodel = \"gpt-5\"\n";
    std::fs::write(&codex, original_codex).expect("write");
    let status = install("codex", &home, &data);
    assert_eq!(status.state, InstallState::Installed, "{status:?}");
    let text = std::fs::read_to_string(&codex).expect("read");
    assert!(text.contains("model = \"gpt-5\""));
    assert!(text.contains("notify = ["));
    assert!(text.contains("lumen-codex-hook"));
    remove("codex", &home, &data);
    assert_eq!(
        std::fs::read_to_string(&codex).expect("restored"),
        original_codex
    );

    let kimi = home.join(".kimi-code/config.toml");
    std::fs::create_dir_all(kimi.parent().expect("parent")).expect("dir");
    std::fs::write(&kimi, "[ui]\ntheme = \"dark\"\n").expect("write");
    let status = install("kimi", &home, &data);
    assert_eq!(status.state, InstallState::Installed, "{status:?}");
    assert_eq!(status.installed_events, KIMI_EVENTS.len());
    let text = std::fs::read_to_string(&kimi).expect("read");
    assert!(text.contains("[[hooks]]"));
    assert!(text.contains("event = \"Stop\""));
    remove("kimi", &home, &data);
    assert!(
        std::fs::read_to_string(&kimi)
            .expect("restored")
            .contains("[ui]")
    );
    assert!(
        !std::fs::read_to_string(&kimi)
            .expect("restored")
            .contains("[[hooks]]")
    );
}

#[test]
fn all_twenty_three_installers_install_and_uninstall_under_temp_home() {
    let root = tempdir("all");
    let home = root.join("home");
    let data = root.join("data");
    let statuses = install_all(&home, &data);
    assert_eq!(statuses.len(), 23);
    for status in &statuses {
        assert_eq!(status.state, InstallState::Installed, "{status:?}");
        assert!(Path::new(&status.script_path).exists(), "{}", status.agent);
    }
    let removed = remove_all(&home, &data);
    for status in &removed {
        assert_eq!(status.state, InstallState::NotInstalled, "{status:?}");
    }
    let listed = status_all(&home, &data);
    assert!(
        listed
            .iter()
            .all(|status| status.state == InstallState::NotInstalled)
    );
}

#[test]
fn user_edits_after_install_are_preserved_on_remove() {
    let root = tempdir("edits");
    let home = root.join("home");
    let data = root.join("data");
    install("claude", &home, &data);
    let config = home.join(".claude/settings.json");
    let mut value: Value =
        serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
    value["theme"] = json!("light");
    std::fs::write(&config, serde_json::to_string_pretty(&value).expect("json")).expect("write");
    remove("claude", &home, &data);
    let after: Value =
        serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
    assert_eq!(after["theme"], "light");
    assert!(after.get("hooks").is_none());
}

#[test]
fn reinstall_after_an_edit_still_removes_the_hooks() {
    let root = tempdir("reinstall");
    let home = root.join("home");
    let data = root.join("data");
    let config = home.join(".claude/settings.json");
    std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
    std::fs::write(&config, "{}\n").expect("write");
    install("claude", &home, &data);
    let mut value: Value =
        serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
    value["theme"] = json!("light");
    std::fs::write(&config, value.to_string()).expect("edit");
    install("claude", &home, &data);
    let removed = remove("claude", &home, &data);
    assert_eq!(removed.state, InstallState::NotInstalled, "{removed:?}");
    let left = std::fs::read_to_string(&config).expect("kept");
    assert!(
        left.contains("light") && !left.contains("lumen-claude-hook"),
        "{left}"
    );
}

#[test]
fn the_users_codex_notifier_comes_back_after_codex_edits_the_config() {
    let root = tempdir("notify");
    let home = root.join("home");
    let data = root.join("data");
    let config = home.join(".codex/config.toml");
    std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
    std::fs::write(&config, "notify = [\"my-notifier\"]\n").expect("write");
    install("codex", &home, &data);
    install("codex", &home, &data);
    let mut text = std::fs::read_to_string(&config).expect("read");
    text.push_str("\n[projects.work]\ntrust_level = \"trusted\"\n");
    std::fs::write(&config, text).expect("edit");
    remove("codex", &home, &data);
    let left = std::fs::read_to_string(&config).expect("kept");
    assert!(
        left.contains("my-notifier") && left.contains("trust_level"),
        "{left}"
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_config_stays_a_link() {
    let root = tempdir("link");
    let home = root.join("home");
    let data = root.join("data");
    let config = home.join(".claude/settings.json");
    std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
    let target = root.join("dotfiles.json");
    std::fs::write(&target, "{}\n").expect("write");
    std::os::unix::fs::symlink(&target, &config).expect("link");
    install("claude", &home, &data);
    assert!(
        std::fs::symlink_metadata(&config)
            .expect("meta")
            .is_symlink()
    );
    assert!(
        std::fs::read_to_string(&target)
            .expect("read")
            .contains("lumen-claude-hook")
    );
    remove("claude", &home, &data);
    assert!(
        std::fs::symlink_metadata(&config)
            .expect("meta")
            .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(&target).expect("read"), "{}\n");
}

fn config_of(home: &Path, agent: &str) -> PathBuf {
    let config = home.join(installer_spec(agent).expect("spec").config_rel);
    std::fs::create_dir_all(config.parent().expect("parent")).expect("dir");
    config
}

#[test]
fn a_third_install_keeps_what_the_user_wrote() {
    let root = tempdir("third");
    for (agent, before, added, kept) in [
        ("claude", "{}\n", "{\"theme\":\"light\",", "light"),
        ("codex", "", "model = \"mine\"\n", "mine"),
        ("kimi", "", "[ui]\nname = \"mine\"\n", "mine"),
    ] {
        let home = root.join(agent).join("home");
        let data = root.join(agent).join("data");
        let config = config_of(&home, agent);
        std::fs::write(&config, before).expect("write");
        install(agent, &home, &data);
        let text = std::fs::read_to_string(&config).expect("read");
        let edited = if agent == "claude" {
            text.replacen('{', added, 1)
        } else {
            format!("{added}{text}")
        };
        std::fs::write(&config, edited).expect("edit");
        install(agent, &home, &data);
        install(agent, &home, &data);
        let left = std::fs::read_to_string(&config).expect("read");
        assert!(left.contains(kept), "{agent}: {left}");
        // Without the sidecar (a reset data folder) the user's lines still stay.
        std::fs::remove_dir_all(&data).expect("reset");
        install(agent, &home, &data);
        install(agent, &home, &data);
        remove(agent, &home, &data);
        let left = std::fs::read_to_string(&config).expect("kept");
        assert!(left.contains(kept), "{agent}: {left}");
    }
}

#[test]
fn a_config_that_is_not_utf8_is_refused_untouched() {
    let root = tempdir("utf8");
    let home = root.join("home");
    let data = root.join("data");
    for agent in ["claude", "codex", "kimi", "cursor"] {
        let config = config_of(&home, agent);
        std::fs::write(&config, b"# \xff\n").expect("write");
        assert_eq!(install(agent, &home, &data).state, InstallState::Error);
        assert_eq!(remove(agent, &home, &data).state, InstallState::Error);
        assert_eq!(
            std::fs::read(&config).expect("kept"),
            b"# \xff\n",
            "{agent}"
        );
    }
}

#[test]
fn a_users_command_in_our_group_survives() {
    let root = tempdir("mixed");
    let home = root.join("home");
    let data = root.join("data");
    let config = config_of(&home, "claude");
    install("claude", &home, &data);
    let mut value: Value =
        serde_json::from_str(&std::fs::read_to_string(&config).expect("read")).expect("json");
    value["hooks"]["Stop"][0]["hooks"]
        .as_array_mut()
        .expect("hooks")
        .push(json!({"type": "command", "command": "say mine"}));
    std::fs::write(&config, value.to_string()).expect("edit");
    for _ in 0..2 {
        install("claude", &home, &data);
        let text = std::fs::read_to_string(&config).expect("read");
        assert_eq!(text.matches("say mine").count(), 1, "{text}");
    }
    remove("claude", &home, &data);
    let text = std::fs::read_to_string(&config).expect("read");
    assert!(
        text.contains("say mine") && !text.contains("lumen-claude-hook"),
        "{text}"
    );
}

#[test]
fn the_claude_gate_entry_blocks_on_failure() {
    let root = tempdir("on-failure");
    let home = root.join("home");
    let data = root.join("data");
    let lumen = root.join("lumen");
    std::fs::write(&lumen, "").expect("write");
    install_with("claude", &home, &data, Some(&lumen));
    let text = std::fs::read_to_string(home.join(".claude/settings.json")).expect("read");
    let value: Value = serde_json::from_str(&text).expect("json");
    let gates: Vec<&Value> = value["hooks"]["PreToolUse"]
        .as_array()
        .expect("definitions")
        .iter()
        .flat_map(|definition| definition["hooks"].as_array().expect("hooks"))
        .filter(|hook| hook["onFailure"] == "block")
        .collect();
    assert_eq!(gates.len(), 1, "{text}");
    assert_eq!(gates[0]["timeout"], GATE_TIMEOUT_SECONDS);
}

#[test]
fn an_overridden_config_dir_gets_the_hook() {
    let root = tempdir("override");
    let home = root.join("home");
    let data = root.join("data");
    let moved = root.join("moved");
    for (agent, variable, file) in [
        ("claude", "CLAUDE_CONFIG_DIR", "settings.json"),
        ("codex", "CODEX_HOME", "config.toml"),
        ("copilot", "COPILOT_HOME", "hooks/lumen.json"),
        ("kimi", "KIMI_CODE_HOME", "config.toml"),
        ("qwen-code", "QWEN_HOME", "settings.json"),
        ("gemini", "GEMINI_CLI_HOME", ".gemini/settings.json"),
    ] {
        let folder = moved.join(agent);
        let env = |name: &str| (name == variable).then(|| folder.clone().into_os_string());
        let status = install_in(agent, &home, &data, None, &env);
        assert_eq!(status.state, InstallState::Installed, "{status:?}");
        assert!(folder.join(file).is_file(), "{agent}");
        // The variable is gone by the time of the uninstall.
        remove(agent, &home, &data);
        assert!(!folder.join(file).exists(), "{agent}");
    }
    assert!(!home.exists());
}

#[test]
fn the_gate_script_names_the_appimage_file() {
    let program = program_from(
        Some("/tmp/.mount_x/usr/bin/lumen".into()),
        Some("/apps/Lumen.AppImage".into()),
        Some("/tmp/.mount_x".into()),
    );
    assert_eq!(program, Some(PathBuf::from("/apps/Lumen.AppImage")));
    // Variables inherited from another AppImage change nothing.
    let program = program_from(
        Some("/usr/bin/lumen".into()),
        Some("/apps/Other.AppImage".into()),
        Some("/tmp/.mount_y".into()),
    );
    assert_eq!(program, Some(PathBuf::from("/usr/bin/lumen")));
}

#[test]
fn startup_rewrites_a_gate_script_that_names_a_vanished_program() {
    let root = tempdir("moved-app");
    let home = root.join("home");
    let data = root.join("data");
    let (old, new) = (root.join("old-lumen"), root.join("new-lumen"));
    std::fs::write(&old, "").expect("write");
    install_with("claude", &home, &data, Some(&old));
    std::fs::remove_file(&old).expect("remove");
    assert_eq!(status("claude", &home, &data).state, InstallState::Partial);
    std::fs::write(&new, "").expect("write");
    refresh_gates_with(&home, &data, Some(&new));
    let scripts = agent_hooks_dir(&data).join("scripts");
    let name = crate::scripts::gate_file_name("claude");
    let text = std::fs::read_to_string(scripts.join(name)).expect("script");
    assert!(text.contains("new-lumen"), "{text}");
    assert_eq!(
        status("claude", &home, &data).state,
        InstallState::Installed
    );
}

#[test]
fn windows_hook_commands_are_runnable_by_the_shell_that_reads_them() {
    let gate = Gate {
        script: Path::new(r"C:\Users\주완\lumen-claude-gate.cmd"),
        program: Path::new(r"C:\Users\주완\lumen.exe"),
        data_dir: Path::new(r"C:\Users\주완\data"),
    };
    let claude = gate_hook("claude", &gate, true);
    assert_eq!(claude["command"], r"C:\Users\주완\lumen.exe");
    assert_eq!(claude["args"][3], "claude");
    assert!(owned_hook(&claude, "claude"));
    let gemini = gate_hook("gemini", &gate, true);
    let command = gemini["command"].as_str().expect("command");
    assert!(command.starts_with("& '"), "{command}");
}

/// Every row of the table, against the values from when the installer and the hook matched ids.
#[test]
fn every_row_sets_its_gate_and_idle_report() {
    for row in AGENT_HOOKS {
        assert_eq!(
            row.gate.is_some(),
            GATED_AGENTS.contains(&row.id),
            "{}",
            row.id
        );
        assert_eq!(row.idle_means_done, row.id == "opencode", "{}", row.id);
        let Some(gate) = row.gate else { continue };
        assert_eq!(gate.event == "BeforeTool", row.id == "gemini", "{}", row.id);
        let reply = match row.id {
            "gemini" => GateReply::Decision,
            "copilot" => GateReply::Flat,
            "kimi" => GateReply::HookSpecificUnnamed,
            _ => GateReply::HookSpecific,
        };
        assert_eq!(gate.reply, reply, "{}", row.id);
        assert_eq!(
            gate.can_ask,
            !matches!(row.id, "gemini" | "kimi"),
            "{}",
            row.id
        );
        assert_eq!(gate.silent_pass, row.id == "kimi", "{}", row.id);
        assert_eq!(gate.silent_pass, row.silent_reply, "{}", row.id);
        let claude = row.id == "claude";
        assert_eq!(gate.chat_asks, claude, "{}", row.id);
        assert_eq!(gate.windows_exec_form, claude, "{}", row.id);
        assert_eq!(gate.block_on_failure, claude, "{}", row.id);
        let per_second = if row.id == "gemini" { 1_000 } else { 1 };
        assert_eq!(gate.timeout_per_second, per_second, "{}", row.id);
    }
    // The catalog and this table name the same login variables.
    for row in AGENT_HOOKS {
        let home_env = lumen_agents::spec(row.id).and_then(|spec| spec.home_env);
        if let (Some(home_env), Some((env, _))) = (home_env, row.config_env) {
            assert_eq!(home_env, env, "{}", row.id);
        }
    }
}
