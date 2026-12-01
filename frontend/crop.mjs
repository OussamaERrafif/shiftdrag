import { node } from "./api.mjs";

export function cropRectangle(start, end, width, height) {
  const pixel = (value, length) => Math.round(Math.min(1, Math.max(0, value)) * length);
  const x = pixel(Math.min(start[0], end[0]), width);
  const y = pixel(Math.min(start[1], end[1]), height);
  const right = pixel(Math.max(start[0], end[0]), width);
  const bottom = pixel(Math.max(start[1], end[1]), height);
  return { x, y, width: right - x, height: bottom - y };
}

export async function createCrop(preview, container) {
  const image = new Image();
  image.src = preview.data_url;
  await image.decode();
  const canvas = node("canvas", undefined, "crop-canvas");
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  canvas.setAttribute("aria-label", "Drag to select a crop. The fields below set exact pixel coordinates.");
  const context = canvas.getContext("2d");
  const { width, height } = preview;
  const fields = node("div", undefined, "crop-fields");
  const inputs = {};
  for (const [key, labelText, value, max] of [["x", "Left", 0, width - 1], ["y", "Top", 0, height - 1],
    ["width", "Width", width, width], ["height", "Height", height, height]]) {
    const label = node("label", labelText, "field");
    const input = node("input");
    input.type = "number";
    input.name = key;
    input.min = key === "x" || key === "y" ? "0" : "1";
    input.max = max;
    input.value = value;
    input.required = true;
    input.addEventListener("input", draw);
    inputs[key] = input;
    label.append(input);
    fields.append(label);
  }
  let origin = null;
  function draw() {
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const x = inputs.x.valueAsNumber * canvas.width / width;
    const y = inputs.y.valueAsNumber * canvas.height / height;
    const w = inputs.width.valueAsNumber * canvas.width / width;
    const h = inputs.height.valueAsNumber * canvas.height / height;
    context.fillStyle = "#1c143a88";
    context.beginPath();
    context.rect(0, 0, canvas.width, canvas.height);
    context.rect(x, y, w, h);
    context.fill("evenodd");
    context.strokeStyle = "#f98a5d";
    context.lineWidth = 2;
    context.strokeRect(x, y, w, h);
  }
  function position(event) {
    const bounds = canvas.getBoundingClientRect();
    return [(event.clientX - bounds.left) / bounds.width, (event.clientY - bounds.top) / bounds.height];
  }
  function update(event) {
    if (!origin) return;
    const rectangle = cropRectangle(origin, position(event), width, height);
    for (const [key, value] of Object.entries(rectangle)) inputs[key].value = value;
    draw();
  }
  canvas.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    canvas.setPointerCapture(event.pointerId);
    origin = position(event);
    update(event);
  });
  canvas.addEventListener("pointermove", update);
  canvas.addEventListener("pointerup", (event) => { update(event); origin = null; });
  canvas.addEventListener("lostpointercapture", () => { origin = null; });
  container.replaceChildren(canvas, fields);
  draw();
}
