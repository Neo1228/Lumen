//! The system calls a command inside bubblewrap is refused, as a filter `bwrap --seccomp` loads.
//!
//! The filter is a list of refusals: a call it does not name is allowed. A list of permissions
//! would be stronger and stop programs at each call that is new to it; Docker, Flatpak and the
//! Codex CLI weigh this differently, and a build tool that fails for no visible reason would have
//! people turn the sandbox off. Refused is:
//!
//! * what namespaces leave open. A Unix socket on the disk (a container daemon, an agent, a
//!   terminal multiplexer) accepts whoever sees its file, also on a read-only mount; a socket
//!   family without a namespace (`AF_VSOCK`) reaches the host of a virtual machine; the kernel's
//!   key rings belong to the user. So only internet and netlink sockets can be made. Of
//!   `socketpair` only the kinds that stay connected to each other work: a datagram socket of a
//!   pair can still send to any address. `io_uring` makes sockets past this filter;
//! * namespaces of the command's own, in which it would be root over parts of the kernel that no
//!   other user can reach, and with them mounts ([`PRIVILEGED`]);
//! * calls for the administrator and for looking into the kernel, which no build makes.
//!
//! `ptrace` stays: it reaches only the command's own processes, and the leak check of the
//! address sanitizer needs it.

use std::io::Write as _;
use std::os::fd::{AsRawFd as _, OwnedFd};
use std::path::PathBuf;
use std::sync::OnceLock;

use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

/// What the filter needs to know about a processor: `AUDIT_ARCH` and the numbers of its calls.
struct Arch {
    audit: u32,
    socket: u32,
    socketpair: u32,
    clone: u32,
    refused: &'static [u32],
    /// From this number on a call is one of the x32 set, which has numbers of its own.
    x32: Option<u32>,
}

/// The calls of [`Arch::refused`], in order: `add_key`, `request_key`, `keyctl`; `mount`,
/// `umount2`, `pivot_root`, `chroot`; `unshare`, `setns`; `bpf`, `perf_event_open`,
/// `userfaultfd`, `open_by_handle_at`; `kexec_load`, `kexec_file_load`, `init_module`,
/// `finit_module`, `delete_module`, `reboot`, `swapon`, `swapoff`, `acct`, `syslog`, `quotactl`,
/// `settimeofday`, `clock_settime`; on x86-64 also `iopl` and `ioperm`.
const X86_64: [u32; 27] = [
    248, 249, 250, 165, 166, 155, 161, 272, 308, 321, 298, 323, 304, 246, 320, 175, 313, 176, 169,
    167, 168, 163, 103, 179, 164, 227, 172,
];
const IOPERM: u32 = 173;
const AARCH64: [u32; 26] = [
    217, 218, 219, 40, 39, 41, 51, 97, 268, 280, 241, 282, 265, 104, 294, 105, 273, 106, 142, 224,
    225, 89, 116, 60, 170, 112,
];

const ARCH: Option<Arch> = if cfg!(target_arch = "x86_64") {
    Some(Arch {
        audit: 0xC000_003E,
        socket: 41,
        socketpair: 53,
        clone: 56,
        refused: &X86_64,
        x32: Some(0x4000_0000),
    })
} else if cfg!(target_arch = "aarch64") {
    Some(Arch {
        audit: 0xC000_00B7,
        socket: 198,
        socketpair: 199,
        clone: 220,
        refused: &AARCH64,
        x32: None,
    })
} else {
    None
};

/// Refused under the same number everywhere: `io_uring_setup`, `io_uring_enter` and
/// `io_uring_register`; `open_tree`, `move_mount`, `fsopen`, `fsconfig`, `fsmount`, `fspick` and
/// `mount_setattr`; `pidfd_getfd`; `quotactl_fd`.
const PRIVILEGED: [u32; 12] = [425, 426, 427, 428, 429, 430, 431, 432, 433, 442, 438, 443];
/// Its flags lie in memory, where a filter cannot look. Told that it does not exist, the C
/// library uses `clone`.
const CLONE3: u32 = 435;
/// `CLONE_NEWNS`, `CLONE_NEWCGROUP`, `CLONE_NEWUTS`, `CLONE_NEWIPC`, `CLONE_NEWUSER`,
/// `CLONE_NEWPID` and `CLONE_NEWNET`.
const NEW_NAMESPACES: u32 = 0x7E02_0000;
/// `AF_INET`, `AF_INET6` and `AF_NETLINK`.
const FAMILIES: [u32; 3] = [2, 10, 16];
/// `SOCK_STREAM` and `SOCK_SEQPACKET`, below the flags of a socket's type.
const PAIRS: [u32; 2] = [1, 5];
const TYPE_MASK: u32 = 0xF;

// Codes of classic BPF, and the answers of a seccomp filter (linux/bpf_common.h,
// linux/seccomp.h).
const LOAD: u16 = 0x20;
const AND: u16 = 0x54;
const IF_EQUAL: u16 = 0x15;
const IF_AT_LEAST: u16 = 0x35;
const IF_ANY_BIT: u16 = 0x45;
const RETURN: u16 = 0x06;
const KILL: u32 = 0x8000_0000;
/// Fail the call with `EPERM`.
const REFUSE: u32 = 0x0005_0001;
/// Fail the call with `ENOSYS`.
const UNKNOWN: u32 = 0x0005_0026;
const ALLOW: u32 = 0x7FFF_0000;
// Offsets in `struct seccomp_data`; both processors store the low half of an argument first.
const NUMBER: u32 = 0;
const ARCHITECTURE: u32 = 4;
const FIRST_ARGUMENT: u32 = 16;
const SECOND_ARGUMENT: u32 = 24;

/// One instruction: code, value, and how many to skip when the test holds or fails.
type Step = (u16, u32, u8, u8);

/// For the call `number`: run `then`, which answers; for another go on behind it.
fn on_call(code: &mut Vec<Step>, number: u32, then: &[Step]) {
    let behind = u8::try_from(then.len()).unwrap_or(u8::MAX);
    code.push((IF_EQUAL, number, 0, behind));
    code.extend_from_slice(then);
}

/// Allow when what is loaded is one of `values`, else refuse.
fn only(values: &[u32]) -> Vec<Step> {
    let mut code: Vec<Step> = values
        .iter()
        .flat_map(|value| [(IF_EQUAL, *value, 0, 1), (RETURN, ALLOW, 0, 0)])
        .collect();
    code.push((RETURN, REFUSE, 0, 0));
    code
}

/// The filter as the kernel reads it. Programs for another processor, 32-bit ones included, are
/// ended: their calls have other numbers.
fn program(arch: &Arch) -> Vec<u8> {
    let mut code: Vec<Step> = vec![
        (LOAD, ARCHITECTURE, 0, 0),
        (IF_EQUAL, arch.audit, 1, 0),
        (RETURN, KILL, 0, 0),
        (LOAD, NUMBER, 0, 0),
    ];
    if let Some(first) = arch.x32 {
        code.extend([(IF_AT_LEAST, first, 0, 1), (RETURN, REFUSE, 0, 0)]);
        on_call(&mut code, IOPERM, &[(RETURN, REFUSE, 0, 0)]);
    }
    for call in PRIVILEGED.iter().chain(arch.refused) {
        on_call(&mut code, *call, &[(RETURN, REFUSE, 0, 0)]);
    }
    on_call(&mut code, CLONE3, &[(RETURN, UNKNOWN, 0, 0)]);
    on_call(
        &mut code,
        arch.clone,
        &[
            (LOAD, FIRST_ARGUMENT, 0, 0),
            (IF_ANY_BIT, NEW_NAMESPACES, 0, 1),
            (RETURN, REFUSE, 0, 0),
            (RETURN, ALLOW, 0, 0),
        ],
    );
    let mut pair = vec![(LOAD, SECOND_ARGUMENT, 0, 0), (AND, TYPE_MASK, 0, 0)];
    pair.extend(only(&PAIRS));
    on_call(&mut code, arch.socketpair, &pair);
    let mut socket = vec![(LOAD, FIRST_ARGUMENT, 0, 0)];
    socket.extend(only(&FAMILIES));
    on_call(&mut code, arch.socket, &socket);
    code.push((RETURN, ALLOW, 0, 0));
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
