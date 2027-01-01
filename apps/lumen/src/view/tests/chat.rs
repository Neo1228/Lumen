mod attachments;

mod popovers;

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
        session.messages.push(Msg::assistant("### What's happening\n\nTwo smaller problems make it worse:\n\n- first `item` here\n\n> quoted words"));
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
                error,
                ..Msg::assistant(text)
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

// ---- windowed building of long messages -------------------------------------------------------

thread_local! {
    /// `(scroll distance from the bottom, build every item)` of [`long_view`].
    static LONG_VIEW: std::cell::Cell<(f32, bool)> = const { std::cell::Cell::new((0.0, false)) };
}

const LONG_W: f32 = 760.0;
const LONG_H: f32 = 600.0;

/// The first session's transcript alone, built lazily or whole.
fn long_view(state: &State, _cx: &mut lumen_framework::Cx<State>) -> El {
    let (scroll_up, whole) = LONG_VIEW.get();
    let session = &state.sessions()[0];
    let children = if whole {
        slice_items(
            build_items(state, session, 0, LONG_W),
            LONG_W,
            LONG_H,
            scroll_up,
        )
    } else {
        TranscriptLayout::measure(state, session, 0, LONG_W).slice(
            state,
            session,
            0,
            LONG_W,
            crate::view::chat::layout::SliceWindow {
                view_h: LONG_H,
                scroll_up,
                origin: Some((0.0, 0.0)),
            },
        )
    };
    col()
        .size(Size::Fixed(LONG_W), Size::Fixed(LONG_H))
        .clip()
        .children(children)
}

/// A prompt and a reply whose code block, quote, table and prompt each run far past one screen.
fn long_message_state(name: &str) -> (TempDir, State) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let mut reply = String::from("```rust\n");
    for n in 0..300 {
        reply.push_str(&format!("    let row_{n} = compute({n});\n"));
    }
    reply.push_str("```\n\n> ");
    for n in 0..700 {
        reply.push_str(&format!("quoted{n} "));
    }
    reply.push_str("\n\n| key | value |\n|---|---|\n");
    for n in 0..120 {
        reply.push_str(&format!("| k{n} | v{n} |\n"));
    }
    reply.push_str("\nlast words");
    let prompt: Vec<String> = (0..90).map(|n| format!("prompt line {n}")).collect();
    let session = &mut state.raw().sessions[0];
    session.messages = vec![Msg::user(prompt.join("\n")), Msg::assistant(reply)];
    let key = format!("user-message:{}:0", session.id);
    state.raw().expanded_details.insert(key);
    (dir, state)
}

/// Every text that shows on screen and where, in drawing order.
fn shown_texts(runtime: &Runtime<State>) -> Vec<(String, [u32; 4])> {
    runtime
        .scene()
        .texts
        .iter()
        .filter(|text| {
            let area = text.clip.unwrap_or(text.rect);
            area.w > 0.0 && area.h > 0.0 && area.y < LONG_H && area.y + area.h > 0.0
        })
        .map(|text| {
            let r = text.rect;
            (text.content.clone(), [r.x, r.y, r.w, r.h].map(f32::to_bits))
        })
        .collect()
}

#[test]
fn long_blocks_draw_in_view_exactly_what_the_whole_build_draws() {
    cache_reset();
    let (_dir, state) = long_message_state("long-window");
    let total = TranscriptLayout::measure(&state, &state.sessions()[0], 0, LONG_W).total();
    assert!(total > 8.0 * LONG_H, "{total}");
    LONG_VIEW.set((0.0, false));
    let mut runtime = Runtime::new(state, long_view, (LONG_W, LONG_H), Env::default());
    let mut scroll_up = 0.0;
    while scroll_up < total {
        let mut draw = |whole: bool| {
            LONG_VIEW.set((scroll_up, whole));
            let _ = runtime.state_mut();
            runtime.frame(0.0);
            shown_texts(&runtime)
        };
        let lazy = draw(false);
        let whole = draw(true);
        assert!(!lazy.is_empty(), "nothing at {scroll_up}");
        assert_eq!(lazy, whole, "scrolled {scroll_up}");
        scroll_up += 437.0;
    }
}

#[test]
fn rows_of_a_long_code_block_in_view_select_and_copy_their_source() {
    cache_reset();
    let (_dir, state) = long_message_state("long-select");
    let total = TranscriptLayout::measure(&state, &state.sessions()[0], 0, LONG_W).total();
    // Somewhere in the middle of the 300 rows of code.
    LONG_VIEW.set((total - 3200.0, false));
    let mut runtime = Runtime::new(state, long_view, (LONG_W, LONG_H), Env::default());
    runtime.frame(0.0);
    let (middle, number) = runtime
        .scene()
        .texts
        .iter()
        .find(|text| text.content.starts_with("row_") && text.rect.y > 100.0)
        .map(|text| {
            let number = text.content.trim_start_matches("row_").to_owned();
            (text.rect.y + text.rect.h * 0.5, number)
        })
        .expect("a code row in view");
    let state = runtime.state_mut();
    // Drag from the start of that row to past its end.
    assert!(state.selection_pointer_down(16.0, middle));
    state.selection_pointer_move(LONG_W - 40.0, middle);
    state.selection_pointer_up();
    assert_eq!(
        state.chat_selection_text(),
        Some(format!("    let row_{number} = compute({number});"))
    );
}

#[test]
fn a_streamed_append_lays_out_only_what_it_added() {
    cache_reset();
    let (_dir, mut state) = long_message_state("long-stream");
    let mut reply = String::new();
    for n in 0..200 {
        reply.push_str(&format!("Paragraph {n} of the answer.\n\n"));
    }
    state.raw().sessions[0].messages[1] = Msg::assistant(reply);
    let height =
        |state: &State| TranscriptLayout::measure(state, &state.sessions()[0], 0, LONG_W).total();
    let before = height(&state);
    let held = crate::view::chat::window::memo_size().0;
    state.raw().sessions[0].messages[1]
        .text
        .push_str("One more paragraph.");
    let after = height(&state);
    assert!(after > before);
    let added = crate::view::chat::window::memo_size().0 - held;
    assert!(added <= 2, "{added} layouts for one new paragraph");
}

#[test]
fn text_after_the_calls_selects_its_own_words() {
    cache_reset();
    let dir = temp_dir("lead-select");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let mut reply = Msg::assistant("Looking first.\n\nThe answer follows.");
    reply.lead = Some("Looking first.\n\n".len());
    reply.tools = vec![note("read", "src/lib.rs", "completed")];
    state.raw().sessions[0].messages = vec![reply];
    LONG_VIEW.set((0.0, false));
    let mut runtime = Runtime::new(state, long_view, (LONG_W, LONG_H), Env::default());
    runtime.frame(0.0);
    let line = runtime
        .scene()
        .texts
        .iter()
        .find(|text| text.content == "The answer follows.")
        .map(|text| text.rect)
        .expect("the answer is drawn");
    let state = runtime.state_mut();
    assert!(state.selection_pointer_down_ext(line.x + 4.0, line.y + line.h * 0.5, false, 3));
    state.selection_pointer_up();
    assert_eq!(
        state.chat_selection_text().as_deref(),
        Some("The answer follows.")
    );
}

#[test]
fn a_live_run_of_calls_says_the_current_one_and_counts_the_steps() {
    use crate::view::chat::tools::tool_run_sentence;
    let calls = [
        note("read", "src/a.rs", "completed"),
        note("run_command", "cargo test", "completed"),
        note("read", "crates/ui/src/layout.rs", "running"),
    ];
    assert_eq!(
        tool_run_sentence(&calls, true),
        "Reading layout.rs · 3 steps"
    );
    assert_eq!(
        tool_run_sentence(&calls, false),
        "Read 2 files and ran 1 command",
        "a settled run keeps its counts"
    );
}

#[test]
fn a_closed_run_of_calls_names_what_it_touched() {
    use crate::view::chat::tools::tool_run_names;
    let calls = [
        note("read", "src/a.rs", "completed"),
        note("run_command", "cargo test", "completed"),
        note("read", "src/b.rs", "completed"),
        note("edit", "src/retry.rs", "completed"),
        note("edit", "src/retry.rs", "completed"),
    ];
    assert_eq!(tool_run_names(&calls), "retry.rs, a.rs, b.rs");
    assert_eq!(tool_run_names(&calls[..1]), "a.rs");
    let many: Vec<_> = ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"]
        .iter()
        .map(|name| note("read", name, "completed"))
        .collect();
    assert_eq!(tool_run_names(&many), "a.rs, b.rs, c.rs, +2");
    let commands = [
        note("run_command", "cargo fmt", "completed"),
        note("run_command", "cargo test", "completed"),
    ];
    assert_eq!(tool_run_names(&commands), "cargo test");
    assert_eq!(
        tool_run_names(&calls[1..2]),
        "",
        "the sentence is the command"
    );
}

#[test]
fn a_failed_count_is_readable_in_both_themes() {
    use crate::theme_tokens::contrast_ratio;
    for dark in [true, false] {
        crate::theme_tokens::set_dark(dark);
        let t = crate::theme_tokens::tokens();
        let ratio = contrast_ratio(t.danger, t.surface);
        assert!(ratio >= 4.5, "dark {dark}: {ratio}");
    }
    crate::theme_tokens::set_dark(true);
}

// ---- edge cases of the windowed transcript ----------------------------------------------------

#[test]
fn a_tool_card_that_opens_moves_the_messages_below_it() {
    cache_reset();
    let dir = temp_dir("tool-heights");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let mut reply = Msg::assistant("Done.");
    let mut call = note("run_command", "cargo test", "completed");
    call.result = "a line of output\n".repeat(20);
    reply.tools = vec![call];
    let session = &mut state.raw().sessions[0];
    session.messages = vec![reply, Msg::assistant("Next.")];
    let id = session.id.clone();
    state.raw().expanded_details.insert(format!("{id}:0"));
    let layout = |state: &State| TranscriptLayout::measure(state, &state.sessions()[0], 0, LONG_W);
    let closed = layout(&state).slot_height(0);
    state
        .raw()
        .expanded_details
        .insert(format!("tool.{id}:0.0"));
    let open = layout(&state);
    let built: f32 = build_items(&state, &state.sessions()[0], 0, LONG_W)
        .iter()
        .map(|(height, _)| *height)
        .sum();
    assert!(open.slot_height(0) > closed, "{closed}");
    assert!(
        (open.total() - built).abs() < 0.5,
        "{} vs {built}",
        open.total()
    );
}

const WINDOW: (f32, f32) = (1512.0, 948.0);

/// Whether the active find match is painted where it can be seen.
fn active_match_shown(runtime: &Runtime<State>) -> bool {
    runtime.scene().rects.iter().any(|rect| {
        if rect.fill != crate::view::brand::FIND_ACTIVE {
            return false;
        }
        let (mut area, clip) = (rect.rect, rect.clip.unwrap_or(rect.rect));
        area.w = (area.x + area.w).min(clip.x + clip.w) - area.x.max(clip.x);
        area.h = (area.y + area.h).min(clip.y + clip.h) - area.y.max(clip.y);
        area.x = area.x.max(clip.x);
        area.y = area.y.max(clip.y);
        area.w > 1.0
            && area.h > 1.0
            && area.x >= 0.0
            && area.x < WINDOW.0
            && area.y >= 0.0
            && area.y < WINDOW.1
    })
}

fn find_in(name: &str, messages: Vec<Msg>) -> (TempDir, bool) {
    cache_reset();
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.raw().sessions[0].messages = messages;
    let mut runtime = runtime_for(state, WINDOW);
    let state = runtime.state_mut();
    state.open_chat_find();
    state.handle_key(lumen_framework::KeyInput::Text("needle".into()));
    runtime.frame(0.0);
    let _ = runtime.state_mut();
    runtime.frame(0.0);
    let shown = active_match_shown(&runtime);
    (dir, shown)
}

fn filler() -> Msg {
    Msg::assistant("Some more prose follows. ".repeat(400))
}

#[test]
fn find_shows_a_match_after_a_tall_block_of_short_lines() {
    let code = "}\n".repeat(100);
    let reply = format!("```\n{code}```\n\nneedle {}", "and more prose ".repeat(250));
    let (_dir, shown) = find_in("find-after-code", vec![Msg::assistant(reply)]);
    assert!(shown);
}

#[test]
fn find_opens_a_folded_prompt_to_its_match() {
    let mut lines: Vec<String> = (0..90).map(|n| format!("prompt line {n}")).collect();
    lines[80].push_str(" needle");
    let (_dir, shown) = find_in("find-folded", vec![Msg::user(lines.join("\n")), filler()]);
    assert!(shown);
}

#[test]
fn find_shows_a_match_in_a_table_cell() {
    let mut table = String::from("| key | value |\n|---|---|\n");
    for n in 0..80 {
        let value = if n == 40 { "needle" } else { "hay" };
        table.push_str(&format!("| k{n} | {value} |\n"));
    }
    let (_dir, shown) = find_in("find-table", vec![Msg::assistant(table), filler()]);
    assert!(shown);
}

#[test]
fn find_shows_a_match_far_along_a_wide_code_line() {
    let reply = format!("```\n{}needle\n```", "x".repeat(900));
    let (_dir, shown) = find_in("find-wide", vec![Msg::assistant(reply), filler()]);
    assert!(shown);
}

#[test]
fn selecting_a_word_of_a_reply_prompt_copies_that_word() {
    cache_reset();
    let dir = temp_dir("select-reply-prompt");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.raw().sessions[0].messages = vec![Msg::user(
        "> Replying to my earlier message:\n> hi\n\nrun `ls` now",
    )];
    let mut runtime = runtime_for(state, WINDOW);
    let line = runtime
        .scene()
        .texts
        .iter()
        .find(|text| text.content.trim() == "now" && text.rect.x > WINDOW.0 * 0.5)
        .map(|text| {
            (
                text.rect.x + text.rect.w * 0.7,
                text.rect.y + text.rect.h * 0.5,
            )
        })
        .expect("the prompt is drawn");
    let state = runtime.state_mut();
    assert!(state.selection_pointer_down_ext(line.0, line.1, false, 2));
    state.selection_pointer_up();
    assert_eq!(state.chat_selection_text().as_deref(), Some("now"));
}

/// The first message in view after a frame at `width`.
fn top_message(state: &State, width: f32) -> usize {
    use crate::view::chat::layout::ScrollSource;
    let resolved = TranscriptLayout::resolve(
        state,
        &state.sessions()[0],
        0,
        width,
        LONG_H,
        ScrollSource::Tracked,
    );
    let top = resolved.layout.scroll_top(LONG_H, resolved.scroll_up);
    resolved.layout.locate(top + 1.0).0
}

#[test]
fn the_reading_position_holds_when_the_pane_changes_width() {
    for count in [10_usize, 60] {
        cache_reset();
        let dir = temp_dir("reflow");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.raw().sessions[0].messages = (0..count)
            .map(|n| Msg::assistant(format!("message {n}. {}", "words that wrap ".repeat(60))))
            .collect();
        let _ = top_message(&state, 900.0);
        *state.raw().scroll_up = 700.0;
        let wide = top_message(&state, 900.0);
        assert!(wide > 0 && wide + 1 < count, "{count}: {wide}");
        assert_eq!(top_message(&state, 500.0), wide, "{count} narrowed");
        assert_eq!(top_message(&state, 900.0), wide, "{count} widened");
    }
}

#[test]
fn the_reading_position_holds_when_the_last_reply_shrinks() {
    cache_reset();
    let dir = temp_dir("shrink");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.raw().sessions[0].messages = (0..10)
        .map(|n| Msg::assistant(format!("message {n}. {}", "words that wrap ".repeat(60))))
        .collect();
    let _ = top_message(&state, 700.0);
    *state.raw().scroll_up = 700.0;
    let before = top_message(&state, 700.0);
    state.raw().sessions[0].messages[9].text = "short".into();
    assert_eq!(top_message(&state, 700.0), before);
}

#[test]
fn a_streaming_code_block_stays_wrapped_as_it_grows() {
    cache_reset();
    let dir = temp_dir("stream-wrap");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let first = format!("```rust\nlet a = \"{}\";\n", "y".repeat(300));
    state.raw().sessions[0].messages = vec![Msg::assistant(first.clone())];
    let mut runtime = runtime_for(state, WINDOW);
    let key = first_key(&runtime, "code.wrap").expect("a wrap control");
    let height = |runtime: &Runtime<State>| {
        let block = first_key(runtime, "code.scroll").expect("the block");
        tree_rect(runtime.tree_text(), &format!("key={block} ")).3
    };
    let unwrapped = height(&runtime);
    click(&mut runtime, &key);
    let wrapped = height(&runtime);
    assert!(wrapped > unwrapped, "{unwrapped} -> {wrapped}");
    // The block grows, and a note arrives above its message.
    let messages = &mut runtime.state_mut().raw().sessions[0].messages;
    messages[0].text = format!("{first}let b = 1;\n");
    messages.insert(0, Msg::system("a note"));
    runtime.frame(0.0);
    let grown = first_key(&runtime, "code.wrap").expect("still there");
    assert_eq!(
        grown, key,
        "the control keeps its key, so focus and feedback stay"
    );
    assert!(height(&runtime) > wrapped, "still wrapped");
}

#[test]
fn rows_a_long_block_does_not_build_are_still_readable() {
    cache_reset();
    let mut table = String::from("| key | value |\n|---|---|\n");
    for n in 0..200 {
        table.push_str(&format!("| k{n} | v{n} |\n"));
    }
    let code: String = (0..200).map(|n| format!("let row_{n} = 1;\n")).collect();
    for (name, reply, last) in [
        ("a11y-table", table, "v199"),
        (
            "a11y-code",
            format!("```rust\n{code}```"),
            "let row_199 = 1;",
        ),
    ] {
        let dir = temp_dir(name);
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.raw().sessions[0].messages = vec![Msg::assistant(reply), filler(), filler()];
        *state.raw().scroll_up = 1_000_000.0;
        let runtime = runtime_for(state, WINDOW);
        assert!(runtime.tree_text().contains(last), "{name}");
    }
}

/// A code block, a user bubble with an inline chip and a reply with one, all selected.
fn selected_fills(name: &str, dark: bool) -> (TempDir, Runtime<State>) {
    cache_reset();
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.raw().sessions[0].messages = vec![
        Msg::user("Why does `retry_budget` run out before the third attempt?"),
        Msg::assistant(
            "The counter in `attempts_left` is taken twice:\n\n```rust\nfn attempts_left(used: u32) -> u32 {\n    MAX_ATTEMPTS.saturating_sub(used * 2)\n}\n```\n\nTake it once.",
        ),
    ];
    state.handle_resize(1920.0, 1080.0);
    state.set_theme(dark);
    let mut runtime = runtime_for(state, (1920.0, 1080.0));
    runtime.set_theme(dark);
    runtime.state_mut().chat_select_all();
    runtime.frame(0.0);
    (dir, runtime)
}

#[test]
fn a_selection_is_painted_over_code_blocks_bubbles_and_chips() {
    for dark in [false, true] {
        let (_dir, runtime) = selected_fills("selection-over-fills", dark);
        let wash = crate::view::chat::select::selection_wash();
        let scene = runtime.scene();
        // A code block, the user bubble, an inline chip.
        for needle in ["MAX_ATTEMPTS", "retry_budget", "attempts_left"] {
            let text = scene
                .texts
                .iter()
                .find(|text| text.content.contains(needle) && text.rect.x > 200.0)
                .unwrap_or_else(|| panic!("{needle} is drawn"));
            let (x, y) = (text.rect.x + 4.0, text.rect.y + text.rect.h * 0.5);
            assert!(
                scene.rects.iter().any(|rect| rect.fill == wash
                    && rect.layer > text.layer
                    && x >= rect.rect.x
                    && x < rect.rect.x + rect.rect.w
                    && y >= rect.rect.y
                    && y < rect.rect.y + rect.rect.h),
                "{needle}: the selection is under what covers it"
            );
        }
        let Some(out) = lumen_common::proc::login_env::var_os("LUMEN_CROPS_DIR") else {
            continue;
        };
        let scaled = scene.scaled_for_render(2.0);
        let shot = lumen_framework::render::render_headless(&scaled, 3840, 2160)
            .expect("renders offscreen");
        let name = if dark {
            "selection-dark"
        } else {
            "selection-light"
        };
        let out = std::path::PathBuf::from(out);
        lumen_framework::render::write_png(out.join(format!("{name}.png")), &shot)
            .expect("writes the frame");
    }
    crate::theme_tokens::set_dark(true);
}

#[test]
fn pressing_continue_on_the_spend_pause_row_removes_it() {
    let dir = temp_dir("spend-continue");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_session_spend_limit(100);
    if let Some(session) = state.raw().sessions.first_mut() {
        let mut paid = Msg::assistant("done");
        paid.cost_usd = 1.5;
        let mut pause = Msg::assistant("Paused");
        pause.error = true;
        pause.notice = Some(lumen_core::session::MsgNotice::SpendPause);
        session.messages = vec![Msg::user("go"), paid, pause];
    }
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    for key in ["msg.retry ", "key=msg.provider.switch "] {
        assert!(
            !runtime.tree_text().contains(key),
            "no error recoveries: {key}"
        );
    }
    click(&mut runtime, "msg.spend.continue");
    assert!(!runtime.tree_text().contains("key=msg.spend.continue "));
    let session = runtime.state().active_session().expect("a chat");
    assert!(!session.messages.iter().any(State::is_spend_pause));
}
