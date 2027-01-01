//! Which process runs the background services, seen through `State`.

use lumen_bots::BotStore;
use lumen_bots::model::{ConnectorConfig, ConnectorKind};
use lumen_common::testutil::TestDir;

use std::path::Path;
use std::time::Duration;

use crate::State;

/// One unpaused bot with an enabled connector that has no token: hosted, it only fails.
fn add_bot(data: &Path, name: &str) -> String {
    let store = BotStore::new(data.join("bots"));
    let mut bots = store.load();
    let id = store.create(&mut bots, name, None, 1).expect("bot").id;
    for bot in &mut bots {
        if bot.id == id {
            let mut config = ConnectorConfig::new(ConnectorKind::Telegram);
            config.enabled = true;
            bot.connectors.push(config);
        }
    }
    store.save(&bots).expect("save");
    id
}

/// Run the next tick's bot work now instead of after the poll interval.
fn tick_soon(state: &mut State) {
    std::thread::sleep(Duration::from_millis(750));
    state.tick();
}

#[test]
fn bots_hosts_run_in_one_process_of_a_data_dir_and_move_on_when_it_exits() {
    let dir = TestDir::with_prefix("lumen-bots-host", "elect");
    let data = dir.join("data");
    let id = add_bot(&data, "Watcher");

    // A command or an SSH host never takes a message.
    let command = State::headless_with_data_dir(data.clone(), crate::HeadlessRun::STORED);
    assert!(!command.bots_host_running(&id));

    let first = State::new_with_data_dir(data.clone());
    assert!(first.bots_host_running(&id));
    let mut second = State::new_with_data_dir(data);
    assert!(!second.bots_host_running(&id));
    assert!(second.bots_hosted_elsewhere());
    assert!(!second.runs_background_services());
    assert!(second.bots_sidebar_rows()[0].running);
    tick_soon(&mut second);
    assert!(!second.bots_host_running(&id));

    drop(first);
    tick_soon(&mut second);
    assert!(second.bots_host_running(&id));
    assert!(!second.bots_hosted_elsewhere());
    drop(command);
}

#[test]
fn bots_hosts_follow_what_another_process_saves_and_the_daemon_may_hold_them() {
    let dir = TestDir::with_prefix("lumen-bots-host", "follow");
    let data = dir.join("data");
    // `lumen serve`: headless, then told to handle what others hand it.
    let mut daemon = State::headless_with_data_dir(data.clone(), crate::HeadlessRun::STORED);
    daemon.set_external_polling(true);
    assert!(daemon.runs_background_services());
    let id = add_bot(&data, "Added elsewhere");
    daemon.tick();
    assert!(daemon.bots_host_running(&id));
    daemon.set_external_polling(false);
    assert!(!daemon.bots_host_running(&id));
    assert!(!daemon.runs_background_services());
}

#[test]
fn bots_schedules_stay_untouched_in_a_process_without_the_lease() {
    let dir = TestDir::with_prefix("lumen-bots-host", "schedule");
    let data = dir.join("data");
    let store = BotStore::new(data.join("bots"));
    let mut bots = Vec::new();
    store.create(&mut bots, "Daily", None, 1).expect("bot");
    bots[0].schedules.push(lumen_bots::model::BotSchedule {
        id: "s".to_owned(),
        prompt: "report".to_owned(),
        enabled: true,
        last_run: 1,
        ..lumen_bots::model::BotSchedule::default()
    });
    store.save(&bots).expect("save");
    let _holder =
        lumen_common::fslock::lock_file(&data.join(lumen_bots::lease::LOCK_FILE), Duration::ZERO)
            .expect("lease");
    State::headless_with_data_dir(data.clone(), crate::HeadlessRun::STORED).tick();
    State::new_with_data_dir(data).tick();
    assert_eq!(store.load()[0].schedules[0].last_run, 1);
}
