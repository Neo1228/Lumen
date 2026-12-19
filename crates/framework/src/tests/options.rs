#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::options::{TreeTarget, help_text, parse_args_from, version_text};

#[test]
fn version_flag_prints_crate_version() {
    for flag in ["--version", "-V"] {
        let o = parse_args_from((320.0, 200.0), &argv(&[flag])).unwrap();
        assert!(o.version, "{flag}");
        assert!(o.headless(), "{flag}");
    }
    let line = version_text();
    assert!(line.starts_with("lumen "), "{line}");
    assert!(line.contains(env!("CARGO_PKG_VERSION")), "{line}");
    assert!(help_text("Lumen", "").contains("--version"));
}

#[test]
fn parse_args_accepts_a11y_flag() {
    let args = vec!["--a11y".to_string()];
    let options = parse_args_from((320.0, 200.0), &args).unwrap();
    assert!(options.a11y);
    assert!(options.headless());
    assert_eq!(options.size, (320.0, 200.0));
    assert!(options.tree.is_none());
}

#[test]
fn help_text_uses_app_title_and_description() {
    let help = help_text("Lumen", "native coding-agent desktop app");
    assert!(help.starts_with("Lumen — native coding-agent desktop app\n"));
    assert!(!help.contains("lumen — native GPU UI framework"));
    let bare = help_text("", "");
    assert!(bare.starts_with("Lumen app\n"));
    let titled = help_text("Hello", "");
    assert!(titled.starts_with("Hello\n"));
}

#[test]
fn parse_args_rejects_flag_as_scene_value() {
    let args = vec!["--scene".to_string(), "--snap".to_string()];
    assert!(parse_args_from((320.0, 200.0), &args).is_err());
}

#[test]
fn parse_args_rejects_non_finite_or_negative_metrics() {
    for args in [
        vec!["--scale".to_string(), "NaN".to_string()],
        vec!["--scale".to_string(), "inf".to_string()],
        vec!["--size".to_string(), "infx200".to_string()],
        vec!["--size".to_string(), "320xNaN".to_string()],
        vec!["--at".to_string(), "inf".to_string()],
        vec!["--at".to_string(), "-1".to_string()],
    ] {
        assert!(
            parse_args_from((320.0, 200.0), &args).is_err(),
            "expected error for {args:?}"
        );
    }
    let options = parse_args_from(
        (320.0, 200.0),
        &[
            "--scale".to_string(),
            "2".to_string(),
            "--size".to_string(),
            "640x480".to_string(),
            "--at".to_string(),
            "0.25".to_string(),
        ],
    )
    .unwrap();
    assert_eq!(options.scale, 2.0);
    assert_eq!(options.size, (640.0, 480.0));
    assert_eq!(options.at, Some(0.25));
}

fn argv(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn parse_args_rejects_degenerate_and_huge_surfaces() {
    for args in [
        argv(&["--size", "0x0"]),
        argv(&["--size", "0x100"]),
        argv(&["--size", "100"]),
        argv(&["--size", "x"]),
        argv(&["--size", "10x10x10"]),
        argv(&["--size", "100000x100000"]),
        argv(&["--size", "1e9x1e9"]),
        argv(&["--size", "0.1x0.1"]),
        argv(&["--scale", "0"]),
        argv(&["--scale", "-2"]),
        argv(&["--scale", "abc"]),
        argv(&["--scale", "1000000"]),
        argv(&["--size", "8000x8000", "--scale", "4"]),
        argv(&["--size"]),
        argv(&["--scale"]),
        argv(&["--snap"]),
        argv(&["--snap", "--scale", "2"]),
        argv(&["--script"]),
        argv(&["--script", "--a11y"]),
        argv(&["--scene"]),
        argv(&["--at"]),
        argv(&["--bogus"]),
        argv(&["--at", "1e300"]),
    ] {
        assert!(
            parse_args_from((320.0, 200.0), &args).is_err(),
            "expected error for {args:?}"
        );
    }
}

#[test]
fn parse_args_errors_are_friendly() {
    let error = parse_args_from((320.0, 200.0), &argv(&["--size", "0x0"]))
        .err()
        .expect("expected error");
    let text = error.to_string();
    assert!(text.contains("--size"), "{text}");
    let error = parse_args_from((320.0, 200.0), &argv(&["--bogus"]))
        .err()
        .expect("expected error");
    assert!(error.to_string().contains("--help"), "{}", error);
}

#[test]
fn tree_flag_takes_an_optional_output_path() {
    let o = parse_args_from((320.0, 200.0), &argv(&["--tree", "tree.txt"])).unwrap();
    assert_eq!(o.tree, Some(TreeTarget::File("tree.txt".into())));
    // A following flag is not a path: the tree goes to stdout and the flag still applies.
    let o = parse_args_from((320.0, 200.0), &argv(&["--tree", "--scale", "2"])).unwrap();
    assert_eq!(o.tree, Some(TreeTarget::Stdout));
    assert!((o.scale - 2.0).abs() < f32::EPSILON);
}

#[test]
fn parse_args_accepts_edge_valid_values() {
    let o = parse_args_from((320.0, 200.0), &argv(&["--size", "4x4", "--scale", "0.5"])).unwrap();
    assert_eq!(o.size, (4.0, 4.0));
    let o = parse_args_from(
        (320.0, 200.0),
        &argv(&["--size", "4096X2048", "--scale", "2"]),
    )
    .unwrap();
    assert_eq!(o.size, (4096.0, 2048.0));
    let o = parse_args_from((320.0, 200.0), &argv(&["--tree", "--a11y"])).unwrap();
    assert_eq!(o.tree, Some(TreeTarget::Stdout));
    assert!(o.a11y);
    let o = parse_args_from((320.0, 200.0), &argv(&["--help"])).unwrap();
    assert!(o.help);
}

#[test]
fn positional_launch_targets_are_accepted() {
    let o = parse_args_from(
        (320.0, 200.0),
        &argv(&[
            "/tmp/workspace",
            "lumen://open?path=%2Ftmp%2Fa.rs&line=4",
            "--window",
        ]),
    )
    .expect("positional paths and URLs are desktop targets");
    assert_eq!(o.size, (320.0, 200.0));
    assert!(!o.headless());
    assert!(parse_args_from((320.0, 200.0), &argv(&["--bogus"])).is_err());
}
