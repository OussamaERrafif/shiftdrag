import { basename, button, invoke, listen, node } from "./api.mjs";

const feedback = document.querySelector("#drag-feedback");
const shelf = document.querySelector("#shelf-items");
const sample = document.querySelector("#sample");

function makeDraggable(element, path) {
  let origin = null;
  element.addEventListener("dragstart", (event) => event.preventDefault());
  element.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    origin = [event.clientX, event.clientY];
    element.setPointerCapture(event.pointerId);
  });
  element.addEventListener("pointermove", (event) => {
    if (!origin || !(event.buttons & 1) || Math.hypot(event.clientX - origin[0], event.clientY - origin[1]) < 8) return;
    origin = null;
    element.releasePointerCapture(event.pointerId);
    feedback.textContent = "";
    invoke("native_drag", { path }).catch((error) => { feedback.textContent = String(error); });
  });
  for (const event of ["pointerup", "pointercancel", "lostpointercapture"]) {
    element.addEventListener(event, () => { origin = null; });
  }
}

if (sample) makeDraggable(sample, null);
if (shelf) {
  let previous = "";
  function render({ shelf: files }) {
    const key = JSON.stringify(files);
    if (key === previous) return;
    previous = key;
    shelf.replaceChildren();
    if (!files.length) shelf.append(node("p", "Your shelf is empty.", "card"));
    for (const path of files) {
      const row = node("div", undefined, "card shelf-row");
      const grip = button(basename(path), () => {}, "file-grip");
      grip.title = path;
      makeDraggable(grip, path);
      row.append(grip, button("Remove", () => invoke("remove_shelf", { path }).catch((error) => {
        feedback.textContent = String(error);
      }), "text-button"));
      shelf.append(row);
    }
  }
  await listen("desktop-state", render);
  render(await invoke("desktop_state"));
}
