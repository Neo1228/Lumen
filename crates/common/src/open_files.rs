//! The open-file limit. A process started from the Dock or a launcher gets a soft limit of 256 on
//! macOS, which a few terminals, agents and language servers use up.

/// What the soft limit is raised to, when the hard limit allows it.
#[cfg(unix)]
const WANTED: u64 = 10_240;

/// Raise the soft limit on open files to `min(hard, 10240)`; never lowers it.
///
/// Children inherit the raised limit: giving them the old one back needs code between `fork` and
/// `exec`, and only a program that `select`s on more than 1024 descriptors would notice.
///
/// # Errors
///
/// The system refused the new limit; the old one stays.
pub fn raise_limit() -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        let limit = getrlimit(Resource::Nofile);
        let target = limit.maximum.map_or(WANTED, |hard| hard.min(WANTED));
        if limit.current.is_some_and(|soft| soft < target) {
            setrlimit(
                Resource::Nofile,
                Rlimit {
                    current: Some(target),
                    maximum: limit.maximum,
                },
            )?;
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use rustix::process::{Resource, getrlimit};

    #[test]
    fn the_limit_is_raised_and_never_lowered() {
        let before = getrlimit(Resource::Nofile);
        super::raise_limit().expect("raise");
        let after = getrlimit(Resource::Nofile).current;
        let hard = before.maximum.unwrap_or(u64::MAX);
        let least = before.current.map(|soft| soft.max(hard.min(super::WANTED)));
        assert_eq!(after, least);
    }
}
