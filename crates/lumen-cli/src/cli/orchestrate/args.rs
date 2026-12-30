//! Argument parsing of `lumen orchestrate`.

use super::*;

/// Parsed flags of one orchestration verb.
#[derive(Default)]
pub(crate) struct Args {
    pub(crate) values: BTreeMap<String, String>,
    pub(crate) switches: HashSet<String>,
}

pub(crate) fn invalid(message: impl std::fmt::Display) -> CliError {
    CliError::invalid_argument(message)
}

pub(crate) fn runtime(message: impl std::fmt::Display) -> CliError {
    CliError::new(message.to_string())
}

pub(crate) fn data_dir_of(provided: Option<&Path>) -> PathBuf {
    provided.map_or_else(
        || {
            // An agent of a run reports to the store of its driver.
            lumen_common::proc::login_env::var_os("LUMEN_ORCHESTRATION_DATA_DIR")
                .filter(|dir| !dir.is_empty())
                .map_or_else(lumen_state::default_data_dir, PathBuf::from)
        },
        Path::to_path_buf,
    )
}

impl Args {
    pub(crate) fn parse(
        rest: &[String],
        valued: &[&str],
        switches: &[&str],
    ) -> Result<Self, CliError> {
        let mut args = Self::default();
        let mut index = 0;
        while index < rest.len() {
            let arg = rest[index].as_str();
            index += 1;
            if !arg.starts_with("--") {
                return Err(invalid(format!("unexpected argument '{arg}'")));
            }
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (arg, None),
            };
            if switches.contains(&name) {
                if inline.is_some() {
                    return Err(invalid(format!("{name} takes no value")));
                }
                args.switches.insert(name.to_owned());
            } else if valued.contains(&name) {
                let value = match inline {
                    Some(value) => value,
                    None => {
                        let Some(value) = rest.get(index) else {
                            return Err(invalid(format!("{name} requires a value")));
                        };
                        index += 1;
                        value.clone()
                    }
                };
                args.values.insert(name.to_owned(), value);
            } else {
                return Err(invalid(format!("unknown flag '{name}'")));
            }
        }
        Ok(args)
    }

    pub(crate) fn value(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub(crate) fn required(&self, name: &str) -> Result<&str, CliError> {
        self.value(name)
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| invalid(format!("{name} is required")))
    }

    pub(crate) fn switch(&self, name: &str) -> bool {
        self.switches.contains(name)
    }

    pub(crate) fn json(&self) -> bool {
        self.switch("--json")
    }
}
