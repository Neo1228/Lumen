//! The voice dictation pane.

use super::*;

pub(super) fn dictation_engine_id(engine: DictationEngine) -> &'static str {
    match engine {
        DictationEngine::Auto => "settings.dictation_engine_auto",
        DictationEngine::Local => "settings.dictation_engine_local",
        DictationEngine::Endpoint => "settings.dictation_engine_endpoint",
    }
}

pub(super) fn dictation_engine_key(engine: DictationEngine) -> &'static str {
    match engine {
        DictationEngine::Auto => "settings.dictation.engine.auto",
        DictationEngine::Local => "settings.dictation.engine.local",
        DictationEngine::Endpoint => "settings.dictation.engine.endpoint",
    }
}

pub(super) fn dictation_language_id(language: DictationLanguage) -> (&'static str, &'static str) {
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

pub(super) fn dictation_status_summary(state: &State) -> String {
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

pub(super) fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Speech models that download to disk: Pane row index (matches `voice_model_download`), title
/// and description. Parakeet is not listed: the local pipeline runs whisper.cpp models only.
pub(super) const VOICE_MODELS: [(u8, &str, &str); 2] = [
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

pub(super) fn voice_model_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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

pub(super) fn remove_model_button(state: &State, kp: &str, index: u8) -> El {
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

pub(in crate::view) fn dictation_rows(state: &State, cols: SettingsCols, kp: &str) -> Vec<El> {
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
