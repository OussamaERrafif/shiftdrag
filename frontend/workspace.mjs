import { basename, button, invoke, listen, node } from "./api.mjs";
import { createCrop } from "./crop.mjs";
import { drawWheel } from "./wheel-drawing.mjs";

const pageContent = document.querySelector("#page");
const status = document.querySelector("#status");
const optionDialog = document.querySelector("#options");
const optionForm = document.querySelector("#options-form");
const optionFields = document.querySelector("#option-fields");
const optionApply = document.querySelector("#apply-options");
const optionError = document.querySelector("#dialog-error");
const shortcut = document.querySelector("#shortcut-toggle");
const titles = {
  workspace: ["Drag. Drop. Done.", "Convert and edit files where you work."],
  shelf: ["Shelf", "Keep files within reach between apps."],
  activity: ["Activity", "Conversions and file actions from this session."],
  settings: ["Settings", "Output preferences, shortcuts, and local engines."],
  help: ["Help", "Learn how to convert, edit, and reuse files with ShiftDrag."],
};
let state = null;
let page = "";
let openToken = null;
let working = false;

function call(name, args) {
  return invoke(name, args).catch((error) => { status.textContent = String(error); });
}

function activityList(history, emptyMessage) {
  if (!history.length) return [node("p", emptyMessage, "card")];
  return history.map((item) => {
    const row = node("article", undefined, "activity-card");
    row.append(node("strong", item.title), node("p", item.detail, item.ok ? "" : "error"));
    if (item.path) row.append(button("Show in Explorer", () => call("reveal_output", { path: item.path }), "text-button"));
    return row;
  });
}

function drawHome() {
  pageContent.append(document.querySelector("#home-template").content.cloneNode(true));
  pageContent.querySelector("#browse-files").onclick = () => call("browse");
  pageContent.querySelector("#drag-lab").onclick = () => call("open_lab");
  pageContent.querySelector("#all-activity").onclick = () => navigate("activity");
  pageContent.querySelectorAll("[data-quick]").forEach((button) => {
    button.onclick = () => call("browse", { quick: button.dataset.quick });
  });
  const paint = drawWheel(document.querySelector("#hero-wheel"), {
    mode: "Convert", items: ["PNG", "WEBP", "TIFF", "PDF", "JPG"].map((label) => ({ label })),
    fileLabel: "IMAGE FILE", glass: true,
  });
  paint(0);
}

function drawShelf() {
  const panel = node("section", undefined, "card");
  panel.append(node("p", "Open the floating shelf to add files or drag them into another app."));
  const actions = node("div", undefined, "action-row");
  actions.append(button("Open floating shelf", () => call("open_shelf"), "button primary"));
  panel.append(actions);
  pageContent.replaceChildren(panel);
  if (!state.shelf.length) pageContent.append(node("p", "Your shelf is empty. Use Ctrl → Float to add files.", "card"));
  for (const path of state.shelf) {
    const row = node("div", undefined, "card");
    row.append(node("strong", basename(path)), node("p", path));
    pageContent.append(row);
  }
}

function drawActivity() {
  const content = [];
  if (state.busy) {
    const panel = node("section", undefined, "card");
    panel.append(node("p", state.status));
    if (state.cancellable) {
      const row = node("div", undefined, "action-row");
      row.append(button("Cancel current job", () => call("cancel_job")));
      panel.append(row);
    }
    content.push(panel);
  }
  content.push(...activityList(state.history, state.busy ? "Output will appear here as the job finishes." : "Drop or choose files to start a conversion."));
  pageContent.replaceChildren(...content);
}

function field(name, label, value, attrs = {}, className = "") {
  const element = node("label", label, "field " + className);
  const input = node("input");
  input.name = name;
  Object.assign(input, attrs);
  input.value = value;
  element.append(input);
  return element;
}

function drawSettings() {
  const { preferences: settings, engines } = state;
  const form = node("form");
  const appearance = node("section", undefined, "card");
  appearance.append(node("h2", "Wheel and video"));
  const checkbox = node("label");
  const glass = node("input");
  glass.type = "checkbox";
  glass.checked = settings.Glass;
  checkbox.append(glass, " Translucent wheel segments");
  appearance.append(checkbox);
  const card = node("section", undefined, "card");
  card.append(node("h2", "Files and local engines"));
  const info = node("div", undefined, "engine-list");
  for (const [label, value] of [["FFmpeg", engines.ffmpeg], ["ffprobe", engines.ffprobe], ["PDFium", engines.pdfium], ["LibreOffice", engines.office]]) {
    const line = node("p");
    line.append(node("strong", label), " · ", value ?? "Unavailable");
    info.append(line);
  }
  card.append(info);
  const fields = node("div", undefined, "settings-grid");
  const speed = node("label", "Video encoding speed", "field");
  const select = node("select");
  select.name = "VideoPreset";
  for (const value of ["veryfast", "fast", "medium"]) select.append(node("option", value));
  select.value = settings.VideoPreset;
  speed.append(select);
  fields.append(
    field("FFmpeg", "FFmpeg executable override", settings.FFmpeg),
    field("LibreOffice", "LibreOffice executable override", settings.LibreOffice),
    field("OutputFolder", "Output folder", settings.OutputFolder, { placeholder: "Beside each original" }, "wide"),
    field("Quality", "JPEG quality (1–100)", settings.Quality, { type: "number", required: true, min: 1, max: 100 }),
    speed,
  );
  const actions = node("div", undefined, "form-actions");
  const save = node("button", "Save preferences", "button primary");
  save.type = "submit";
  const output = fields.querySelector("[name=OutputFolder]");
  actions.append(save, button("Choose output folder…", async () => {
    const path = await call("choose_folder");
    if (path) output.value = path;
  }));
  const feedback = node("p", "", "error");
  feedback.setAttribute("role", "alert");
  card.append(fields, actions, feedback);
  form.append(appearance, card);
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    save.disabled = true;
    feedback.textContent = "";
    const values = Object.fromEntries(new FormData(form));
    values.Quality = Number(values.Quality);
    values.Glass = glass.checked;
    values.Enabled = state.preferences.Enabled;
    try { await invoke("save_preferences", { preferences: values }); }
    catch (error) { feedback.textContent = String(error); }
    finally { save.disabled = false; }
  });
  pageContent.append(form);
}

function drawHelp() {
  pageContent.append(document.querySelector("#help-template").content.cloneNode(true));
  for (const link of pageContent.querySelectorAll(".help-topics a")) {
    link.addEventListener("click", (event) => {
      event.preventDefault();
      const heading = pageContent.querySelector(link.hash);
      heading.focus({ preventScroll: true });
      heading.scrollIntoView({ block: "start" });
    });
  }
  for (const shortcut of pageContent.querySelectorAll("[data-help-page]")) {
    shortcut.addEventListener("click", () => {
      const destination = shortcut.dataset.helpPage;
      navigate(destination);
      document.querySelector(`[data-page="${destination}"]`).focus();
    });
  }
}

function navigate(destination) {
  page = destination;
  const [title, subtitle] = titles[page];
  document.querySelector("#title").textContent = title;
  document.querySelector("#subtitle").textContent = subtitle;
  document.querySelectorAll("[data-page]").forEach((nav) => {
    if (nav.dataset.page === page) nav.setAttribute("aria-current", "page");
    else nav.removeAttribute("aria-current");
  });
  pageContent.replaceChildren();
  if (page === "workspace") drawHome();
  if (page === "settings" && state) drawSettings();
  if (page === "help") drawHelp();
  refreshPage();
}

function refreshPage() {
  if (!state) return;
  if (page === "workspace") {
    pageContent.querySelectorAll("#browse-files, [data-quick]").forEach((button) => { button.disabled = state.busy; });
    pageContent.querySelector("#recent").replaceChildren(...activityList(state.history.slice(0, 2), "Your recent outputs will appear here."));
  }
  if (page === "shelf") drawShelf();
  if (page === "activity") drawActivity();
}

const num = (min, max, step = 1) => ({ type: "number", min, max, step, required: true });
const time = { type: "number", min: 0, step: "any", required: true };
const duration = { ...time, min: 0.001 };
const left = ["x", "Left offset in pixels", 0, num(0, 65535)];
const top = ["y", "Top offset in pixels", 0, num(0, 65535)];
const options = {
  resize: [["width", "Maximum width in pixels", 1600, num(1, 65535)]],
  watermark: [["text", "Watermark text", "My photo", { maxLength: 200, required: true }]],
  background: [["color", "Background color", "#ffffff", { type: "color", required: true }]],
  trim: [["start", "Start time in seconds", 0, time], ["duration", "Duration in seconds", 10, duration]],
  frame: [["start", "Time in seconds", 0, time]],
  speed: [["speed", "Playback multiplier (0.5–2)", 1.5, num(.5, 2, "any")]],
  cropvideo: [left, top, ["width", "Width in pixels (even)", 640, num(2, 65534, 2)], ["height", "Height in pixels (even)", 360, num(2, 65534, 2)]],
  redactvideo: [left, top, ["width", "Rectangle width in pixels", 200, num(1, 65535)], ["height", "Rectangle height in pixels", 100, num(1, 65535)]],
  splitvideo: [["duration", "Seconds per clip", 30, duration]],
  channels: [["channels", "Channels (1 mono, 2 stereo)", 1, num(1, 2)]],
  bleep: [["start", "Start time in seconds", 0, time], ["duration", "Duration in seconds", 1, duration]],
  organizepdf: [["pages", "Page order, for example 3,1,2", "1", { required: true }], ["rotation", "Rotate selected pages in degrees", 0, num(0, 270, 90)]],
};

function dialogError(error) {
  optionError.hidden = !error;
  optionError.textContent = error;
}

async function showPending(pending) {
  if (!pending) {
    openToken = null;
    if (optionDialog.open) optionDialog.close();
    return;
  }
  if (pending.token === openToken) return;
  openToken = pending.token;
  const { id, label, detail } = pending.operation;
  document.querySelector("#dialog-title").textContent = label;
  document.querySelector("#dialog-description").textContent = id === "crop" && pending.files.length > 1
    ? "Drag to select a rectangle. The same pixel coordinates will be applied to each image." : detail;
  optionFields.replaceChildren();
  dialogError("");
  optionApply.disabled = false;
  optionApply.textContent = id === "crop" ? "Save cropped copy" : /^\w+to$/.test(id) ? "Choose folder…" : "Apply";
  for (const info of options[id] ?? []) optionFields.append(field(...info));
  if (!optionDialog.open) optionDialog.showModal();
  if (id === "crop") {
    optionApply.disabled = true;
    optionFields.append(node("p", "Loading image…"));
    try {
      const preview = await invoke("crop_preview", { token: pending.token });
      if (openToken !== pending.token) return;
      const content = node("div", undefined, "crop-content");
      await createCrop(preview, content);
      if (openToken !== pending.token) return;
      optionFields.replaceChildren(...content.childNodes);
      optionApply.disabled = false;
    } catch (error) {
      if (openToken === pending.token) dialogError(String(error));
    }
  }
}

async function discard() {
  if (!working && openToken !== null) await call("discard_pending", { token: openToken });
}

optionDialog.addEventListener("cancel", (event) => { event.preventDefault(); discard(); });
document.querySelector("#cancel-options").onclick = discard;
optionForm.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (working || openToken === null) return;
  const pending = state.pending;
  const values = Object.fromEntries(new FormData(optionForm));
  if (pending.operation.id === "crop") {
    const inputs = [...optionFields.querySelectorAll("input")];
    if (Number(values.x) + Number(values.width) > Number(inputs.find((input) => input.name === "width").max) ||
      Number(values.y) + Number(values.height) > Number(inputs.find((input) => input.name === "height").max)) {
      dialogError("The crop rectangle must fit within the image.");
      return;
    }
  }
  working = true;
  optionApply.disabled = true;
  dialogError("");
  try {
    let folder = null;
    if (["copyto", "moveto"].includes(pending.operation.id)) {
      folder = await invoke("choose_folder");
      if (!folder) return;
    }
    await invoke("run_pending", { token: pending.token, options: values, folder });
  } catch (error) {
    dialogError(String(error));
  } finally {
    working = false;
    optionApply.disabled = false;
  }
});

function render(incoming) {
  const settingsChanged = !state || JSON.stringify(state.preferences) !== JSON.stringify(incoming.preferences);
  state = incoming;
  status.textContent = state.status;
  shortcut.setAttribute("aria-pressed", String(state.preferences.Enabled));
  document.querySelector("#shortcut-state").textContent = state.preferences.Enabled ? "Running in the tray" : "Shortcuts paused";
  if (settingsChanged && page === "settings") {
    pageContent.replaceChildren();
    drawSettings();
  }
  refreshPage();
  showPending(state.pending);
}

document.querySelectorAll("[data-page]").forEach((nav) => {
  nav.onclick = () => {
    navigate(nav.dataset.page);
    if (nav.dataset.page === "shelf") call("open_shelf");
  };
});
shortcut.onclick = () => call("toggle_shortcuts");
navigate("workspace");
await listen("desktop-state", render);
await listen("show-activity", () => navigate("activity"));
await listen("job-progress", (message) => { status.textContent = message; });
for (const event of ["tauri://drag-enter", "tauri://drag-leave", "tauri://drag-drop"]) {
  await listen(event, () => document.querySelector("#dropzone")?.classList.toggle("drag-over", event === "tauri://drag-enter"));
}
render(await invoke("desktop_state"));
