#!/usr/bin/env node
// Minimal Chrome DevTools Protocol driver for visual/e2e checks of the web client.
// Usage: node tools/cdp-play.mjs <script.json>
// script: { "chrome": "/usr/bin/chromium", "width": 960, "height": 720,
//           "tabs": [ { "url": "...", "steps": [ {"wait":1000}, {"click":[x,y]}, {"rclick":[x,y]},
//                       {"move":[x,y]}, {"key":"KeyW","ms":500}, {"type":"AB2CD"}, {"shot":"out.png"},
//                       {"eval":"js expr", "save":"name"}, {"goto":"url"} ] } ] }
// Tabs run concurrently; {"waitfor":"name"} in one tab waits until another tab saved that value,
// and string fields may reference saved values as "${name}".
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const script = JSON.parse(readFileSync(process.argv[2], "utf8"));
const port = 9300 + Math.floor(Math.random() * 500);
const profile = mkdtempSync(join(tmpdir(), "cdp-"));
const chrome = spawn(script.chrome || "/usr/bin/chromium", [
  "--headless=new", "--no-sandbox", "--enable-unsafe-swiftshader", "--use-angle=swiftshader",
  "--autoplay-policy=no-user-gesture-required", `--remote-debugging-port=${port}`,
  `--user-data-dir=${profile}`, "about:blank",
], { stdio: "ignore" });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let browserWs;
for (let i = 0; i < 50; i++) {
  try {
    const v = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
    browserWs = v.webSocketDebuggerUrl;
    break;
  } catch { await sleep(200); }
}
if (!browserWs) { console.error("chrome did not start"); process.exit(1); }

const ws = new WebSocket(browserWs);
await new Promise((r) => ws.addEventListener("open", r));
let nextId = 1;
const pending = new Map();
const consoleLog = [];
ws.addEventListener("message", (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
  if (m.method === "Runtime.consoleAPICalled") consoleLog.push(`[${m.sessionId?.slice(0, 4)}] ${m.params.type}: ${m.params.args.map((a) => a.value ?? a.description).join(" ")}`);
  if (m.method === "Runtime.exceptionThrown") consoleLog.push(`[${m.sessionId?.slice(0, 4)}] EXCEPTION: ${m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text}`);
});
function send(method, params = {}, sessionId) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params, sessionId }));
  return new Promise((r) => pending.set(id, r));
}

const W = script.width || 960, H = script.height || 720;
const saved = {};
const subst = (s) => (typeof s === "string" ? s.replace(/\$\{(\w+)\}/g, (_, k) => saved[k] ?? "") : s);

async function runTab(tab, idx) {
  const { result } = await send("Target.createTarget", { url: "about:blank" });
  const { result: att } = await send("Target.attachToTarget", { targetId: result.targetId, flatten: true });
  const sid = att.sessionId;
  await send("Runtime.enable", {}, sid);
  await send("Page.enable", {}, sid);
  await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: 1, mobile: false }, sid);
  await send("Emulation.setFocusEmulationEnabled", { enabled: true }, sid);
  await send("Page.navigate", { url: subst(tab.url) }, sid);
  const mouse = (type, x, y, button = "left") =>
    send("Input.dispatchMouseEvent", { type, x, y, button, clickCount: type === "mouseMoved" ? 0 : 1, buttons: type === "mousePressed" ? (button === "left" ? 1 : 2) : 0 }, sid);
  for (const st of tab.steps) {
    if (st.wait) await sleep(st.wait);
    if (st.waitfor) { while (saved[st.waitfor] === undefined) await sleep(100); }
    if (st.goto) await send("Page.navigate", { url: subst(st.goto) }, sid);
    if (st.move) await mouse("mouseMoved", st.move[0], st.move[1]);
    if (st.click || st.rclick) {
      const [x, y] = st.click || st.rclick;
      const b = st.click ? "left" : "right";
      await mouse("mouseMoved", x, y);
      await mouse("mousePressed", x, y, b);
      await sleep(st.hold || 60);
      await mouse("mouseReleased", x, y, b);
    }
    if (st.key) {
      const code = st.key;
      const key = code.startsWith("Key") ? code.slice(3).toLowerCase() : code.startsWith("Digit") ? code.slice(5) : code;
      await send("Input.dispatchKeyEvent", { type: "keyDown", code, key, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0) }, sid);
      await sleep(st.ms || 80);
      await send("Input.dispatchKeyEvent", { type: "keyUp", code, key, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0) }, sid);
    }
    if (st.type) {
      for (const ch of subst(st.type)) {
        const code = /[0-9]/.test(ch) ? `Digit${ch}` : `Key${ch.toUpperCase()}`;
        await send("Input.dispatchKeyEvent", { type: "keyDown", code, key: ch.toLowerCase(), text: ch.toLowerCase(), windowsVirtualKeyCode: ch.toUpperCase().charCodeAt(0) }, sid);
        await send("Input.dispatchKeyEvent", { type: "keyUp", code, key: ch.toLowerCase(), windowsVirtualKeyCode: ch.toUpperCase().charCodeAt(0) }, sid);
        await sleep(40);
      }
    }
    if (st.eval) {
      let v;
      for (let tries = 0; tries < (st.until ? 200 : 1); tries++) {
        const { result: r } = await send("Runtime.evaluate", { expression: subst(st.eval), returnByValue: true }, sid);
        v = r?.result?.value;
        if (!st.until || v) break;
        await sleep(100);
      }
      console.log(`tab${idx} eval ${st.eval} => ${JSON.stringify(v)}`);
      if (st.save) saved[st.save] = v;
    }
    if (st.shot) {
      const { result: r } = await send("Page.captureScreenshot", { format: "png" }, sid);
      writeFileSync(st.shot, Buffer.from(r.data, "base64"));
      console.log(`tab${idx} screenshot ${st.shot}`);
    }
  }
}

try {
  await Promise.all(script.tabs.map((t, i) => runTab(t, i)));
} finally {
  console.log(consoleLog.filter((l) => !/GPU stall|present in JS bundle/.test(l)).join("\n"));
  ws.close();
  chrome.kill("SIGKILL");
  process.exit(0);
}
