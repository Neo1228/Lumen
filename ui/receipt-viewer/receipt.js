// A strict subset of hearth-core receipt v1: the exact compact export, not arbitrary JSON.
// Preserve unsigned integers through u64::MAX. Never use the rendered text as hash input.
"use strict";
const Receipt = (() => {
  const limit = 16_384;
  const isHash = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
  const isId = value => typeof value === "string" && /^[0-9a-f]{32}$/.test(value);

  function requireThat(valid) {
    if (!valid) throw new Error("Invalid H-001 export");
  }

  function record(value) {
    return value !== null && typeof value === "object" && !Array.isArray(value);
  }

  function fields(value, order) {
    // Spaces are excluded by the input alphabet. Order is significant for serde_json.
    requireThat(record(value) && Object.keys(value).join(" ") === order);
  }

  function unsigned(value, max = 0xffff_ffff_ffff_ffffn) {
    return typeof value === "bigint" && value >= 0n && value <= max;
  }

  function compact(value) {
    if (typeof value === "bigint") return String(value);
    if (typeof value === "string") return JSON.stringify(value);
    if (Array.isArray(value)) return "[" + value.map(compact).join(",") + "]";
    requireThat(record(value));
    return "{" + Object.entries(value).map(([k, v]) => compact(k) + ":" + compact(v)).join(",") + "}";
  }

  function parse(bytes) {
    requireThat(bytes instanceof Uint8Array && bytes.length > 0 && bytes.length <= limit);
    const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    const text = raw.endsWith("\n") ? raw.slice(0, -1) : raw;
    // v1 exports have no escapes, spaces or brackets inside strings. Bound depth before JSON.parse.
    requireThat(!/[^a-z0-9_.:,"{}\[\]\/-]/.test(text));
    let depth = 0;
    let insideString = false;
    for (const char of text) {
      if (char === '"') insideString = !insideString;
      if (insideString) requireThat(!"[]{}".includes(char));
      if (char === "{" || char === "[") requireThat(++depth <= 5);
      if (char === "}" || char === "]") requireThat(--depth >= 0);
    }
    const receipt = JSON.parse(text, (_key, value, context) => {
      if (typeof value !== "number") return value;
      // Older engines lack context.source. Only exact integers can safely fall back.
      requireThat(Number.isSafeInteger(value) || context?.source !== undefined);
      const source = context?.source ?? String(value);
      requireThat(/^(0|[1-9][0-9]{0,19})$/.test(source));
      const integer = BigInt(source);
      requireThat(unsigned(integer));
      return integer;
    });
    // Duplicate keys, non-canonical number spellings and whitespace cannot survive this round trip.
    requireThat(text === compact(receipt));
    return receipt;
  }

  async function digest(domain, value) {
    const data = new TextEncoder().encode("HEARTH:" + domain + ":1\0" + compact(value));
    const hash = await globalThis.crypto.subtle.digest("SHA-256", data);
    return Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2, "0")).join("");
  }

  function policy(p) {
    fields(p, "schema run_id instance action target bytes content_sha256 policy contract created_at expires_at");
    const i = p.instance;
    fields(i, "id uid root_device root_inode stage_inode witness_inode location_sha256");
    requireThat(p.schema === 1n && p.action === "stage_text" && p.policy === "single-owner/create-only/v1");
    requireThat(p.contract === "nonblank_note_v1" && isId(p.run_id) && isId(i.id));
    requireThat(typeof p.target === "string" && /^[a-z0-9][a-z0-9_-]{0,47}\.txt$/.test(p.target));
    requireThat(unsigned(p.bytes, 65_536n) && p.bytes > 0n && isHash(p.content_sha256));
    requireThat(unsigned(p.created_at) && unsigned(p.expires_at));
    requireThat(p.expires_at > p.created_at && p.expires_at - p.created_at <= 3_600n);
    requireThat(isHash(i.location_sha256) && unsigned(i.uid, 0xffff_ffffn) && unsigned(i.root_device));
    requireThat(unsigned(i.root_inode) && unsigned(i.stage_inode) && unsigned(i.witness_inode));
    requireThat(i.stage_inode !== i.witness_inode);
  }

  function transition(from, entry, p, proposalDigest) {
    const { fact, at, previous } = entry;
    const current = at < p.expires_at;
    if (typeof fact === "string") {
      switch (fact) {
        case "proposed": requireThat(from === null && at === p.created_at); break;
        case "expired": requireThat(!current && ["proposed", "approved", "intent"].includes(from)); break;
        case "conflict": requireThat(from === "intent"); break;
        default: requireThat(false);
      }
      return { state: fact };
    }
    requireThat(record(fact) && Object.keys(fact).length === 1);
    const [[state, value]] = Object.entries(fact);
    switch (state) {
      case "approved":
      case "rejected":
        fields(value, "digest");
        requireThat(current && value.digest === proposalDigest);
        requireThat(from === "proposed" || (state === "rejected" && from === "approved"));
        break;
      case "intent":
        fields(value, "grant_tip");
        requireThat(current && from === "approved" && value.grant_tip === previous);
        break;
      case "verified":
      case "observed_match":
        fields(value, "device inode uid links mode bytes sha256");
        requireThat(from === "intent" && value.device === p.instance.root_device && unsigned(value.inode));
        requireThat(value.uid === p.instance.uid && value.links === 2n && value.mode === 0o600n);
        requireThat(value.bytes === p.bytes && value.sha256 === p.content_sha256);
        break;
      case "refuted":
      case "unknown":
        requireThat(from === "intent");
        requireThat(["digest", "metadata"].includes(value) ||
          (state === "unknown" && ["missing", "inaccessible", "namespace", "sync", "interrupted"].includes(value)));
        return { state, reason: value };
      default: requireThat(false);
    }
    return { state };
  }

  // Audit is internal consistency only. The caller must not infer authorship or current file state.
  async function audit(bytes) {
    const receipt = parse(bytes);
    fields(receipt, "proposal proposal_digest entries");
    const { proposal: p, entries, proposal_digest: proposalDigest } = receipt;
    policy(p);
    requireThat(Array.isArray(entries) && entries.length >= 1 && entries.length <= 4);
    requireThat(await digest("proposal", p) === proposalDigest);
    let previous = proposalDigest;
    let last = p.created_at;
    let state = null;
    const events = [];
    for (const entry of entries) {
      fields(entry, "seq at previous fact hash");
      requireThat(entry.seq === BigInt(events.length + 1) && unsigned(entry.at) && entry.at >= last);
      requireThat(entry.previous === previous && isHash(entry.hash));
      const event = transition(state, entry, p, proposalDigest);
      requireThat(await digest("entry", [entry.seq, entry.at, previous, entry.fact]) === entry.hash);
      events.push({ ...event, at: entry.at, hash: entry.hash });
      state = event.state;
      previous = entry.hash;
      last = entry.at;
    }
    // Do not pass the store identifier, uid, device, inode or path fingerprint to the renderer.
    return {
      target: p.target, runId: p.run_id, size: p.bytes, expiresAt: p.expires_at,
      contentHash: p.content_sha256, proposalDigest, events, tip: previous,
    };
  }

  return Object.freeze({ limit, audit, isHash });
})();
if (typeof module !== "undefined") module.exports = Receipt;
