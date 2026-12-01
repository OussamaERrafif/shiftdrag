import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { copyFile, mkdtemp, readFile, readdir } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const exe = resolve(process.argv[2] ?? "build/ShiftDrag.exe");
const inputDriver = process.argv[3] ? resolve(process.argv[3]) : null;
const fixture = await mkdtemp(join(process.env.SHIFTDRAG_UI_TEST_ROOT ?? tmpdir(), "shiftdrag-ui-"));
const sample = join(fixture, "sample.png");
await copyFile(new URL("../assets/brand/icon-256.png", import.meta.url), sample);

const server = createServer();
server.listen(0, "127.0.0.1");
await once(server, "listening");
const { port } = server.address();
server.close();
const env = {
  ...process.env,
  SHIFTDRAG_HOME: join(fixture, "settings"),
  WEBVIEW2_USER_DATA_FOLDER: join(fixture, "webview"),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-address=127.0.0.1 --remote-debugging-port=" + port,
};

function launch() {
  return spawn(exe, [sample], { env, windowsHide: true, stdio: ["ignore", "inherit", "inherit"] });
}

async function relaunch() {
  const process = launch();
  const timeout = new AbortController();
  const timer = setTimeout(() => timeout.abort(), 10_000);
  try {
    const [code] = await once(process, "exit", { signal: timeout.signal });
    assert.equal(code, 0, "The second instance failed to forward its files");
  } finally {
    clearTimeout(timer);
    if (process.exitCode === null) process.kill();
  }
}

async function nativeInput(...args) {
  const child = spawn(inputDriver, [app.pid, ...args].map(String), { windowsHide: true, stdio: ["ignore", "inherit", "inherit"] });
  const [exit] = await once(child, "exit");
  assert.equal(exit, 0, "Native input failed for " + args[0]);
}

async function until(description, check, ms = 15_000) {
  const end = Date.now() + ms;
  let lastError;
  while (Date.now() < end) {
    try {
      const result = await check();
      if (result) return result;
    } catch (error) {
      lastError = error;
    }
    await delay(100);
  }
  throw new Error("Timed out " + description, { cause: lastError });
}

const sockets = [];
async function connect(page) {
  const target = await until("waiting for " + page, async () => {
    const response = await fetch("http://127.0.0.1:" + port + "/json/list");
    return (await response.json()).find(({ url }) => url.endsWith("/" + page) || (page === "index.html" && url.endsWith("/")));
  }, 25_000);
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  sockets.push(socket);
  await once(socket, "open");
  let id = 0;
  const pending = new Map();
  socket.addEventListener("message", ({ data }) => {
    const message = JSON.parse(data);
    const request = pending.get(message.id);
    if (!request) return;
    pending.delete(message.id);
    if (message.error) request.reject(new Error(message.error.message));
    else request.resolve(message.result);
  });
  async function send(method, params) {
    const current = ++id;
    return await new Promise((resolve, reject) => {
      pending.set(current, { resolve, reject });
      socket.send(JSON.stringify({ id: current, method, params }));
    });
  }
  async function evaluate(expression) {
    const result = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) throw new Error(result.result.description ?? "WebView evaluation failed");
    return result.result.value;
  }
  return { evaluate, send };
}

function key(window, value) {
  return window.evaluate("document.dispatchEvent(new KeyboardEvent('keydown', { key: " + JSON.stringify(value) + ", bubbles: true }))");
}

function screenTarget(window, selector) {
  return window.evaluate(`(() => {
    const box = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();
    return { x: Math.round((box.x + box.width / 2) * devicePixelRatio),
      y: Math.round((box.y + box.height / 2) * devicePixelRatio), scale: devicePixelRatio };
  })()`);
}

async function pick(wheel, name) {
  const selector = "[role=button][aria-label=" + JSON.stringify(name) + "]";
  await until("waiting for " + name, () => wheel.evaluate("!!document.querySelector(" + JSON.stringify(selector) + ")"));
  await wheel.evaluate("document.querySelector(" + JSON.stringify(selector) + ").dispatchEvent(new MouseEvent('click', { bubbles: true }))");
}

async function output(pattern) {
  const path = await until("waiting for " + pattern, async () => (await readdir(fixture)).find((file) => pattern.test(file)));
  return readFile(join(fixture, path));
}

const app = launch();
let wheel;
try {
  const [main, radial, shelf] = await Promise.all([connect("index.html"), connect("wheel.html"), connect("shelf.html")]);
  wheel = radial;
  const modeSelected = (mode) => wheel.evaluate("document.querySelector('[data-mode=" + mode + "]')?.getAttribute('aria-pressed') === 'true'");
  await until("waiting for workspace state", () => main.evaluate("document.querySelector('#status')?.textContent === 'Ready'"));
  await until("waiting for the initial Convert wheel", () => modeSelected("Convert"));
  await key(wheel, "Alt");
  await until("switching to the Tools wheel", () => modeSelected("Tools"));
  await key(wheel, "PageDown");
  await until("paging the Tools wheel", () => wheel.evaluate("document.querySelector('#page-number').textContent === '2 / 2'"));
  await key(wheel, "Shift");
  await until("switching back to Convert", () => modeSelected("Convert"));
  await key(wheel, "ArrowRight");
  await key(wheel, "Enter");
  assert.deepEqual([...((await output(/sample-converted.*\.jpg$/)).subarray(0, 2))], [255, 216]);
  await until("showing conversion Activity", () => main.evaluate("document.querySelector('#page').textContent.includes('Show in Explorer')"));

  await relaunch();
  await key(wheel, "Alt");
  await pick(wheel, "Crop");
  const bounds = await until("opening the crop editor", () => main.evaluate("document.querySelector('canvas')?.getBoundingClientRect().toJSON()"));
  const start = { x: bounds.x + bounds.width * 5 / 256, y: bounds.y + bounds.height * 7 / 256 };
  const end = { x: bounds.x + bounds.width * 55 / 256, y: bounds.y + bounds.height * 37 / 256 };
  await main.send("Input.dispatchMouseEvent", { type: "mousePressed", button: "left", buttons: 1, clickCount: 1, ...start });
  await main.send("Input.dispatchMouseEvent", { type: "mouseMoved", button: "left", buttons: 1, ...end });
  await main.send("Input.dispatchMouseEvent", { type: "mouseReleased", button: "left", buttons: 0, clickCount: 1, ...end });
  await main.evaluate("document.querySelector('#apply-options').click()");
  const cropped = await output(/sample-crop.*\.png$/);
  assert.deepEqual([cropped.readUInt32BE(16), cropped.readUInt32BE(20)], [50, 30]);

  await relaunch();
  await key(wheel, "Control");
  await pick(wheel, "Float");
  await until("adding the file to the shelf", () => shelf.evaluate("document.querySelector('.file-grip')?.textContent === 'sample.png'"));
  if (inputDriver) {
    const target = await screenTarget(shelf, ".file-grip");
    await nativeInput("ole-shelf", target.x, target.y, target.scale);
    assert.deepEqual([...((await output(/^sample-converted \(1\)\.jpg$/)).subarray(0, 2))], [255, 216]);
  }
  await shelf.evaluate("document.querySelector('.shelf-row .text-button').click()");
  await until("removing the shelf entry", () => shelf.evaluate("document.querySelector('#shelf-items').textContent.includes('empty')"));

  await main.evaluate("document.querySelector('[data-page=settings]').click()");
  await until("loading settings", () => main.evaluate("!!document.querySelector('[name=Quality]')"));
  await main.evaluate("document.querySelector('[name=Quality]').value = 92; document.querySelector('[name=OutputFolder]').value = "
    + JSON.stringify(fixture) + "; document.querySelector('main form').requestSubmit()");
  const settings = await until("saving settings", async () => JSON.parse(await readFile(join(fixture, "settings", "settings.json"), "utf8")));
  assert.equal(settings.Quality, 92);
  assert.deepEqual(await readFile(sample), await readFile(new URL("../assets/brand/icon-256.png", import.meta.url)));

  await main.evaluate(`document.querySelector('[data-page=help]').click();
    for (const image of document.querySelectorAll('.help-section img')) image.loading = 'eager';`);
  await until("loading all four Help screenshots", () => main.evaluate(`(() => {
    const images = [...document.querySelectorAll('.help-section img')];
    return images.length === 4 && images.every((image) => image.complete && image.naturalWidth > 0);
  })()`));
  await main.evaluate("document.querySelector('.help-topics a[href=\"#help-crop\"]').click()");
  assert.equal(await main.evaluate("document.activeElement.id"), "help-crop");
  await main.evaluate("document.querySelector('[data-help-page=activity]').click()");
  assert.equal(await main.evaluate("document.querySelector('[data-page=activity]').getAttribute('aria-current')"), "page");
  console.log("PASS  WebView2 workspace, wheel, single instance, JPEG, pointer crop, shelf, settings, and illustrated Help");

  if (inputDriver) {
    await nativeInput("close-shelf");
    await nativeInput("minimize");
    await relaunch();
    await nativeInput("visible");
    await key(wheel, "Escape");
    await nativeInput("close");
    await relaunch();
    await nativeInput("visible");
    await key(wheel, "Escape");
    const lab = await connect("lab.html");
    await main.evaluate("window.__TAURI__.core.invoke('open_lab')");
    await lab.evaluate(`window.pointerTrace = [];
      for (const type of ["pointerdown", "pointermove", "pointerup", "pointercancel"]) {
        document.addEventListener(type, event => window.pointerTrace.push([type, event.target.id, event.buttons]), true);
      }`);
    const target = await screenTarget(lab, "#sample");
    try {
      await nativeInput("ole", target.x, target.y, target.scale);
    } catch (error) {
      console.error("Drag test at failure", await lab.evaluate("({ feedback: document.body.innerText, pointerTrace })"));
      throw error;
    }
    assert.deepEqual([...((await output(/^ShiftDrag sample-converted.*\.jpg$/)).subarray(0, 2))], [255, 216]);
    const diagnostics = await readFile(join(fixture, "settings", "wheel-diagnostics.log"), "utf8");
    assert.match(diagnostics, /external=true.*builds=[3-9]\d*.*dragEvents=[1-9]\d*.*applied=true/);
    console.log("PASS  Native OLE file drop, modifier changes, and tray lifecycle");
  }
  console.log("UI fixtures: " + fixture);
} catch (error) {
  if (wheel) {
    const state = await wheel.evaluate("window.__TAURI__.core.invoke('wheel_state')").catch(String);
    const text = await wheel.evaluate("document.body.innerText").catch(String);
    const module = await wheel.evaluate("import('./radial.mjs').then(() => 'loaded').catch(error => String(error.stack ?? error))").catch(String);
    console.error("Wheel at failure", state, text, module);
  }
  throw error;
} finally {
  for (const socket of sockets) socket.close();
  if (app.exitCode === null) {
    app.kill();
    await once(app, "exit");
  }
}
