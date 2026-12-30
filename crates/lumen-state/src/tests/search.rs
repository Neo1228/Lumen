//! Session search: matching, caches, the background scan of cold transcripts, and a timing run.

use std::time::Instant;

use super::support::*;
use crate::model::{Msg, Session};
use crate::session::Needle;
use crate::*;

fn hits(state: &mut State, query: &str) -> (Vec<usize>, Vec<usize>) {
    state.chats.search = query.into();
    let sidebar = state.filtered_sessions();
    state.history_set_query(query);
    let page = state.history_rows().iter().map(|row| row.index).collect();
    (sidebar, page)
}

#[test]
fn matching_in_place_agrees_with_lowercasing_the_text() {
    let texts = [
        "",
        "서버 재연결",
        "The Reconnect BUDGET",
        "API 서버",
        "İstanbul",
        "300 \u{212a}elvin",
        "Éclair ÉÉ",
        "ΟΔΟΣ",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab",
    ];
    let queries = [
        "서버",
        "재연",
        "budget",
        "api 서버",
        "i",
        "ist",
        "k",
        "300 k",
        "éé",
        "οδος",
        "ab",
        "b",
        "연결!",
        "\u{307}",
    ];
    for text in texts {
        for query in queries {
            assert_eq!(
                Needle::new(query).matches(text),
                text.to_lowercase().contains(&query.to_lowercase()),
                "{query:?} in {text:?}"
            );
        }
    }
}

#[test]
fn a_two_letter_korean_query_finds_a_message_and_a_new_message_refreshes_both_lists() {
    let (mut state, _dir) = fresh_state("search-korean");
    state.chats.sessions = vec![session(0, 2), session(1, 2)];
    state.chats.sessions[1]
        .messages
        .push(Msg::user("배포 일정 확인"));
    assert_eq!(hits(&mut state, "배포"), (vec![1], vec![1]));

    state.chats.sessions[0]
        .messages
        .push(Msg::assistant("배포했습니다"));
    assert_eq!(hits(&mut state, "배포"), (vec![0, 1], vec![0, 1]));

    // The lowercased copy a non-ASCII cased query needs follows the transcript too.
    assert_eq!(hits(&mut state, "éÉ"), (vec![], vec![]));
    state.chats.sessions[1].messages.push(Msg::user("ÉÉ"));
    assert_eq!(hits(&mut state, "éÉ"), (vec![1], vec![1]));
}

#[test]
fn composed_and_jamo_spellings_of_a_korean_word_find_each_other() {
    let composed = "배포";
    let jamo = "\u{1107}\u{1162}\u{1111}\u{1169}";
    let (mut state, _dir) = fresh_state("search-jamo");
    state.chats.sessions = vec![session(0, 1), session(1, 1)];
    state.chats.sessions[0]
        .messages
        .push(Msg::user(format!("{jamo} 일정.txt")));
    state.chats.sessions[1]
        .messages
        .push(Msg::user(format!("{composed} 일정.txt")));
    for query in [composed, jamo] {
        assert_eq!(hits(&mut state, query), (vec![0, 1], vec![0, 1]), "{query}");
    }
    // The lowercased copy of a query with non-ASCII cased letters is composed too.
    let mixed = format!("É {composed}");
    state.chats.sessions[0]
        .messages
        .push(Msg::user(format!("é {jamo}")));
    assert_eq!(hits(&mut state, &mixed), (vec![0], vec![0]));
}

#[test]
fn a_korean_query_finds_a_cold_session() {
    let (mut state, _dir) = fresh_state("search-cold");
    let mut old = session(7, 60);
    old.messages[3].text = "배포 일정".into();
    state.chats.sessions.push(old);
    let index = state.chats.sessions.len() - 1;
    state.save();
    assert_eq!(state.evict_cold_transcripts(50, 60), 1);
    assert_eq!(hits(&mut state, "배포"), (vec![index], vec![index]));
    assert_eq!(hits(&mut state, "일정표"), (vec![], vec![]));
    assert!(state.is_cold("bulk-7"));
}

/// Turns the view workers on for the process, so run it alone (nextest does).
#[test]
#[ignore = "timing run, not a check"]
fn cold_search_time() {
    let (mut state, _dir) = fresh_state("search-cold-time");
    state
        .chats
        .sessions
        .extend((0..10).map(|n| session(n, 3_000)));
    state.save();
    assert_eq!(state.evict_cold_transcripts(2_000, 60), 10);
    for enabled in [false, true] {
        if enabled {
            view_jobs::enable();
        }
        state.chats.search = if enabled { "재연" } else { "점검" }.into();
        let start = Instant::now();
        let first = state.filtered_sessions().len();
        let blocked = start.elapsed();
        while state.filtered_sessions().len() < 10 && start.elapsed().as_secs() < 60 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let all = state.filtered_sessions().len();
        println!(
            "LATENCY cold workers={enabled}: first call {blocked:.1?} ({first}), all {all} after {:.1?}",
            start.elapsed()
        );
        assert_eq!(all, 10);
    }
}

fn session(n: usize, messages: usize) -> Session {
    let messages = (0..messages)
        .map(|m| {
            Msg::user(format!(
                "{m}: 스트림 재연결 로직을 점검합니다. The Reconnect backoff resets after a \
                 healthy stream; see transport.rs for the retry budget and jitter."
            ))
        })
        .collect();
    Session {
        extra: Default::default(),
        id: format!("bulk-{n}"),
        parent_id: None,
        title: format!("Session {n}"),
        badge: "S".into(),
        badge_color: 0,
        messages,
        updated: 1_000 + n as u64,
        unread: false,
    }
}

#[test]
#[ignore = "timing run, not a check"]
fn search_time() {
    for count in [500, 5_000] {
        let (mut state, _dir) = fresh_state("search-time");
        state.chats.sessions = (0..count).map(|n| session(n, 100)).collect();
        for query in ["뷁뷁", "재연", "zzqx", "reconnect budget", "éé"] {
            state.chats.search = query.into();
            state.chats.search_cache.borrow_mut().take();
            let start = Instant::now();
            let hits = state.filtered_sessions().len();
            let side = start.elapsed();
            state.history_set_query(query);
            let start = Instant::now();
            let rows = state.history_rows().len();
            let first = start.elapsed();
            let start = Instant::now();
            std::hint::black_box(state.history_rows());
            println!(
                "LATENCY {count} {query:?}: sidebar {side:.1?} ({hits}), history {first:.1?} \
                 ({rows}), repeat {:.1?}",
                start.elapsed()
            );
        }
    }
}
