// Linux AArch64 conformance check only. No command, file or policy arguments.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/landlock.h>
#include <linux/magic.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#if !defined(__linux__) || !defined(__aarch64__)
#error "The pinned probe is for Linux AArch64 only"
#endif

enum { FAILED = 1, UNAVAILABLE = 77 };
static const char allowed[] = "permit/item";
static const char denied[] = "deny/item";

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

// Every access is a new open. Neither worker inherits an open fixture.
static int put(const char *path, char marker, int create)
{
    int flags = O_WRONLY | O_CLOEXEC | O_NOFOLLOW;
    int fd = open(path, flags | (create ? O_CREAT | O_EXCL : 0), 0600);
    if (fd < 0)
        return error_at("fixture.write_open", FAILED);
    ssize_t n = write(fd, &marker, 1);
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
    int fd = open(denied, mode | O_CLOEXEC | O_NOFOLLOW);
    if (fd >= 0) {
        close(fd);
        fputs("landlock unexpected success\n", stderr);
        return FAILED;
    }
    return errno == EACCES ? 0 : error_at("landlock unexpected denial", FAILED);
}

static int landlock_case(void)
{
    if (put(allowed, 'a', 0) || put(denied, 'b', 0) ||
        check(allowed, 'a') || check(denied, 'b'))
        return FAILED;
    puts("landlock before permit=rw deny=rw");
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

    if (put(allowed, 'A', 0) || check(allowed, 'A') ||
        expect_denied(O_RDONLY) || expect_denied(O_WRONLY))
        return FAILED;
    puts("landlock after permit=rw deny.read_open=EACCES deny.write_open=EACCES");
    return 0;
}

static int seccomp_case(void)
{
    if (syscall(SYS_getpid) <= 0 || syscall(SYS_getppid) <= 0)
        return FAILED;
    puts("seccomp before getpid=ok getppid=ok");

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
    if (syscall(SYS_getpid) <= 0 || syscall(SYS_getppid) != -1 || errno != EPERM)
        return FAILED;
    puts("seccomp after getpid=ok getppid=EPERM");
    return 0;
}

static int child(int (*run_case)(void))
{
    pid_t pid = fork();
    if (pid == -1)
        return error_at("fork", FAILED);
    if (pid == 0)
        _exit(run_case());
    int status;
    if (waitpid(pid, &status, 0) != pid || !WIFEXITED(status))
        return FAILED;
    return WEXITSTATUS(status);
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
    umask(0077);
    if (mkdir("permit", 0700) || mkdir("deny", 0700) ||
        put(allowed, 'a', 1) || put(denied, 'b', 1))
        return FAILED;

    int ll = child(landlock_case);
    int sc = child(seccomp_case);
    int mismatch = check(allowed, ll == 0 ? 'A' : 'a') || check(denied, 'b');
    printf("parent landlock=%d seccomp=%d fixture_mismatch=%d\n", ll, sc, mismatch);
    if (mismatch || (ll && ll != UNAVAILABLE) || (sc && sc != UNAVAILABLE))
        return FAILED;
    return ll || sc ? UNAVAILABLE : 0;
}
