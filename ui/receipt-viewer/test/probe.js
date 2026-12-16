// Loaded only by browser.cjs into the isolated copy, with real CLI exports in fixture.
"use strict";
(async () => {
  // Let the browser finish async File/WebCrypto tasks before the virtual clock goes idle.
  const keepAlive = setInterval(() => {}, 5);
  const page = document.documentElement;
  const get = id => document.getElementById(id);
  const expect = (condition, name) => { if (!condition) throw new Error(name); };
  function choose(contents) {
    const data = new DataTransfer();
    data.items.add(new File([contents], "export.json", { type: "application/json" }));
    get("file").files = data.files;
    get("file").dispatchEvent(new Event("change", { bubbles: true }));
  }
  function untilVisible(id) {
    return new Promise(resolve => {
      if (!get(id).hidden) return resolve();
      const observer = new MutationObserver(() => {
        if (!get(id).hidden) { observer.disconnect(); resolve(); }
      });
      observer.observe(get(id), { attributes: true, attributeFilter: ["hidden"] });
    });
  }
  function enter(value) {
    get("pin").value = value;
    get("pin").dispatchEvent(new Event("input"));
    expect(!get("result").textContent, "stale-result");
    get("check").click();
  }
  function layout() {
    expect(page.scrollWidth <= page.clientWidth, "overflow");
    expect(page.scrollHeight <= page.clientHeight, "crop");
    expect(get("target").getBoundingClientRect().height > 10, "hidden");
  }
  try {
    expect(!get("open").disabled && get("review").hidden, "startup");
    choose(atob(fixture.approved));
    await untilVisible("review");
    expect(get("state").textContent === "approved" && document.activeElement === get("target"), "approval");
    expect(get("events").childElementCount === 2, "approval-count");
    expect(get("guidance").textContent.includes("hearth show"), "approval-guidance");
    choose("<not-a-receipt>");
    await untilVisible("warning");
    expect(!get("target").textContent && !get("events").childElementCount, "stale-view");
    choose("a".repeat(16_385));
    expect(!get("warning").hidden && get("review").hidden, "size");
    choose(atob(fixture.verified));
    choose(atob(fixture.approved));
    await untilVisible("review");
    expect(get("state").textContent === "approved", "race");
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(document.activeElement === get("open") && get("review").hidden, "escape");
    choose(atob(fixture.verified));
    await untilVisible("review");
    expect(get("state").textContent === "verified" && get("target").textContent === "handoff.txt", "history");
    expect(get("current").parentNode.textContent.includes("미확인"), "current");
    expect(get("guidance").textContent.includes("hearth verify"), "verified-guidance");
    expect(get("events").childElementCount === 4 && get("period").textContent.includes(" UTC"), "timeline");
    expect(!get("result").textContent && !get("pin").value, "pin-default");
    enter(fixture.earlier);
    expect(get("result").textContent.includes("다릅니다") && get("trust").textContent === "끝값 불일치", "mismatch");
    enter(fixture.pin + "a");
    expect(get("pin").getAttribute("aria-invalid") === "true", "length");
    enter(fixture.pin);
    expect(get("result").textContent.includes("일치합니다") && get("trust").textContent === "입력한 끝값과 일치", "pin");
    expect(!get("run").textContent.includes("/") && !document.body.textContent.includes("인계 메모:"), "privacy");
    for (const item of document.querySelectorAll("details")) {
      item.open = true;
      expect(page.scrollWidth <= page.clientWidth, "expanded-overflow");
      item.open = false;
    }
    await document.fonts.ready;
    layout();
    if (page.clientWidth <= 500) {
      // Chromium can clamp native windows to 500 CSS px. Check a 320 px column separately.
      document.body.style.width = "320px";
      expect(document.body.clientWidth === 320 && document.body.scrollWidth === 320, "column");
      for (const item of document.querySelectorAll("details")) {
        item.open = true;
        expect(document.body.scrollWidth === 320, "expanded-column");
        item.open = false;
      }
      document.body.style.width = "";
    }
    expect(performance.getEntriesByType("resource").every(e => new URL(e.name).protocol === "file:"), "resource");
    document.activeElement.blur();
    window.scrollTo(0, 0);
    page.dataset.probe = "pass-" + page.clientWidth;
  } catch (error) {
    page.dataset.probe = "fail-" + error.message.replace(/[^a-z-]/g, "").slice(0, 40);
  } finally {
    clearInterval(keepAlive);
  }
})();
