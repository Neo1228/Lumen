//! The language servers of this computer on a small project, in the sandbox: each must still
//! report a mistake and complete a name although it can only read the project.
//!
//! Started by hand with `--run-ignored only`, because a test otherwise uses no installed tool:
//! `LUMEN_TEST_PATH` names the folders with the servers and what they start, and
//! `LUMEN_TEST_TYPESCRIPT` a folder with the TypeScript package, which its server needs.

#![allow(clippy::expect_used, clippy::panic, reason = "test assertions")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_common::sandbox::{Level, Support, Tools, save_level, support};
use lumen_common::testutil::{TestDir, git};
use serde_json::Value;

use super::*;

struct Project {
    server: &'static str,
    language: &'static str,
    files: &'static [(&'static str, &'static str)],
    /// The first file is opened; completion is asked for behind this text in it.
    complete_after: &'static str,
    offers: &'static str,
}

const PROJECTS: [Project; 6] = [
    Project {
        server: "gopls",
        language: "go",
        files: &[
            (
                "main.go",
                "package main\n\nimport \"strings\"\n\nfunc main() {\n\tvar n int = \"text\"\n\tstrings.ToUp\n}\n",
            ),
            ("go.mod", "module small\n\ngo 1.21\n"),
        ],
        complete_after: "strings.ToUp",
        offers: "ToUpper",
    },
    Project {
        server: "typescript-language-server --stdio",
        language: "typescript",
        files: &[
            (
                "a.ts",
                "import { greeting } from './b';\nconst n: number = 'text';\ngreeting.toUpper\n",
            ),
            ("b.ts", "export const greeting = 'hello';\n"),
            ("package.json", "{}\n"),
            ("tsconfig.json", "{}\n"),
        ],
        complete_after: "greeting.toUpper",
        offers: "toUpperCase",
    },
    Project {
        server: "clangd",
        language: "c",
        files: &[
            (
                "a.c",
                "#include \"b.h\"\nint main(void) {\n  int n = missing;\n  return small_na;\n}\n",
            ),
            ("b.h", "int small_name;\n"),
            ("compile_flags.txt", "-I.\n"),
        ],
        complete_after: "return small_na",
        offers: "small_name",
    },
    Project {
        server: "rust-analyzer",
        language: "rust",
        files: &[
            (
                "src/main.rs",
                "fn small_name() {}\nfn main() {\n    let n: u32 = \"text\";\n    small_na\n}\n",
            ),
            (
                "Cargo.toml",
                "[package]\nname = \"small\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
        ],
        complete_after: "    small_na",
        offers: "small_name",
    },
    Project {
        server: "pyright-langserver --stdio",
        language: "python",
        files: &[
            ("a.py", "import b\nn: int = 'text'\nb.small_na\n"),
            ("b.py", "def small_name() -> None: ...\n"),
            ("pyproject.toml", ""),
        ],
        complete_after: "b.small_na",
        offers: "small_name",
    },
    Project {
        server: "pylsp",
        language: "python",
        files: &[
            ("a.py", "import b\nb.small_na\nn = (\n"),
            ("b.py", "def small_name() -> None: ...\n"),
            ("pyproject.toml", ""),
        ],
        complete_after: "b.small_na",
        offers: "small_name",
    },
];

fn files_of(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_path_buf()];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(&folder).expect("folder").flatten() {
            if entry.path().is_dir() {
                open.push(entry.path());
            }
            found.push(entry.path());
        }
    }
    found.sort();
    found
}

/// What the server reported of the opened file and offered behind the text.
fn use_server(project: &Project, command: &str, root: &Path, data: &Path) -> (usize, String) {
    for (name, text) in project.files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
        std::fs::write(path, text).expect("file");
    }
    let (name, text) = project.files[0];
    let file = root.join(name);
    let args = ["-c".to_owned(), command.to_owned()];
    let tools = Tools::of(root, data);
    let shell = Path::new("/bin/sh");
    let mut session = Session::spawn_with(shell, &args, root, false, &tools).expect("start");
    session.did_open(&file, project.language, text);
    let offset = text.find(project.complete_after).expect("place") + project.complete_after.len();
    let end = Instant::now() + Duration::from_secs(60);
    let (mut reported, mut offered) = (0, String::new());
    let mut asked = Instant::now();
    while Instant::now() < end && (reported == 0 || !offered.contains(project.offers)) {
        for event in session.poll() {
            match event {
                Event::Diagnostics { items, .. } => reported = reported.max(items.len()),
                Event::Response {
                    result: Ok(result), ..
                } => offered = result.to_string(),
                Event::Refused(refused) => eprintln!("{}: refused {refused:?}", project.server),
                Event::RefusedElsewhere(path) => {
                    eprintln!("{}: refused {}", project.server, path.display());
                }
                Event::Exited(why) => panic!("{}: {why}", project.server),
                _ => {}
            }
        }
        if session.is_ready() && asked.elapsed() > Duration::from_secs(1) {
            asked = Instant::now();
            session.request(Kind::Completion, &file, offset, Value::Null, 1);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    session.shutdown();
    (reported, offered)
}

#[test]
#[ignore = "uses the language servers of this computer"]
fn common_servers_work_although_they_only_read_the_project() {
    assert!(!matches!(support(), Support::Unavailable(_)), "a sandbox");
    let path = lumen_common::proc::login_env::var("LUMEN_TEST_PATH").expect("LUMEN_TEST_PATH");
    let mut used = 0;
    for project in &PROJECTS {
        let program = project.server.split(' ').next().unwrap_or_default();
        let there = std::env::split_paths(&path).any(|folder| folder.join(program).is_file());
        if !there {
            eprintln!("{program}: not on this computer");
            continue;
        }
        let dir = TestDir::with_prefix("lumen-lsp-real", program).canonical();
        let (root, data) = (dir.join("project"), dir.join("data"));
        std::fs::create_dir_all(&root).expect("folder");
        git(&root, &["init", "-q"]);
        save_level(&data, Level::Offline).expect("level");
        if let Ok(package) = lumen_common::proc::login_env::var("LUMEN_TEST_TYPESCRIPT") {
            std::fs::create_dir(root.join("node_modules")).expect("folder");
            std::os::unix::fs::symlink(package, root.join("node_modules/typescript"))
                .expect("link");
        }
        let command = format!("PATH='{path}':\"$PATH\" exec {}", project.server);
        let (reported, offered) = use_server(project, &command, &root, &data);
        assert!(reported > 0, "{program} reported nothing");
        assert!(offered.contains(project.offers), "{program}: {offered}");
        let own = files_of(&root).into_iter().filter(|path| {
            let name = path.strip_prefix(&root).unwrap_or(path);
            let folder = |(file, _): &(&str, &str)| Path::new(file).starts_with(name);
            !name.starts_with(".git")
                && !name.starts_with("node_modules")
                && !project.files.iter().any(folder)
        });
        assert_eq!(own.collect::<Vec<_>>(), Vec::<PathBuf>::new(), "{program}");
        eprintln!("{program}: {reported} reported, completion works, nothing left behind");
        used += 1;
    }
    assert!(used > 0, "no server was used");
}

/// `LUMEN_TEST_CLONE` is a module of Go whose `main.go` uses `new.One`, from a dependency that
/// `GOPROXY` offers and the cache in `GOPATH` lacks.
#[test]
#[ignore = "uses the language servers of this computer"]
fn gopls_knows_a_dependency_once_it_was_fetched() {
    let var = |name: &str| lumen_common::proc::login_env::var(name).expect(name);
    let (path, root) = (
        var("LUMEN_TEST_PATH"),
        PathBuf::from(var("LUMEN_TEST_CLONE")),
    );
    let data = TestDir::with_prefix("lumen-lsp-real", "clone").canonical();
    save_level(&data, Level::Workspace).expect("level");
    let text = std::fs::read_to_string(root.join("main.go")).expect("main.go");
    let files: [(&'static str, &'static str); 1] = [("main.go", text.leak())];
    let project = Project {
        server: "gopls",
        language: "go",
        files: files.to_vec().leak(),
        complete_after: "new.On",
        offers: "func() int",
    };
    let command = format!("PATH='{path}':\"$PATH\" exec gopls");
    let (reported, offered) = use_server(&project, &command, &root, &data);
    eprintln!("before: {reported} reported, offered {offered}");
    assert!(reported > 0 && !offered.contains(project.offers));

    let tools = Tools::of(&root, &data);
    let fetch = tools.fetch_for("gopls".as_ref(), &root).expect("go.mod");
    let fetched = tools.fetch(&fetch, &|| eprintln!("downloads"), &|| false);
    assert_eq!(fetched, lumen_common::sandbox::Fetched::Changed);
    let (_, offered) = use_server(&project, &command, &root, &data);
    assert!(offered.contains(project.offers), "{offered}");
}
