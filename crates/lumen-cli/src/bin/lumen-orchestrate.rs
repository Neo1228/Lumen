//! Headless orchestration CLI (`lumen-orchestrate send|inbox|done|...`), the agent-facing helper.

fn main() {
    std::process::exit(lumen_cli::orchestrate_main());
}
