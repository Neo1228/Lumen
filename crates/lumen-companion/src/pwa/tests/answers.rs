//! An approval is answered once: late, replayed and racing answers are refused with what stands.

use super::harness::*;
use crate::pwa::store::lock;
use crate::pwa::{claim_approval, take_approvals};

fn paired(server: &crate::pwa::CompanionServer, name: &str) -> Result<String, String> {
    let token = server.pair_device_for_tests(name)?;
    Ok(format!(
        "Authorization: Bearer {token}\r\nContent-Type: application/json\r\n"
    ))
}

fn answer(
    server: &crate::pwa::CompanionServer,
    auth: &str,
    id: u64,
    decision: &str,
) -> Result<TestResponse, String> {
    let body = format!("{{\"id\":{id},\"decision\":\"{decision}\"}}");
    send(server.addr(), "POST", "/api/approval", auth, Some(&body))
}

#[test]
fn a_tap_on_a_request_that_is_gone_is_not_reported_as_done() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("answers-gone")?;
    // What the computer says it is waiting for: one chat card and one worker card.
    std::fs::write(
        dir.join("companion-state.json"),
        r#"{"approvals":[{"id":3,"tool":"run_command","detail":"ls"}]}"#,
    )
    .map_err(|err| err.to_string())?;
    crate::pwa::publish_attention(
        &dir,
        &[crate::pwa::AttentionCard {
            id: 4,
            owner: "orchestration".to_owned(),
            title: "A worker asks".to_owned(),
            tool: "permission".to_owned(),
            detail: "ls".to_owned(),
            expires: None,
        }],
    )?;
    let server = new_server(&dir)?;
    let phone = paired(&server, "Phone")?;

    let gone = answer(&server, &phone, 9, "approve")?;
    assert_eq!(gone.status, 410, "{}", gone.body);
    assert_eq!(
        gone.json()?["error"],
        "this request is no longer waiting on the computer"
    );
    assert!(take_approvals(&dir).is_empty(), "nothing is queued");
    assert_eq!(answer(&server, &phone, 3, "approve")?.status, 200);
    assert_eq!(answer(&server, &phone, 4, "deny")?.status, 200);
    // A second tap on one just answered is told how it ended, not that it is gone.
    assert_eq!(answer(&server, &phone, 3, "deny")?.status, 409);
    server.stop();
    Ok(())
}

#[test]
fn a_late_a_replayed_and_a_racing_answer_are_refused() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("answers")?;
    let server = new_server(&dir)?;
    let first = paired(&server, "First")?;
    let second = paired(&server, "Second")?;

    // Late: the computer answered before the tap arrived.
    assert_eq!(claim_approval(&dir, 5, false, "local"), None);
    let late = answer(&server, &first, 5, "approve")?;
    assert_eq!(late.status, 409);
    let late = late.json()?;
    assert_eq!(late["error"], "already answered");
    assert_eq!(late["resolved"]["by"], "local");
    assert_eq!(late["resolved"]["allowed"], false);
    assert!(take_approvals(&dir).is_empty(), "nothing is queued");

    // Two phones at once: one is taken, the other is told the outcome.
    let [one, two] = std::thread::scope(|scope| {
        [(&first, "approve"), (&second, "deny")]
            .map(|(auth, decision)| {
                let server = &server;
                scope.spawn(move || answer(server, auth, 6, decision))
            })
            .map(|phone| {
                phone
                    .join()
                    .unwrap_or_else(|_| Err("phone thread".to_owned()))
            })
    });
    let (one, two) = (one?, two?);
    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    let queued = take_approvals(&dir);
    assert_eq!(queued.len(), 1, "{queued:?}");
    let refused = if one.status == 409 { one } else { two };
    let refused = refused.json()?;
    assert_eq!(refused["resolved"]["by"], "phone");
    assert_eq!(refused["resolved"]["allowed"], queued[0].1 == "approve");

    // Replayed after a reconnect, before and after the desktop took it.
    assert_eq!(answer(&server, &first, 7, "approve")?.status, 200);
    assert_eq!(answer(&server, &first, 7, "approve")?.status, 409);
    assert_eq!(take_approvals(&dir).len(), 1);
    assert_eq!(claim_approval(&dir, 7, true, "phone"), None);
    assert_eq!(answer(&server, &first, 7, "deny")?.status, 409);
    assert!(take_approvals(&dir).is_empty());
    server.stop();
    Ok(())
}

#[test]
fn a_phone_approves_a_large_diff_only_after_it_was_given_the_end() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("answers-large")?;
    std::fs::write(
        dir.join("companion-state.json"),
        r#"{"approvals":[
            {"id":3,"tool":"write_file","detail":"write_file big.txt","diff":"+first\n","diff_truncated":true},
            {"id":4,"tool":"write_file","detail":"write_file .env","diff":"+KEY=1\n"},
            {"id":5,"tool":"write_file","detail":"write_file lost.txt","diff":"+first\n","diff_truncated":true}
        ]}"#,
    )
    .map_err(|err| err.to_string())?;
    let whole: String = (0..6_000).map(|n| format!("+added line {n}\n")).collect();
    crate::pwa::publish_approval_content(&dir, 3, &whole)?;
    let server = new_server(&dir)?;
    let phone = paired(&server, "Phone")?;

    let unread = answer(&server, &phone, 3, "approve")?;
    assert_eq!(unread.status, 403, "{}", unread.body);
    let (mut from, mut read, mut parts) = (0, String::new(), 0);
    let seen = loop {
        let path = format!("/api/approval/content?id=3&from={from}");
        let part = send(server.addr(), "GET", &path, &phone, None)?;
        assert_eq!(part.status, 200, "{}", part.body);
        let part = part.json()?;
        read.push_str(part["diff"].as_str().ok_or("diff")?);
        parts += 1;
        match part["next"].as_u64() {
            Some(next) => {
                assert!(part["seen"].is_null(), "no proof before the end");
                from = next;
            }
            None => break part["seen"].as_str().ok_or("seen")?.to_owned(),
        }
    };
    assert!(parts > 1);
    assert_eq!(read, whole);
    let body = format!("{{\"id\":3,\"decision\":\"approve\",\"seen\":\"{seen}\"}}");
    let approved = send(server.addr(), "POST", "/api/approval", &phone, Some(&body))?;
    assert_eq!(approved.status, 200, "{}", approved.body);

    // What the phone is not shown (a secret file, a diff nobody kept) is approved on the
    // computer; denying stays open.
    for id in [4, 5] {
        assert_eq!(answer(&server, &phone, id, "approve")?.status, 403, "{id}");
        assert_eq!(answer(&server, &phone, id, "deny")?.status, 200, "{id}");
    }
    server.stop();
    Ok(())
}

#[test]
fn a_phone_allows_what_cannot_be_shown_only_by_saying_so() -> Result<(), String> {
    let _serial = lock(&TEST_GUARD);
    let dir = TempDir::new("answers-unseen")?;
    std::fs::write(
        dir.join("companion-state.json"),
        r#"{"approvals":[{"id":3,"tool":"write_file","detail":"write_file logo.png",
            "unseen":[{"path":"logo.png","rows":["Binary file"]}]}]}"#,
    )
    .map_err(|err| err.to_string())?;
    let server = new_server(&dir)?;
    let phone = paired(&server, "Phone")?;

    let plain = answer(&server, &phone, 3, "approve")?;
    assert_eq!(plain.status, 403, "{}", plain.body);
    let body = r#"{"id":3,"decision":"approve","without_viewing":true}"#;
    let named = send(server.addr(), "POST", "/api/approval", &phone, Some(body))?;
    assert_eq!(named.status, 200, "{}", named.body);
    server.stop();
    Ok(())
}
