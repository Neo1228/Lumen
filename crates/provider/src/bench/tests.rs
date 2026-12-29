use lumen_common::testutil::TestDir;

use super::*;

fn options(dir: &TestDir, base: String) -> Options {
    Options {
        base,
        key: String::new(),
        provider: "openai".into(),
        arms: vec![
            Arm {
                name: "fake-model".into(),
                model: "fake-model".into(),
                explore_model: None,
            },
            Arm {
                name: "other".into(),
                model: "other".into(),
                explore_model: None,
            },
        ],
        repeats: 3,
        caches: vec![Cache::Cold, Cache::Warm],
        timeout: Duration::from_secs(30),
        allow_commands: false,
        price: Some(Price {
            input: 1.0,
            cached_input: 0.1,
            output: 4.0,
        }),
        max_spend: 0.0,
        work_dir: dir.join("work"),
    }
}

#[test]
fn the_built_in_tasks_run_against_the_fake_model_and_failed_runs_are_paid_for() {
    let dir = TestDir::with_prefix("lumen-bench", "run").canonical();
    let tasks = parse_tasks(BUILTIN_TASKS).expect("built-in tasks");
    let base = serve_fake(tasks.clone()).expect("fake model");
    let records = run(&options(&dir, base), &tasks, &mut |_| {}).expect("runs");
    let summaries = summarize(&records);
    // Baseline, its repeat and the second model, each cold and warm.
    assert_eq!(summaries.len(), 6);
    for summary in &summaries {
        assert_eq!(summary.runs, 12, "{summary:?}");
        assert!(summary.successes < summary.runs, "{summary:?}");
        assert!(summary.successes >= 8, "{records:?}");
        let cost = summary.cost_usd.expect("priced");
        let each = summary.cost_per_success.expect("per success");
        assert!((each * summary.successes as f64 - cost).abs() < 1e-12);
    }
    // Priming runs are recorded and left out of the table.
    assert_eq!(records.iter().filter(|r| r.priming).count(), 12);
    let cached = |cache: Cache| -> u64 {
        records
            .iter()
            .filter(|r| !r.priming && r.cache == cache)
            .map(|r| r.cached_tokens)
            .sum()
    };
    assert!(cached(Cache::Warm) > cached(Cache::Cold));
    let report = markdown("test", &records);
    assert!(report.contains("A/A (cold)"), "{report}");
    assert!(report.contains("fake-model (A/A)"), "{report}");
    assert!(report.contains("## Failed runs"), "{report}");
}

#[test]
fn a_spend_limit_stops_new_runs_and_an_unknown_price_is_not_zero() {
    let dir = TestDir::with_prefix("lumen-bench", "spend").canonical();
    let tasks = parse_tasks(BUILTIN_TASKS).expect("built-in tasks");
    let base = serve_fake(tasks.clone()).expect("fake model");
    let mut limited = options(&dir, base);
    limited.max_spend = 1e-9;
    let records = run(&limited, &tasks, &mut |_| {}).expect("runs");
    assert_eq!(records.len(), 1);

    limited.price = None;
    limited.arms.truncate(1);
    limited.repeats = 1;
    limited.caches = vec![Cache::Cold];
    let records = run(&limited, &tasks[..1], &mut |_| {}).expect("runs");
    assert!(
        records.iter().all(|run| run.cost_usd.is_none()),
        "{records:?}"
    );
    assert!(summarize(&records)[0].cost_per_success.is_none());
}

#[test]
fn follow_up_turns_replay_the_chat_and_are_all_paid_for() {
    let dir = TestDir::with_prefix("lumen-bench", "followups").canonical();
    let tasks = |followups: &str| {
        parse_tasks(&format!(
            r#"[{{"id":"chat","prompt":"say it",{followups}
                "checks":[{{"reply_contains":"done"}}],"fake":[{{"say":"done"}},{{"say":"done"}},{{"say":"done"}}]}}]"#
        ))
        .expect("tasks")
    };
    let measured = |tasks: &[Task]| {
        let base = serve_fake(tasks.to_vec()).expect("fake model");
        let mut options = options(&dir, base);
        options.arms.truncate(1);
        options.repeats = 1;
        options.caches = vec![Cache::Cold];
        run(&options, tasks, &mut |_| {}).expect("runs")
    };
    let one = measured(&tasks(""));
    let three = measured(&tasks(r#""followups":["again","and again"],"#));
    assert!(three.iter().all(|run| run.success), "{three:?}");
    assert!(three[0].input_tokens > 3 * one[0].input_tokens, "{three:?}");
}

#[test]
fn a_command_is_refused_unless_it_was_allowed() {
    let dir = TestDir::with_prefix("lumen-bench", "deny").canonical();
    let tasks = parse_tasks(
        r#"[{"id":"cmd","prompt":"make the file","checks":[
            {"file_contains":{"path":"made.txt","text":"x"}}],
            "fake":[{"tool":{"name":"run_command","arguments":{"command":"echo x > made.txt"}}},
                    {"say":"done"}]}]"#,
    )
    .expect("tasks");
    let base = serve_fake(tasks.clone()).expect("fake model");
    let mut options = options(&dir, base);
    options.arms.truncate(1);
    options.repeats = 1;
    options.caches = vec![Cache::Cold];
    let records = run(&options, &tasks, &mut |_| {}).expect("runs");
    assert!(records.iter().all(|run| !run.success), "{records:?}");
    assert!(!dir.join("work/cmd/made.txt").exists());
}

#[test]
fn task_files_cannot_reach_outside_their_workspace() {
    for bad in [
        r#"[{"id":"a","prompt":"p","files":{"../x":""},"checks":[{"reply_contains":"y"}]}]"#,
        r#"[{"id":"../a","prompt":"p","checks":[{"reply_contains":"y"}]}]"#,
        r#"[{"id":"a","prompt":"p","checks":[{"file_contains":{"path":"/etc/hosts","text":"x"}}]}]"#,
        r#"[{"id":"a","prompt":"p","checks":[]}]"#,
        "[]",
    ] {
        assert!(parse_tasks(bad).is_err(), "{bad}");
    }
}
