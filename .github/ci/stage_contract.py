"""Black-box checks for the StageText v1 CLI. No network, credentials or user data."""

import json
import os
import subprocess
import tempfile
import unittest
from hashlib import sha256
from pathlib import Path

HEARTH = Path("target/debug/hearth").resolve(strict=True)
NOTE = "첫 안\t검토\n".encode()
TARGET = "memo.txt"


def encode(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


class StageContract(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="hearth-contract-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.store = self.root / "store"
        self.stage = self.store / "stage"
        self.dest = self.stage / TARGET
        self.witness = self.store / "witness"
        self.cli("init", "store")

    def cli(self, *args, data=b"", code=0):
        result = subprocess.run(
            [HEARTH, *args],
            cwd=self.root,
            env={"LANG": "C"},
            input=data,
            capture_output=True,
            timeout=10,
            check=False,
        )
        self.assertEqual(result.returncode, code, args[0])
        self.assertNotIn(b"\x1b", result.stderr)
        self.assertNotIn(NOTE, result.stderr)
        if code in (0, 4):
            self.assertFalse(result.stderr)
            return json.loads(result.stdout)
        if result.stdout:
            # A name conflict returns a receipt, not an argument error.
            self.assertEqual((args[0], code), ("apply", 3))
            record = json.loads(result.stdout)
            self.assertEqual(record["state"], "conflict")
            return record
        self.assertTrue(result.stderr)
        return None

    def propose(self):
        p = self.cli("propose", "store", TARGET, data=NOTE)
        self.key = p["run_id"]
        self.digest = p["proposal_digest"]
        self.pin = self.witness / self.key

    def approve(self):
        self.propose()
        self.cli("approve", "store", self.key, self.digest)

    def publish(self):
        self.approve()
        applied = self.cli("apply", "store", self.key)
        self.assertEqual(applied["state"], "verified")
        self.tip = applied["tip"]
        self.receipt = self.cli("export", "store", self.key)

    def empty(self):
        self.assertEqual(list(self.stage.iterdir()), [])
        self.assertEqual(list(self.witness.iterdir()), [])

    def refused(self, body=NOTE, name=TARGET, ttl="900"):
        self.cli("propose", "store", name, "--ttl", ttl, data=body, code=2)
        self.assertEqual(self.cli("list", "store"), [])
        self.empty()

    def unchanged(self, state):
        self.assertEqual(self.cli("show", "store", self.key)["state"], state)
        self.empty()

    def check_live(self, verdict, reason):
        now = self.cli("verify", "store", self.key, code=4)
        self.assertEqual(
            (now["state"], now["verdict"], now["reason"]), ("verified", verdict, reason)
        )
        self.assertEqual(self.cli("export", "store", self.key), self.receipt)
        self.assertEqual(
            self.cli("check", self.tip, data=encode(self.receipt))["scope"],
            "metadata_only",
        )

    def invalid_receipt(self):
        self.cli("check", self.tip, data=encode(self.receipt), code=2)

    def test_P01_invalid_utf8(self):
        self.refused(b"\xff")

    def test_P02_only_whitespace(self):
        self.refused("\u3000\t\n".encode())

    def test_P03_multibyte_over_limit(self):
        self.refused(b"a" * 65534 + "한".encode())

    def test_P04_nul(self):
        self.refused(NOTE + b"\0")

    def test_P05_direction_control(self):
        self.refused(NOTE + "\u2066".encode())

    def test_P06_terminal_control(self):
        self.refused(NOTE + b"\x1b")

    def test_P07_nested_name(self):
        self.refused(name="child/memo.txt")

    def test_P08_long_stem(self):
        self.refused(name="a" * 49 + ".txt")

    def test_P09_zero_lifetime(self):
        self.refused(ttl="0")

    def test_P10_excessive_lifetime(self):
        self.refused(ttl="3601")

    def test_A01_no_approval(self):
        self.propose()
        self.cli("apply", "store", self.key, code=3)
        self.unchanged("proposed")

    def test_A02_other_proposal_same_content(self):
        self.propose()
        other = self.cli("propose", "store", TARGET, data=NOTE)
        self.assertNotEqual(self.digest, other["proposal_digest"])
        self.cli("approve", "store", self.key, other["proposal_digest"], code=3)
        self.unchanged("proposed")

    def test_A03_approval_for_another_store(self):
        self.propose()
        self.cli("init", "second")
        self.cli("approve", "second", self.key, self.digest, code=3)
        self.assertEqual(self.cli("list", "second"), [])
        self.unchanged("proposed")

    def test_A04_duplicate_approval(self):
        self.approve()
        self.cli("approve", "store", self.key, self.digest, code=3)
        self.unchanged("approved")

    def test_A05_withdrawal_with_wrong_digest(self):
        self.approve()
        self.cli("reject", "store", self.key, "wrong", code=3)
        self.unchanged("approved")

    def test_A06_withdraw_then_apply(self):
        self.approve()
        self.cli("reject", "store", self.key, self.digest)
        self.cli("apply", "store", self.key, code=3)
        self.unchanged("rejected")

    def test_A07_reapprove_rejected(self):
        self.propose()
        self.cli("reject", "store", self.key, self.digest)
        self.cli("approve", "store", self.key, self.digest, code=3)
        self.unchanged("rejected")

    def test_A08_recovery_without_intent(self):
        self.approve()
        self.cli("recover", "store", self.key, code=3)
        self.unchanged("approved")

    def test_A09_duplicate_after_publish(self):
        self.publish()
        self.cli("apply", "store", self.key, code=3)
        self.assertEqual(self.cli("export", "store", self.key), self.receipt)
        self.assertEqual(self.dest.read_bytes(), NOTE)

    def test_A10_withdrawal_after_publish(self):
        self.publish()
        self.cli("reject", "store", self.key, self.digest, code=3)
        self.assertEqual(self.cli("export", "store", self.key), self.receipt)
        self.assertEqual(self.dest.read_bytes(), NOTE)

    def test_F01_same_content_collision(self):
        self.approve()
        self.dest.write_bytes(NOTE)
        before = self.dest.stat()
        self.assertEqual(
            self.cli("apply", "store", self.key, code=3)["state"], "conflict"
        )
        self.assertTrue(os.path.samestat(before, self.dest.stat()))
        self.assertFalse(self.pin.samefile(self.dest))
        self.assertEqual(self.dest.read_bytes(), NOTE)

    def test_F02_existing_directory(self):
        self.approve()
        self.dest.mkdir()
        self.assertEqual(
            self.cli("apply", "store", self.key, code=3)["state"], "conflict"
        )
        self.assertTrue(self.dest.is_dir())

    def test_F03_store_move(self):
        self.approve()
        self.store.rename(self.root / "moved")
        self.cli("apply", "moved", self.key, code=3)
        self.assertEqual(list((self.root / "moved/stage").iterdir()), [])

    def test_F04_stage_identity_change(self):
        self.approve()
        self.stage.rename(self.root / "previous")
        self.stage.mkdir(mode=0o700)
        self.cli("apply", "store", self.key, code=3)
        self.empty()
        self.assertEqual(list((self.root / "previous").iterdir()), [])

    def test_F05_same_length_content_change(self):
        self.publish()
        self.dest.write_bytes("둘 안\t검토\n".encode())
        self.check_live("refuted", "digest")

    def test_F06_mode_change(self):
        self.publish()
        self.dest.chmod(0o400)
        self.check_live("refuted", "metadata")

    def test_F07_extra_link(self):
        self.publish()
        os.link(self.dest, self.root / "third")
        self.check_live("refuted", "metadata")

    def test_F08_missing_witness(self):
        self.publish()
        self.pin.rename(self.root / "displaced")
        self.check_live("unverified", "missing")

    def test_F09_missing_destination(self):
        self.publish()
        self.dest.rename(self.root / "displaced")
        self.check_live("unverified", "missing")
        self.assertFalse(self.dest.exists())

    def test_F10_unrelated_destination_with_same_content(self):
        self.publish()
        self.dest.rename(self.root / "original")
        self.dest.write_bytes(NOTE)
        self.check_live("unverified", "namespace")

    def test_E01_valid_prefix_wrong_tip(self):
        self.publish()
        self.receipt["entries"].pop()
        self.invalid_receipt()

    def test_E02_reordered_entries(self):
        self.publish()
        history = self.receipt["entries"]
        history[1], history[2] = history[2], history[1]
        self.invalid_receipt()

    def test_E03_duplicate_entry(self):
        self.publish()
        self.receipt["entries"][2] = self.receipt["entries"][1]
        self.invalid_receipt()

    def test_E04_extra_property(self):
        self.publish()
        self.receipt["proposal"]["outside"] = True
        self.invalid_receipt()

    def test_E05_changed_policy(self):
        self.publish()
        self.receipt["proposal"]["policy"] = "unsupported"
        self.invalid_receipt()

    def test_E06_changed_target(self):
        self.publish()
        self.receipt["proposal"]["target"] = "next.txt"
        self.invalid_receipt()

    def test_E07_changed_expiry(self):
        self.publish()
        self.receipt["proposal"]["expires_at"] -= 1
        self.invalid_receipt()

    def test_E08_changed_observation(self):
        self.publish()
        self.receipt["entries"][-1]["fact"]["verified"]["links"] = 1
        self.invalid_receipt()

    def test_E09_valid_json_over_limit(self):
        self.publish()
        data = encode(self.receipt).ljust(16385)
        self.cli("check", self.tip, data=data, code=2)

    def test_E10_wrong_external_pin(self):
        self.publish()
        self.cli("check", self.digest, data=encode(self.receipt), code=2)

    def test_C01_policy_upper_limits(self):
        data = b"a" * 65533 + "한".encode()
        p = self.cli("propose", "store", "a" * 48 + ".txt", "--ttl", "3600", data=data)
        self.assertEqual(p["content"].encode(), data)
        self.assertEqual(p["proposal"]["bytes"], 65536)
        self.empty()

    def test_C02_observation_and_privacy(self):
        self.publish()
        self.assertEqual(self.dest.read_bytes(), NOTE)
        self.assertTrue(self.dest.samefile(self.pin))
        self.assertEqual(self.dest.stat().st_nlink, 2)
        self.assertEqual(self.cli("verify", "store", self.key)["verdict"], "verified")
        self.assertNotIn("content", self.receipt)
        self.assertNotIn("첫 안".encode(), encode(self.receipt))
        (summary,) = self.cli("list", "store")
        self.assertEqual(set(summary), {"run_id", "state", "created_at", "expires_at"})

    def test_C03_independent_v1_commitments(self):
        # The wire order comes from Rust. Only these bounded ASCII metadata fields
        # are in scope; this is not a general canonical JSON implementation.
        self.publish()
        proposal = self.receipt["proposal"]
        self.assertEqual(proposal["content_sha256"], sha256(NOTE).hexdigest())
        previous = sha256(b"HEARTH:proposal:1\0" + encode(proposal)).hexdigest()
        self.assertEqual(previous, self.digest)
        self.assertEqual(len(self.receipt["entries"]), 4)
        for n, row in enumerate(self.receipt["entries"], 1):
            self.assertEqual((row["seq"], row["previous"]), (n, previous))
            data = encode([n, row["at"], previous, row["fact"]])
            previous = sha256(b"HEARTH:entry:1\0" + data).hexdigest()
            self.assertEqual(previous, row["hash"])
        self.assertEqual(previous, self.tip)
        check = self.cli("check", self.tip, data=encode(self.receipt))
        self.assertEqual(
            (check["chain_valid"], check["scope"]), (True, "metadata_only")
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
