import { invoke } from "./api.mjs";
import { drawWheel, hit } from "./wheel-drawing.mjs";

const svg = document.querySelector("#wheel");
const caption = document.querySelector("#wheel-caption");
let menu = null;
let selected = null;
let paintSelection = () => {};

function choose(index) {
  if (menu && !menu.external && index !== null) {
    return command("wheel_choose", { revision: menu.revision, index });
  }
}

function command(name, values) {
  if (menu) {
    return invoke(name, { session: menu.session, ...values }).catch((error) => { caption.textContent = String(error); });
  }
}

function updateSelected(index) {
  selected = index;
  paintSelection(index);
  caption.textContent = menu.items[index]?.detail ?? (menu.external
    ? "Release the key. Drop onto a segment. Center cancels."
    : "Choose a segment, or use arrow keys and Enter.");
}

function render(incoming) {
  if (!incoming) {
    menu = null;
    svg.replaceChildren();
    return;
  }
  const changed = !menu || menu.session !== incoming.session || menu.revision !== incoming.revision;
  menu = incoming;
  if (changed) {
    document.body.classList.toggle("external", menu.external);
    paintSelection = drawWheel(svg, {
      ...menu, fileLabel: menu.file_label, interactive: !menu.external, choose,
      cancel: () => command("wheel_close"),
    });
    document.querySelectorAll("[data-mode]").forEach((button) => button.setAttribute("aria-pressed", String(button.dataset.mode === menu.mode)));
    document.querySelector("#wheel-pages").hidden = menu.pages < 2;
    document.querySelector("#page-number").textContent = (menu.page + 1) + " / " + menu.pages;
  }
  if (changed || menu.external) updateSelected(menu.selected);
}

svg.addEventListener("pointermove", (event) => {
  if (!menu || menu.external) return;
  const bounds = svg.getBoundingClientRect();
  const index = hit(event.clientX - bounds.left, event.clientY - bounds.top, menu.items.length);
  if (index !== selected) updateSelected(index);
});
svg.addEventListener("pointerleave", () => {
  if (menu && !menu.external) updateSelected(null);
});
svg.addEventListener("click", () => {
  if (menu && !menu.external) command("wheel_close");
});
document.querySelectorAll("[data-mode]").forEach((button) => {
  button.addEventListener("click", () => command("wheel_change_mode", { mode: button.dataset.mode }));
});
document.querySelector("#wheel-close").addEventListener("click", () => command("wheel_close"));
document.querySelector("#previous-page").addEventListener("click", () => command("wheel_page", { direction: -1 }));
document.querySelector("#next-page").addEventListener("click", () => command("wheel_page", { direction: 1 }));
document.addEventListener("wheel", (event) => {
  if (!menu || menu.pages < 2 || event.deltaY === 0) return;
  event.preventDefault();
  command("wheel_page", { direction: Math.sign(event.deltaY) });
}, { passive: false });
document.addEventListener("keydown", (event) => {
  if (!menu || menu.external) return;
  const mode = { Shift: "Convert", Alt: "Tools", Control: "Actions" }[event.key];
  if (mode) {
    event.preventDefault();
    if (!event.repeat) command("wheel_change_mode", { mode });
    return;
  }
  const count = menu.items.length;
  switch (event.key) {
    case "Escape": command("wheel_close"); break;
    case "PageDown": command("wheel_page", { direction: 1 }); break;
    case "PageUp": command("wheel_page", { direction: -1 }); break;
    case "ArrowRight":
    case "ArrowDown":
      if (count) updateSelected(((selected ?? -1) + 1) % count);
      break;
    case "ArrowLeft":
    case "ArrowUp":
      if (count) updateSelected(((selected ?? 0) + count - 1) % count);
      break;
    case "Enter":
      if (event.target.closest?.("button")) return;
      choose(selected);
      break;
    default: return;
  }
  event.preventDefault();
});
const updates = new window.__TAURI__.core.Channel();
updates.onmessage = render;
await invoke("watch_wheel", { updates });
