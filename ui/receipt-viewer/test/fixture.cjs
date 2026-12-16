// Local-only synthetic note. Keep the receipt and the apply response separate.
"use strict";
const { spawnSync } = require("node:child_process");
const { mkdirSync, mkdtempSync, lstatSync } = require("node:fs");
const { join, resolve } = require("node:path");
const assert = require("node:assert/strict");

const root = resolve(__dirname, "../../..");
const cli = process.env.HEARTH_BIN || join(root, "target/debug/hearth");

function scratch() {
  const local = join(root, ".local");
  mkdirSync(local, { recursive: true, mode: 0o700 });
  assert(lstatSync(local).isDirectory(), "Use a real private .local directory");
  return mkdtempSync(join(local, "viewer-"));
}

function run(args, input = "", expected = 0) {
  const result = spawnSync(cli, args, { input, timeout: 10_000 });
  assert.ifError(result.error);
  assert.equal(result.status, expected, "hearth " + args[0] + ": unexpected exit code");
  return result.stdout;
}

function exportNote(dir, withPauses = false) {
  const store = join(dir, "store");
  const pause = seconds => {
    if (withPauses) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, seconds * 1000);
  };
  run(["init", store]);
  const proposal = JSON.parse(run(["propose", store, "handoff.txt", "--ttl", "900"],
    "인계 메모: 재현 성공, 원인은 아직 확인하지 못했습니다.\n"));
  const id = proposal.proposal.run_id;
  const take = () => run(["export", store, id]);
  const proposed = take();
  pause(2);
  const approval = JSON.parse(run(["approve", store, id, proposal.proposal_digest]));
  const approved = take();
  pause(3);
  const result = JSON.parse(run(["apply", store, id]));
  const verified = take();
  assert.equal(JSON.parse(run(["verify", store, id])).verdict, "verified");
  assert.equal(JSON.parse(run(["check", result.tip], verified)).state, "verified");
  run(["check", approval.tip], verified, 2);
  return { proposed, approved, verified, pin: result.tip, earlier: approval.tip };
}

module.exports = { scratch, run, exportNote };
