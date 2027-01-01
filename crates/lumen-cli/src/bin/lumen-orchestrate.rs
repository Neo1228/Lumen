//! Headless orchestration CLI (`lumen-orchestrate send|inbox|done|...`), the agent-facing helper.

fn main() {
    if let Some(code) = lumen_common::proc::launcher_main(lumen_state::i18n::agent_prompt_refusal) {
        std::process::exit(code);
    }
    lumen_common::proc::prepare_launcher();
    std::process::exit(lumen_cli::orchestrate_main());
}
