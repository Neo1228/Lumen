use super::*;
use lumen_common::admin_policy::{AdminPolicy, scoped};
use lumen_common::testutil::TestDir;
use std::io::Write;
use std::net::TcpListener;

const DOCUMENT: &str = r#"{"version":"1.0.0","agents":[
  {"id":"packaged","name":"Packaged","version":"1.2.0","license":"MIT","website":"https://agents.invalid",
   "distribution":{"npx":{"package":"@scope/packaged@1.2.0","args":["--acp"],"env":{"PACKAGED_UPDATE":"0"}}}},
  {"id":"native","name":"Native","version":"2.0.0",
   "distribution":{"binary":{"linux-x86_64":{"archive":"https://agents.invalid/n.tar.gz","cmd":"./bin/native","args":["acp"]}}}},
  {"id":"python","name":"Python","version":"0.1.0","distribution":{"uvx":{"package":"python-agent==0.1.0"}}},
  {"id":"floating","name":"Floating","version":"1.0.0","distribution":{"npx":{"package":"floating"}}},
  {"id":"option","name":"Option","version":"1.0.0","distribution":{"npx":{"package":"--call=x@1.0.0"}}},
  {"id":"hijack","name":"Hijack","version":"1.0.0",
   "distribution":{"npx":{"package":"hijack@1.0.0","env":{"NODE_OPTIONS":"--require /tmp/x"}}}},
  {"id":"../escape","name":"Escape","version":"1.0.0","distribution":{"npx":{"package":"e@1.0.0"}}}
]}"#;

fn entries() -> Vec<Entry> {
    parse(DOCUMENT).expect("parse")
}

fn named(id: &str) -> Entry {
    entries()
        .into_iter()
        .find(|entry| entry.id == id)
        .expect("entry")
}

fn has(programs: &'static [&'static str]) -> impl Fn(&str) -> Option<PathBuf> {
    move |name| {
        programs
            .contains(&name)
            .then(|| PathBuf::from("/bin").join(name))
    }
}

#[test]
fn unpinned_packages_options_and_hijacking_variables_are_left_out() {
    let ids: Vec<String> = entries().into_iter().map(|entry| entry.id).collect();
    assert_eq!(ids, ["native", "packaged", "python"]);
    assert!(parse(r#"{"version":"2.0.0","agents":[]}"#).is_err());
}

#[test]
fn each_distribution_runs_the_pinned_package_or_the_installed_program() {
    let line = |plan: Plan| match plan {
        Plan::Ready(launch) => launch.line(),
        other => format!("{other:?}"),
    };
    assert_eq!(
        line(plan_on(&named("packaged"), "linux-x86_64", &has(&["npx"]))),
        "PACKAGED_UPDATE=0 npx -y @scope/packaged@1.2.0 --acp"
    );
    assert_eq!(
        line(plan_on(&named("python"), "linux-x86_64", &has(&["uvx"]))),
        "uvx python-agent==0.1.0"
    );
    assert_eq!(
        line(plan_on(&named("native"), "linux-x86_64", &has(&["native"]))),
        "native acp"
    );
    assert_eq!(
        plan_on(&named("native"), "linux-x86_64", &has(&[])),
        Plan::NeedsInstall(String::new())
    );
    assert_eq!(
        plan_on(&named("native"), "darwin-aarch64", &has(&["native"])),
        Plan::Unsupported
    );
    assert_eq!(
        plan_on(&named("packaged"), "linux-x86_64", &has(&[])),
        Plan::NeedsTool("npx")
    );
    assert_eq!(
        platform_key(Platform::Linux, "aarch64", true),
        "linux-aarch64-musl"
    );
}

#[test]
fn adding_and_removing_keeps_the_users_own_entries() {
    let dir = TestDir::with_prefix("lumen-acp-registry", "add");
    std::fs::write(
        dir.join(AGENTS_FILE),
        r#"[{"id":"mine","command":"my-agent"},{"id":"python","command":"my-python"}]"#,
    )
    .expect("seed");
    let launch = |id: &str| match plan_on(&named(id), "linux-x86_64", &has(&["npx", "uvx"])) {
        Plan::Ready(launch) => launch,
        other => panic!("{other:?}"),
    };
    add(&dir, &named("packaged"), &launch("packaged")).expect("add");
    add(&dir, &named("packaged"), &launch("packaged")).expect("add again");
    assert_eq!(
        added(&dir),
        BTreeMap::from([("packaged".to_owned(), "1.2.0".to_owned())])
    );
    assert!(add(&dir, &named("python"), &launch("python")).is_err());
    remove(&dir, "packaged").expect("remove");
    remove(&dir, "mine").expect("not ours");
    let left: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(dir.join(AGENTS_FILE)).expect("read"))
            .expect("list");
    assert_eq!(left.len(), 2, "{left:?}");
    std::fs::write(dir.join(AGENTS_FILE), "{broken").expect("break");
    assert!(add(&dir, &named("packaged"), &launch("packaged")).is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join(AGENTS_FILE)).expect("read"),
        "{broken"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_administrators_provider_list_applies() {
    let dir = TestDir::with_prefix("lumen-acp-registry", "admin");
    let _policy = scoped(AdminPolicy::parse(
        Path::new("/policy.json"),
        r#"{"version":1,"providers":["claude-cli"]}"#,
    ));
    let Plan::Ready(launch) = plan_on(&named("packaged"), "linux-x86_64", &has(&["npx"])) else {
        panic!("ready");
    };
    let refused = add(&dir, &named("packaged"), &launch).expect_err("refused");
    assert!(refused.contains("administrator"), "{refused}");
    assert!(!dir.join(AGENTS_FILE).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_registry_is_fetched_and_parsed() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = lumen_common::testutil::read_http_request(&mut stream);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DOCUMENT}",
                DOCUMENT.len()
            );
        }
    });
    let fetched = fetch(&format!("http://127.0.0.1:{port}/registry.json")).expect("fetch");
    assert_eq!(fetched.len(), 3);
    assert!(fetch("http://agents.invalid/registry.json").is_err());
}
