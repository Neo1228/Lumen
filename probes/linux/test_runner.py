"""Negative preflight controls. No real daemon, kernel or container in these tests."""

import hashlib
import os
import platform
import shutil
import socket
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
DARWIN_ARM = platform.system() == "Darwin" and platform.machine() == "arm64"


class Preflight(unittest.TestCase):
    def setUp(self):
        scratch = HERE.parents[1] / ".local"
        scratch.mkdir(exist_ok=True, mode=0o700)
        tmp = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.env = {"HOME": str(self.home), "PATH": f"{self.home}:/usr/bin:/bin"}
        for name in ("run.sh", "probe.c"):
            shutil.copyfile(HERE / name, self.home / name)
        # Never fall through to a real Docker binary. Any attempt to run fails.
        self.helper("docker", "echo unexpected >> calls; exit 99")

    def helper(self, name, body):
        program = self.home / name
        program.write_text("#!/bin/sh\nset -eu\n" + body + "\n", encoding="ascii")
        program.chmod(0o700)

    def reject(self, expected, calls=(), args=()):
        result = subprocess.run(
            ["/bin/sh", "./run.sh", *args],
            cwd=self.home,
            env=self.env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=5,
            check=False,
        )
        self.assertEqual(result.returncode, expected, result.stderr)
        trace = self.home / "calls"
        self.assertEqual(
            trace.read_text().splitlines() if trace.exists() else [],
            list(calls),
            result.stderr,
        )

    def test_source_pin(self):
        source = (HERE / "probe.c").read_bytes()
        self.assertLessEqual(len(source), 65536)
        self.assertIn(
            f"source_sha={hashlib.sha256(source).hexdigest()}\n",
            (HERE / "run.sh").read_text(),
        )

    def test_argument(self):
        self.reject(64, args=("unexpected",))

    def test_unsupported_host(self):
        self.helper("uname", 'echo "Darwin x86_64"')
        self.reject(77)

    @unittest.skipUnless(DARWIN_ARM, "requires the supported host")
    def test_source_change(self):
        (self.home / "probe.c").write_bytes(b"changed")
        self.reject(66)

    @unittest.skipUnless(DARWIN_ARM, "requires the supported host")
    def test_oversized_source(self):
        (self.home / "probe.c").write_bytes(b"x" * 65537)
        self.reject(66)

    @unittest.skipUnless(DARWIN_ARM, "requires the supported host")
    def test_missing_home(self):
        del self.env["HOME"]
        self.reject(77)

    @unittest.skipUnless(DARWIN_ARM, "requires the supported host")
    def test_source_link(self):
        (self.home / "probe.c").rename(self.home / "original.c")
        (self.home / "probe.c").symlink_to("original.c")
        self.reject(66)

    @unittest.skipUnless(DARWIN_ARM, "requires the supported host")
    def test_missing_socket(self):
        self.reject(77)

    @unittest.skipUnless(DARWIN_ARM, "requires the supported host")
    def test_daemon_rejections(self):
        # AF_UNIX bind creates only a private file. No listen, connect, or send.
        (self.home / ".colima/default").mkdir(parents=True)
        start = Path.cwd()
        with socket.socket(socket.AF_UNIX) as marker:
            try:
                os.chdir(self.home)  # sockaddr_un limits the length of the path.
                marker.bind(".colima/default/docker.sock")
            finally:
                os.chdir(start)
            # The script must use only the explicit socket and a clean CLI environment.
            self.env.update(
                DOCKER_CONTEXT="discard",
                DOCKER_CONFIG="discard",
                DOCKER_HOST="discard",
                HTTP_PROXY="discard",
            )
            self.helper(
                "docker",
                """
[ "$1" = --config ] && [ "$2" = /var/empty ] && [ "$3" = --host ] &&
  [ "$4" = "unix://$PWD/.colima/default/docker.sock" ] &&
  [ "$HOME" = /var/empty ] || exit 99
[ -z "${DOCKER_CONTEXT-}${DOCKER_CONFIG-}${DOCKER_HOST-}${HTTP_PROXY-}" ] || exit 99
echo "$5" >> calls
case "$(cat scenario):$5" in
  offline:version|missing:image) exit 1 ;;
  guest:version|image:image) echo linux/amd64 ;;
  missing:version|image:version) echo linux/arm64 ;;
  *) exit 99 ;;
esac""",
            )
            for scenario, calls in (
                ("offline", ["version"]),
                ("guest", ["version"]),
                ("missing", ["version", "image"]),
                ("image", ["version", "image"]),
            ):
                with self.subTest(scenario=scenario):
                    (self.home / "scenario").write_text(scenario)
                    (self.home / "calls").write_bytes(b"")
                    self.reject(77, calls=calls)


if __name__ == "__main__":
    unittest.main()
