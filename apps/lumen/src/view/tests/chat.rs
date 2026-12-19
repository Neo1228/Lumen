use super::*;

#[test]
fn code_fence_labels_follow_picker_and_alias_tables() {
    assert_eq!(code_fence_language_label("rs"), "Rust");
    assert_eq!(code_fence_language_label("TS"), "TypeScript");
    assert_eq!(code_fence_language_label("sh"), "Shell");
    assert_eq!(code_fence_language_label("text"), "Plain text");
    assert_eq!(code_fence_language_label("svg"), "XML");
    assert_eq!(code_fence_language_label("zig"), "Zig");
    assert_eq!(code_fence_language_label("brainfuck"), "brainfuck");
}

#[test]
fn heading_levels_scale_the_chat_base_size() {
    let dir = temp_dir("headings");
    let state = State::new_with_data_dir(dir.to_path_buf());
    let blocks = crate::markdown::parse_blocks("# One\n\n## Two\n\n### Three\n\n#### Four");
    let items = build_markdown_items(&state, &blocks, 700.0, 13.0, fg_body());
    let mut sizes = Vec::new();
    for (_, el) in &items {
        text_sizes(el, &mut sizes);
    }
    let size_of = |word: &str| sizes.iter().find(|(t, _)| t == word).map(|(_, s)| *s);
    assert!((size_of("One").unwrap_or(0.0) - 13.0 * 1.2857143).abs() < 0.01);
    assert!((size_of("Two").unwrap_or(0.0) - 13.0 * 1.1428571).abs() < 0.01);
    assert!((size_of("Three").unwrap_or(0.0) - 13.0 * 1.0714286).abs() < 0.01);
    assert!((size_of("Four").unwrap_or(0.0) - 13.0).abs() < 0.01);
}

#[test]
fn untagged_code_copy_icon_shows_only_while_hovered() {
    let dir = temp_dir("codehover");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let blocks = crate::markdown::parse_blocks("```\nlet x = 1\n```");
    let transparent = |state: &State| {
        let items = build_markdown_items(state, &blocks, 700.0, 13.0, fg_body());
        let mut found = false;
        fn walk(el: &El, found: &mut bool) {
            if let lumen_framework::NodeKind::Icon(spec) = &el.kind {
                *found |= spec.color.a == 0;
            }
            for child in &el.children {
                walk(child, found);
            }
        }
        for (_, el) in &items {
            walk(el, &mut found);
        }
        found
    };
    assert!(
        transparent(&state),
        "idle untagged block hides its copy glyph"
    );
    let key = stable_key("code.block", "let x = 1", "", 1);
    *state.raw().hovered = Some(key);
    assert!(
        !transparent(&state),
        "hovering the block reveals the copy glyph"
    );
}

#[test]
fn stable_key_of_pieces_equals_the_key_of_their_concatenation() {
    use crate::view::chat::code::stable_key_of;
    let pieces = ["name", "", "α β", "42"];
    assert_eq!(
        stable_key_of("table.scroll", pieces, "", 3),
        stable_key("table.scroll", &pieces.concat(), "", 3)
    );
    assert_ne!(
        stable_key_of("table.scroll", pieces, "", 3),
        stable_key_of("table.scroll", pieces, "", 4),
        "the sequence number is part of the key"
    );
}

#[test]
fn markdown_tables_and_quotes_render_in_transcript() {
    let dir = temp_dir("markdown");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.push(Msg {
            role: RoleKind::Assistant,
            text:
                "> Keep the stream alive\n\n| Name | Value |\n| --- | ---: |\n| heartbeat | 25s |"
                    .into(),
            thought: String::new(),
            images: Vec::new(),
            thought_secs: None,
            tools: Vec::new(),
            error: false,
            tokens: 0,
            cached_tokens: 0,
            cost_usd: 0.0,
            timestamp: 0,
        });
    }
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("Keep the stream alive"));
    assert!(text.contains("heartbeat"));
    assert!(text.contains("25s"));
}

#[test]
fn bold_inline_spans_pair_measured_and_painted_weight() {
    // A bold run measured with the bold face but painted regular left a gap before ", but".
    let line = rich_line("every **10 seconds**, but", 13.0, fg_body(), 400.0);
    let painted_bold = line.children.iter().any(|c| match &c.kind {
        lumen_framework::NodeKind::Text(spec) => {
            spec.content == "10 seconds" && spec.weight == lumen_framework::FontWeight::SemiBold
        }
        _ => false,
    });
    assert!(painted_bold, "bold span must paint bold");
}

#[test]
fn tool_lines_pick_category_glyph_and_verb_without_a_status_word() {
    let mut out = Vec::new();
    texts_of(
        &activity_row_from_note(&note("read_file", "src/stream.ts", "done"), 700.0),
        &mut out,
    );
    assert_eq!(
        out,
        ["Read", "stream.ts"],
        "verb + basename, no status word"
    );

    let mut out = Vec::new();
    texts_of(
        &activity_row_from_note(&note("run_command", "cargo test", "done"), 700.0),
        &mut out,
    );
    assert_eq!(out, ["cargo test"], "a command row is the command alone");

    let mut out = Vec::new();
    texts_of(
        &activity_row_from_note(&note("search_files", "reconnect", "running"), 700.0),
        &mut out,
    );
    assert_eq!(out, ["Searching", "reconnect"]);

    let mut out = Vec::new();
    texts_of(
        &activity_row_from_note(&note("replace_in_file", "a/b.rs", "error"), 700.0),
        &mut out,
    );
    assert_eq!(out, ["Tried to edit", "b.rs"]);

    let mut out = Vec::new();
    texts_of(
        &activity_row_from_note(&note("mcp__x__tool", "arg", "done"), 700.0),
        &mut out,
    );
    assert_eq!(out, ["Tool", "arg"], "an MCP row is named after its tool");
}

#[test]
fn code_block_wrap_toggle_changes_height_and_survives_a_rebuild() {
    let dir = temp_dir("codewrap");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let long = "x".repeat(300);
    let source = format!("let line = \"{long}\"");
    let blocks = crate::markdown::parse_blocks(&format!("```rust\n{source}\n```"));
    let height = |state: &State| {
        build_markdown_items(state, &blocks, 600.0, 13.0, fg_body())
            .iter()
            .map(|(h, _)| *h)
            .sum::<f32>()
    };
    // `overflow-x-auto` by default: one row plus the 12px sleek track.
    let unwrapped = height(&state);
    let key = stable_key("code.wrap", &source, "rust", 0);
    state.toggle_code_wrap(&key);
    assert!(
        state.code_wrap(&key),
        "the set holds blocks switched to wrapped"
    );
    assert!(
        height(&state) > unwrapped,
        "wrapping a 300-char line adds rows"
    );
    state.toggle_code_wrap(&key);
    assert_eq!(height(&state), unwrapped);
}

#[test]
fn unwrapped_code_block_scrolls_horizontally_only_when_it_overflows() {
    let dir = temp_dir("codescroll");
    let state = State::new_with_data_dir(dir.to_path_buf());
    fn scrollers(el: &El, out: &mut Vec<(Option<f32>, f32)>) {
        if el.style.overflow_x == lumen_framework::Overflow::Scroll {
            out.push((el.style.content_width, 0.0));
        }
        for child in &el.children {
            scrollers(child, out);
        }
    }
    let widths = |src: &str| {
        let blocks = crate::markdown::parse_blocks(src);
        let mut out = Vec::new();
        for (_, el) in build_markdown_items(&state, &blocks, 600.0, 13.0, fg_body()) {
            scrollers(&el, &mut out);
        }
        out
    };
    let long = format!("```rust\nlet a = \"{}\"\n```", "y".repeat(300));
    let found = widths(&long);
    assert_eq!(found.len(), 1, "one horizontal scroller per code block");
    assert!(
        found[0].0.is_some_and(|w| w > 600.0),
        "content is wider than the lane"
    );
    let short = widths("```\nlet x = 1\n```");
    assert_eq!(short.len(), 1, "untagged blocks scroll too");
}

#[test]
fn message_row_actions_render_for_the_live_session_with_unique_keys() {
    let dir = temp_dir("msgactions");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        for (role, text) in [
            (RoleKind::User, "Why does it stall?"),
            (RoleKind::Assistant, "The stream goes quiet."),
        ] {
            session.messages.push(Msg {
                role,
                text: text.into(),
                thought: String::new(),
                images: Vec::new(),
                thought_secs: None,
                tools: Vec::new(),
                error: false,
                tokens: 0,
                cached_tokens: 0,
                cost_usd: 0.0,
                timestamp: 0,
            });
        }
    }
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains(".copy "), "copy action");
    assert!(text.contains(".reply "), "reply action");
    assert!(text.contains(".fork "), "latest response offers fork");
    let mut seen = std::collections::HashSet::new();
    for token in text.split_whitespace() {
        if let Some(key) = token.strip_prefix("key=") {
            assert!(seen.insert(key.to_owned()), "duplicate key {key}");
        }
    }
}

#[test]
fn transcript_lines_are_reported_where_they_are_drawn() {
    let dir = temp_dir("selgeom");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.push(Msg {
            role: RoleKind::Assistant,
            text: "### What's happening\n\nTwo smaller problems make it worse:\n\n- first `item` here\n\n> quoted words".into(),
            thought: String::new(),
            images: Vec::new(),
            thought_secs: None,
            tools: Vec::new(),
            error: false,
            tokens: 0,
            cached_tokens: 0,
            cost_usd: 0.0,
            timestamp: 0,
        });
    }
    let mut runtime = Runtime::new(state, view, (1512.0, 948.0), Env::default());
    runtime.frame(0.0);
    let text = runtime.tree_text().to_owned();
    for needle in [
        "\"Two smaller problems make it worse:\"",
        "\"What's happening\"",
        "\"quoted words\"",
    ] {
        let (x, y, w, h) = tree_rect(&text, needle);
        let state = runtime.state();
        assert!(
            state.selectable_text_at(x + 4.0, y + h * 0.5),
            "{needle}: reported line misses the drawn text at {x},{y} {w}x{h}"
        );
        // Heading and quote text boxes grow to the lane; only fitted ones bound the line.
        assert!(
            w > 700.0 || !state.selectable_text_at(x + w + 40.0, y + h * 0.5),
            "{needle}: line extends past the drawn text"
        );
    }
    // Drag across a whole paragraph line: the copied text is that line.
    let (x, y, w, h) = tree_rect(&text, "\"Two smaller problems make it worse:\"");
    let state = runtime.state_mut();
    assert!(state.selection_pointer_down(x + 0.5, y + h * 0.5));
    state.selection_pointer_move(x + w + 3.0, y + h * 0.5);
    state.selection_pointer_up();
    assert_eq!(
        state.chat_selection_text().as_deref(),
        Some("Two smaller problems make it worse:")
    );
    // The next frame paints the selected span as a rect under the text.
    runtime.frame(0.0);
    let after = runtime.tree_text().to_owned();
    let expected = format!("[{x},{y} ");
    let painted = after.lines().any(|line| {
        line.contains(&expected)
            && !line.contains("Text ")
            && line
                .rsplit(' ')
                .next()
                .is_some_and(|size| size.trim_end_matches(']').ends_with("x20"))
    });
    assert!(
        painted,
        "selection highlight rect missing at {x},{y}:\n{after}"
    );
}

#[test]
fn failed_turn_offers_retry_and_composer_shows_the_workspace_footer() {
    let dir = temp_dir("retry");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        for (role, text, error) in [
            (RoleKind::User, "run it", false),
            (RoleKind::Assistant, "Error: HTTP 500", true),
        ] {
            session.messages.push(Msg {
                role,
                text: text.into(),
                thought: String::new(),
                images: Vec::new(),
                thought_secs: None,
                tools: Vec::new(),
                error,
                tokens: 0,
                cached_tokens: 0,
                cost_usd: 0.0,
                timestamp: 0,
            });
        }
    }
    assert!(state.can_retry_last_turn());
    let text = tree(state, 1512.0, 948.0);
    assert!(
        text.contains("key=msg.retry"),
        "retry button on the failed turn"
    );
    assert!(
        text.contains("key=composer.footer.folder"),
        "workspace folder chip under the composer"
    );
}

#[test]
fn tool_run_header_summarises_categories() {
    use crate::view::chat::tools::tool_run_sentence;
    let calls = [
        note("read_file", "a.rs", "done"),
        note("read_file", "b.rs", "done"),
        note("run_command", "cargo test", "done"),
        note("replace_in_file", "a.rs", "done"),
    ];
    assert_eq!(
        tool_run_sentence(&calls, false),
        "Read 2 files, ran 1 command, and edited 1 file"
    );
    assert_eq!(
        tool_run_sentence(&calls, true),
        "Reading 2 files, running 1 command, and editing 1 file"
    );
    assert_eq!(tool_run_sentence(&calls[..2], false), "Read 2 files");
    assert_eq!(
        tool_run_sentence(&calls[1..3], false),
        "Read 1 file and ran 1 command"
    );
    // A lone settled shell call reads as its command; live it stays a count.
    assert_eq!(tool_run_sentence(&calls[2..3], false), "cargo test");
    assert_eq!(tool_run_sentence(&calls[2..3], true), "Running 1 command");
    assert_eq!(
        tool_run_sentence(&[note("mcp__srv__tool", "x", "done")], false),
        "Used 1 integration"
    );
}

#[test]
fn user_bubbles_hug_short_text_and_render_inline_markdown() {
    use crate::state::Msg;
    let short = Msg::user("Ok");
    let (_, el) = crate::view::chat::messages::user_item(&short, 700.0, false);
    let bubble_w = el
        .children
        .iter()
        .map(|child| match child.style.width {
            Size::Fixed(w) => w,
            _ => 0.0,
        })
        .fold(0.0_f32, f32::max);
    assert!(
        bubble_w < 60.0,
        "short prompt must hug its text: {bubble_w}"
    );
    let rich = Msg::user("run **this** with `code`");
    let (_, el) = crate::view::chat::messages::user_item(&rich, 700.0, false);
    let mut out = Vec::new();
    texts_of(&el, &mut out);
    assert!(
        out.iter().all(|t| !t.contains("**") && !t.contains('`')),
        "{out:?}"
    );
}

#[test]
fn quotes_headings_and_tables_resolve_inline_markers() {
    let dir = temp_dir("inline_blocks");
    let state = State::new_with_data_dir(dir.to_path_buf());
    let blocks = crate::markdown::parse_blocks(
        "# A **bold** head\n\n> quoted **text**\n\n| h | `c` |\n|---|---|\n| **x** | y |\n\n1. one\n2. **two**",
    );
    let items = build_markdown_items(&state, &blocks, 700.0, 13.0, fg_body());
    let mut out = Vec::new();
    for (_, el) in &items {
        texts_of(el, &mut out);
    }
    assert!(
        out.iter().all(|t| !t.contains("**") && !t.contains('`')),
        "{out:?}"
    );
    assert!(out.iter().any(|t| t == "1."), "{out:?}");
    assert!(out.iter().any(|t| t == "2."), "{out:?}");
}
