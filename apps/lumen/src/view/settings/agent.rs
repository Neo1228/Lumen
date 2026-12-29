//! Chat & agent, Editor and Terminal panes.

use crate::icons::{self, AppIcon};
use crate::view::theme::ALPHA_TINT;
use crate::view::theme::{
    ALPHA_ROW_HOVER, ALPHA_SOFT, FS_BODY, FS_LABEL, FS_SMALL, FS_TINY, RADIUS_SM,
};
use lumen_provider::HarnessMode;

use crate::keepawake::KeepAwakeMode;
use crate::state::i18n::Arg;
use crate::state::{
    ApprovalMode, CommandSandboxLevel as Level, Confirm, DictationEngine, DictationLanguage,
    PickerKind, SettingsField, TERMINAL_SCROLLBACK_CHOICES, TerminalFontFamily,
};
use crate::view::i18n::tr_args;
use crate::view::prelude::*;
use crate::view::settings::fields::{action_button, danger_button, muted_line, text_field};
use crate::view::settings::general::{choice_options, preview_lines};
use crate::view::settings::i18n::tr;
use crate::view::settings::rows::{
    SettingsCols, anchored, settings_action_row, settings_group_marker, settings_group_marker_desc,
    settings_info_row, settings_picker_row, settings_select_row, settings_switch_row,
    settings_toggle_row, settings_toggle_row_locked, taller,
};
use crate::view::settings_a_parts::bare_segments::bare_segment_row;
use crate::view::theme::{fg_text, wash};
use lumen_terminal::terminal::TerminalPalette;

/// The Defaults group is drawn first in the Agents pane by [`super::agent_cli::agent_cli_rows`],
/// so the pane router gets nothing here.
pub(super) fn agent_rows(_state: &State, _cols: SettingsCols, _kp: &str) -> Vec<El> {
    Vec::new()
}

/// Model, reasoning effort, mode and approval policy for new chats.
pub(super) fn chat_defaults_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let model = if state.has_connection() {
        format!("{} · {}", state.provider_label(), state.model_label())
    } else {
        crate::view::i18n::tr("sidebar_home.connect.none")
    };
    // The efforts the current model accepts (all of them when no model is selected).
    let efforts: Vec<lumen_provider::Effort> = state.selected_model().map_or_else(
        || lumen_provider::Effort::ALL.to_vec(),
        |spec| {
            lumen_provider::Effort::ALL
                .into_iter()
                .filter(|effort| spec.efforts.contains(effort))
                .collect()
        },
    );
    let mut rows = vec![
        settings_group_marker_desc(
            "settings.defaults",
            "settings.model_reasoning_effort_mode_and_approval_for_new_chats",
        ),
        anchored(
            state,
            kp,
            "model",
            settings_picker_row(
                state,
                cols,
                "settings.model",
                "settings.agent_model_hint",
                &model,
                &format!("{kp}settings.agent.model"),
                |s| {
                    s.set_picker(PickerKind::Models);
                },
            ),
        ),
        anchored(
            state,
            kp,
            "effort",
            settings_select_row(
                state,
                cols,
                "settings.reasoning_effort",
                "settings.agent_effort_hint",
                &choice_options(
                    settings.effort,
                    &efforts
                        .iter()
                        .map(|&effort| (effort.label(), effort.as_str(), effort))
                        .collect::<Vec<_>>(),
                ),
                "effort",
                kp,
                State::select_effort,
            ),
        ),
        anchored(
            state,
            kp,
            "mode",
            settings_toggle_row_locked(
                state,
                cols,
                "settings.mode",
                match settings.mode {
                    HarnessMode::Plan => "picker.mode.plan_desc",
                    HarnessMode::Build => match settings.approval_mode {
                        ApprovalMode::Ask => "picker.mode.build_desc",
                        ApprovalMode::Auto => "picker.mode.build_desc_auto",
                        ApprovalMode::Deny => "picker.mode.build_desc_deny",
                    },
                    HarnessMode::AcceptEdits => "picker.mode.accept_edits_desc",
                    HarnessMode::Full => "picker.mode.full_desc",
                },
                &choice_options(
                    settings.mode,
                    &[
                        ("picker.mode.plan", "settings.mode.plan", HarnessMode::Plan),
                        (
                            "picker.mode.build",
                            "settings.mode.build",
                            HarnessMode::Build,
                        ),
                        (
                            "picker.mode.accept_edits",
                            "settings.mode.accept_edits",
                            HarnessMode::AcceptEdits,
                        ),
                        ("picker.mode.full", "settings.mode.full", HarnessMode::Full),
                    ],
                ),
                kp,
                State::select_mode,
                &[
                    HarnessMode::Plan,
                    HarnessMode::Build,
                    HarnessMode::AcceptEdits,
                    HarnessMode::Full,
                ]
                .map(|mode| state.mode_lock(mode).is_some()),
            ),
        ),
        anchored(
            state,
            kp,
            "approval",
            settings_toggle_row(
                state,
                cols,
                "settings.approval_policy",
                match settings.approval_mode {
                    ApprovalMode::Ask => "picker.mode.build_desc",
                    ApprovalMode::Auto => "picker.mode.build_desc_auto",
                    ApprovalMode::Deny => "picker.mode.build_desc_deny",
                },
                &choice_options(
                    settings.approval_mode,
                    &[
                        (
                            "permission.approval.auto",
                            "settings.approval.auto",
                            ApprovalMode::Auto,
                        ),
                        (
                            "permission.approval.ask",
                            "settings.approval.ask",
                            ApprovalMode::Ask,
                        ),
                        (
                            "permission.approval.deny",
                            "settings.approval.deny",
                            ApprovalMode::Deny,
                        ),
                    ],
                ),
                kp,
                State::set_approval_mode,
            ),
        ),
    ];
    rows.push(anchored(
        state,
        kp,
        "keepawake",
        settings_toggle_row(
            state,
            SettingsCols {
                small: true,
                ..cols
            },
            "settings.keep_computer_awake",
            "settings.agent_mode_prevents_idle_sleep_while_agents_work_keep_the_lid_op",
            &choice_options(
                settings.keepawake_mode,
                &[
                    (
                        "settings.on",
                        "settings.awake.always",
                        KeepAwakeMode::Always,
                    ),
                    ("settings.agent", "settings.awake.busy", KeepAwakeMode::Busy),
                    ("settings.off", "settings.awake.off", KeepAwakeMode::Off),
                ],
            ),
            kp,
            State::set_keepawake_mode,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "command-sandbox",
        settings_toggle_row(
            state,
            cols,
            "chat_agents.sandbox.title",
            state.command_sandbox_explanation(),
            &choice_options(
                state.command_sandbox_level(),
                &[
                    ("chat_agents.sandbox.off", "off", Level::Off),
                    (
                        "chat_agents.sandbox.workspace",
                        "workspace",
                        Level::Workspace,
                    ),
                    ("chat_agents.sandbox.offline", "offline", Level::Offline),
                ],
            ),
            kp,
            State::set_command_sandbox_level,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "subagent-budget",
        settings_select_row(
            state,
            cols,
            "chat_agents.subagent.budget_title",
            "chat_agents.subagent.budget_desc",
            &choice_options(
                state.subagent_token_budget(),
                &[
                    ("chat_agents.subagent.budget_off", "0", 0),
                    ("chat_agents.subagent.budget_50k", "50000", 50_000),
                    ("chat_agents.subagent.budget_200k", "200000", 200_000),
                    ("chat_agents.subagent.budget_500k", "500000", 500_000),
                    ("chat_agents.subagent.budget_1m", "1000000", 1_000_000),
                ],
            ),
            "subagent-budget",
            kp,
            State::set_subagent_token_budget,
        ),
    ));
    rows.push(anchored(
        state,
        kp,
        "subagent-parallel",
        settings_select_row(
            state,
            cols,
            "chat_agents.subagent.parallel_title",
            "chat_agents.subagent.parallel_desc",
            &choice_options(
                state.subagent_parallel(),
                &[
                    ("chat_agents.subagent.parallel_1", "1", 1),
                    ("chat_agents.subagent.parallel_2", "2", 2),
                    ("chat_agents.subagent.parallel_4", "4", 4),
                    ("chat_agents.subagent.parallel_8", "8", 8),
                ],
            ),
            "subagent-parallel",
            kp,
            State::set_subagent_parallel,
        ),
    ));
    rows
}

fn dictation_engine_id(engine: DictationEngine) -> &'static str {
    match engine {
        DictationEngine::Auto => "settings.dictation_engine_auto",
        DictationEngine::Local => "settings.dictation_engine_local",
        DictationEngine::Endpoint => "settings.dictation_engine_endpoint",
    }
}

fn dictation_engine_key(engine: DictationEngine) -> &'static str {
    match engine {
        DictationEngine::Auto => "settings.dictation.engine.auto",
        DictationEngine::Local => "settings.dictation.engine.local",
        DictationEngine::Endpoint => "settings.dictation.engine.endpoint",
    }
}

fn dictation_language_id(language: DictationLanguage) -> (&'static str, &'static str) {
    match language {
        DictationLanguage::Auto => (
            "settings.dictation_lang_auto",
            "settings.dictation.lang.auto",
        ),
        DictationLanguage::En => ("settings.dictation_lang_en", "settings.dictation.lang.en"),
        DictationLanguage::Ko => ("settings.dictation_lang_ko", "settings.dictation.lang.ko"),
        DictationLanguage::Ja => ("settings.dictation_lang_ja", "settings.dictation.lang.ja"),
        DictationLanguage::Zh => ("settings.dictation_lang_zh", "settings.dictation.lang.zh"),
        DictationLanguage::Es => ("settings.dictation_lang_es", "settings.dictation.lang.es"),
        DictationLanguage::Fr => ("settings.dictation_lang_fr", "settings.dictation.lang.fr"),
        DictationLanguage::De => ("settings.dictation_lang_de", "settings.dictation.lang.de"),
    }
}

fn dictation_status_summary(state: &State) -> String {
    let backends = state.dictation_backends();
    if !backends.probed {
        return tr("settings.dictation_not_checked").to_string();
    }
    let names = backends.recorder_names().join(", ");
    let recorders = if names.is_empty() {
        tr("settings.dictation_recorders_none").to_string()
    } else {
        tr_args(
            "settings.dictation_recorders_arg0",
            &[("names", Arg::Str(&names))],
        )
    };
    let local = match (&backends.whisper, &backends.whisper_model) {
        (None, _) => tr("settings.dictation_local_none").to_string(),
        (Some(bin), None) => tr_args(
            "settings.dictation_local_no_model",
            &[("bin", Arg::Str(&file_name(bin)))],
        ),
        (Some(bin), Some(model)) if backends.whisper_model_exists => tr_args(
            "settings.dictation_local_ready",
            &[
                ("bin", Arg::Str(&file_name(bin))),
                ("model", Arg::Str(&file_name(model))),
            ],
        ),
        (Some(bin), Some(model)) => tr_args(
            "settings.dictation_local_model_missing",
            &[
                ("bin", Arg::Str(&file_name(bin))),
                ("path", Arg::Str(&model.to_string_lossy())),
            ],
        ),
    };
    let endpoint = if let Some(problem) = &backends.endpoint_problem {
        tr_args(
            "settings.dictation_endpoint_problem",
            &[("problem", Arg::Str(problem))],
        )
    } else if let Some(endpoint) = &backends.endpoint {
        if backends.endpoint_keys > 0 {
            tr_args(
                "settings.dictation_endpoint_ready",
                &[("endpoint", Arg::Str(endpoint))],
            )
        } else {
            tr_args(
                "settings.dictation_endpoint_no_key",
                &[("endpoint", Arg::Str(endpoint))],
            )
        }
    } else {
        tr("settings.dictation_not_checked").to_string()
    };
    format!("{recorders}\n{local}\n{endpoint}")
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Speech models that download to disk: Pane row index (matches `voice_model_download`), title
/// and description. Parakeet is not listed: the local pipeline runs whisper.cpp models only.
const VOICE_MODELS: [(u8, &str, &str); 2] = [
    (
        1,
        "settings_a.voice.model_whisper_tiny",
        "settings_a.voice.model_whisper_tiny_desc",
    ),
    (
        2,
        "settings_a.voice.model_whisper_turbo",
        "settings_a.voice.model_whisper_turbo_desc",
    ),
];

fn voice_model_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let mut rows = Vec::new();
    // One download at a time: the other rows offer no Download meanwhile.
    let downloading = VOICE_MODELS
        .iter()
        .any(|(index, ..)| state.voice_model_progress(*index).is_some());
    let backends = state.dictation_backends();
    let no_whisper = backends.probed && backends.whisper.is_none();
    for (index, title, desc) in VOICE_MODELS.iter().copied() {
        let key = format!("{kp}settings.voice.model.{index}");
        let is_downloaded = state.voice_model_installed(index);
        let in_use = is_downloaded && state.voice_model_in_use(index);
        let progress = state.voice_model_progress(index);
        let mut controls = Vec::new();
        if let Some(percent) = progress {
            controls.push(
                El::text(
                    tr_args(
                        "chat_agents.voice.progress",
                        &[("percent", Arg::Usize(usize::from(percent)))],
                    ),
                    FS_LABEL,
                    crate::view::theme::muted(),
                )
                .size(Size::Fixed(48.0), Size::Fixed(20.0)),
            );
            controls.push(action_button(
                state,
                kp,
                &format!("voice.model.cancel.{index}"),
                "chat_agents.voice.cancel",
                move |s: &mut State| s.voice_model_cancel(),
            ));
        } else if in_use {
            controls.push(
                El::text(
                    tr("settings_a.voice.in_use"),
                    FS_LABEL,
                    crate::view::theme::green(),
                )
                .size(Size::Fixed(64.0), Size::Fixed(20.0)),
            );
            controls.push(remove_model_button(state, kp, index));
        } else if is_downloaded {
            controls.push(action_button(
                state,
                kp,
                &format!("voice.model.use.{index}"),
                "settings.use",
                move |s: &mut State| s.voice_model_use(index),
            ));
            controls.push(remove_model_button(state, kp, index));
        } else if !downloading {
            controls.push(action_button(
                state,
                kp,
                &format!("voice.model.download.{index}"),
                "settings_a.voice.download",
                move |s: &mut State| s.voice_model_download(index),
            ));
        }
        let title_text = tr(title);
        rows.push(anchored(
            state,
            kp,
            &format!("voice-model-{index}"),
            settings_action_row(
                cols,
                &title_text,
                if no_whisper && cfg!(windows) {
                    "nav_flows.voice.needs_whisper_windows"
                } else if no_whisper {
                    "nav_flows.voice.needs_whisper"
                } else {
                    desc
                },
                controls,
            ),
        ));
        let _ = key;
    }
    rows
}

fn remove_model_button(state: &State, kp: &str, index: u8) -> El {
    let armed = state
        .settings_ui()
        .confirm_armed(&Confirm::VoiceModelRemove(index));
    danger_button(
        state,
        kp,
        &format!("voice.model.delete.{index}"),
        "settings.remove",
        armed,
        move |s: &mut State| s.voice_model_delete(index),
    )
}

pub(super) fn dictation_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let field_w = if cols.stacked {
        (cols.content_w - 8.0 - 66.0).max(80.0)
    } else {
        214.0 - 54.0
    };
    let summary = dictation_status_summary(state);
    let engine_choices: Vec<(&str, &str, DictationEngine)> = DictationEngine::ALL
        .iter()
        .map(|engine| {
            (
                dictation_engine_id(*engine),
                dictation_engine_key(*engine),
                *engine,
            )
        })
        .collect();
    let language_choices: Vec<(&str, &str, DictationLanguage)> = DictationLanguage::ALL
        .iter()
        .map(|language| {
            let (label, key) = dictation_language_id(*language);
            (label, key, *language)
        })
        .collect();
    let save_field = |field: SettingsField, label: &'static str, action: fn(&mut State, &str)| {
        action_button(
            state,
            kp,
            &format!("dictation.{label}"),
            "settings.apply",
            move |s| {
                let value = s.settings_ui().text(field).to_owned();
                action(s, &value);
            },
        )
    };
    let mut rows = vec![
        settings_group_marker_desc(
            "settings.voice_input",
            "settings.dictation_backend_language_and_model",
        ),
        anchored(
            state,
            kp,
            "dictation-status",
            settings_action_row(
                cols,
                "settings.dictation_backends",
                &summary,
                vec![action_button(
                    state,
                    kp,
                    "dictation.detect",
                    "settings.detect_again",
                    |s| s.refresh_dictation_backends(),
                )],
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-engine",
            settings_toggle_row(
                state,
                cols,
                "settings.dictation_engine",
                "settings.dictation_engine_desc",
                &choice_options(prefs.dictation_engine, &engine_choices),
                kp,
                State::set_dictation_engine,
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-language",
            settings_select_row(
                state,
                small,
                "settings.dictation_language",
                "settings.dictation_language_desc",
                &choice_options(prefs.dictation_language, &language_choices),
                "dictation_language",
                kp,
                State::set_dictation_language,
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-silence",
            settings_switch_row(
                state,
                cols,
                "settings.dictation_silence_stop",
                "settings.dictation_silence_stop_desc",
                prefs.dictation_silence_stop,
                &format!("{kp}settings.dictation.silence"),
                State::set_dictation_silence_stop,
            ),
        ),
        settings_group_marker_desc(
            "settings.voice_speech_model",
            "settings.voice_speech_model_desc",
        ),
        anchored(
            state,
            kp,
            "dictation-endpoint",
            settings_action_row(
                cols,
                "settings.dictation_endpoint",
                "settings.dictation_endpoint_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::DictationEndpoint,
                        "settings.dictation_endpoint_placeholder",
                        field_w,
                    ),
                    save_field(SettingsField::DictationEndpoint, "endpoint", |s, value| {
                        s.set_dictation_endpoint(value)
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-model",
            settings_action_row(
                cols,
                "settings.dictation_model",
                "settings.dictation_model_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::DictationModel,
                        "settings.dictation_model_placeholder",
                        field_w,
                    ),
                    save_field(SettingsField::DictationModel, "model", |s, value| {
                        s.set_dictation_model(value)
                    }),
                ],
            ),
        ),
        anchored(
            state,
            kp,
            "dictation-whisper-model",
            settings_action_row(
                cols,
                "settings.dictation_whisper_model",
                "settings.dictation_whisper_model_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::DictationWhisperModel,
                        "settings.dictation_whisper_model_placeholder",
                        field_w,
                    ),
                    save_field(
                        SettingsField::DictationWhisperModel,
                        "whisper",
                        |s, value| s.set_dictation_whisper_model(value),
                    ),
                ],
            ),
        ),
        settings_group_marker_desc(
            "settings_a.voice.vocabulary_title",
            "settings_a.voice.vocabulary_desc",
        ),
        anchored(
            state,
            kp,
            "voice-vocabulary",
            settings_action_row(
                cols,
                "settings_a.voice.vocabulary_title",
                "settings_a.voice.vocabulary_desc",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::VoiceVocabulary,
                        "settings_a.voice.vocabulary_placeholder",
                        // Wide enough for its placeholder in every language.
                        field_w
                            .max(240.0)
                            .min((cols.content_w - 8.0 - 66.0).max(80.0)),
                    ),
                    action_button(state, kp, "voice.vocabulary.save", "settings.apply", |s| {
                        let value = s
                            .settings_ui()
                            .text(SettingsField::VoiceVocabulary)
                            .to_owned();
                        s.set_voice_vocabulary(&value);
                    }),
                ],
            ),
        ),
        settings_group_marker_desc("settings.voice_words", "settings.voice_words_desc"),
        anchored(
            state,
            kp,
            "dictation-fillers",
            settings_switch_row(
                state,
                cols,
                "settings.remove_filler_words",
                "settings.drop_um_uh_and_er_from_english_dictation_before_it",
                state.pane_prefs().remove_fillers,
                &format!("{kp}settings.dictation.fillers"),
                State::set_remove_fillers,
            ),
        ),
        settings_group_marker("settings.privacy"),
        anchored(
            state,
            kp,
            "dictation-privacy",
            settings_info_row(
                "settings.dictation_privacy_title",
                format!(
                    "{}\n{}",
                    tr("settings.dictation_privacy_note"),
                    tr("settings.dictation_permission_note")
                ),
            ),
        ),
    ];
    // Above the privacy heading, which is the second to last row.
    let privacy_pos = rows.len().saturating_sub(2);
    rows.splice(privacy_pos..privacy_pos, voice_model_rows(state, cols, kp));
    rows
}

pub(super) fn editor_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let settings = state.settings();
    let prefs = state.settings_ui().prefs();
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let font = prefs.editor_font_size();
    let font_controls = font_stepper_controls(
        state,
        kp,
        "editor.font",
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(font)))],
        ),
        |s| s.step_editor_font_size(-1.0),
        |s| s.step_editor_font_size(1.0),
    );
    let weight = prefs.editor_font_weight();
    let weight_controls = value_stepper_controls(
        state,
        kp,
        "editor.weight",
        weight.to_string(),
        |s| s.step_editor_font_weight(-1),
        |s| s.step_editor_font_weight(1),
        "settings.decrease_font_weight",
        "settings.increase_font_weight",
    );
    let line_value = prefs.editor_line_height;
    let line_text = if line_value <= 0.0 {
        tr("settings.auto").to_string()
    } else if line_value >= 8.0 {
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(line_value)))],
        )
    } else {
        tr_args(
            "settings.value_multiplier",
            &[("value", Arg::Str(&format!("{line_value:.1}")))],
        )
    };
    let line_controls = value_stepper_controls(
        state,
        kp,
        "editor.line-height",
        line_text,
        |s| s.step_editor_line_height(-1.0),
        |s| s.step_editor_line_height(1.0),
        "settings.decrease_line_height",
        "settings.increase_line_height",
    );
    let ms = prefs.auto_save_delay_ms();
    let delay_controls = value_stepper_controls(
        state,
        kp,
        "editor.auto-save-delay",
        tr_args("settings.value_ms", &[("value", Arg::Str(&ms.to_string()))]),
        |s| {
            s.step_auto_save_delay_ms(-(crate::state::AUTO_SAVE_DELAY_STEP as i32));
        },
        |s| {
            s.step_auto_save_delay_ms(crate::state::AUTO_SAVE_DELAY_STEP as i32);
        },
        "settings.decrease_auto_save_delay",
        "settings.increase_auto_save_delay",
    );
    let family_labels: Vec<String> = TerminalFontFamily::ALL
        .iter()
        .map(|family| {
            if *family == TerminalFontFamily::Default {
                tr("settings.same_as_terminal_font").to_string()
            } else {
                (*family).label().to_owned()
            }
        })
        .collect();
    let family_keys: Vec<String> = TerminalFontFamily::ALL
        .iter()
        .map(|family| format!("settings.editor-family.{}", family.id()))
        .collect();
    let family_options: Vec<(&str, &str, bool, TerminalFontFamily)> = TerminalFontFamily::ALL
        .iter()
        .enumerate()
        .map(|(index, family)| {
            (
                family_labels[index].as_str(),
                family_keys[index].as_str(),
                prefs.editor_font_family == *family,
                *family,
            )
        })
        .collect();
    let eol_choices = [
        (
            "settings.auto",
            "settings.eol.auto",
            crate::state::EditorEndOfLine::Auto,
        ),
        ("LF", "settings.eol.lf", crate::state::EditorEndOfLine::Lf),
        (
            "settings.crlf",
            "settings.eol.crlf",
            crate::state::EditorEndOfLine::Crlf,
        ),
    ];
    let ligature_choices = [
        (
            "settings.off",
            "settings.ligatures.off",
            crate::state::EditorLigatures::Off,
        ),
        (
            "settings.auto",
            "settings.ligatures.auto",
            crate::state::EditorLigatures::Auto,
        ),
        (
            "settings.on",
            "settings.ligatures.on",
            crate::state::EditorLigatures::On,
        ),
    ];
    let diff_choices = [
        (
            "chat.approval.inline",
            "settings.diff-view.inline",
            crate::state::DiffDefaultView::Inline,
        ),
        (
            "settings.side_by_side",
            "settings.diff-view.side-by-side",
            crate::state::DiffDefaultView::SideBySide,
        ),
    ];
    let markdown_choices = [
        (
            "inspector.viewer.source",
            "settings.markdown-view.source",
            crate::state::MarkdownDefaultView::Source,
        ),
        (
            "inspector.viewer.preview",
            "settings.markdown-view.preview",
            crate::state::MarkdownDefaultView::Preview,
        ),
        (
            "chat.approval.split",
            "settings.markdown-view.split",
            crate::state::MarkdownDefaultView::Split,
        ),
    ];
    let mut rows = editor_import_rows(state, cols, kp);
    rows.extend(vec![
        settings_group_marker("settings.opening_files"),
        anchored(
            state,
            kp,
            "open-files-side-panel",
            settings_switch_row(
                state,
                cols,
                "settings.open_files_in_side_panel",
                "settings.open_files_in_side_panel_desc",
                prefs.open_files_in_side_panel,
                &format!("{kp}settings.open_files_side_panel"),
                State::set_open_files_in_side_panel,
            ),
        ),
        anchored(
            state,
            kp,
            "turn-diffs",
            settings_switch_row(
                state,
                cols,
                "settings.show_turn_diffs",
                "settings_a.editor.turn_diffs_desc",
                state.turn_diffs_shown(),
                &format!("{kp}settings.turn_diffs"),
                State::set_turn_diffs_shown,
            ),
        ),
        anchored(
            state,
            kp,
            "remote-schemas",
            settings_switch_row(
                state,
                cols,
                "settings.remote_schemas",
                "settings.remote_schemas_desc",
                settings.remote_schemas,
                &format!("{kp}settings.remote_schemas"),
                State::set_remote_schemas,
            ),
        ),
        settings_group_marker("settings.saving"),
        anchored(
            state,
            kp,
            "format-on-save",
            settings_switch_row(
                state,
                cols,
                "settings.format_on_save",
                "settings.run_the_project_formatter_on_manual_and_automatic_saves_off_by_d",
                settings.format_on_save,
                &format!("{kp}settings.format"),
                State::set_format_on_save,
            ),
        ),
        anchored(
            state,
            kp,
            "final-newline",
            settings_switch_row(
                state,
                cols,
                "settings.insert_final_newline",
                "settings.end_non_empty_files_with_a_line_break_when_you_save_off",
                state.pane_prefs().final_newline,
                &format!("{kp}settings.final_newline"),
                State::set_final_newline,
            ),
        ),
        anchored(
            state,
            kp,
            "trim-trailing",
            settings_switch_row(
                state,
                cols,
                "settings.trim_trailing_whitespace",
                "settings.remove_spaces_and_tabs_at_the_end_of_each_line_when_you",
                state.pane_prefs().trim_trailing_whitespace,
                &format!("{kp}settings.trim_trailing"),
                State::set_trim_trailing_whitespace,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-minimap",
            settings_switch_row(
                state,
                cols,
                "settings.editor_minimap",
                "settings_a.editor.minimap_desc",
                prefs.editor_minimap,
                &format!("{kp}settings.editor_minimap"),
                State::set_editor_minimap,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-inline-blame",
            settings_switch_row(
                state,
                cols,
                "settings.editor_inline_blame",
                "settings_a.editor.blame_desc",
                prefs.editor_inline_blame,
                &format!("{kp}settings.editor_inline_blame"),
                State::set_editor_inline_blame,
            ),
        ),
        anchored(
            state,
            kp,
            "line-endings",
            settings_toggle_row(
                state,
                small,
                "settings.line_endings",
                "settings.auto_keeps_existing_line_endings_lf_or_crlf_rewrites_them_on_save",
                &choice_options(prefs.editor_end_of_line, &eol_choices),
                kp,
                State::set_editor_end_of_line,
            ),
        ),
        anchored(
            state,
            kp,
            "auto-save-delay",
            settings_action_row(
                cols,
                "settings.auto_save_delay",
                "settings.how_long_the_editor_waits_after_your_last_edit_before_saving_automatic",
                delay_controls,
            ),
        ),
        settings_group_marker("settings.editor"),
        anchored(
            state,
            kp,
            "editor-font-family",
            settings_select_row(
                state,
                small,
                "settings.editor_font_family",
                "settings.applies_to_editors_and_diffs_empty_follows_the_terminal_font",
                &family_options,
                "editor_font_family",
                kp,
                State::set_editor_font_family,
            ),
        ),
        anchored(
            state,
            kp,
            "font-size",
            settings_action_row(
                cols,
                "settings.editor_font_size",
                "settings.text_size_of_the_file_viewer_and_editor",
                font_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-font-weight",
            settings_action_row(
                cols,
                "settings.editor_font_weight",
                "settings.100_to_900_400_is_regular",
                weight_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-line-height",
            settings_action_row(
                cols,
                "settings.editor_line_height",
                "settings.a_font_size_multiplier_pixels_from_8_up_or_auto",
                line_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "editor-ligatures",
            settings_toggle_row(
                state,
                small,
                "settings.editor_font_ligatures",
                "settings.shape_ligatures_such_as_and_in_editors_and_diffs",
                &choice_options(prefs.editor_ligatures, &ligature_choices),
                kp,
                State::set_editor_ligatures,
            ),
        ),
        anchored(
            state,
            kp,
            "vim",
            settings_toggle_row(
                state,
                cols,
                "settings.editor_keybindings",
                "settings.use_vim_motions_and_commands_in_editable_files_and_diffs",
                &choice_options(
                    settings.vim_mode,
                    &[
                        ("settings.default", "settings.vim.off", false),
                        ("settings.vim", "settings.vim.on", true),
                    ],
                ),
                kp,
                State::set_vim_mode,
            ),
        ),
        anchored(
            state,
            kp,
            "word-wrap",
            settings_switch_row(
                state,
                cols,
                "settings.wrap_lines_in_the_editor",
                "settings.wrap_long_lines_in_file_editors_instead_of_requiring_horizontal_scroll",
                prefs.word_wrap(),
                &format!("{kp}settings.wordwrap"),
                State::set_word_wrap,
            ),
        ),
        anchored(
            state,
            kp,
            "indent",
            settings_toggle_row(
                state,
                small,
                "settings.default_indentation",
                "settings.width_for_files_that_show_none_files_keep_the_indentation_they_a",
                &choice_options(
                    prefs.indent_width,
                    &[
                        ("settings.by_language", "settings.indent.auto", 0_u8),
                        ("2", "settings.indent.2", 2),
                        ("4", "settings.indent.4", 4),
                        ("8", "settings.indent.8", 8),
                    ],
                ),
                kp,
                State::set_indent_width,
            ),
        ),
        settings_group_marker("settings.diffs"),
        anchored(
            state,
            kp,
            "diff-default-view",
            settings_toggle_row(
                state,
                small,
                "settings.default_diff_view",
                "settings.layout_new_diffs_open_in_the_diff_header_toggle_still_switches_the_ope",
                &choice_options(prefs.diff_default_view, &diff_choices),
                kp,
                State::set_diff_default_view,
            ),
        ),
        anchored(
            state,
            kp,
            "diff-wrap",
            settings_toggle_row(
                state,
                small,
                "settings.wrap_lines_in_diffs",
                "settings.wrap_long_lines_in_new_diffs_instead_of_scrolling_sideways",
                &choice_options(
                    prefs.diff_wrap_lines,
                    &[
                        ("settings.off", "settings.diff-wrap.off", false),
                        ("settings.on", "settings.diff-wrap.on", true),
                    ],
                ),
                kp,
                State::set_diff_wrap_lines,
            ),
        ),
        anchored(
            state,
            kp,
            "diff-collapse",
            settings_toggle_row(
                state,
                small,
                "settings.collapse_unchanged_lines",
                "settings.show_the_whole_file_with_unchanged_regions_folded_in_new_diffs",
                &choice_options(
                    prefs.diff_collapse_unchanged,
                    &[
                        ("settings.off", "settings.diff-collapse.off", false),
                        ("settings.on", "settings.diff-collapse.on", true),
                    ],
                ),
                kp,
                State::set_diff_collapse_unchanged,
            ),
        ),
        anchored(
            state,
            kp,
            "diff-authorship",
            settings_toggle_row(
                state,
                small,
                "git.authorship.setting",
                "git.authorship.setting_hint",
                &choice_options(
                    prefs.diff_authorship,
                    &[
                        ("settings.off", "settings.diff-authorship.off", false),
                        ("settings.on", "settings.diff-authorship.on", true),
                    ],
                ),
                kp,
                State::set_diff_authorship,
            ),
        ),
        settings_group_marker("settings.markdown"),
        anchored(
            state,
            kp,
            "markdown-default-view",
            settings_toggle_row(
                state,
                small,
                "settings.default_markdown_view",
                "settings.how_markdown_files_open_in_the_viewer_the_header_toggle_still_switches",
                &choice_options(prefs.markdown_default_view, &markdown_choices),
                kp,
                State::set_markdown_default_view,
            ),
        ),
    ]);
    rows
}

/// Offered only when an editor with settings is installed here.
fn editor_import_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let editors = state.importable_editors();
    let preview = state.editor_preview();
    if editors.is_empty() && preview.is_none() {
        return Vec::new();
    }
    let mut rows = vec![settings_group_marker("platform_cli.editor_import.title")];
    for (index, source) in editors.iter().enumerate() {
        rows.push(settings_action_row(
            cols,
            &tr_args(
                "platform_cli.editor_import.from",
                &[("editor", Arg::Str(source.name))],
            ),
            "platform_cli.editor_import.desc",
            vec![action_button(
                state,
                kp,
                &format!("editor_import.{index}"),
                "platform_cli.transfer.preview",
                move |s| s.preview_editor_import(index),
            )],
        ));
    }
    let Some(preview) = preview else {
        return rows;
    };
    let mut lines: Vec<String> = preview
        .changes
        .iter()
        .map(|line| format!("{}: {}", line.name, line.value))
        .collect();
    if lines.is_empty() {
        lines.push(tr("platform_cli.editor_import.nothing"));
    }
    rows.extend(preview_lines(&lines, cols));
    if !preview.unmapped.is_empty() {
        let text = tr_args(
            "platform_cli.editor_import.unmapped",
            &[("list", Arg::Str(&preview.unmapped.join(", ")))],
        );
        rows.push(muted_line(text, cols.content_w - 32.0));
    }
    rows.push(settings_action_row(
        cols,
        "platform_cli.editor_import.confirm",
        "platform_cli.editor_import.confirm_desc",
        vec![
            action_button(
                state,
                kp,
                "editor_import.cancel",
                "platform_cli.transfer.cancel",
                State::cancel_editor_import,
            ),
            action_button(
                state,
                kp,
                "editor_import.apply",
                "platform_cli.transfer.apply",
                State::apply_editor_import,
            ),
        ],
    ));
    rows
}

fn speed_label(x100: u16) -> String {
    if x100.is_multiple_of(100) {
        format!("{}x", x100 / 100)
    } else {
        format!("{:.2}x", f32::from(x100) / 100.0)
    }
}

/// One bordered scroll-speed card with a value pill, full-width track and thumb, and min/max labels.
#[allow(clippy::too_many_arguments)]
fn scroll_mini_card(
    state: &State,
    kp: &str,
    id: &str,
    title: &str,
    desc: &str,
    value: u16,
    min: u16,
    max: u16,
    step: u16,
    which: u8,
    width: f32,
) -> El {
    let key = format!("{kp}settings.terminal.speed.{id}");
    let hovered = crate::view::widgets::is_hovered(state, &key);
    let inner_w = (width - 24.0).max(40.0);
    let desc_lines =
        crate::view::text::wrap_to_width(&tr(desc), 11.0, (inner_w - 62.0).max(8.0), false);
    let desc_h = desc_lines.len().max(1) as f32 * 16.0;
    let header_h = 20.0 + desc_h;
    let mut desc_col = col().size(Size::Grow(1.0), Size::Fixed(desc_h)).gap(0.0);
    for line in desc_lines {
        desc_col = desc_col.child(
            El::text(line, FS_TINY, crate::view::theme::muted())
                .size(Size::Grow(1.0), Size::Fixed(16.0)),
        );
    }
    let value_pill = row()
        .size(Size::Fixed(52.0), Size::Fixed(20.0))
        .radius(RADIUS_SM)
        .fill(crate::theme_tokens::fg_u8(ALPHA_ROW_HOVER))
        .border(t().border, 1.0)
        .center()
        .child(
            El::mono(speed_label(value), 11.0, fg_text())
                .size(Size::Fixed(44.0), Size::Fixed(16.0)),
        );
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(header_h))
        .align(Align::Start)
        .gap(8.0)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(header_h))
                .gap(0.0)
                .child(
                    El::text(
                        crate::view::text::fit_text(
                            &tr(title),
                            12.0,
                            (inner_w - 62.0).max(8.0),
                            true,
                        ),
                        FS_SMALL,
                        fg_text(),
                    )
                    .medium()
                    .size(Size::Grow(1.0), Size::Fixed(20.0)),
                )
                .child(desc_col),
        )
        .child(value_pill);
    let track_h = 6.0_f32;
    let thumb = 16.0_f32;
    let inner_w = inner_w.round();
    let ratio = if max > min {
        f32::from(value.saturating_sub(min)) / f32::from(max - min)
    } else {
        0.0
    };
    let travel = (inner_w - thumb).max(0.0);
    let thumb_x = (ratio * travel).round().clamp(0.0, travel);
    let fill_w = (thumb_x + thumb / 2.0).max(track_h).round();
    let next = if value >= max {
        min
    } else {
        (value + step).min(max)
    };
    let track_color = if hovered {
        crate::theme_tokens::fg_u8(ALPHA_TINT)
    } else {
        crate::theme_tokens::fg_u8(ALPHA_SOFT)
    };
    let slider = row()
        .key(key)
        .role("slider")
        .label(tr(title))
        .focusable(true)
        .access(
            lumen_framework::AccessInfo::default()
                .with_value(speed_label(value))
                .with_numeric(
                    f64::from(value),
                    f64::from(min),
                    f64::from(max),
                    f64::from(step),
                ),
        )
        .size(Size::Fixed(inner_w), Size::Fixed(16.0))
        .on_press(move |s: &mut State| s.set_terminal_scroll_speed(which, next))
        .on_adjust(move |s: &mut State, dir: i32| s.step_terminal_scroll_speed(which, dir > 0))
        .child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(track_h))
                .radius(track_h / 2.0)
                .fill(track_color)
                .absolute(0.0, (16.0 - track_h) / 2.0),
        )
        .child(
            row()
                .size(Size::Fixed(fill_w), Size::Fixed(track_h))
                .radius(track_h / 2.0)
                .fill(t().primary)
                .absolute(0.0, (16.0 - track_h) / 2.0),
        )
        .child(
            row()
                .size(Size::Fixed(thumb), Size::Fixed(thumb))
                .radius(thumb / 2.0)
                .fill(t().background)
                .border(t().primary, 1.5)
                .shadow(lumen_framework::Shadow::sm())
                .absolute(thumb_x, 0.0),
        );
    let min_label = speed_label(min);
    let max_label = speed_label(max);
    let range = row()
        .size(Size::Grow(1.0), Size::Fixed(14.0))
        .child(
            El::mono(min_label, 10.0, crate::view::theme::muted())
                .size(Size::Grow(1.0), Size::Fixed(14.0)),
        )
        .child(
            El::mono(max_label, 10.0, crate::view::theme::muted())
                .size(Size::Auto, Size::Fixed(14.0)),
        );
    let height = 24.0 + header_h + 12.0 + 16.0 + 4.0 + 14.0;
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .padding(Edges::all(12.0))
        .gap(0.0)
        .radius(RADIUS_SM)
        .fill(crate::view::theme::over(
            wash(t().background, 128),
            t().card,
        ))
        .border(t().border, 1.0)
        .child(header)
        .child(row().size(Size::Grow(1.0), Size::Fixed(12.0)))
        .child(slider)
        .child(row().size(Size::Grow(1.0), Size::Fixed(4.0)))
        .child(range)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrollbackChoice {
    Preset(u32),
    Custom,
}

/// The reference rows, and the index where the Shell group ends.
fn terminal_reference_rows(state: &State, cols: SettingsCols, kp: &str) -> (Vec<El>, usize) {
    let prefs = state.pane_prefs();
    let small = SettingsCols {
        small: false,
        ..cols
    };
    let shell_custom = prefs.terminal_shell_mode == "custom";
    let shell_w = if cols.stacked {
        (cols.content_w - 8.0).max(120.0)
    } else {
        232.0
    };
    let mut rows: Vec<El> = Vec::new();
    rows.push(settings_group_marker_desc(
        "settings.terminal_shell",
        "settings.choose_what_lumen_opens_for_new_local_terminal_panes",
    ));
    rows.push(anchored(
        state,
        kp,
        "shell",
        bare_segment_row(
            state,
            cols,
            "settings.terminal_shell",
            &[
                (
                    "settings.system_shell_bin_zsh",
                    "settings.term.shell.system",
                    !shell_custom,
                    0_u8,
                ),
                (
                    "settings.custom_shell",
                    "settings.term.shell.custom",
                    shell_custom,
                    1_u8,
                ),
            ],
            kp,
            |s, index| s.set_terminal_shell_mode(index == 1),
        ),
    ));
    if shell_custom {
        rows.push(anchored(
            state,
            kp,
            "shell-custom",
            settings_action_row(
                cols,
                "settings.custom_shell",
                "settings.enter_a_name_on_path_or_an_executable_path_lumen",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::TerminalShell,
                        "settings.fish_nu_or_bin_zsh",
                        shell_w,
                    ),
                    action_button(state, kp, "terminal.shell.apply", "git.stash.apply", |s| {
                        let shell = s
                            .settings_ui()
                            .text(SettingsField::TerminalShell)
                            .to_owned();
                        s.set_terminal_shell(&shell);
                    }),
                ],
            ),
        ));
    }
    let shell_end = rows.len();
    rows.push(settings_group_marker_desc(
        "settings.rendering",
        "settings.terminal_renderer_behavior_for_live_panes_and_new_panes",
    ));
    // No GPU-acceleration choice: the grid is always painted by the native renderer, so there is
    // no WebGL/DOM split to pick between.
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.color_contrast",
        "settings.balances_readability_with_your_terminal_theme",
        &[
            (
                "settings.automatic",
                "settings.term.contrast.auto",
                prefs.terminal_contrast == 0,
                0_u8,
            ),
            (
                "settings.off",
                "settings.term.contrast.off",
                prefs.terminal_contrast == 1,
                1_u8,
            ),
            (
                "settings.custom",
                "settings.term.contrast.custom",
                prefs.terminal_contrast == 2,
                2_u8,
            ),
        ],
        kp,
        State::set_terminal_contrast,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "settings.bold_text_in_bright_colors",
            "settings.use_brighter_versions_of_the_eight_base_ansi_colors_for",
            prefs.terminal_bold_bright,
            &format!("{kp}settings.term.bold_bright"),
            State::set_terminal_bold_bright,
        ),
        15.0,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "settings.inline_images",
            "settings.display_sixel_iterm2_iip_and_kitty_graphics_in_terminals",
            prefs.terminal_inline_images,
            &format!("{kp}settings.term.inline_images"),
            State::set_terminal_inline_images,
        ),
        15.0,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "settings.image_previews_in_pane_headers",
            "settings.show_recent_local_images_you_paste_or_drop",
            prefs.terminal_image_previews,
            &format!("{kp}settings.term.image_previews"),
            State::set_terminal_image_previews,
        ),
        15.0,
    ));
    rows.push(settings_group_marker_desc(
        "terminal_browser.floating.group",
        "terminal_browser.floating.group_desc",
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "terminal_browser.floating.enabled",
            "terminal_browser.floating.enabled_desc",
            prefs.floating_terminal_enabled,
            &format!("{kp}settings.term.floating_enabled"),
            State::set_floating_terminal_enabled,
        ),
        15.0,
    ));
    rows.push(taller(
        settings_switch_row(
            state,
            cols,
            "terminal_browser.floating.status_button",
            "terminal_browser.floating.status_button_desc",
            prefs.floating_terminal_status_button,
            &format!("{kp}settings.term.floating_status_button"),
            State::set_floating_terminal_status_button,
        ),
        15.0,
    ));
    rows.push(settings_group_marker_desc(
        "settings.terminal_interaction",
        "settings.scrolling_mouse_and_clipboard_behavior_for_terminal_panes",
    ));
    rows.push(settings_action_row(
        cols,
        "settings.scroll_speed",
        "settings_a.terminal.scroll_speed_desc",
        vec![action_button(
            state,
            kp,
            "terminal.speed.reset",
            "history.reset",
            |s| {
                s.reset_terminal_scroll_speed();
            },
        )],
    ));
    let gap = 12.0;
    let card_w = ((cols.content_w - gap) / 2.0).floor().max(120.0);
    let card_heights = [
        scroll_mini_card(
            state,
            kp,
            "normal",
            "settings.normal",
            "settings.scrollback_wheel_multiplier",
            prefs.terminal_scroll_normal_x100,
            50,
            300,
            5,
            0,
            card_w,
        ),
        scroll_mini_card(
            state,
            kp,
            "tui",
            "settings.tui",
            "settings.discrete_wheel_reports_for_full_screen_terminal_apps",
            prefs.terminal_scroll_tui_x100,
            100,
            1000,
            100,
            2,
            card_w,
        ),
    ];
    let card_h = card_heights
        .iter()
        .filter_map(|card| match card.style.height {
            Size::Fixed(h) => Some(h),
            _ => None,
        })
        .fold(0.0_f32, f32::max);
    rows.push(
        row()
            .size(Size::Grow(1.0), Size::Fixed(card_h))
            .align(Align::Start)
            .justify(Justify::Start)
            .gap(gap)
            // The pair stays level: the shorter card takes the taller one's height.
            .children(card_heights.map(|mut card| {
                card.style.height = Size::Fixed(card_h);
                card
            })),
    );
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.scroll_to_bottom_on_input",
        "settings_a.terminal.scroll_input_desc",
        prefs.terminal_scroll_on_input,
        &format!("{kp}settings.term.scroll_input"),
        State::set_terminal_scroll_on_input,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.right_click_to_paste",
        "settings.right_click_pastes_the_clipboard_off_opens_the_context",
        prefs.terminal_right_click_paste,
        &format!("{kp}settings.term.right_click_paste"),
        State::set_terminal_right_click_paste,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.focus_follows_mouse",
        "settings_a.terminal.focus_desc",
        prefs.terminal_focus_follows_mouse,
        &format!("{kp}settings.term.focus_follows_mouse"),
        State::set_terminal_focus_follows_mouse,
    ));
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.copy_on_select",
        "settings.copy_selected_text_in_terminals_as_soon_as_you_release",
        &[
            (
                "settings.off",
                "settings.copyonselect.off",
                !state.settings_ui().prefs().terminal_copy_on_select(),
                false,
            ),
            (
                "settings.on",
                "settings.copyonselect.on",
                state.settings_ui().prefs().terminal_copy_on_select(),
                true,
            ),
        ],
        kp,
        State::set_terminal_copy_on_select,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.trim_indentation_on_copy",
        "settings.remove_only_the_shared_leading_spaces_when_copying",
        prefs.terminal_trim_indent_copy,
        &format!("{kp}settings.term.trim_indent"),
        State::set_terminal_trim_indent_copy,
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.allow_clipboard_writes_osc_52",
        "settings_a.terminal.osc52_desc",
        prefs.terminal_allow_osc52,
        &format!("{kp}settings.term.osc52"),
        State::set_terminal_allow_osc52,
    ));
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.predict_typing_in_remote_terminals",
        "settings_a.terminal.predictive_desc",
        &[
            (
                "settings.off",
                "settings.term.predict.off",
                prefs.terminal_predict_remote == 0,
                0_u8,
            ),
            (
                "settings.auto",
                "settings.term.predict.auto",
                prefs.terminal_predict_remote == 1,
                1_u8,
            ),
            (
                "settings.always",
                "settings.term.predict.always",
                prefs.terminal_predict_remote == 2,
                2_u8,
            ),
        ],
        kp,
        State::set_terminal_predict_remote,
    ));
    rows.push(settings_toggle_row(
        state,
        small,
        "settings.predicted_text_style",
        "settings.style_typed_text_until_the_remote_host_confirms_it",
        &[
            (
                "settings.underline",
                "settings.term.predictstyle.underline",
                prefs.terminal_predicted_style == 0,
                0_u8,
            ),
            (
                "settings.dim",
                "settings.term.predictstyle.dim",
                prefs.terminal_predicted_style == 1,
                1_u8,
            ),
            (
                "overlay.details.color_none",
                "settings.term.predictstyle.none",
                prefs.terminal_predicted_style == 2,
                2_u8,
            ),
        ],
        kp,
        State::set_terminal_predicted_style,
    ));
    rows.push(settings_group_marker_desc(
        "settings.manage_sessions",
        "settings.restart_the_terminal_session_or_open_a_new_one_when_a_pane_stops_respo",
    ));
    rows.push(anchored(
        state,
        kp,
        "terminal",
        settings_action_row(
            cols,
            "settings.terminal_session",
            "settings.runs_an_interactive_shell_in_the_current_workspace",
            vec![
                action_button(state, kp, "terminal.open", "addrepo.open.button", |s| {
                    s.open_terminal()
                }),
                action_button(state, kp, "terminal.restart", "settings.restart", |s| {
                    s.terminal_restart()
                }),
            ],
        ),
    ));
    rows.push(settings_group_marker_desc(
        "settings.advanced",
        "settings_a.terminal.advanced_desc",
    ));
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.save_shell_history_by_workspace",
        "settings.applies_to_new_bash_zsh_and_fish_sessions_in_this",
        prefs.terminal_save_history,
        &format!("{kp}settings.term.save_history"),
        State::set_terminal_save_history,
    ));
    // Only Mac keyboards have an Option key that can also type characters.
    if cfg!(target_os = "macos") {
        rows.push(settings_toggle_row(
            state,
            small,
            "settings.option_as_alt",
            "settings_a.terminal.option_as_alt_desc",
            &[
                (
                    "settings.auto",
                    "settings.term.alt.auto",
                    prefs.terminal_option_as_alt == 0,
                    0_u8,
                ),
                (
                    "settings.left",
                    "settings.term.alt.left",
                    prefs.terminal_option_as_alt == 1,
                    1_u8,
                ),
                (
                    "settings.right",
                    "settings.term.alt.right",
                    prefs.terminal_option_as_alt == 2,
                    2_u8,
                ),
                (
                    "settings.off",
                    "settings.term.alt.off",
                    prefs.terminal_option_as_alt == 3,
                    3_u8,
                ),
            ],
            kp,
            State::set_terminal_option_as_alt,
        ));
    }
    rows.push(settings_switch_row(
        state,
        cols,
        "settings.jis_yen_to_backslash",
        "settings.pressing_the_jis_yen_key_sends_a_backslash_instead",
        prefs.terminal_jis_yen,
        &format!("{kp}settings.term.jis_yen"),
        State::set_terminal_jis_yen,
    ));
    (rows, shell_end)
}

pub(super) fn terminal_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
    let (mut rows, shell_end) = terminal_reference_rows(state, cols, kp);
    let (look, advanced) = terminal_rows_existing(state, cols, kp);
    // Reference order: Terminal shell, Rendering/Appearance (typography, palette, theme library),
    // Interaction, Sessions, Advanced.
    let tail = rows.split_off(shell_end);
    rows.extend(look);
    rows.extend(tail);
    rows.extend(advanced);
    rows
}

fn terminal_rows_existing(state: &State, cols: SettingsCols, kp: &str) -> (Vec<El>, Vec<El>) {
    let small = SettingsCols {
        small: true,
        ..cols
    };
    let font = state.settings_ui().prefs().terminal_font_size();
    let font_controls = font_stepper_controls(
        state,
        kp,
        "terminal.font",
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(font)))],
        ),
        |s| s.step_terminal_font_size(-1.0),
        |s| s.step_terminal_font_size(1.0),
    );
    let line_px = state.settings_ui().prefs().terminal_row_height();
    let line_controls = value_stepper_controls(
        state,
        kp,
        "terminal.lineheight",
        tr_args(
            "settings.value_px",
            &[("value", Arg::Str(&format_px(line_px)))],
        ),
        |s| s.step_terminal_line_height(-1.0),
        |s| s.step_terminal_line_height(1.0),
        "settings.decrease_line_height",
        "settings.increase_line_height",
    );
    let family = state.settings_ui().prefs().terminal_font_family;
    let family_keys: Vec<String> = TerminalFontFamily::ALL
        .iter()
        .map(|family| format!("settings.fontfamily.{}", family.id()))
        .collect();
    let family_options: Vec<(&str, &str, bool, TerminalFontFamily)> = TerminalFontFamily::ALL
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            (
                choice.label(),
                family_keys[index].as_str(),
                family == *choice,
                *choice,
            )
        })
        .collect();
    let import_w = if cols.stacked {
        (cols.content_w - 16.0 - 152.0).max(80.0)
    } else {
        (cols.content_w - 24.0 - 152.0).clamp(120.0, 220.0)
    };
    let scrollback_custom = state.terminal_scrollback_is_custom();
    let scrollback = state.settings_ui().prefs().terminal_scrollback();
    let mut scrollback_choices: Vec<(String, String, ScrollbackChoice)> =
        TERMINAL_SCROLLBACK_CHOICES
            .iter()
            .map(|&rows| {
                (
                    format_rows(rows),
                    format!("settings.scrollback.{rows}"),
                    ScrollbackChoice::Preset(rows),
                )
            })
            .collect();
    scrollback_choices.push((
        tr("settings_a.terminal.scrollback_custom"),
        "settings.scrollback.custom".to_owned(),
        ScrollbackChoice::Custom,
    ));
    let scrollback_options: Vec<(&str, &str, bool, ScrollbackChoice)> = scrollback_choices
        .iter()
        .map(|(label, key, choice)| {
            let selected = match choice {
                ScrollbackChoice::Custom => scrollback_custom,
                ScrollbackChoice::Preset(rows) => !scrollback_custom && scrollback == *rows,
            };
            (label.as_str(), key.as_str(), selected, *choice)
        })
        .collect();
    let palette = state.settings_ui().prefs().terminal_palette();
    let palette_keys: Vec<String> = TerminalPalette::ALL
        .iter()
        .map(|p| format!("settings.palette.{}", p.id()))
        .collect();
    let palette_options: Vec<(&str, &str, bool, TerminalPalette)> = TerminalPalette::ALL
        .iter()
        .enumerate()
        .map(|(index, palette_choice)| {
            (
                palette_choice.label(),
                palette_keys[index].as_str(),
                palette == *palette_choice,
                *palette_choice,
            )
        })
        .collect();
    let look = vec![
        settings_group_marker_desc("settings.appearance", "settings_a.terminal.look_desc"),
        anchored(
            state,
            kp,
            "terminal-font",
            settings_action_row(
                cols,
                "settings.terminal_font_size",
                "settings.text_size_of_the_terminal_grid",
                font_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-line-height",
            settings_action_row(
                cols,
                "settings.terminal_line_height",
                "settings.row_height_of_the_terminal_grid_in_pixels",
                line_controls,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-font-family",
            settings_select_row(
                state,
                small,
                "settings.terminal_font_family",
                "settings.monospace_family_for_the_terminal_grid_missing_fonts_fall_back_t",
                &family_options,
                "terminal_font_family",
                kp,
                State::set_terminal_font_family,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-palette",
            settings_select_row(
                state,
                small,
                "settings.terminal_palette",
                "settings_a.terminal.palette_desc",
                &palette_options,
                "terminal_palette",
                kp,
                State::set_terminal_palette,
            ),
        ),
        anchored(
            state,
            kp,
            "terminal-import",
            settings_action_row(
                cols,
                "settings_a.terminal.import_color_scheme",
                "settings.path_to_an_iterm2_itermcolors_alacritty_toml_yaml_ghostty_kitty",
                vec![
                    text_field(
                        state,
                        kp,
                        SettingsField::ColorSchemePath,
                        "settings_a.terminal.color_scheme_path",
                        import_w,
                    ),
                    action_button(
                        state,
                        kp,
                        "terminal.browse",
                        "a11y_i18n.settings.browse",
                        |s| {
                            s.pick_settings_file(SettingsField::ColorSchemePath);
                        },
                    ),
                    action_button(state, kp, "terminal.import", "settings.import", |s| {
                        let path = s
                            .settings_ui()
                            .text(SettingsField::ColorSchemePath)
                            .to_owned();
                        s.import_color_scheme(&path);
                    }),
                ],
            ),
        ),
        settings_group_marker_desc(
            "settings.terminal.theme_library",
            "settings_a.terminal.theme_library_desc",
        ),
        anchored(
            state,
            kp,
            "terminal-themes",
            super::terminal_themes::terminal_theme_library_row(state, cols, kp),
        ),
    ];
    // The bell and scrollback rows close the Advanced group of the reference layout.
    let advanced = vec![
        anchored(
            state,
            kp,
            "terminal-bell",
            settings_switch_row(
                state,
                cols,
                "settings.terminal_bell_notifications",
                "settings.notify_and_flash_the_pane_when_a_bell_rings_in_an_unfocused_term",
                state.settings_ui().prefs().notify_terminal_bell,
                &format!("{kp}settings.notify.bell"),
                State::set_notify_terminal_bell,
            ),
        ),
        anchored(
            state,
            kp,
            "scrollback",
            scrollback_row(state, cols, kp, &scrollback_options, scrollback_custom),
        ),
    ];
    (look, advanced)
}

fn scrollback_row(
    state: &State,
    cols: SettingsCols,
    kp: &str,
    options: &[(&str, &str, bool, ScrollbackChoice)],
    custom: bool,
) -> El {
    let title = tr("settings_a.terminal.scrollback_title");
    let max_w = (cols.content_w - 8.0).max(140.0);
    let group_w = crate::view::widgets::segment_group_natural_width(options, true).min(max_w);
    let group_h = crate::view::widgets::segment_group_height(options, group_w, true);
    let mut control = crate::view::widgets::segment_group(
        state,
        title.as_str(),
        options,
        group_w,
        &format!("{kp}settings.scrollback"),
        true,
        |s: &mut State, choice: ScrollbackChoice| match choice {
            ScrollbackChoice::Custom => s.set_terminal_scrollback_custom(true),
            ScrollbackChoice::Preset(rows) => {
                if s.pane_prefs().terminal_scrollback_custom {
                    s.set_terminal_scrollback_custom(false);
                }
                s.set_terminal_scrollback(rows);
            }
        },
    );
    if custom {
        let field_w = if cols.stacked {
            (cols.content_w - 8.0).min(180.0)
        } else {
            140.0
        };
        control = col()
            .size(
                Size::Fixed(group_w.max(field_w)),
                Size::Fixed(group_h + 6.0 + 36.0),
            )
            .gap(6.0)
            .child(control)
            .child(text_field(
                state,
                kp,
                SettingsField::TerminalScrollback,
                "5000",
                field_w,
            ));
    }
    settings_action_row(
        cols,
        "settings_a.terminal.scrollback_title",
        "settings_a.terminal.scrollback_desc",
        vec![control],
    )
}

fn format_px(size: f32) -> String {
    if (size - size.round()).abs() < 0.01 {
        format!("{}", size.round() as i32)
    } else {
        format!("{size:.1}")
    }
}

fn format_rows(rows: u32) -> String {
    let digits = rows.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn font_stepper_controls(
    state: &State,
    kp: &str,
    id: &str,
    value: String,
    dec: fn(&mut State),
    inc: fn(&mut State),
) -> Vec<El> {
    value_stepper_controls(
        state,
        kp,
        id,
        value,
        dec,
        inc,
        "settings.decrease_font_size",
        "settings.increase_font_size",
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "one shared stepper builder for plain and font-size rows"
)]
fn value_stepper_controls(
    state: &State,
    kp: &str,
    id: &str,
    value: String,
    dec: fn(&mut State),
    inc: fn(&mut State),
    dec_label: &str,
    inc_label: &str,
) -> Vec<El> {
    let tone = fg_text();
    let step = |suffix: &str, name: &str, icon: AppIcon, press: fn(&mut State)| {
        crate::view::settings::general::zoom_button(
            state,
            &format!("{kp}settings.{id}.{suffix}"),
            tr(name),
            icons::svg(icon),
            None,
            true,
            press,
        )
    };
    vec![
        step("down", dec_label, AppIcon::Minus, dec),
        row()
            .size(Size::Fixed(56.0), Size::Fixed(24.0))
            .center()
            .child(
                El::text(value, FS_BODY, tone)
                    .medium()
                    .size(Size::Fixed(54.0), Size::Fixed(20.0)),
            ),
        step("up", inc_label, AppIcon::Plus, inc),
    ]
}

#[cfg(test)]
mod tests {
    use super::format_rows;

    #[test]
    fn scrollback_row_counts_use_thousands_separators() {
        assert_eq!(format_rows(1000), "1,000");
        assert_eq!(format_rows(10_000), "10,000");
        assert_eq!(format_rows(1_234_567), "1,234,567");
        assert_eq!(format_rows(500), "500");
    }
}
