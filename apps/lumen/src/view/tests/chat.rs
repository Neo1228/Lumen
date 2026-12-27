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
            worked_secs: None,
            lead: None,
            decisions: Vec::new(),
            tools: Vec::new(),
            error: false,
            tokens: 0,
            cached_tokens: 0,
            cost_usd: 0.0,
            timestamp: 0,
            omitted: 0,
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
fn a_finished_turn_folds_under_worked_for_and_a_running_one_shows_its_step() {
    let dir = temp_dir("worked");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let call = |status: &str| crate::state::ToolNote {
        id: "a".into(),
        parent: String::new(),
        name: "run_command".into(),
        detail: "cargo test".into(),
        status: status.into(),
        result: String::new(),
    };
    let mut done = Msg::assistant("Done.");
    done.tools = vec![call("done")];
    done.worked_secs = Some(154);
    let mut running = Msg::assistant("Running.");
    running.tools = vec![call("running")];
    let index = state.active_index();
    if let Some(session) = state.raw().sessions.get_mut(index) {
        session.messages = vec![Msg::user("go"), done, Msg::user("again"), running];
    }
    state.simulate_turn(Some((index, 3)));
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains("Worked for 2m 34s"), "{text}");
    assert_eq!(text.matches("key=thread.worked.").count(), 1);
    let line = text
        .lines()
        .find(|line| line.contains("key=chat.turn.activity "))
        .expect("status line");
    assert!(line.contains("· cargo test"), "{line}");
    assert!(!line.contains("run_command"), "{line}");
}

#[test]
fn an_empty_project_list_says_why_and_offers_to_add_one() {
    let dir = temp_dir("noprojects");
    let state = State::new_with_data_dir(dir.to_path_buf());
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains("No projects yet"), "{text}");
    assert!(text.contains("key=workspaces.empty.add"), "{text}");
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
                worked_secs: None,
                lead: None,
                decisions: Vec::new(),
                tools: Vec::new(),
                error,
                tokens: 0,
                cached_tokens: 0,
                cost_usd: 0.0,
                timestamp: 0,
                omitted: 0,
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
