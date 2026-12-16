"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { createHash } = require("node:crypto");
const Receipt = require("../receipt.js");
const { scratch, run, exportNote } = require("./fixture.cjs");

test("actual CLI exports and an independently retained apply tip", async () => {
  const cli = exportNote(scratch());
  for (const expected of ["proposed", "approved", "verified"]) {
    const view = await Receipt.audit(cli[expected]);
    assert.equal(view.events.at(-1).state, expected);
    assert.equal(view.target, "handoff.txt");
    assert.deepEqual(Object.keys(view).sort(),
      ["contentHash", "events", "expiresAt", "proposalDigest", "runId", "size", "target", "tip"]);
    if (expected === "verified") {
      assert.equal(view.tip, cli.pin);
      assert.notEqual(view.tip, cli.earlier);
    }
  }
});

// A second serializer for test vectors. Rust's checker decides whether every chain is valid.
function hash(kind, value) {
  return createHash("sha256").update("HEARTH:" + kind + ":1\0").update(JSON.stringify(value)).digest("hex");
}
const observation = { device: 2, inode: 6, uid: 1, links: 2, mode: 384, bytes: 1, sha256: "b".repeat(64) };
const max = JSON.rawJSON("18446744073709551615");

function makeExport(states, edit = () => {}, mutateEntry = () => {}) {
  const p = {
    schema: 1, run_id: "a".repeat(32),
    instance: { id: "f".repeat(32), uid: 1, root_device: 2, root_inode: max, stage_inode: 4,
      witness_inode: 5, location_sha256: "c".repeat(64) },
    action: "stage_text", target: "a.txt", bytes: 1, content_sha256: observation.sha256,
    policy: "single-owner/create-only/v1", contract: "nonblank_note_v1", created_at: 100, expires_at: 120,
  };
  edit(p);
  const digest = hash("proposal", p);
  let previous = digest;
  const entries = states.map((state, index) => {
    let fact = state;
    if (state === "approved" || state === "rejected") fact = { [state]: { digest } };
    if (state === "intent") fact = { intent: { grant_tip: previous } };
    if (state === "verified" || state === "observed_match") fact = { [state]: { ...observation } };
    const entry = { seq: index + 1, at: state === "expired" ? 120 : 100 + index, previous, fact };
    mutateEntry(entry);
    entry.hash = hash("entry", [entry.seq, entry.at, entry.previous, entry.fact]);
    previous = entry.hash;
    return entry;
  });
  return { bytes: Buffer.from(JSON.stringify({ proposal: p, proposal_digest: digest, entries })), tip: previous };
}
const approved = ["proposed", "approved"];
const intent = [...approved, "intent"];
const done = [...intent, "verified"];

test("Rust agrees on legal v1 paths, reasons, u64 integers and deadline boundaries", async () => {
  const cases = [
    ["proposed"], approved, intent, done, ["proposed", "rejected"], [...approved, "rejected"],
    ["proposed", "expired"], [...approved, "expired"], [...intent, "expired"],
    [...intent, "observed_match"], [...intent, "conflict"],
    ...["digest", "metadata"].map(refuted => [...intent, { refuted }]),
    ...["missing", "inaccessible", "namespace", "metadata", "digest", "sync", "interrupted"]
      .map(unknown => [...intent, { unknown }]),
  ];
  for (const states of cases) {
    const { bytes, tip } = makeExport(states);
    const view = await Receipt.audit(bytes);
    const rust = JSON.parse(run(["check", tip], bytes));
    assert.equal(view.tip, rust.tip);
    assert.equal(view.events.at(-1).state, rust.state);
  }
  const { bytes, tip } = makeExport(done, undefined, e => { if (e.seq === 4) e.at = max; });
  assert.equal((await Receipt.audit(bytes)).events.at(-1).at, 18_446_744_073_709_551_615n);
  assert.equal(JSON.parse(run(["check", tip], bytes)).state, "verified");
});

test("a consistent hash chain cannot override policy, timing, binding or observation", async () => {
  const bad = [
    makeExport([]), makeExport(["approved"]), makeExport(["proposed", "intent"]),
    makeExport([...approved, "verified"]), makeExport([...approved, "approved"]),
    makeExport([...done, "expired"]), makeExport([...intent, { refuted: "sync" }]),
    makeExport([...intent, { unknown: "new_reason" }]), makeExport([...intent, "success"]),
    ...[
      p => { p.schema = 2; }, p => { p.target = "../a.txt"; }, p => { p.target = "<b>.txt"; },
      p => { p.bytes = 0; }, p => { p.bytes = 65_537; }, p => { p.policy = "any"; },
      p => { p.contract = "new"; }, p => { p.instance.uid = 4_294_967_296; },
      p => { p.instance.stage_inode = 5; }, p => { p.expires_at = p.created_at; },
      p => { p.expires_at = 3701; }, p => { p.action = "write"; }, p => { p.other = 1; },
      p => { p.instance.root_inode = JSON.rawJSON("18446744073709551616"); },
    ].map(edit => makeExport(["proposed"], edit)),
    makeExport(["proposed", "expired"], undefined, e => { if (e.seq === 2) e.at = 119; }),
    ...[
      e => { e.seq++; }, e => { e.previous = "1".repeat(64); },
      e => { if (e.seq === 1) e.at++; }, e => { if (e.seq === 2) e.at = 120; },
      e => { if (e.seq === 3) e.at = 100; }, e => { if (e.seq === 3) e.at = 120; },
      e => { if (e.seq === 2) e.fact.approved.digest = "1".repeat(64); },
      e => { if (e.seq === 3) e.fact.intent.grant_tip = "1".repeat(64); },
      ...Object.keys(observation).map(key => e => {
        if (e.seq === 4) e.fact.verified[key] = key === "sha256" ? "a".repeat(64) :
          key === "inode" ? -1 : observation[key] + 1;
      }),
    ].map(mutate => makeExport(done, undefined, mutate)),
  ];
  for (const { bytes, tip } of bad) {
    run(["check", tip], bytes, 2);
    await assert.rejects(Receipt.audit(bytes));
  }
});

test("corrupt bytes, duplicate fields, large/deep input, unsupported representations", async () => {
  const { bytes } = makeExport(done);
  const raw = bytes.toString();
  for (const invalid of [
    Buffer.alloc(0), Buffer.alloc(Receipt.limit + 1, 65), Buffer.of(255), Buffer.from("[".repeat(3000)),
    Buffer.from(raw.replace("a.txt", "b.txt")), Buffer.from(raw.replace('"schema":1', '"schema":1,"schema":1')),
    Buffer.from(raw.replace('"schema":1', '"schema":1e0')), Buffer.from(raw.replace("a.txt", "a\\u002etxt")),
    Buffer.from(raw.replace('"bytes":1', '"bytes":"1"')), Buffer.from(raw.replace('{"proposal":', '{"__proto__":{},"proposal":')),
    Buffer.from(raw.replace("proposal", "proposal ")), Buffer.from(raw + "\n\n"), Buffer.from(raw.slice(1)),
  ]) await assert.rejects(Receipt.audit(invalid));
  assert(Receipt.isHash("a".repeat(64)));
  for (const bad of ["A".repeat(64), "a".repeat(65), "a".repeat(64) + "\n", "a".repeat(63), 4]) {
    assert(!Receipt.isHash(bad));
  }
});
