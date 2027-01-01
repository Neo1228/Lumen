//! The system calls a command inside bubblewrap is refused, as a filter `bwrap --seccomp` loads.
//!
//! Namespaces leave three ways to the outside that Seatbelt closes: a Unix socket on the disk
//! (a container daemon, an agent, a terminal multiplexer) accepts whoever sees its file, also on
//! a read-only mount; a socket family without a namespace (`AF_VSOCK`) reaches the host of a
//! virtual machine; and the kernel's key rings belong to the user, not to a namespace. So only
//! internet and netlink sockets can be made (`socketpair` still works), `io_uring`, which makes
//! sockets past this filter, is refused, and so are the calls for keys. Codex and Anthropic's
//! sandbox runtime refuse Unix sockets the same way.

use std::io::Write as _;
use std::os::fd::{AsRawFd as _, OwnedFd};
use std::path::PathBuf;
use std::sync::OnceLock;

use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

/// What the filter needs to know about a processor: `AUDIT_ARCH`, and the numbers of `socket`,
/// `add_key`, `request_key` and `keyctl`.
struct Arch {
    audit: u32,
    socket: u32,
    keys: [u32; 3],
    /// From this number on a call is one of the x32 set, which has numbers of its own.
    x32: Option<u32>,
}

const ARCH: Option<Arch> = if cfg!(target_arch = "x86_64") {
    Some(Arch {
        audit: 0xC000_003E,
        socket: 41,
        keys: [248, 249, 250],
        x32: Some(0x4000_0000),
    })
} else if cfg!(target_arch = "aarch64") {
    Some(Arch {
        audit: 0xC000_00B7,
        socket: 198,
        keys: [217, 218, 219],
        x32: None,
    })
} else {
    None
};

/// `io_uring_setup`, `io_uring_enter` and `io_uring_register`, the same everywhere.
const IO_URING: [u32; 3] = [425, 426, 427];
/// `AF_INET`, `AF_INET6` and `AF_NETLINK`.
const FAMILIES: [u32; 3] = [2, 10, 16];

// Codes of classic BPF, and the answers of a seccomp filter (linux/bpf_common.h, linux/seccomp.h).
const LOAD: u16 = 0x20;
const IF_EQUAL: u16 = 0x15;
const IF_AT_LEAST: u16 = 0x35;
const RETURN: u16 = 0x06;
const KILL: u32 = 0x8000_0000;
/// Fail the call with `EPERM`.
const REFUSE: u32 = 0x0005_0001;
const ALLOW: u32 = 0x7FFF_0000;
// Offsets in `struct seccomp_data`; both processors store the low half of an argument first.
const NUMBER: u32 = 0;
const ARCHITECTURE: u32 = 4;
const FIRST_ARGUMENT: u32 = 16;

/// The filter as the kernel reads it. Programs for another processor, 32-bit ones included, are
/// ended: their calls have other numbers.
fn program(arch: &Arch) -> Vec<u8> {
    // Each instruction: code, value, and how many to skip when the test holds or fails.
    let mut code: Vec<(u16, u32, u8, u8)> = vec![
        (LOAD, ARCHITECTURE, 0, 0),
        (IF_EQUAL, arch.audit, 1, 0),
        (RETURN, KILL, 0, 0),
        (LOAD, NUMBER, 0, 0),
    ];
    for (test, value) in arch
        .x32
        .map(|first| (IF_AT_LEAST, first))
        .into_iter()
        .chain(
            IO_URING
                .iter()
                .chain(&arch.keys)
                .map(|call| (IF_EQUAL, *call)),
        )
    {
        code.push((test, value, 0, 1));
        code.push((RETURN, REFUSE, 0, 0));
    }
    code.push((IF_EQUAL, arch.socket, 1, 0));
    code.push((RETURN, ALLOW, 0, 0));
    code.push((LOAD, FIRST_ARGUMENT, 0, 0));
    for family in FAMILIES {
        code.push((IF_EQUAL, family, 0, 1));
        code.push((RETURN, ALLOW, 0, 0));
    }
    code.push((RETURN, REFUSE, 0, 0));
    code.iter()
        .flat_map(|(code, value, holds, fails)| {
            let mut bytes = code.to_ne_bytes().to_vec();
            bytes.extend([*holds, *fails]);
            bytes.extend(value.to_ne_bytes());
            bytes
        })
        .collect()
}

/// Whether there is a filter for this processor.
pub(super) fn known() -> bool {
    ARCH.is_some()
}

/// Where a program this process starts can open the filter. It is held in memory and sealed, so
/// that nothing can change it, and not a file some command may reach.
pub(super) fn file() -> Result<PathBuf, String> {
    static FILTER: OnceLock<OwnedFd> = OnceLock::new();
    let held = match FILTER.get() {
        Some(held) => held,
        None => {
            let made = sealed().map_err(|err| format!("the system call filter: {err}"))?;
            FILTER.get_or_init(|| made)
        }
    };
    Ok(PathBuf::from(format!(
        "/proc/{}/fd/{}",
        std::process::id(),
        held.as_raw_fd()
    )))
}

fn sealed() -> std::io::Result<OwnedFd> {
    let arch = ARCH.ok_or(std::io::ErrorKind::Unsupported)?;
    let held = memfd_create(
        "lumen-filter",
        MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
    )?;
    let mut file = std::fs::File::from(held);
    file.write_all(&program(&arch))?;
    fcntl_add_seals(
        &file,
        SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL,
    )?;
    Ok(file.into())
}
