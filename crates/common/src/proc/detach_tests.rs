use super::*;
use crate::testutil::rerun_with_env;

#[test]
fn a_window_drops_what_the_launcher_set_and_keeps_a_persons_askpass() {
    let ours = OsStr::new("/lumen-launcher");
    for (askpass, kept) in [("/lumen-launcher", None), ("/theirs", Some("/theirs"))] {
        if rerun_with_env(
            module_path!(),
            "a_window_drops_what_the_launcher_set_and_keeps_a_persons_askpass",
            &[
                ("LUMEN_NO_PROMPT", ours),
                ("GIT_TERMINAL_PROMPT", OsStr::new("0")),
                ("SSH_ASKPASS", OsStr::new(askpass)),
                ("LUMEN_TEST_KEPT", OsStr::new(kept.unwrap_or_default())),
            ],
        ) {
            continue;
        }
        // Replaces this process with the same test, without the marker the second time.
        restore_prompts();
        let var = crate::proc::login_env::var_os;
        assert_eq!(var("LUMEN_NO_PROMPT"), None);
        assert_eq!(var("GIT_TERMINAL_PROMPT"), None);
        let expected = var("LUMEN_TEST_KEPT").filter(|kept| !kept.is_empty());
        assert_eq!(var("SSH_ASKPASS"), expected);
        return;
    }
}
