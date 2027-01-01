use crate::State;

#[test]
fn a_missing_launcher_is_said_in_the_status_line_and_the_inbox() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-state", "launcher");
    let mut state = State::headless_with_data_dir(dir.join("data"));
    for refused in [true, false] {
        lumen_core::proc::stage_launcher_problem("the disk is full", refused);
        state.tick();
        let status = state.status().to_string();
        assert!(status.contains("the disk is full"), "{status}");
        let entry = &state.attention.inbox[0];
        assert_eq!(entry.body, status);
        assert_eq!(entry.body.contains("Nothing was started"), refused);
    }
}
