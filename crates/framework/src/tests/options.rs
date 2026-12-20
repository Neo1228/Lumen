#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::options::{TreeTarget, parse_args_from};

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
fn tree_flag_takes_an_optional_output_path() {
    let o = parse_args_from((320.0, 200.0), &argv(&["--tree", "tree.txt"])).unwrap();
    assert_eq!(o.tree, Some(TreeTarget::File("tree.txt".into())));
    // A following flag is not a path: the tree goes to stdout and the flag still applies.
    let o = parse_args_from((320.0, 200.0), &argv(&["--tree", "--scale", "2"])).unwrap();
    assert_eq!(o.tree, Some(TreeTarget::Stdout));
    assert!((o.scale - 2.0).abs() < f32::EPSILON);
}
