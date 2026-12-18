mod agent_loop;
mod approval;
mod defs;
mod error;
mod fs_tools;
mod paths;
mod shell;
mod stream;
mod tool_json;

#[cfg(test)]
mod leak_tests;
#[cfg(test)]
mod security_tests;
#[cfg(test)]
mod tests;

pub(crate) use agent_loop::send_native;
pub(crate) use defs::native_models;
pub use shell::{run_shell_bounded, run_user_shell_bounded};

#[cfg(test)]
pub(crate) use paths::{is_within, resolve_tool_path};
