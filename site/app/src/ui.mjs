// The account page in the browser: builds the screens with DOM calls only. Everything that came
// from the server or the person (names, emails) goes in as text (`textContent`), never as markup.
// The logic and every request are in account.mjs.
import { Account, AccountError } from "./account.mjs";
import { STRINGS, pickLang } from "./strings.mjs";

const lang = pickLang(location.search, navigator.languages);
const S = STRINGS[lang];
const meta = (name) => document.querySelector(`meta[name="${name}"]`)?.content ?? "";

/** This tab's storage. A browser told to keep nothing throws when asked for it (or has none), and
 * a full one when something is saved: signing in then lasts while the page is open. */
function tabStorage() {
  const kept = new Map();
  const tab = (use) => {
    try {
      return use(sessionStorage) ?? null;
    } catch {
      return undefined;
    }
  };
  return {
    getItem: (k) => kept.get(k) ?? tab((s) => s.getItem(k)) ?? null,
    setItem(k, v) {
      if (tab((s) => s.setItem(k, v)) === undefined) kept.set(k, v);
      else kept.delete(k);
    },
    removeItem(k) {
      kept.delete(k);
      tab((s) => s.removeItem(k));
    },
  };
}

const account = new Account({
  url: meta("tutio-sync-url"),
  key: meta("tutio-sync-key"),
  fetch: (...args) => fetch(...args),
  storage: tabStorage(),
  crypto,
});

const app = document.getElementById("app");

/** A text with `{name}` placeholders filled, as plain text. */
function tr(key, values = {}) {
  return (S[key] ?? key).replace(/\{(\w+)\}/g, (_, k) => String(values[k] ?? ""));
}

/** The sentence for an error. */
function errorText(e) {
  const code = e instanceof AccountError ? e.code : "failed";
  return S[`err_${code}`] ?? S.err_failed;
}

/**
 * An element. `props` are set as properties (`text` becomes textContent, `on*` listeners,
 * `attrs` attributes); children are nodes or strings (text nodes).
 */
function h(tag, props = {}, ...children) {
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

function field(id, label, input) {
  return h("div", { className: "field" }, h("label", { htmlFor: id, text: label }), Object.assign(input, { id }));
}

function input(props) {
  return h("input", { className: "input", ...props });
}

/** A line under a form or a section that says how it went. */
function statusLine() {
  return h("p", { className: "status", attrs: { role: "status" } });
}

function say(line, text, bad = false) {
  line.textContent = text;
  line.classList.toggle("bad", bad);
}

/** Runs `work` with `button` busy; returns its result, or undefined after saying what failed. */
async function busy(button, line, work) {
  button.disabled = true;
  try {
    return await work();
  } catch (e) {
    if (e instanceof AccountError && e.code === "session_expired") {
      signInScreen(S.err_session_expired);
      return undefined;
    }
    if (e instanceof AccountError && e.code === "reauth_needed") {
      return reauth(() => busy(button, line, work));
    }
    if (e instanceof AccountError && e.code === "profile_gone") {
      dashboard(errorText(e), true);
      return undefined;
    }
    say(line, errorText(e), true);
    return undefined;
  } finally {
    button.disabled = false;
  }
}

// ---- language and frame -----------------------------------------------------------------

function frame() {
  document.documentElement.lang = lang;
  document.title = S.title;
  document.querySelector("[data-open]").textContent = S.open;
  const other = document.querySelector("[data-other-lang]");
  const otherLang = lang === "en" ? "pt-BR" : "en";
  other.textContent = S.other;
  other.href = `?lang=${otherLang}`;
  other.hreflang = otherLang;
  other.lang = otherLang;
  const home = document.querySelector("[data-home]");
  home.href = lang === "en" ? "https://tutio.online/en/" : "https://tutio.online/";
  home.title = S.back;
}

/** The screen's heading; signed out, the page is one narrow column in the middle. */
function heading(text, narrow = false) {
  document.querySelector("[data-heading]").textContent = text;
  document.getElementById("main").classList.toggle("narrow", narrow);
}

/** `text` with its `{link}` as a link to Tutio in the browser, on this same host. */
function withAppLink(text) {
  const [before, after = ""] = text.split("{link}");
  return [before, h("a", { href: "/", text: S.appLink }), after];
}

/** A password field with a button that shows what was typed. */
function passwordField(id, label, box) {
  const show = h("button", {
    className: "reveal",
    type: "button",
    text: S.show,
    attrs: { "aria-pressed": "false", "aria-controls": id },
    onclick: () => {
      const hidden = box.type === "password";
      box.type = hidden ? "text" : "password";
      show.textContent = hidden ? S.hide : S.show;
      show.setAttribute("aria-pressed", String(hidden));
      box.focus();
    },
  });
  const el = field(id, label, box);
  el.append(h("div", { className: "with-reveal" }, box, show));
  return el;
}

// ---- signing in ---------------------------------------------------------------------------

let screenGen = 0;

function signInScreen(message = "", mode = "password", email = "") {
  screenGen++;
  const line = statusLine();
  if (message) say(line, message, true);
  const emailInput = input({ type: "email", autocomplete: "username", required: true, value: email });
  heading(S.signInTitle, true);
  const card = h("section", { className: "card" }, h("p", { className: "lead" }, withAppLink(S.signInLead)));

  if (mode === "password") {
    const pass = input({ type: "password", autocomplete: "current-password", required: true });
    const submit = h("button", { className: "btn primary", type: "submit", text: S.signIn });
    const form = h(
      "form",
      {
        onsubmit: async (e) => {
          e.preventDefault();
          const ok = await busy(submit, line, () => account.signIn(emailInput.value, pass.value));
          if (ok) dashboard();
        },
      },
      field("in-email", S.email, emailInput),
      passwordField("in-pass", S.password, pass),
      line,
      h("div", { className: "row" }, submit),
    );
    card.append(
      form,
      h("p", { className: "links" }, h("button", { type: "button", className: "link", text: S.codeInstead, onclick: () => signInScreen("", "code", emailInput.value) })),
      h("p", { className: "muted small" }, withAppLink(S.forgot)),
    );
  } else {
    const send = h("button", { className: "btn primary", type: "submit", text: S.sendCode });
    const codeInput = input({ inputMode: "numeric", autocomplete: "one-time-code", maxLength: 10, required: true });
    const use = h("button", { className: "btn primary", type: "submit", text: S.useCode });
    const codeForm = h(
      "form",
      {
        hidden: true,
        onsubmit: async (e) => {
          e.preventDefault();
          const ok = await busy(use, line, () => account.signInWithCode(emailInput.value, codeInput.value));
          if (ok) dashboard();
        },
      },
      field("in-code", S.code, codeInput),
      h("div", { className: "row" }, use),
    );
    const sendForm = h(
      "form",
      {
        onsubmit: async (e) => {
          e.preventDefault();
          const sent = await busy(send, line, async () => {
            await account.requestCode(emailInput.value);
            return true;
          });
          if (sent) {
            say(line, tr("codeSent", { email: emailInput.value.trim() }));
            codeForm.hidden = false;
            // The code is the next step now; sending another stays there, quieter.
            send.classList.remove("primary");
            send.textContent = S.sendAgain;
            codeInput.focus();
          }
        },
      },
      field("in-email", S.email, emailInput),
      h("div", { className: "row" }, send),
    );
    card.append(
      sendForm,
      codeForm,
      line,
      h("p", { className: "links" }, h("button", { type: "button", className: "link", text: S.passwordInstead, onclick: () => signInScreen("", "password", emailInput.value) })),
    );
  }
  app.replaceChildren(card);
  emailInput.value ? card.querySelector("input:not([type=email])")?.focus() : emailInput.focus();
}

/** Asks for the password (or an emailed code) again, then runs `again`. */
function reauth(again) {
  return new Promise((resolve) => {
    const line = statusLine();
    const pass = input({ type: "password", autocomplete: "current-password", required: true });
    const ok = h("button", { className: "btn primary", type: "submit", text: S.confirm });
    const cancel = h("button", { className: "btn", type: "button", text: S.cancel, onclick: () => close(undefined) });
    const dialog = h(
      "dialog",
      { className: "reauth", attrs: { "aria-labelledby": "reauth-title" } },
      h("h2", { id: "reauth-title", text: S.reauthTitle }),
      h("p", { className: "lead", text: S.reauthLead }),
    );
    const form = h(
      "form",
      {
        onsubmit: async (e) => {
          e.preventDefault();
          const done = await busy(ok, line, () => (codeMode ? account.reauthWithCode(pass.value) : account.reauth(pass.value)));
          if (done) close(await again());
        },
      },
      field("re-pass", S.password, pass),
      line,
      h("div", { className: "row" }, ok, cancel),
    );
    let codeMode = false;
    const codeLink = h("button", {
      type: "button",
      className: "link",
      text: S.reauthCode,
      onclick: async () => {
        const sent = await busy(codeLink, line, async () => {
          await account.requestCode(account.session?.email ?? "");
          return true;
        });
        if (!sent) return;
        codeMode = true;
        form.querySelector("label").textContent = S.code;
        Object.assign(pass, { type: "text", inputMode: "numeric", autocomplete: "one-time-code", value: "" });
        say(line, tr("codeSent", { email: account.session?.email ?? "" }));
        codeLink.hidden = true;
        pass.focus();
      },
    });
    dialog.append(form, h("p", { className: "links" }, codeLink));
    let result;
    function close(value) {
      result = value;
      dialog.close();
    }
    // Escape closes it too: whatever ends it, the page goes on without the change.
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(result);
    });
    document.body.append(dialog);
    dialog.showModal();
    pass.focus();
  });
}

// ---- signed in ----------------------------------------------------------------------------

async function dashboard(flash = "", bad = false) {
  const gen = ++screenGen;
  heading(S.heading);
  // Reloading after a change keeps the page where it is; only the first load shows it is working.
  if (!app.querySelector(".profiles")) app.replaceChildren(h("p", { className: "muted loading", text: S.loading }));
  let house;
  try {
    house = await account.household();
  } catch (e) {
    if (gen !== screenGen) return;
    if (e instanceof AccountError && e.code === "session_expired") return signInScreen(S.err_session_expired);
    app.replaceChildren(h("p", { className: "status bad", text: errorText(e) }), h("button", { className: "btn", text: S.retry, onclick: () => dashboard() }));
    return;
  }
  if (gen !== screenGen) return;
  const top = statusLine();
  if (flash) say(top, flash, bad);
  app.replaceChildren(top, whoSection(), profilesSection(house), familySection(house), accountSection(), usageSection(), deleteSection());
}

function whoSection() {
  const out = h("button", { className: "btn small", type: "button", text: S.signOut });
  out.addEventListener("click", async () => {
    out.disabled = true;
    await account.signOut();
    signInScreen();
  });
  return h("div", { className: "who" }, h("span", { text: tr("signedInAs", { email: account.session?.email ?? "" }) }), out);
}

function avatar(p) {
  const el = h("span", { className: "avatar", attrs: { "aria-hidden": "true" }, text: [...p.name.trim()][0]?.toUpperCase() ?? "?" });
  // Only a colour the app could have saved; anything else keeps the default.
  if (/^#[0-9a-f]{3,8}$/i.test(p.color ?? "")) el.style.backgroundColor = p.color;
  // The portrait the apps show, over the letter: without its file the letter stays.
  if (p.avatar) {
    const img = h("img", { alt: "", width: 48, height: 48, onerror: () => img.remove() });
    img.src = `/avatars/s/${p.avatar}.webp`;
    el.append(img);
  }
  return el;
}

function profilesSection(house) {
  const section = h("section", { className: "card" }, h("h2", { text: S.profilesTitle }), h("p", { className: "lead", text: S.profilesLead }));
  if (!house.profiles.length) {
    section.append(h("p", { className: "muted", text: S.noProfiles }));
    return section;
  }
  const list = h("ul", { className: "profiles" });
  for (const p of house.profiles) list.append(profileRow(p));
  section.append(list, h("p", { className: "muted small", text: S.pinNote }));
  return section;
}

function profileRow(p) {
  const line = statusLine();
  const badges = h(
    "span",
    { className: "badges" },
    p.main && h("span", { className: "badge", text: S.main }),
    p.hasPin && h("span", { className: "badge", text: S.pinBadge }),
    p.kids && h("span", { className: "badge kids", text: S.kidsBadge }),
  );
  const pinForm = pinEditor(p, line);
  const actions = h("div", { className: "actions" });
  const pinButton = h("button", {
    className: "btn small",
    type: "button",
    text: p.hasPin ? S.changePin : S.setPin,
    onclick: () => {
      pinForm.hidden = !pinForm.hidden;
      if (!pinForm.hidden) pinForm.querySelector("input").focus();
    },
  });
  actions.append(pinButton);
  if (p.hasPin) {
    const remove = h("button", { className: "btn small", type: "button", text: S.removePin });
    remove.addEventListener("click", async () => {
      const done = await busy(remove, line, () => account.setPin(p.uid, null));
      if (done) dashboard(tr("pinRemoved", { name: p.name }));
    });
    actions.append(remove);
  }
  if (!p.main) {
    const kids = h("button", { className: "btn small", type: "button", text: p.kids ? S.kidsOff : S.kidsOn, attrs: { "aria-pressed": String(p.kids) } });
    kids.addEventListener("click", async () => {
      const done = await busy(kids, line, () => account.setKids(p.uid, !p.kids));
      if (done) dashboard(tr(p.kids ? "kidsRemoved" : "kidsSaved", { name: p.name }));
    });
    actions.append(kids);
  }
  return h(
    "li",
    {},
    h("div", { className: "who-row" }, avatar(p), h("div", { className: "name" }, h("b", { text: p.name }), badges), actions),
    p.main && h("p", { className: "muted small", text: S.mainNoKids }),
    pinForm,
    line,
  );
}

function pinEditor(p, line) {
  const id = `pin-${p.uid}`.replace(/[^\w-]/g, "_");
  const pin = input({ type: "password", inputMode: "numeric", autocomplete: "off", maxLength: 6, pattern: "[0-9]{4,6}", required: true });
  const again = input({ type: "password", inputMode: "numeric", autocomplete: "off", maxLength: 6, pattern: "[0-9]{4,6}", required: true });
  const save = h("button", { className: "btn primary small", type: "submit", text: S.savePin });
  const form = h(
    "form",
    {
      className: "pin-form",
      hidden: true,
      onsubmit: async (e) => {
        e.preventDefault();
        if (pin.value !== again.value) return say(line, S.pinMismatch, true);
        const done = await busy(save, line, () => account.setPin(p.uid, pin.value));
        pin.value = again.value = "";
        if (done) dashboard(tr("pinSaved", { name: p.name }));
      },
    },
    field(`${id}-a`, S.newPin, pin),
    field(`${id}-b`, S.repeatPin, again),
    h("div", { className: "row" }, save, h("button", { className: "btn small", type: "button", text: S.cancel, onclick: () => (form.hidden = true) })),
  );
  return form;
}

function familySection(house) {
  const line = statusLine();
  const main = house.profiles.find((p) => p.main)?.name ?? "";
  const toggle = h("button", { className: "btn", type: "button", text: house.locked ? S.turnLockOff : S.turnLockOn, attrs: { "aria-pressed": String(house.locked) } });
  toggle.addEventListener("click", async () => {
    const done = await busy(toggle, line, () => account.setFamilyLock(!house.locked));
    if (done) dashboard(house.locked ? S.lockSavedOff : S.lockSavedOn);
  });
  return h(
    "section",
    { className: "card" },
    h("h2", { text: S.familyTitle }),
    h("p", { className: "lead", text: tr("familyLead", { main }) }),
    h("div", { className: "row" }, h("span", { className: `state ${house.locked ? "on" : ""}`, text: house.locked ? S.lockOn : S.lockOff }), toggle),
    line,
  );
}

function accountSection() {
  const line = statusLine();
  const current = input({ type: "password", autocomplete: "current-password", required: true });
  const next = input({ type: "password", autocomplete: "new-password", minLength: 8, required: true });
  const save = h("button", { className: "btn primary", type: "submit", text: S.savePassword });
  const form = h(
    "form",
    {
      hidden: true,
      onsubmit: async (e) => {
        e.preventDefault();
        const done = await busy(save, line, async () => {
          await account.changePassword(current.value, next.value);
          return true;
        });
        current.value = next.value = "";
        if (done) {
          form.hidden = true;
          say(line, S.passwordSaved);
        }
      },
    },
    passwordField("pw-current", S.currentPassword, current),
    passwordField("pw-new", S.newPassword, next),
    h("small", { className: "muted", text: S.newPasswordHint }),
    h("div", { className: "row" }, save, h("button", { className: "btn", type: "button", text: S.cancel, onclick: () => (form.hidden = true) })),
  );
  const open = h("button", {
    className: "btn",
    type: "button",
    text: S.changePassword,
    onclick: () => {
      form.hidden = false;
      current.focus();
    },
  });
  return h("section", { className: "card" }, h("h2", { text: S.accountTitle }), h("div", { className: "row" }, open), form, line);
}

function usageSection() {
  const list = h("ul", { className: "usage" });
  const section = h("section", { className: "card" }, h("h2", { text: S.usageTitle }), h("p", { className: "lead", text: S.usageLead }), list);
  const fmt = new Intl.NumberFormat(lang);
  account.usage().then(
    (rows) => {
      for (const { table, used, cap } of rows) {
        const bar = h("span", { className: "bar" }, h("span", { className: "fill" }));
        bar.firstChild.style.width = `${Math.min(100, (used / cap) * 100)}%`;
        list.append(h("li", {}, h("span", { text: S[`usage_${table}`] ?? table }), bar, h("span", { className: "muted", text: tr("usageOf", { used: fmt.format(used), cap: fmt.format(cap) }) })));
      }
    },
    () => section.remove(),
  );
  return section;
}

function deleteSection() {
  const line = statusLine();
  const email = account.session?.email ?? "";
  const typed = input({ type: "email", autocomplete: "off", required: true });
  const go = h("button", { className: "btn danger", type: "submit", text: S.deleteNow });
  const form = h(
    "form",
    {
      hidden: true,
      onsubmit: async (e) => {
        e.preventDefault();
        const done = await busy(go, line, async () => {
          await account.deleteAccount(typed.value);
          return true;
        });
        if (done) heading(S.deletedTitle, true);
        if (done) app.replaceChildren(h("section", { className: "card" }, h("p", { className: "lead", text: S.deleted })));
      },
    },
    field("del-email", tr("deleteConfirm", { email }), typed),
    h("div", { className: "row" }, go, h("button", { className: "btn", type: "button", text: S.cancel, onclick: () => (form.hidden = true) })),
  );
  const start = h("button", {
    className: "btn danger",
    type: "button",
    text: S.deleteStart,
    onclick: () => {
      form.hidden = false;
      typed.focus();
    },
  });
  return h("section", { className: "card danger-zone" }, h("h2", { text: S.deleteTitle }), h("p", { className: "lead", text: S.deleteLead }), h("div", { className: "row" }, start), form, line);
}

frame();
if (!meta("tutio-sync-url") || !meta("tutio-sync-key")) app.replaceChildren(h("p", { className: "status bad", text: S.err_failed }));
else if (account.session) dashboard();
else signInScreen();
