// The account page's building blocks: elements made with DOM calls only. Text always goes in as
// text (`textContent`), never as markup, whoever wrote it.

/**
 * An element. `props` are set as properties (`text` becomes textContent, `on*` listeners,
 * `attrs` attributes); children are nodes or strings (text nodes).
 */
export function h(tag, props = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "text") el.textContent = v;
    else if (k === "attrs") for (const [a, av] of Object.entries(v)) el.setAttribute(a, av);
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el[k] = v;
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    el.append(typeof c === "string" ? document.createTextNode(c) : c);
  }
  return el;
}

export function field(id, label, input) {
  return h("div", { className: "field" }, h("label", { htmlFor: id, text: label }), Object.assign(input, { id }));
}

export function input(props) {
  return h("input", { className: "input", ...props });
}

export function button(text, props = {}) {
  const { kind = "", ...rest } = props;
  return h("button", { className: `btn ${kind}`.trim(), type: "button", text, ...rest });
}

export function card(title, lead, ...children) {
  return h("section", { className: "card" }, title && h("h2", { text: title }), lead && h("p", { className: "lead", text: lead }), ...children);
}

/** A list to choose from: `options` are [value, label]. */
export function select(options, value, props) {
  const el = h("select", { className: "input", ...props }, options.map(([v, label]) => h("option", { value: v, text: label })));
  el.value = value;
  return el;
}

/** One setting: its name (and what it does) on one side, its control on the other. */
export function setting(id, label, hint, control) {
  const hintId = `${id}-hint`;
  Object.assign(control, { id });
  if (hint) control.setAttribute("aria-describedby", hintId);
  return h(
    "div",
    { className: "setting" },
    h("div", { className: "what" }, h("label", { htmlFor: id, text: label }), hint && h("p", { id: hintId, className: "muted small", text: hint })),
    control,
  );
}

/** A switch: a checkbox drawn as one. */
export function toggle(checked, onchange) {
  return h("input", { type: "checkbox", className: "switch", checked, onchange, attrs: { role: "switch" } });
}

/** A line under a form or a section that says how it went. */
export function statusLine() {
  return h("p", { className: "status", attrs: { role: "status" } });
}

export function say(line, text, bad = false) {
  line.textContent = text;
  line.classList.toggle("bad", bad);
}
