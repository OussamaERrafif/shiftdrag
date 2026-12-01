const CENTER = 190;
const NS = "http://www.w3.org/2000/svg";

function point(radius, angle) {
  const radians = angle * Math.PI / 180;
  return [CENTER + radius * Math.cos(radians), CENTER + radius * Math.sin(radians)];
}

function svgNode(tag, attrs, label) {
  const node = document.createElementNS(NS, tag);
  for (const [name, value] of Object.entries(attrs)) node.setAttribute(name, value);
  if (label !== undefined) node.textContent = label;
  return node;
}

function gradient(id, start, end) {
  const node = svgNode("linearGradient", { id, x2: "0%", y2: "100%" });
  for (const [offset, color, opacity] of [[0, ...start], [1, ...end]]) {
    node.append(svgNode("stop", { offset, "stop-color": color, "stop-opacity": opacity }));
  }
  return node;
}

export function hit(x, y, count) {
  x -= CENTER;
  y -= CENTER;
  const radius = Math.hypot(x, y);
  if (count === 0 || radius < 78 || radius > 170) return null;
  const step = 360 / count;
  const angle = (Math.atan2(y, x) * 180 / Math.PI + 90 + step / 2 + 360) % 360;
  return Math.floor(angle / step) % count;
}

export function drawWheel(svg, { mode, items, fileLabel, glass, interactive = false, choose, cancel }) {
  svg.replaceChildren();
  svg.classList.toggle("wheel-glass", glass);
  const definitions = svgNode("defs", {});
  definitions.append(
    gradient("segment", ["#ffffff", .91], ["#e9e4f9", .79]),
    gradient("active", ["#845ffc", 1], ["#5635dc", .96]),
    gradient("core", ["#ffffff", .98], ["#eae5fa", .92]),
  );
  svg.append(definitions, svgNode("circle", { cx: 190, cy: 190, r: 171, class: "wheel-ring" }));
  const step = 360 / items.length;
  const rendered = items.map((item, index) => {
    const angle = -90 + index * step;
    const start = angle - step / 2 + 1.1;
    const end = angle + step / 2 - 1.1;
    const flag = end - start > 180 ? 1 : 0;
    const path = ["M", point(83, start), "L", point(165, start), "A", 165, 165, 0, flag, 1, point(165, end),
      "L", point(83, end), "A", 83, 83, 0, flag, 0, point(83, start), "Z"].join(" ");
    const group = svgNode("g", {});
    const shape = svgNode("path", { d: path, class: "wheel-segment" });
    const [x, y] = point(124, angle);
    const label = item.label.replace(" selection", "");
    const caption = svgNode("text", { x, y, class: "wheel-label" + (label.length > 12 ? " small" : "") }, label);
    if (interactive) {
      group.setAttribute("role", "button");
      group.setAttribute("aria-label", item.label);
      group.setAttribute("tabindex", "0");
      group.addEventListener("click", (event) => { event.stopPropagation(); choose(index); });
      group.addEventListener("keydown", (event) => {
        if (event.key === " " || event.key === "Enter") {
          event.preventDefault();
          event.stopPropagation();
          choose(index);
        }
      });
    }
    group.append(shape, caption);
    svg.append(group);
    return [shape, caption];
  });
  const core = svgNode("circle", { cx: 190, cy: 190, r: 72, class: "wheel-core" });
  if (interactive) {
    core.setAttribute("role", "button");
    core.setAttribute("aria-label", "Cancel");
    core.addEventListener("click", (event) => { event.stopPropagation(); cancel(); });
  }
  const selectedLabel = svgNode("text", { x: 190, y: 188, class: "wheel-label wheel-selected-name" });
  svg.append(core,
    svgNode("text", { x: 190, y: 158, class: "wheel-label wheel-mode" }, mode.toUpperCase()),
    selectedLabel,
    svgNode("text", { x: 190, y: 219, class: "wheel-label wheel-file" }, fileLabel),
  );
  return (selected) => {
    rendered.forEach((pair, index) => pair.forEach((element) => element.classList.toggle("is-selected", index === selected)));
    const label = items[selected]?.label ?? (interactive ? "Choose an action" : "Drop to apply");
    selectedLabel.textContent = label;
    selectedLabel.classList.toggle("small", label.length > 13);
  };
}
