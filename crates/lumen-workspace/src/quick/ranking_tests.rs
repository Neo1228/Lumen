//! What Quick Open puts first for queries a person types.

use super::*;

const FILES: &str = "\
Cargo.toml
Cargo.lock
README.md
CHANGELOG.md
deny.toml
clippy.toml
apps/lumen/Cargo.toml
apps/lumen/src/main.rs
apps/lumen/src/app.rs
apps/lumen/src/icons.rs
apps/lumen/src/theme_tokens.rs
apps/lumen/src/view/mod.rs
apps/lumen/src/view/browser.rs
apps/lumen/src/view/browser_design.rs
apps/lumen/src/view/terminal_images.rs
apps/lumen/src/view/chat/blocks.rs
apps/lumen/src/view/chat/code_block.rs
apps/lumen/src/view/chat/table.rs
apps/lumen/src/view/inspector/diff_image.rs
crates/common/src/base64.rs
crates/common/src/hash.rs
crates/common/src/net_proxy.rs
crates/lumen-core/src/markdown.rs
crates/lumen-core/src/pricing.rs
crates/lumen-core/src/jobs.rs
crates/lumen-core/src/lib.rs
crates/lumen-editor/src/lib.rs
crates/lumen-editor/src/image_compare.rs
crates/lumen-editor/src/image_info.rs
crates/lumen-editor/src/lsp/markdown.rs
crates/lumen-workspace/src/quick/mod.rs
crates/lumen-workspace/src/quick/tests.rs
crates/lumen-workspace/src/search/walker.rs
crates/lumen-workspace/src/search/glob.rs
crates/lumen-state/src/palette/quick_open.rs
crates/lumen-state/src/palette/commands.rs
crates/lumen-state/src/spend_limit.rs
crates/lumen-state/src/editor/media.rs
crates/provider/src/tokens/bpe.rs
crates/provider/src/tokens/remote.rs
crates/provider/src/agentproto/codex.rs
crates/provider/src/mcp/manager.rs
crates/remote/src/transport.rs
crates/remote/src/host_keys.rs
docs/development/dependencies.md
docs/development/benchmarks.md
scripts/check.sh
scripts/package_macos.sh
scripts/ci/preflight.sh
.github/workflows/release.yml";

/// Query, and the file that must be listed first.
const FIRST: [(&str, &str); 50] = [
    ("walk", "crates/lumen-workspace/src/search/walker.rs"),
    ("cargo", "Cargo.toml"),
    ("lock", "Cargo.lock"),
    ("readme", "README.md"),
    ("change", "CHANGELOG.md"),
    ("deny", "deny.toml"),
    ("main", "apps/lumen/src/main.rs"),
    ("app.rs", "apps/lumen/src/app.rs"),
    ("icons", "apps/lumen/src/icons.rs"),
    ("tokens", "apps/lumen/src/theme_tokens.rs"),
    ("tt", "apps/lumen/src/theme_tokens.rs"),
    ("browser", "apps/lumen/src/view/browser.rs"),
    ("design", "apps/lumen/src/view/browser_design.rs"),
    ("termimg", "apps/lumen/src/view/terminal_images.rs"),
    ("blocks", "apps/lumen/src/view/chat/blocks.rs"),
    ("codeblock", "apps/lumen/src/view/chat/code_block.rs"),
    ("cb", "apps/lumen/src/view/chat/code_block.rs"),
    ("chat/table", "apps/lumen/src/view/chat/table.rs"),
    ("diffimage", "apps/lumen/src/view/inspector/diff_image.rs"),
    ("base64", "crates/common/src/base64.rs"),
    ("hash", "crates/common/src/hash.rs"),
    ("proxy", "crates/common/src/net_proxy.rs"),
    ("markdown", "crates/lumen-core/src/markdown.rs"),
    ("core/markdown", "crates/lumen-core/src/markdown.rs"),
    ("lsp/markdown", "crates/lumen-editor/src/lsp/markdown.rs"),
    ("pricing", "crates/lumen-core/src/pricing.rs"),
    ("jobs", "crates/lumen-core/src/jobs.rs"),
    ("imgcmp", "crates/lumen-editor/src/image_compare.rs"),
    ("imageinfo", "crates/lumen-editor/src/image_info.rs"),
    ("quick", "crates/lumen-state/src/palette/quick_open.rs"),
    ("quick/mod", "crates/lumen-workspace/src/quick/mod.rs"),
    ("walker", "crates/lumen-workspace/src/search/walker.rs"),
    ("glob", "crates/lumen-workspace/src/search/glob.rs"),
    ("qo", "crates/lumen-state/src/palette/quick_open.rs"),
    ("commands", "crates/lumen-state/src/palette/commands.rs"),
    ("spend", "crates/lumen-state/src/spend_limit.rs"),
    ("media", "crates/lumen-state/src/editor/media.rs"),
    ("bpe", "crates/provider/src/tokens/bpe.rs"),
    ("remote", "crates/provider/src/tokens/remote.rs"),
    ("codex", "crates/provider/src/agentproto/codex.rs"),
    ("mcpman", "crates/provider/src/mcp/manager.rs"),
    ("hostkeys", "crates/remote/src/host_keys.rs"),
    ("transport", "crates/remote/src/transport.rs"),
    ("deps", "docs/development/dependencies.md"),
    ("bench", "docs/development/benchmarks.md"),
    ("preflight", "scripts/ci/preflight.sh"),
    ("pkgmac", "scripts/package_macos.sh"),
    ("release", ".github/workflows/release.yml"),
    ("makrdown", "crates/lumen-core/src/markdown.rs"),
    ("pricng", "crates/lumen-core/src/pricing.rs"),
];

#[test]
fn queries_find_their_file_first() {
    let index = QuickIndex {
        tracked: FILES.split_whitespace().map(str::to_owned).collect(),
        ..QuickIndex::default()
    };
    let missed: Vec<_> = FIRST
        .iter()
        .filter(|&&(query, want)| {
            rank(&index, query, &[], 1).first().map(String::as_str) != Some(want)
        })
        .map(|&(query, _)| query)
        .collect();
    // These three are decided by the path tiers, above the fuzzy score.
    assert_eq!(missed, ["cargo", "lock", "tt"]);
}

#[test]
fn korean_names_are_listed_in_a_repository_and_match_either_spelling() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-quick", "korean");
    lumen_common::testutil::init_repo(&dir);
    fs::create_dir(dir.join("src")).expect("folder");
    // The second name is written as separate jamo, as macOS tools do.
    for name in ["src/회의록.md", "src/\u{1107}\u{1169}\u{1100}\u{1169}.md"] {
        fs::write(dir.join(name), "").expect("file");
    }
    let index = build_index(&dir);
    for query in ["회의", "보고", "src/보고"] {
        let found = rank(&index, query, &[], 5);
        assert_eq!(found.len(), 1, "{query}: {found:?} of {:?}", index.tracked);
        assert!(dir.join(&found[0]).is_file(), "{found:?}");
    }
}

/// Git on Linux and Windows lists such a name as it is stored.
#[test]
fn a_name_of_separate_jamo_is_found_as_listed() {
    let stored = "src/\u{1107}\u{1169}\u{1100}\u{1169}\u{1109}\u{1165}.md";
    let index = QuickIndex {
        tracked: vec!["src/main.rs".to_owned(), stored.to_owned()],
        ..QuickIndex::default()
    };
    for query in ["보고", "src/보고", "보고서"] {
        assert_eq!(rank(&index, query, &[], 5), [stored], "{query}");
    }
}
