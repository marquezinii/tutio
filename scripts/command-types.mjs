// Writes packages/ui/src/lib/commands.rust.ts: every command's arguments and answer as the Rust
// side declares them (the `#[tauri::command]` functions and the serde types they use). `pnpm check`
// then compares it with what the interface expects (commands.contract.ts), so a field renamed,
// removed or retyped in Rust fails the build instead of reaching a screen as `undefined`.
//
//   node scripts/command-types.mjs           write the file
//   node scripts/command-types.mjs --check   fail if it is not up to date (command-types.test.mjs)
//
// It reads source text, not a compiler's output, and knows only the shapes the commands use today.
// Anything else (an unknown type, an attribute it doesn't read) stops it with the place to look at.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
export const OUTPUT = "packages/ui/src/lib/commands.rust.ts";

/** Where the commands and the types they carry live. */
export const SOURCES = [
  "crates/tutio-core/src",
  "crates/tutio-stream/src",
  "crates/tutio-shell/src",
  "apps/desktop/src-tauri/src",
  "apps/android/src-tauri/src",
];

/** Parameters Tauri fills in by itself: the page never sends them. */
const INJECTED = /^(Shared|State|tauri::State|AppHandle|tauri::AppHandle|Webview|WebviewWindow|Window)\b/;

const NUMBERS = new Set(["u8", "u16", "u32", "u64", "usize", "i8", "i16", "i32", "i64", "isize", "f32", "f64"]);

/** Serde attributes that change nothing about the shape a TypeScript reader sees. */
const SHAPELESS = new Set(["deny_unknown_fields"]);

const camel = (s) => s.replace(/_+([a-z0-9])/g, (_, c) => c.toUpperCase());
const cases = {
  camelCase: (s) => camel(s[0].toLowerCase() + s.slice(1)),
  snake_case: (s) => s.replace(/(?!^)([A-Z])/g, "_$1").toLowerCase(),
  lowercase: (s) => s.toLowerCase(),
};

const TEXT = String.raw`r(#+)"[\s\S]*?"\1|"(?:\\[\s\S]|[^"\\])*"|'(?:\\.|[^'\\])'`;

/** Source without comments and without its unit tests. */
function readable(source) {
  let bare = source.replace(new RegExp(String.raw`${TEXT}|\/\/[^\n]*|\/\*[\s\S]*?\*\/`, "g"), (m) => (m.startsWith("/") ? " " : m));
  for (;;) {
    const tests = bare.match(/#\[cfg\(test\)\]\s*mod \w+ \{/);
    if (!tests) return bare;
    // A brace inside a text closes nothing.
    const braces = bare.replace(new RegExp(TEXT, "g"), (m) => " ".repeat(m.length));
    const open = tests.index + tests[0].length - 1;
    bare = bare.slice(0, tests.index) + bare.slice(open + balanced(braces, open).length + 2);
  }
}

/** From an opening bracket at `at`, the text up to the one that closes it. */
function balanced(text, at) {
  const pairs = { "{": "}", "(": ")", "[": "]", "<": ">" };
  const [open, close] = [text[at], pairs[text[at]]];
  let depth = 0;
  for (let i = at; i < text.length; i++) {
    if (text[i] === open) depth++;
    else if (text[i] === close && text[i - 1] !== "-" && --depth === 0) return text.slice(at + 1, i);
  }
  throw new Error(`no closing ${close}`);
}

/** Splits at the commas that aren't inside brackets or strings. */
function list(text) {
  const parts = [];
  let depth = 0;
  let from = 0;
  for (const m of text.matchAll(/"(?:\\.|[^"\\])*"|->|[<([{]|[>)\]}]|,/g)) {
    if ("<([{".includes(m[0])) depth++;
    else if (">)]}".includes(m[0])) depth--;
    else if (m[0] === "," && depth === 0) {
      parts.push(text.slice(from, m.index));
      from = m.index + 1;
    }
  }
  return [...parts, text.slice(from)].map((p) => p.trim()).filter(Boolean);
}

const ATTRIBUTE = String.raw`#\[(?:[^\[\]]|\[[^\[\]]*\])*\]`;

/** `#[serde(a, b = "c")]`… before an item, as { a: true, b: "c" }. */
function serde(attributes, where) {
  if (/#\[cfg/.test(attributes)) throw new Error(`${where}: #[cfg] is not read by command-types.mjs`);
  const found = {};
  for (const m of attributes.matchAll(/#\[serde\(/g)) {
    for (const part of list(balanced(attributes, m.index + m[0].length - 1))) {
      const [key, value] = part.split(/\s*=\s*/, 2);
      if (!/^\w+$/.test(key)) throw new Error(`${where}: can't read #[serde(${part})]`);
      found[key] = value === undefined ? true : value.replace(/^"|"$/g, "");
    }
  }
  return found;
}

/** Every rule in `found` must be one the reader of that place knows. */
function known(found, names, where) {
  const odd = Object.keys(found).filter((k) => !names.includes(k) && !SHAPELESS.has(k));
  if (odd.length) throw new Error(`${where}: #[serde(${odd.join(", ")})] is not read by command-types.mjs`);
}

/** The leading attributes of a field or variant, and the rest. */
function peel(text) {
  const attributes = text.match(new RegExp(`^(?:\\s*${ATTRIBUTE})*`))[0];
  return [attributes, text.slice(attributes.length).trim()];
}

/** The types declared in one file: name, attributes, generics and body. */
function declarations(file, text) {
  const item = new RegExp(
    String.raw`((?:${ATTRIBUTE}\s*)*)(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+(\w+)\s*(<[^>{(]*>)?\s*\{`,
    "g",
  );
  return [...text.matchAll(item)].map((m) => ({
    file,
    kind: m[2],
    name: m[3],
    derives: m[1],
    serde: () => serde(m[1], `${file} ${m[3]}`),
    generics: list((m[4] ?? "<>").slice(1, -1)).filter((g) => !g.startsWith("'")),
    body: balanced(text, m.index + m[0].length - 1),
  }));
}

/** The commands of one file: name, arguments, answer. */
function commands(file, text) {
  const item = new RegExp(String.raw`#\[tauri::command([^\]]*)\]\s*(?:${ATTRIBUTE}\s*)*pub(?:\([^)]*\))?\s+(?:async\s+)?fn\s+(\w+)`, "g");
  const found = [...text.matchAll(item)].map((m) => {
    if (/#\[cfg/.test(text.slice(text.lastIndexOf("}", m.index) + 1, m.index) + m[0])) throw new Error(`${file} ${m[2]}: #[cfg] on a command is not read by command-types.mjs`);
    if (m[1]) throw new Error(`${file} ${m[2]}: tauri::command${m[1]} is not read`);
    const open = text.indexOf("(", m.index + m[0].length);
    const args = balanced(text, open);
    const answer = text.slice(open + args.length + 2).match(/^\s*(?:->\s*([^{]+?)\s*)?\{/);
    if (!answer) throw new Error(`${file} ${m[2]}: can't read what it returns`);
    return { file, name: m[2], args: list(args), answer: answer[1] ?? "()" };
  });
  // One written another way (not `pub`, `#[command]`) would be missing here without a word.
  const written = text.match(/#\[(?:tauri::)?command\b/g)?.length ?? 0;
  if (written !== found.length) throw new Error(`${file}: ${written} commands written, ${found.length} read by command-types.mjs`);
  return found;
}

/** The Rust sources under `folders`, by path from the repository's root. */
export function sources(folders = SOURCES) {
  const walk = (dir) =>
    readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
      const path = join(dir, e.name);
      if (e.isDirectory()) return e.name === "tests" ? [] : walk(path);
      return e.name.endsWith(".rs") && e.name !== "tests.rs" ? [path] : [];
    });
  return Object.fromEntries(
    folders.flatMap((s) => walk(join(root, s)))
      .sort()
      .map((p) => [relative(root, p).split(sep).join("/"), readFileSync(p, "utf8")]),
  );
}

/** The TypeScript for `files` ({ path: Rust source }). */
export function generate(files) {
  const texts = Object.fromEntries(Object.entries(files).map(([f, s]) => [f, readable(s)]));
  const types = new Map();
  for (const [file, text] of Object.entries(texts)) {
    for (const d of declarations(file, text)) types.set(d.name, [...(types.get(d.name) ?? []), d]);
  }
  /** `pub use …::TitleRef as LocalizeItem`: other names for a type, in one text. */
  const renamed = (t) => [...t.matchAll(/\buse [^;]*?\b(\w+) as (\w+)/g)].map((m) => [m[2], m[1]]);
  const aliases = new Map(Object.values(texts).flatMap(renamed));

  /** TypeScript declarations written so far, by name. */
  const written = new Map();

  /** The declaration `path` means in `file`: the one there, the one imported, or the only one. */
  function find(path, way, file) {
    const last = path.split("::").pop();
    const name = new Map(renamed(texts[file])).get(last) ?? (types.has(last) ? last : (aliases.get(last) ?? last));
    const named = types.get(name) ?? [];
    const readable = (d) => d.derives.includes(way === "Out" ? "Serialize" : "Deserialize");
    const from = path.includes("::")
      ? path.split("::").at(-2)
      : texts[file].match(new RegExp(String.raw`(\w+)::(?:\{[^;]*\b${name}\b[^;]*\}|${name}\b)`))?.[1];
    const inModule = (d) => d.file.endsWith(`/${from}.rs`) || d.file.includes(`/${from}/`);
    const here = path.includes("::") ? [] : named.filter((d) => d.file === file);
    const there = named.filter(inModule);
    const [one, ...more] = here.length ? here : named.length > 1 ? there : named;
    if (!one || more.length || !readable(one)) {
      throw new Error(`${file}: which ${path}? (${named.filter(readable).map((d) => d.file).join(", ") || "none that serde writes or reads"})`);
    }
    return one;
  }

  /** A Rust type as TypeScript, `way` "Out" (what the page gets) or "In" (what it may send). */
  function type(rust, way, file, generics = []) {
    const t = rust.replace(/\s+/g, " ").replace(/^&(?:'\w+ )?(?:mut )?/, "").trim();
    if (t === "()") return "void";
    if (t === "bool") return "boolean";
    if (t === "String" || t === "str") return "string";
    if (NUMBERS.has(t)) return "number";
    if (generics.includes(t)) return t;
    if (/^(?:serde_json::)?Value$/.test(t)) return "unknown";
    const inner = t.match(/^([\w:]+)<([\s\S]*)>$/);
    const args = inner ? list(inner[2]) : [];
    const go = (x) => type(x, way, file, generics);
    switch (inner?.[1].split("::").pop()) {
      case "Box":
      case "Arc":
        return go(args[0]);
      case "Option":
        return `${go(args[0])} | null`;
      case "Vec":
        return `${wrapped(go(args[0]))}[]`;
      case "Channel":
        return `Channel<${type(args[0], "Out", file, generics)}>`;
    }
    const found = find(inner ? inner[1] : t, way, file);
    declare(found, way);
    return `${found.name}${way}${args.length ? `<${args.map(go).join(", ")}>` : ""}`;
  }

  const wrapped = (t) => (t.includes("|") ? `(${t})` : t);

  /** The fields of a struct or of an enum's variant: `{ … }`, and what `flatten` adds to it. */
  function fields(body, d, way, rename, optional = false) {
    const lines = [];
    const flattened = [];
    for (const field of list(body)) {
      const [attributes, rest] = peel(field);
      const m = rest.match(/^(?:pub(?:\([^)]*\))?\s+)?(?:r#)?(\w+)\s*:\s*([\s\S]+)$/);
      const where = `${d.file} ${d.name}.${m?.[1] ?? rest}`;
      if (!m) throw new Error(`${where}: not a field`);
      const s = serde(attributes, where);
      known(s, ["rename", "default", "deserialize_with", "skip_serializing_if", "flatten", "skip", "skip_deserializing", "skip_serializing", "alias"], where);
      if (s.skip || (way === "Out" ? s.skip_serializing : s.skip_deserializing)) continue;
      const t = type(m[2], way, d.file, d.generics);
      if (s.flatten) {
        flattened.push(t);
        continue;
      }
      const option = /^Option</.test(m[2].trim());
      const missing = way === "Out" ? s.skip_serializing_if : optional || s.default || (option && !s.deserialize_with);
      // Left out when it is none, so never null; and a lenient reader takes null as missing.
      const value = way === "Out" && option && missing ? t.replace(/ \| null$/, "") : t;
      const orNull = way === "In" && s.deserialize_with && s.default && !option ? `${value} | null` : value;
      lines.push(`${s.rename ?? rename(m[1])}${missing ? "?" : ""}: ${orNull}`);
    }
    return { lines, flattened };
  }

  const object = ({ lines, flattened }) =>
    [lines.length ? `{ ${lines.join("; ")} }` : "", ...flattened.map(wrapped)].filter(Boolean).join(" & ") || "{}";

  function declare(d, way) {
    const name = `${d.name}${way}`;
    const here = `${d.file} ${d.name}`;
    const before = written.get(name);
    if (before && before.file !== d.file) throw new Error(`two types named ${name}: ${before.file}, ${d.file}`);
    if (before) return;
    const entry = { file: d.file, text: "" };
    written.set(name, entry);
    const s = d.serde();
    known(s, ["rename_all", "tag", "untagged", "default", "rename_all_fields", "from"], here);
    const rename = (rule) => {
      if (rule !== undefined && !cases[rule]) throw new Error(`${here}: rename_all = "${rule}" is not read`);
      return rule ? cases[rule] : (x) => x;
    };
    let shape;
    if (s.from && way === "In") {
      // Read as that other type first.
      shape = type(s.from, way, d.file);
    } else if (d.kind === "struct") {
      shape = object(fields(d.body, d, way, s.rename_all ? camelField(rename(s.rename_all)) : (x) => x, !!s.default));
    } else {
      shape = list(d.body)
        .map((variant) => {
          const [attributes, rest] = peel(variant);
          const [, own, payload] = rest.match(/^(\w+)\s*([\s\S]*)$/);
          const v = serde(attributes, `${here}::${own}`);
          known(v, ["rename", "rename_all", "alias"], `${here}::${own}`);
          const label = JSON.stringify(v.rename ?? rename(s.rename_all)(own));
          if (!payload) return s.tag ? `{ ${s.tag}: ${label} }` : label;
          if (payload.startsWith("(")) {
            const [one, ...more] = list(payload.slice(1, -1));
            if (!s.untagged || more.length) throw new Error(`${here}::${own}: only untagged variants may hold a value`);
            return type(peel(one)[1], way, d.file, d.generics);
          }
          const inside = v.rename_all ?? s.rename_all_fields;
          const parts = fields(payload.slice(1, -1), d, way, inside ? camelField(rename(inside)) : (x) => x);
          if (s.tag) parts.lines.unshift(`${s.tag}: ${label}`);
          else if (!s.untagged) throw new Error(`${here}::${own}: only tagged or untagged enums may hold fields`);
          return object(parts);
        })
        .join(" | ");
    }
    entry.text = `export type ${name}${d.generics.length ? `<${d.generics.join(", ")}>` : ""} = ${shape};`;
  }

  /** Field names are already snake_case: only camelCase changes them. */
  const camelField = (rule) => (rule === cases.camelCase ? camel : (x) => x);

  const found = Object.entries(texts).flatMap(([file, text]) => commands(file, text));
  const lines = found
    .sort((a, b) => (a.name < b.name ? -1 : 1))
    .map(({ file, name, args, answer }) => {
      const sent = args
        .map((a) => a.match(/^(?:mut\s+)?(\w+)\s*:\s*([\s\S]+)$/))
        .filter(([, , t]) => !INJECTED.test(t))
        .map(([, arg, t]) => `${camel(arg)}${/^Option</.test(t) ? "?" : ""}: ${type(t, "In", file)}`);
      return `  ${name}: { args: ${sent.length ? `{ ${sent.join("; ")} }` : "void"}; ret: ${type(answer.match(/^(?:Cmd)?Result<([\s\S]*)>$/)?.[1] ?? answer, "Out", file)} };`;
    });
  const declared = [...written].sort(([a], [b]) => (a < b ? -1 : 1)).map(([, e]) => e.text);
  const body = [...declared, "", "export type RustCommands = {", ...lines, "};", ""].join("\n");
  return [
    "// Generated by scripts/command-types.mjs from the Rust commands: don't edit it, run",
    "// `node scripts/command-types.mjs`. `In` is what a command takes, `Out` what it answers.",
    body.includes("Channel<") ? 'import type { Channel } from "@tauri-apps/api/core";\n' : "",
    body,
  ].join("\n");
}

/** The file as it should be now. */
export const current = () => generate(sources());

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const path = join(root, OUTPUT);
  const text = current();
  if (!process.argv.includes("--check")) writeFileSync(path, text);
  else if (readFileSync(path, "utf8").replaceAll("\r\n", "\n") !== text) {
    console.error(`${OUTPUT} is out of date: run node scripts/command-types.mjs`);
    process.exit(1);
  }
}
