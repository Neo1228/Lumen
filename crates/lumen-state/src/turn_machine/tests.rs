use std::sync::mpsc;

use super::Event::*;
use super::PhaseKind::*;
use super::*;

const ALL_KINDS: [PhaseKind; 6] = [Idle, Queued, Streaming, AwaitingApproval, Stopping, Failed];
const ALL_EVENTS: [Event; 9] = [
    Start,
    ProviderSpoke,
    ApprovalRaised,
    ApprovalResolved,
    Stop,
    Succeeded,
    Errored,
    Settled,
    Acknowledge,
];

/// Every legal move, written out once; anything else must be refused.
const LEGAL: &[(PhaseKind, Event, PhaseKind)] = &[
    (Idle, Start, Queued),
    (Failed, Start, Queued),
    (Queued, ProviderSpoke, Streaming),
    (Streaming, ProviderSpoke, Streaming),
    (Queued, ApprovalRaised, AwaitingApproval),
    (Streaming, ApprovalRaised, AwaitingApproval),
    (AwaitingApproval, ApprovalResolved, Streaming),
    (Queued, Stop, Stopping),
    (Streaming, Stop, Stopping),
    (AwaitingApproval, Stop, Stopping),
    (Queued, Succeeded, Idle),
    (Streaming, Succeeded, Idle),
    (AwaitingApproval, Succeeded, Idle),
    (Stopping, Succeeded, Idle),
    (Queued, Errored, Failed),
    (Streaming, Errored, Failed),
    (AwaitingApproval, Errored, Failed),
    (Stopping, Errored, Idle),
    (Stopping, Settled, Idle),
    (Failed, Acknowledge, Idle),
];

#[test]
fn the_transition_table_allows_exactly_the_listed_moves() {
    for from in ALL_KINDS {
        for event in ALL_EVENTS {
            let expected = LEGAL
                .iter()
                .find(|(f, e, _)| *f == from && *e == event)
                .map(|(_, _, to)| *to);
            assert_eq!(transition(from, event), expected, "{from:?} + {event:?}");
        }
    }
    assert_eq!(LEGAL.len(), 20);
}

#[test]
fn every_phase_can_reach_idle_so_a_turn_can_never_get_stuck() {
    for start in ALL_KINDS {
        let mut seen = vec![start];
        let mut frontier = vec![start];
        while let Some(kind) = frontier.pop() {
            for event in ALL_EVENTS {
                if let Some(next) = transition(kind, event)
                    && !seen.contains(&next)
                {
                    seen.push(next);
                    frontier.push(next);
                }
            }
        }
        assert!(seen.contains(&Idle), "{start:?} never reaches Idle");
    }
}

fn run(slot: (usize, usize)) -> (Run, mpsc::Sender<ChatEvent>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let run = Run::new(Some(rx), Arc::clone(&cancel), PathBuf::from("/w"), slot);
    (run, tx, cancel)
}

#[test]
fn a_turn_owns_its_slot_channel_and_workspace() {
    let mut turn = TurnMachine::default();
    assert!(!turn.busy());
    assert_eq!(turn.slot(), None);
    assert_eq!(turn.cwd(), None);
    let (started, _tx, _cancel) = run((1, 4));
    turn.begin(started).unwrap();
    assert!(turn.busy());
    assert_eq!(turn.kind(), Queued);
    assert_eq!(turn.slot(), Some((1, 4)));
    assert_eq!(turn.cwd(), Some(Path::new("/w")));
    assert!(turn.started().is_some());
    // Indices follow a deleted session.
    if let Some(slot) = turn.slot_mut() {
        slot.0 -= 1;
    }
    assert_eq!(turn.slot(), Some((0, 4)));
}

#[test]
fn a_second_turn_cannot_start_over_a_running_or_stopping_one() {
    let mut turn = TurnMachine::default();
    let (first, _tx, _cancel) = run((0, 1));
    turn.begin(first).unwrap();
    let (second, _tx2, _c2) = run((0, 3));
    assert_eq!(turn.begin(second).unwrap_err(), Refusal::Busy);
    turn.request_stop(Instant::now()).unwrap();
    let (third, _tx3, _c3) = run((0, 3));
    assert_eq!(turn.begin(third).unwrap_err(), Refusal::Stopping);
    assert_eq!(turn.slot(), None, "a stopping turn no longer streams");
    assert!(!turn.busy());
}

#[test]
fn the_first_provider_event_moves_queued_to_streaming_and_only_that() {
    let mut turn = TurnMachine::default();
    turn.provider_spoke();
    assert_eq!(turn.kind(), Idle, "no turn: nothing to move");
    let (started, _tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    turn.provider_spoke();
    assert_eq!(turn.kind(), Streaming);
    turn.provider_spoke();
    assert_eq!(turn.kind(), Streaming);
}

#[test]
fn approvals_park_and_release_the_turn() {
    let mut turn = TurnMachine::default();
    assert!(!turn.sync_approval(true), "no turn, nothing to wait for");
    let (started, _tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    assert!(
        !turn.sync_approval(false),
        "nothing pending, nothing changes"
    );
    assert!(turn.sync_approval(true));
    assert_eq!(turn.kind(), AwaitingApproval);
    assert!(turn.busy());
    assert!(!turn.sync_approval(true), "already waiting");
    assert!(turn.sync_approval(false));
    assert_eq!(turn.kind(), Streaming);
}

#[test]
fn stop_cancels_hands_back_the_slot_and_waits_for_the_provider() {
    let mut turn = TurnMachine::default();
    let (started, tx, cancel) = run((2, 7));
    turn.begin(started).unwrap();
    let stopped = turn.request_stop(Instant::now()).unwrap();
    assert_eq!(stopped.slot, Some((2, 7)));
    assert!(
        cancel.load(Ordering::SeqCst),
        "the provider is told to stop"
    );
    assert_eq!(turn.kind(), Stopping);
    assert!(
        turn.request_stop(Instant::now()).is_none(),
        "stopping twice is a no-op"
    );

    // Events that arrive while stopping are discarded; the turn stays until the provider ends.
    tx.send(ChatEvent::Delta("late".into())).unwrap();
    assert!(!turn.poll_stopping(Instant::now()));
    assert_eq!(turn.kind(), Stopping);
    tx.send(ChatEvent::Done {
        text: String::new(),
    })
    .unwrap();
    assert!(turn.poll_stopping(Instant::now()));
    assert_eq!(turn.kind(), Idle);
}

#[test]
fn a_provider_that_dies_or_ignores_the_cancel_does_not_hold_the_app_forever() {
    let mut turn = TurnMachine::default();
    let (started, tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    let t0 = Instant::now();
    turn.request_stop(t0).unwrap();
    assert!(!turn.poll_stopping(t0));
    // Grace over: the app stops waiting although the channel is still open.
    assert!(turn.poll_stopping(t0 + STOP_GRACE));
    assert_eq!(turn.kind(), Idle);
    drop(tx);

    let (started, tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    turn.request_stop(Instant::now()).unwrap();
    drop(tx);
    assert!(
        turn.poll_stopping(Instant::now()),
        "a disconnected provider has ended"
    );
}

#[test]
fn finishing_ok_goes_idle_and_an_error_is_remembered_until_the_next_turn() {
    let mut turn = TurnMachine::default();
    let (started, _tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    let ended = turn.finish(Ok(())).unwrap();
    assert_eq!(ended.slot, Some((0, 1)));
    assert_eq!(turn.kind(), Idle);
    assert!(turn.finish(Ok(())).is_none(), "nothing left to finish");

    let (started, _tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    turn.finish(Err("HTTP 500".into())).unwrap();
    assert_eq!(turn.kind(), Failed);
    assert_eq!(turn.failure(), Some("HTTP 500"));
    assert!(!turn.busy());
    assert!(
        turn.admits().is_ok(),
        "a failed turn does not block the next one"
    );
    let (retry, _tx, _cancel) = run((0, 3));
    turn.begin(retry).unwrap();
    assert_eq!(turn.failure(), None);

    // An error that lands on a turn that was already stopping is not a failure.
    turn.request_stop(Instant::now()).unwrap();
    turn.finish(Err("cancelled".into())).unwrap();
    assert_eq!(turn.kind(), Idle);

    let (started, _tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    turn.finish(Err("x".into())).unwrap();
    turn.acknowledge();
    assert_eq!(turn.kind(), Idle);
}

#[test]
fn abort_ends_any_phase_at_once() {
    let mut turn = TurnMachine::default();
    assert!(turn.abort().is_none());
    for stop_first in [false, true] {
        let (started, _tx, cancel) = run((0, 1));
        turn.begin(started).unwrap();
        if stop_first {
            turn.request_stop(Instant::now()).unwrap();
        }
        let aborted = turn.abort().unwrap();
        assert!(aborted.cancel.load(Ordering::SeqCst));
        assert_eq!(turn.kind(), Idle);
        assert!(cancel.load(Ordering::SeqCst));
    }
}

#[test]
fn queued_prompts_survive_every_phase_change() {
    let mut turn = TurnMachine::default();
    turn.queue.push_back(PendingPrompt {
        text: "next".into(),
        workspace: None,
        session: None,
    });
    let (started, _tx, _cancel) = run((0, 1));
    turn.begin(started).unwrap();
    turn.finish(Err("boom".into())).unwrap();
    turn.acknowledge();
    assert_eq!(turn.queue.len(), 1);
}
