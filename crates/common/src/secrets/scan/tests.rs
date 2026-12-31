use super::*;

/// Key-shaped text built at run time, so this file holds nothing a scanner reports.
fn key(prefix: &str, n: usize) -> String {
    let tail: String = "Ab3Cd5Ef7Gh9Jk2Lm4Np6Qr8St0"
        .chars()
        .cycle()
        .take(n)
        .collect();
    format!("{prefix}{tail}")
}

fn rules(text: &str) -> Vec<(&'static str, Tier)> {
    let mut out = Vec::new();
    scan_text("f", 1, text, &mut out);
    out.into_iter().map(|l| (l.rule, l.tier)).collect()
}

#[test]
fn certain_shapes_are_found_with_line_and_range() {
    let cases = [
        ("anthropic-key", key("sk-ant-", 24)),
        ("openai-key", key("sk-proj-", 24)),
        ("api-secret-key", key("sk-", 32)),
        ("stripe-key", key("sk_live_", 24)),
        ("github-token", key("ghp_", 36)),
        ("github-token", key("github_pat_", 40)),
        ("gitlab-token", key("glpat-", 20)),
        ("npm-token", key("npm_", 36)),
        ("huggingface-token", key("hf_", 34)),
        ("slack-token", key("xoxb-", 24)),
        ("slack-token", key("xapp-", 24)),
        ("google-api-key", key("AIza", 35)),
        ("aws-access-key", format!("AKIA{}", "Q7ZP2M9KD4XW6RT3")),
        (
            "jwt",
            format!("{}.{}.{}", key("eyJ", 20), key("eyJ", 20), key("", 20)),
        ),
        (
            "webhook-url",
            format!("https://hooks.slack.com/services/{}", key("T0/B0/", 24)),
        ),
        (
            "webhook-url",
            format!("https://discord.com/api/webhooks/123456/{}", key("", 40)),
        ),
        ("telegram-bot-token", format!("123456789:{}", key("AA", 33))),
    ];
    for (rule, secret) in cases {
        let text = format!("one\nx {secret} y\n");
        let found: Vec<_> = find(&text)
            .into_iter()
            .filter(|f| f.tier == Tier::Certain)
            .collect();
        assert_eq!(found.len(), 1, "{rule} {found:?}");
        assert_eq!((found[0].rule, found[0].line), (rule, 2), "{found:?}");
        assert!(secret.ends_with(&text[found[0].range.clone()]), "{rule}");
        let masked = redact_certain(&text, "***");
        assert!(!masked.contains(&text[found[0].range.clone()]), "{masked}");
    }
}

#[test]
fn every_prefix_is_found_at_its_shortest_and_not_below() {
    for (row, (prefix, min, rule)) in PREFIXES.iter().enumerate() {
        let secret = key(prefix, *min);
        assert_eq!(
            rules(&format!("비밀 {secret}")),
            [(*rule, Tier::Certain)],
            "{prefix}"
        );
        let short = key(prefix, min - 1);
        assert!(
            rules(&short)
                .iter()
                .all(|(_, tier)| *tier == Tier::Possible),
            "{prefix}"
        );
        // A row behind a shorter prefix of itself would never be reached.
        assert!(
            PREFIXES[..row].iter().all(|(p, ..)| !prefix.starts_with(p)),
            "{prefix}"
        );
    }
}

#[test]
fn a_token_of_lowercase_letters_is_still_a_token() {
    for (prefix, rule) in [("xoxb-", "slack-token"), ("ghp_", "github-token")] {
        let secret = format!("{prefix}{}", "abcdefghij".repeat(3));
        assert_eq!(rules(&secret), [(rule, Tier::Certain)], "{prefix}");
    }
}

#[test]
fn ordinary_text_has_no_certain_finding() {
    for text in [
        "task-list-item-with-a-very-long-css-class-name",
        ".sk-cube-grid-animation-delay-wrapper",
        "gsk_render_node_get_the_bounds_of_every_child_node_in_order(node)",
        "napi_create_reference_with_a_finalizer_callback(env)",
        "SG.regions.where(name).limit",
        "let marker = \"-----BEGIN PRIVATE KEY-----\";",
        "https://hooks.slack.com/services/",
        "const AKIA_PREFIX: &str = \"AKIA\";",
        "12:34:56 npm_config_registry=https://registry",
    ] {
        assert!(
            rules(text).iter().all(|(_, tier)| *tier == Tier::Possible),
            "{text} {:?}",
            rules(text)
        );
    }
}

#[test]
fn names_are_only_possible_and_a_certain_key_wins_over_its_name() {
    assert_eq!(
        rules("password = \"Zq8vLmN2pRtY\""),
        [(ASSIGNMENT, Tier::Possible)]
    );
    assert_eq!(
        rules(&format!("api_key = \"{}\"", key("sk-ant-", 30))),
        [("anthropic-key", Tier::Certain)]
    );
}

#[test]
fn placeholders_and_allow_comments_pass() {
    let real = key("ghp_", 36);
    for text in [
        format!("t = {real} # gitleaks:allow"),
        "ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxx".to_owned(),
        concat!("AKIAIOSFODNN7", "EX", "AMPLE").to_owned(),
        "api_key = \"<your key>\"".to_owned(),
        "password: ${DB_PASSWORD}".to_owned(),
        "token = \"changeme\"".to_owned(),
    ] {
        assert_eq!(rules(&text), [], "{text}");
    }
    assert_eq!(rules(&format!("t = {real}")).len(), 1);
}

#[test]
fn a_patch_reports_only_added_lines_with_new_file_numbers() {
    let old = key("ghp_", 30);
    let new = key("glpat-", 22);
    let patch = format!(
        "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -3,2 +3,3 @@\n context {old}\n-removed {old}\n+kept\n+added {new}\n"
    );
    let leaks = scan_patch(&patch);
    assert_eq!(leaks.len(), 1, "{leaks:?}");
    assert_eq!(leaks[0].label(), "a.txt:5 (gitlab-token)");
    assert!(!format!("{leaks:?}").contains(&new));
}

#[test]
fn a_private_key_added_by_a_patch_is_one_finding() {
    let begin = ["-----BEGIN ", "OPENSSH PRIVATE KEY-----"].concat();
    let patch = format!(
        "+++ b/id\n@@ -0,0 +1,3 @@\n+{begin}\n+b3BlbnNzaC1rZXktdjEA\n+-----END OPENSSH PRIVATE KEY-----\n"
    );
    let leaks = scan_patch(&patch);
    assert_eq!(leaks.len(), 1, "{leaks:?}");
    assert_eq!((leaks[0].line, leaks[0].rule), (1, PRIVATE_KEY));
}

/// Deterministic mixed text: multi-byte characters next to everything the rules look for.
fn random_text(seed: &mut u64) -> String {
    const PIECES: [&str; 44] = [
        "비밀",
        "키",
        "한",
        "秘密",
        "密钥",
        "トークン",
        "é",
        "e\u{301}",
        "\u{200d}",
        "🔑",
        "👩‍💻",
        " ",
        "  ",
        "\t",
        "\"",
        "'",
        "\\",
        "\\n",
        "=",
        ":",
        "://",
        "@",
        "/",
        ".",
        "-",
        "_",
        "(",
        ")",
        "[",
        "]",
        "bearer ",
        "basic ",
        "token",
        "api_key",
        "password",
        "sk-",
        "ghp_",
        "AKIA",
        "eyJ",
        "hooks.slack.com/services/",
        "A1b2C3d4E5f6G7h8",
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----END ",
        "gitleaks:allow",
    ];
    let mut next = || {
        // xorshift64
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    };
    let mut text = String::new();
    for _ in 0..1 + next() % 8 {
        for _ in 0..next() % 24 {
            text.push_str(PIECES[(next() % PIECES.len() as u64) as usize]);
        }
        text.push_str(if next() % 5 == 0 { "\r\n" } else { "\n" });
    }
    text
}

#[test]
fn random_multibyte_text_never_panics_and_keeps_its_positions() {
    let mut seed = 0x5eed_1234_9abc_def1;
    for round in 0..20_000 {
        let text = random_text(&mut seed);
        for finding in find(&text) {
            let range = finding.range.clone();
            assert!(
                text.get(range.clone()).is_some(),
                "{round} {text:?} {finding:?}"
            );
            let line = 1 + text[..range.start].matches('\n').count();
            assert_eq!(finding.line, line, "{round} {text:?} {finding:?}");
        }
        let _ = redact_certain(&text, "***");
        let _ = redact_loose(&text, "***");
        let lines = text.matches('\n').count();
        let mut leaks = Vec::new();
        scan_text("f", 10, &text, &mut leaks);
        assert!(
            leaks.iter().all(|l| l.line >= 10 && l.line < 10 + lines),
            "{text:?}"
        );
        let patch = format!(
            "+++ b/f\n@@ -0,0 +1,{lines} @@\n{}",
            text.split_inclusive('\n')
                .map(|l| format!("+{l}"))
                .collect::<String>()
        );
        assert!(
            scan_patch(&patch).iter().all(|l| l.line <= lines),
            "{patch:?}"
        );
        let _ = scan_patch(&text);
    }
}

#[test]
fn a_secret_after_multibyte_text_is_still_found() {
    assert_eq!(
        rules("비밀 token = \"Zq8vLmN2pRtY\""),
        [(ASSIGNMENT, Tier::Possible)]
    );
    assert_eq!(
        rules(&format!("키🔑 {}", key("ghp_", 36))),
        [("github-token", Tier::Certain)]
    );
}

const SMALL: usize = 16 * 1024;
/// The larger input is this many times the smaller one: linear work takes about that many times
/// as long on it, quadratic work `GROWTH * GROWTH` times.
const GROWTH: u32 = 64;
/// Three times the linear ratio, so that a busy machine does not fail it and no machine needs
/// its own figure.
const MAX_RATIO: u32 = 3 * GROWTH;
/// An interruption only ever adds time: the fastest run of each size counts.
const ROUNDS: usize = 3;

/// The gates run the scanner on every commit and push, so its time must grow with the size of
/// the input and no faster. Comparing two sizes of the same input holds on a slow or busy
/// machine, where a limit in seconds does not.
///
/// Fails on work that grows faster than the input once that part costs about twice the linear
/// part on the larger input, which is 3.3 % of the time on the smaller one. A scan that is
/// quadratic throughout takes hours on the larger input: the time limit of the test run ends it
/// before the comparison. Does not see a scanner that is slower by a constant factor: that is for
/// the performance budgets. Print the times with `--no-capture`.
fn grows_linearly(what: &str, input: impl Fn(usize) -> String, run: impl Fn(&str)) {
    let timed = |text: &str| {
        let started = std::time::Instant::now();
        run(text);
        started.elapsed()
    };
    let (small, large) = (input(SMALL), input(SMALL * GROWTH as usize));
    let mut fastest = (std::time::Duration::MAX, std::time::Duration::MAX);
    for _ in 0..ROUNDS {
        fastest = (fastest.0.min(timed(&small)), fastest.1.min(timed(&large)));
        if fastest.1 < fastest.0 * MAX_RATIO {
            break;
        }
    }
    let (small, large) = fastest;
    let ratio = large.as_secs_f64() / small.as_secs_f64();
    println!("{what}: {small:?}, {GROWTH} times the size {large:?}: {ratio:.0} times as long");
    assert!(
        large < small * MAX_RATIO,
        "{what}: {small:?}, {GROWTH} times the size {large:?}: {ratio:.0} times as long"
    );
}

#[test]
fn a_patch_scans_in_linear_time() {
    let line =
        "+    let token_count = config.max_tokens.saturating_sub(used); // see https://x.y\n";
    let patch = |size: usize| {
        let lines = size / line.len() + 1;
        format!(
            "+++ b/big.rs\n@@ -0,0 +1,{lines} @@\n{}",
            line.repeat(lines)
        )
    };
    grows_linearly("patch", patch, |patch| {
        assert!(scan_patch(patch).is_empty());
    });
}

/// Minified code and hostile runs: one line, every rule linear.
#[test]
fn a_single_line_scans_in_linear_time() {
    for (name, piece) in [
        (
            "minified",
            "var a=b.token;function f(k){return k+\"://\"+a.sig};",
        ),
        ("guesses", "password:\"Zq8vLmN2pRtY\","),
        ("redacted values", "token=["),
        ("unterminated values", "token=a("),
        ("worded prefixes", "sk-abcdefgh-ijklmnop-"),
        ("token headers", "eyJ-"),
        ("urls", "a://b:"),
        ("auth words", "bearer token:"),
        ("hangul", "비밀키=값"),
    ] {
        grows_linearly(
            &format!("one line, {name}"),
            |size| piece.repeat(size / piece.len() + 1),
            |text| {
                let mut leaks = Vec::new();
                scan_text("min.js", 1, text, &mut leaks);
                let _ = redact_certain(text, "***");
                let _ = redact_loose(text, "***");
            },
        );
    }
}
