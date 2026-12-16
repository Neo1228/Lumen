"use strict";
(() => {
  const get = id => document.getElementById(id);
  const set = (id, value) => { get(id).textContent = value; };
  const labels = {
    proposed: ["제안", "기록에 승인이나 반영 결과가 없습니다."],
    approved: ["승인", "한 번만 반영하도록 승인한 기록입니다. 파일 생성 여부는 알 수 없습니다."],
    rejected: ["거부", "제안 거부를 기록했습니다. 보관함에서 기록을 지웠다는 뜻은 아닙니다."],
    expired: ["기한 만료", "제안의 유효 기간이 끝났습니다. 기존 기록은 남습니다."],
    intent: ["승인 사용", "승인을 사용했지만 결과 기록이 없습니다. 다시 반영하지 말고 보관함에서 결과부터 확인하세요."],
    verified: ["반영 직후 일치", "반영 직후 파일을 다시 읽어 제안과 대조한 기록입니다. 메모 내용의 사실 여부는 검사하지 않습니다."],
    observed_match: ["복구 시점 일치", "복구할 때 제안과 일치하는 파일을 관측했습니다. 누가 만들었는지는 알 수 없습니다."],
    conflict: ["대상 충돌", "기존 대상과 충돌한 기록입니다. 새 파일을 만들었다는 근거는 없습니다."],
    unknown: ["결과 미확정", "결과를 확인할 근거가 부족합니다. 다시 반영하기 전에 보관함을 확인하세요."],
    refuted: ["불일치", "당시 관측한 파일이 제안과 일치하지 않았습니다."],
  };
  const reasons = {
    missing: "파일 없음", inaccessible: "접근 불가", namespace: "경로 확인 불가",
    metadata: "파일 속성 불일치", digest: "본문 해시 불일치", sync: "동기화 문제", interrupted: "작업 중단",
  };
  const pin = get("pin");
  let generation = 0;
  let tip = null;

  function utc(seconds) {
    if (seconds > 8_640_000_000_000n) return seconds + "초 (Unix)";
    return new Date(Number(seconds) * 1000).toISOString().replace("T", " ").replace(".000Z", " UTC");
  }

  function node(tag, text) {
    const el = document.createElement(tag);
    if (text !== undefined) el.textContent = text;
    return el;
  }

  function row(event, index) {
    const item = node("li");
    const details = node("details");
    const summary = node("summary");
    const number = node("span", String(index + 1).padStart(2, "0"));
    number.className = "step";
    const title = node("span", labels[event.state][0]);
    title.append(node("code", event.state));
    summary.append(number, title, node("span", utc(event.at)));
    const hash = node("code", event.hash);
    hash.className = "hash";
    details.append(summary, node("p", labels[event.state][1]), node("strong", "기록 해시"), hash);
    item.append(details);
    return item;
  }

  function guidance(state) {
    const message = get("guidance");
    message.textContent = "이 화면은 보관함에 접근하지 않습니다. ";
    if (state === "verified" || state === "observed_match") {
      message.append("현재 파일은 ", node("code", "hearth verify STORE ID"), "로 따로 확인하세요.");
    } else if (state === "refuted" || state === "unknown") {
      message.append(node("code", "hearth verify"), "도 기존 사유만 표시합니다. 원본과 기록을 보존하세요.");
    } else {
      message.append("보관함의 최신 기록은 ", node("code", "hearth show STORE ID"), "로 확인하세요. 메모 본문이 표시됩니다.");
    }
  }

  function display(receipt) {
    const { events } = receipt;
    const last = events.at(-1);
    const [title, meaning] = labels[last.state];
    guidance(last.state);
    get("summary").dataset.state = last.state;
    set("trust", "끝값 미대조");
    set("target", receipt.target);
    set("size", receipt.size + "바이트");
    set("period", utc(events[0].at) + (events.length > 1 ? " ~ " + utc(last.at) : ""));
    set("last", title);
    set("state", last.state);
    set("meaning", meaning + (last.reason ? " 사유: " + reasons[last.reason] : ""));
    set("count", events.length + "건 · 항목별 해시 보기");
    get("events").replaceChildren(...events.map(row));
    set("expires", utc(receipt.expiresAt));
    set("run", receipt.runId);
    set("proposal", receipt.proposalDigest);
    set("content", receipt.contentHash);
    tip = receipt.tip;
    get("welcome").hidden = true;
    get("review").hidden = false;
    get("controls").hidden = false;
    set("status", events.length + "건을 읽었습니다. 현재 보관함은 미확인 상태입니다.");
    get("target").focus();
  }

  function clear() {
    generation++;
    tip = null;
    pin.value = "";
    pin.removeAttribute("aria-invalid");
    get("file").value = "";
    get("events").replaceChildren();
    get("metadata").open = false;
    get("trust").removeAttribute("data-kind");
    get("summary").removeAttribute("data-state");
    get("review").hidden = true;
    get("controls").hidden = true;
    get("welcome").hidden = false;
    get("warning").hidden = true;
    get("result").removeAttribute("data-kind");
    for (const id of ["status", "warning", "result", "run", "proposal", "content", "target", "size",
      "period", "trust", "count", "expires", "state", "guidance", "meaning", "last"]) set(id, "");
  }

  function warn(message) {
    get("warning").hidden = false;
    set("warning", message);
    get("open").focus();
  }

  async function load(file) {
    clear();
    const ticket = generation;
    if (!file || file.size < 1 || file.size > Receipt.limit) {
      warn("빈 파일이 아닌 16 KiB 이하의 증거 파일 한 개를 선택하세요.");
      return;
    }
    set("status", "기록을 읽고 있습니다.");
    try {
      const data = new Uint8Array(await file.slice(0, Receipt.limit + 1).arrayBuffer());
      if (ticket !== generation) return;
      if (data.length !== file.size) throw new Error("Changed input");
      const receipt = await Receipt.audit(data);
      if (ticket === generation) display(receipt);
    } catch {
      if (ticket !== generation) return;
      clear();
      warn("파일을 읽거나 기록을 대조하지 못했습니다. 편집하지 않은 H-001 내보내기 파일인지 확인하세요.");
    }
  }

  function compare() {
    if (!tip) return;
    const valid = Receipt.isHash(pin.value);
    const matches = valid && tip === pin.value;
    pin.setAttribute("aria-invalid", String(!valid));
    get("result").dataset.kind = matches ? "match" : "alert";
    get("trust").dataset.kind = matches ? "match" : "alert";
    set("trust", !valid ? "끝값 미대조" : matches ? "입력한 끝값과 일치" : "끝값 불일치");
    set("result", !valid ? "공백 없이 소문자 16진수 64자를 입력하세요." :
      matches ? "입력한 끝값과 일치합니다. 서명이나 현재 파일 상태를 증명하지는 않습니다." :
        "입력한 끝값과 다릅니다. 이 기록을 근거로 삼지 말고 출처와 시점을 확인하세요.");
    if (!valid) pin.focus();
  }

  if (window.self !== window.top || location.protocol !== "file:" ||
      typeof Receipt === "undefined" || !window.crypto?.subtle) {
    warn("로컬 파일로 열 수 있고 SHA-256을 지원하는 브라우저에서 index.html을 직접 열어 주세요.");
    return;
  }
  get("open").disabled = false;
  for (const id of ["open", "replace"]) get(id).addEventListener("click", () => get("file").click());
  get("file").addEventListener("change", event => load(event.target.files[0]));
  get("close").addEventListener("click", () => { clear(); get("open").focus(); });
  get("check").addEventListener("click", compare);
  pin.addEventListener("input", () => {
    set("result", "");
    set("trust", "끝값 미대조");
    get("trust").removeAttribute("data-kind");
    pin.removeAttribute("aria-invalid");
    get("result").removeAttribute("data-kind");
  });
  window.addEventListener("keydown", event => {
    if (event.key === "Escape" && !event.isComposing) get("close").click();
  });
  for (const type of ["dragover", "drop"]) window.addEventListener(type, event => event.preventDefault());
  window.addEventListener("pagehide", clear);
})();
