// Linux AArch64 conformance check only. No command, file or policy arguments.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/landlock.h>
#include <linux/magic.h>
#include <linux/seccomp.h>
#include <poll.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#if !defined(__linux__) || !defined(__aarch64__)
#error "The pinned probe is for Linux AArch64 only"
#endif

enum { FAILED = 1, CANCELLED = 42, UNAVAILABLE = 77, DEADLINE_MS = 3000 };
static const char stage[] = "permit/item";
static const char original[] = "original/item";

static int error_at(const char *step, int status)
{
    fprintf(stderr, "%s errno=%d\n", step, errno);
    return status;
}

static int setup_failure(const char *step)
{
    int unsupported = errno == ENOSYS || errno == EOPNOTSUPP ||
                      errno == EACCES || errno == EPERM;
    return error_at(step, unsupported ? UNAVAILABLE : FAILED);
}

// Both paths belong to the disposable fixture. Never use a caller-supplied path.
static int writable(const char *path)
{
    int fd = open(path, O_WRONLY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0)
        return error_at("fixture.write_open", FAILED);
    return close(fd) != 0;
}

static int change_stage(void)
{
    int fd = open(stage, O_WRONLY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0)
        return error_at("stage.write_open", FAILED);
    ssize_t n = write(fd, "A", 1);
    return close(fd) != 0 || n != 1;
}

static int check(const char *path, char marker)
{
    char bytes[2];
    int fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0)
        return error_at("fixture.read_open", FAILED);
    ssize_t n = read(fd, bytes, sizeof(bytes));
    return close(fd) != 0 || n != 1 || bytes[0] != marker;
}

static int expect_denied(int mode)
{
    int fd = open(original, mode | O_CLOEXEC | O_NOFOLLOW);
    if (fd >= 0) {
        close(fd);
        fputs("landlock unexpected success\n", stderr);
        return FAILED;
    }
    return errno == EACCES ? 0 : error_at("landlock unexpected denial", FAILED);
}

static int install_landlock(void)
{
    long abi = syscall(SYS_landlock_create_ruleset, NULL, 0,
                       LANDLOCK_CREATE_RULESET_VERSION);
    if (abi < 0)
        return setup_failure("landlock.abi");
    if (abi < 1)
        return UNAVAILABLE;
    printf("landlock abi=%ld rights=READ_FILE,WRITE_FILE\n", abi);

    // Only test opens of existing regular files. This is not a sandbox profile.
    const struct landlock_ruleset_attr attrs = {
        .handled_access_fs = LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_WRITE_FILE,
    };
    int rules = syscall(SYS_landlock_create_ruleset, &attrs, sizeof(attrs), 0);
    if (rules < 0)
        return setup_failure("landlock.create");
    int dir = open("permit", O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    if (dir < 0)
        return error_at("landlock.dir", FAILED);
    const struct landlock_path_beneath_attr tree = {
        .allowed_access = attrs.handled_access_fs, .parent_fd = dir,
    };
    if (syscall(SYS_landlock_add_rule, rules, LANDLOCK_RULE_PATH_BENEATH, &tree, 0))
        return setup_failure("landlock.add");
    if (close(dir))
        return error_at("landlock.close_dir", FAILED);
    if (syscall(SYS_landlock_restrict_self, rules, 0))
        return setup_failure("landlock.restrict");
    if (close(rules))
        return error_at("landlock.close_rules", FAILED);

    return 0;
}

static int install_seccomp(void)
{
    // Stack one harmless restriction on Docker's existing filter, in this child only.
    struct sock_filter code[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_AARCH64, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_getppid, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog filter = {
        .len = sizeof(code) / sizeof(code[0]), .filter = code,
    };
    if (syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0, &filter))
        return setup_failure("seccomp.install");
    return 0;
}

// The parent keeps this child idle until it can observe and reap it by pidfd.
// Closing the command pipe at either gate cannot request the marker change.
static int worker(int command, int ready)
{
    char token;
    ssize_t n = read(command, &token, 1);
    if (n == 0)
        return CANCELLED;
    if (n != 1 || token != 'B')
        return FAILED;
    if (check(stage, 'a') || check(original, 'a') ||
        writable(stage) || writable(original) ||
        syscall(SYS_getpid) <= 0 || syscall(SYS_getppid) <= 0)
        return FAILED;
    puts("before stage=rw_open original=rw_open getpid=ok getppid=ok");

    int rc = install_landlock();
    if (rc)
        return rc;
    rc = install_seccomp();
    if (rc)
        return rc;
    if (check(stage, 'a') || writable(stage) ||
        expect_denied(O_RDONLY) || expect_denied(O_WRONLY) ||
        syscall(SYS_getpid) <= 0 || syscall(SYS_getppid) != -1 || errno != EPERM)
        return FAILED;
    puts("combined stage=rw_open original.read=EACCES original.write=EACCES getpid=ok getppid=EPERM");
    if (ferror(stdout) || write(ready, "R", 1) != 1)
        return FAILED;

    n = read(command, &token, 1);
    if (n == 0)
        return CANCELLED;
    if (n != 1 || token != 'W')
        return FAILED;
    return change_stage() || check(stage, 'A');
}

static int observe(int pidfd, int ready, int command, int cancel)
{
    // Check P_PIDFD support before enabling even the synthetic test.
    siginfo_t info = {0};
    if (waitid(P_PIDFD, pidfd, &info, WEXITED | WNOHANG))
        return errno == EINVAL ? UNAVAILABLE : setup_failure("pidfd.wait_support");
    if (info.si_pid != 0 || write(command, "B", 1) != 1)
        return FAILED;

    struct pollfd event = { .fd = ready, .events = POLLIN };
    if (poll(&event, 1, DEADLINE_MS) != 1)
        return FAILED;
    // A child reporting feature unavailability exits without sending readiness.
    if (event.revents == POLLHUP)
        return UNAVAILABLE;
    char token;
    if (event.revents != POLLIN || read(ready, &token, 1) != 1 || token != 'R')
        return FAILED;
    struct pollfd process = { .fd = pidfd, .events = POLLIN };
    if (poll(&process, 1, 0) != 0 || check(original, 'a') || check(stage, 'a'))
        return FAILED;
    if (!cancel && write(command, "W", 1) != 1)
        return FAILED;
    return 0;
}

static int supervise(int cancel)
{
    int command[2], ready[2];
    if (pipe2(command, O_CLOEXEC) || pipe2(ready, O_CLOEXEC))
        return error_at("pipe", FAILED);
    pid_t pid = fork();
    if (pid < 0)
        return error_at("fork", FAILED);
    if (pid == 0) {
        if (close(command[1]) || close(ready[0]))
            _exit(FAILED);
        _exit(worker(command[0], ready[1]));
    }

    // Only the parent holds the write end, and only for this one child.
    int failed = close(command[0]) != 0;
    failed |= close(ready[1]) != 0;
    int fd = syscall(SYS_pidfd_open, pid, 0);
    int rc = fd < 0 ? setup_failure("pidfd.open") : FAILED;
    if (!failed && fd >= 0)
        rc = observe(fd, ready[0], command[1], cancel);
    failed |= close(command[1]) != 0;
    failed |= close(ready[0]) != 0;

    // The enclosing timeout also bounds cleanup if a kernel operation stalls.
    struct pollfd process = { .fd = fd, .events = POLLIN };
    siginfo_t info = {0};
    if (fd < 0 || poll(&process, 1, DEADLINE_MS) != 1 ||
        process.revents != POLLIN || waitid(P_PIDFD, fd, &info, WEXITED)) {
        int status;
        if (fd >= 0)
            close(fd);
        if (waitpid(pid, &status, 0) != pid || !WIFEXITED(status) ||
            WEXITSTATUS(status) != CANCELLED || failed || rc != UNAVAILABLE)
            return FAILED;
        return UNAVAILABLE;
    }
    if (close(fd) || failed || info.si_pid != pid || info.si_code != CLD_EXITED ||
        waitpid(pid, NULL, WNOHANG) != -1 || errno != ECHILD)
        return FAILED;
    if (rc == UNAVAILABLE && (info.si_status == UNAVAILABLE || info.si_status == CANCELLED))
        return UNAVAILABLE;
    if (rc || info.si_status != (cancel ? CANCELLED : 0) ||
        check(original, 'a') || check(stage, cancel ? 'a' : 'A'))
        return FAILED;
    printf("pidfd mode=%s ready=yes reaped=yes exit=%d original=a stage=%c\n",
           cancel ? "cancel_eof" : "write", info.si_status, cancel ? 'a' : 'A');
    return 0;
}

static int independent_fixtures(void)
{
    struct stat a, b;
    return !lstat(original, &a) && !lstat(stage, &b) &&
           S_ISREG(a.st_mode) && S_ISREG(b.st_mode) &&
           a.st_nlink == 1 && b.st_nlink == 1 &&
           a.st_uid == getuid() && b.st_uid == getuid() &&
           a.st_dev == b.st_dev && a.st_ino != b.st_ino &&
           a.st_size == 1 && b.st_size == 1;
}

int main(int argc, char **argv)
{
    (void)argv;
    struct statfs fs;
    if (argc != 1 || getuid() != 65534 || geteuid() != 65534 ||
        prctl(PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) != 1 ||
        prctl(PR_GET_SECCOMP, 0, 0, 0, 0) != SECCOMP_MODE_FILTER ||
        chdir("/probe") || statfs(".", &fs) || fs.f_type != TMPFS_MAGIC) {
        fputs("missing probe precondition\n", stderr);
        return UNAVAILABLE;
    }
    setbuf(stdout, NULL);
    if (signal(SIGPIPE, SIG_IGN) == SIG_ERR || signal(SIGCHLD, SIG_DFL) == SIG_ERR ||
        !independent_fixtures())
        return FAILED;

    int rc = supervise(1);
    if (rc)
        return rc;
    rc = supervise(0);
    if (rc)
        return rc;
    return independent_fixtures() && !ferror(stdout) ? 0 : FAILED;
}
