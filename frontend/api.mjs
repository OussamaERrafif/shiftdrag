export function invoke(command, args = {}) {
  return window.__TAURI__.core.invoke(command, args);
}

export function listen(event, callback) {
  return window.__TAURI__.event.listen(event, ({ payload }) => callback(payload));
}

export function node(tag, text, className) {
  const element = document.createElement(tag);
  if (text !== undefined) element.textContent = text;
  if (className) element.className = className;
  return element;
}

export function button(label, action, className = "button") {
  const element = node("button", label, className);
  element.type = "button";
  element.addEventListener("click", action);
  return element;
}

export function basename(path) {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}
