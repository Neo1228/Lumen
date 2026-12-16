// Drive an isolated, offline copy through the real File input handler. No hooks in the viewer.
// Deliberately retain the private profile and captures under .local, never in the Git tree.
"use strict";
const { spawnSync } = require("node:child_process");
const { readFileSync, writeFileSync, copyFileSync } = require("node:fs");
const { join, resolve } = require("node:path");
const { pathToFileURL } = require("node:url");
const { createHash } = require("node:crypto");
const assert = require("node:assert/strict");
const { scratch, exportNote } = require("./fixture.cjs");

const browser = process.env.CHROME_BIN;
assert(browser, "Set CHROME_BIN to a local Chrome or Chromium executable");
const dir = scratch();
const ui = resolve(__dirname, "..");
const { approved, verified, pin, earlier } = exportNote(dir, true);
const fixture = { approved: approved.toString("base64"), verified: verified.toString("base64"), pin, earlier };
const html = readFileSync(join(ui, "index.html"), "utf8");
for (const file of ["viewer.css", "receipt.js", "viewer.js"]) copyFileSync(join(ui, file), join(dir, file));
writeFileSync(join(dir, "index.html"), html.replace("</head>", '<script src="probe.js" defer></script></head>'));
writeFileSync(join(dir, "probe.js"), "const fixture = " + JSON.stringify(fixture) + ";\n" +
  readFileSync(join(__dirname, "probe.js"), "utf8"));
console.log("Private captures:", dir);

for (const [name, width, height] of [["desktop", 1440, 1230], ["narrow", 500, 2000]]) {
  const shot = join(dir, name + ".png");
  const flags = [
    "--headless", "--no-first-run", "--no-default-browser-check", "--disable-extensions",
    "--disable-background-networking", "--disable-sync", "--disable-component-update",
    "--disable-default-apps", "--host-resolver-rules=MAP * ~NOTFOUND",
    "--user-data-dir=" + join(dir, "browser-" + name), "--force-device-scale-factor=1",
    "--window-size=" + width + "," + height, "--hide-scrollbars", "--virtual-time-budget=30000",
    "--run-all-compositor-stages-before-draw", "--dump-dom", "--screenshot=" + shot,
    pathToFileURL(join(dir, "index.html")).href,
  ];
  const result = spawnSync(browser, flags, { timeout: 40_000, encoding: "utf8" });
  assert.ifError(result.error);
  assert.equal(result.status, 0, "headless browser failed");
  const marker = result.stdout.match(/data-probe="([a-z0-9-]+)"/)?.[1];
  assert.equal(marker, "pass-" + width, "in-page DOM checks");
  const image = readFileSync(shot);
  assert.equal(image.readUInt32BE(16), width);
  assert.equal(image.readUInt32BE(20), height);
  console.log(name, marker, width + "x" + height, createHash("sha256").update(image).digest("hex"));
}
