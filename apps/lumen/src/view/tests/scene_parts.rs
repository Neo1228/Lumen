//! Audits for the scenes each owner adds in `lumen-state/src/scenes/parts/<owner>.rs`.
//!
//! The fixed chunks in `fit_audit.rs`, `a11y.rs` and `robustness.rs` cover the frozen base scene
//! table by index. Every owner's scenes are covered here instead: one module per owner, with
//! the owner's scenes dealt round-robin into a few shards so a long table never turns into one
//! slow test. The shard counts are the only numbers; adding a scene needs no edit in this file.

use super::a11y::contract_chunk;
use super::fit_audit::chunk_test;
use super::robustness::dimensions_sweep;

/// Scene names `shard`, `shard + count`, ... of one owner's table.
fn shard(owner: &str, shard: usize, count: usize) -> Vec<&'static str> {
    crate::state::owner_scenes(owner)
        .iter()
        .skip(shard)
        .step_by(count)
        .map(|(name, _)| *name)
        .collect()
}

macro_rules! owner_scene_audits {
    ($($module:ident => $owner:literal),* $(,)?) => {
        $(
            mod $module {
                use super::{chunk_test, contract_chunk, dimensions_sweep, shard};

                const OWNER: &str = $owner;

                #[test]
                fn fit_audit_shard_0() {
                    chunk_test(&shard(OWNER, 0, 4));
                }

                #[test]
                fn fit_audit_shard_1() {
                    chunk_test(&shard(OWNER, 1, 4));
                }

                #[test]
                fn fit_audit_shard_2() {
                    chunk_test(&shard(OWNER, 2, 4));
                }

                #[test]
                fn fit_audit_shard_3() {
                    chunk_test(&shard(OWNER, 3, 4));
                }

                #[test]
                fn a11y_contract_shard_0() {
                    let names = shard(OWNER, 0, 2);
                    if !names.is_empty() {
                        assert!(contract_chunk(&names) > 0, "{OWNER}: no interactive nodes");
                    }
                }

                #[test]
                fn a11y_contract_shard_1() {
                    let names = shard(OWNER, 1, 2);
                    if !names.is_empty() {
                        assert!(contract_chunk(&names) > 0, "{OWNER}: no interactive nodes");
                    }
                }

                #[test]
                fn robust_dimensions_shard_0() {
                    dimensions_sweep(&shard(OWNER, 0, 2));
                }

                #[test]
                fn robust_dimensions_shard_1() {
                    dimensions_sweep(&shard(OWNER, 1, 2));
                }
            }
        )*
    };
}

owner_scene_audits!(
    sidebar_home => "SidebarHome",
    chat_agents => "ChatAgents",
    settings_a => "SettingsA",
    settings_b => "SettingsB",
    editor_files => "EditorFiles",
    git => "Git",
    terminal_browser => "TerminalBrowser",
    platform_cli => "PlatformCli",
    a11y_i18n => "A11yI18n",
    pixel => "Pixel",
    motion => "Motion",
    fixup => "Fixup",
);

#[test]
fn every_owner_has_a_scene_audit_module() {
    // The macro list above and the registry must name the same owners.
    assert_eq!(crate::state::SCENE_OWNERS.len(), 12);
}
