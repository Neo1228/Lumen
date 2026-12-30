//! The Tailscale rows of Settings, over a fake `tailscale` CLI. Set `LUMEN_CROPS_DIR` to also
//! write English and Korean PNG crops of what each state looks like.
//! The stand-in CLI is a shell script, so these tests are Unix-only.
#![cfg(unix)]

use std::path::{Path, PathBuf};

use super::*;
use crate::state::{Lang, SettingsPane};

const SIZE: (f32, f32) = (1280.0, 2600.0);
const SCALE: f32 = 2.0;

/// `tailscale status --json` in `state`, with certificates for `certs` (`null` when HTTPS is off).
fn status(state: &str, certs: &str) -> String {
    format!(
        r#"{{"BackendState":"{state}","AuthURL":"https://login.tailscale.com/a/abc",
"CurrentTailnet":{{"MagicDNSSuffix":"tailnet.test","MagicDNSEnabled":true}},
"CertDomains":{certs},
"Self":{{"DNSName":"box.tailnet.test.","UserID":7}},
"User":{{"7":{{"LoginName":"owner@mail.test"}}}},
"Peer":{{
"nodekey:a":{{"DNSName":"buildbox.tailnet.test.","OS":"linux","Online":true,"sshHostKeys":["ssh-ed25519 AAAA"]}},
"nodekey:b":{{"DNSName":"studio.tailnet.test.","OS":"macOS","Online":false}}}}}}"#
    )
}

const CERTS: &str = r#"["box.tailnet.test"]"#;

/// A CLI that answers `status` and `serve status` with the given text and records nothing else.
fn fake_cli(dir: &Path, status: &str, serve: &str) -> PathBuf {
    let path = dir.join("tailscale");
    let body = format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n\"status --json\") printf '%s' '{status}' ;;\n\"serve status\") printf '%s' '{serve}' ;;\n*) exit 1 ;;\nesac\n"
    );
    lumen_common::testutil::write_script(&path, &body);
    path
}

struct Shown {
    _dir: TempDir,
    runtime: Runtime<State>,
}

/// `pane` after the CLI answered, in `lang`.
fn show(pane: SettingsPane, lang: Lang, status: &str, serve: &str) -> Shown {
    let dir = temp_dir("tailscale-ui");
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.mobile_set_tailscale_bin(Some(fake_cli(&dir, status, serve)));
    state.set_language(lang);
    state.show_settings_pane(pane);
    if pane == SettingsPane::Remote {
        state.remote_tailnet_find();
        lumen_common::testutil::wait_for("the device list", || {
            state.tick();
            state.remote_tailnet().is_some()
        });
    } else {
        state.mobile_tailscale_probe();
        lumen_common::testutil::wait_for("the status probe", || {
            state.tick();
            match state.settings_ui().mobile().tailscale() {
                // On a loaded machine `serve status` can miss the CLI timeout: ask again, as
                // the person would with the check button.
                Some(found) if found.running && found.serve_config.is_none() => {
                    state.mobile_tailscale_probe();
                    false
                }
                found => found.is_some(),
            }
        });
    }
    finish_background_work(&mut state);
    state.handle_resize(SIZE.0, SIZE.1);
    Shown {
        _dir: dir,
        runtime: runtime_for(state, SIZE),
    }
}

/// Write the part of the pane around the element keyed `key` as `<name>-<lang>.png`.
fn crop(runtime: &Runtime<State>, key: &str, above: f32, height: f32, name: &str) {
    let Some(out) = lumen_common::proc::login_env::var_os("LUMEN_CROPS_DIR") else {
        return;
    };
    let (_, y, ..) = tree_rect(runtime.tree_text(), &format!("key={key} "));
    let scene = runtime.scene().scaled_for_render(SCALE);
    let (width, full) = ((SIZE.0 * SCALE) as u32, (SIZE.1 * SCALE) as u32);
    let mut shot =
        lumen_framework::render::render_headless(&scene, width, full).expect("renders offscreen");
    let top = ((y - above).max(0.0) * SCALE) as u32;
    let rows = ((height * SCALE) as u32).min(full - top);
    let stride = width as usize * 4;
    shot.pixels = shot.pixels[top as usize * stride..(top + rows) as usize * stride].to_vec();
    shot.height = rows;
    let path = PathBuf::from(out).join(format!("{name}.png"));
    lumen_framework::render::write_png(path, &shot).expect("writes the crop");
}

const CHECK: &str = "settings.mobile.tailscale.check";
const SERVE: &str = "settings.mobile.tailscale.serve";
const HELP: &str = "settings.mobile.tailscale.help";
const ANYONE: &str = "settings.mobile.tailnet.anyone";

#[test]
fn each_missing_step_is_named_and_serve_is_offered_only_when_it_can_work() {
    let signed_out = status("NeedsLogin", CERTS);
    let https_off = status("Running", "null");
    let ready = status("Running", CERTS);
    let taken =
        r#"{"Web":{"box.tailnet.test:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}}}}"#;
    for (lang, code) in [(Lang::En, "en"), (Lang::Ko, "ko")] {
        for (name, status, serve, expected, serve_button, help) in [
            (
                "signed-out",
                &signed_out,
                "{}",
                ["signed out", "로그아웃"],
                false,
                true,
            ),
            (
                "https-off",
                &https_off,
                "{}",
                ["certificates are off", "HTTPS"],
                false,
                true,
            ),
            (
                "port-taken",
                &ready,
                taken,
                ["127.0.0.1:3000", "127.0.0.1:3000"],
                false,
                false,
            ),
            (
                "ready",
                &ready,
                "{}",
                ["box.tailnet.test", "box.tailnet.test"],
                true,
                false,
            ),
        ] {
            let shown = show(SettingsPane::Mobile, lang, status, serve);
            let tree = shown.runtime.tree_text();
            let text = expected[usize::from(code == "ko")];
            assert!(tree.contains(text), "{name} {code}: no {text:?}");
            let has = |key: &str| tree.contains(&format!("key={key} "));
            assert_eq!(has(SERVE), serve_button, "{name} {code}");
            assert_eq!(has(HELP), help, "{name} {code}");
            assert_eq!(
                has(ANYONE),
                name == "ready" || name == "port-taken",
                "{name} {code}"
            );
            crop(
                &shown.runtime,
                CHECK,
                90.0,
                430.0,
                &format!("mobile-{name}-{code}"),
            );
        }
    }
}

#[test]
fn a_device_from_the_tailnet_fills_the_host_dialog() {
    for (lang, code) in [(Lang::En, "en"), (Lang::Ko, "ko")] {
        let mut shown = show(SettingsPane::Remote, lang, &status("Running", CERTS), "{}");
        let tree = shown.runtime.tree_text().to_owned();
        assert!(tree.contains("buildbox.tailnet.test"), "{code}");
        assert!(tree.contains("Tailscale SSH"), "{code}");
        crop(
            &shown.runtime,
            "settings.remote.tailnet.find",
            40.0,
            260.0,
            &format!("remote-devices-{code}"),
        );
        let add = first_key(&shown.runtime, "settings.remote.tailnet.add.0")
            .or_else(|| {
                shown
                    .runtime
                    .tree_text()
                    .split_whitespace()
                    .filter_map(|token| token.strip_prefix("key="))
                    .find(|key| key.contains("tailnet.add.0"))
                    .map(str::to_owned)
            })
            .expect("an add button");
        click(&mut shown.runtime, &add);
        let tree = shown.runtime.tree_text();
        assert!(tree.contains("remote.dialog"), "{code}: no dialog");
        assert!(tree.contains("buildbox.tailnet.test"), "{code}");
    }
}
