// The account page in the browser: builds the screens with DOM calls only. Everything that came
// from the server or the person (names, emails) goes in as text (`textContent`), never as markup.
// The logic and every request are in account.mjs, and what the lists show is worked out in
// view.mjs. Signed in, the address says which screen is open (`#security`, `#profile/<uid>`), so
// Back works.
import { AVATARS, Account, AccountError, LANG_FIELD, MAX_PROFILES, PROFILE_COLOR } from "./account.mjs";
import { button, card, field, h, input, say, select, setting, statusLine, toggle } from "./dom.mjs";
import { STRINGS, appLanguage, pickLang } from "./strings.mjs";
import { deviceOf, historyCsv, watchHistory } from "./view.mjs";

const lang = pickLang(location.search, navigator.languages);
const S = STRINGS[lang];
const meta = (name) => document.querySelector(`meta[name="${name}"]`)?.content ?? "";

/** One of the browser's storages. A browser told to keep nothing throws when asked for it (or has
 * none), and a full one when something is saved: signing in then lasts while the page is open. */
function browserStorage(which) {
  const kept = new Map();
  const tab = (use) => {
    try {
      return use(which()) ?? null;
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
  storage: browserStorage(() => sessionStorage),
  local: browserStorage(() => localStorage),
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

/** What just happened, over the screen. */
function flash(text, bad = false) {
  say(document.querySelector("[data-flash]"), text, bad);
}

/** Whether `e` ended the session. If so, the screen asks to sign in, unless one already does. */
function signedOut(e, first = false) {
  if (!(e instanceof AccountError && e.code === "session_expired")) return false;
  if (house || first) signInScreen(S.err_session_expired);
  return true;
}

/**
 * Runs `work` with `control` busy (`free`: still usable); returns its result, or undefined after
 * saying what failed.
 */
async function busy(control, line, work, free = false) {
  const focused = document.activeElement === control;
  control.disabled = !free;
  try {
    return await work();
  } catch (e) {
    if (signedOut(e, true)) return undefined;
    if (e instanceof AccountError && e.code === "reauth_needed") {
      return reauth(() => busy(control, line, work, free));
    }
    if (e instanceof AccountError && e.code === "profile_gone") {
      dashboard(errorText(e), true);
      return undefined;
    }
    say(line, errorText(e), true);
    return undefined;
  } finally {
    control.disabled = false;
    // Disabling it took the keyboard off it: back, unless it went somewhere else meanwhile.
    if (focused && document.activeElement === document.body) control.focus({ preventScroll: true });
  }
}

// ---- language and frame -----------------------------------------------------------------

function frame() {
  document.documentElement.lang = lang;
  document.querySelector("[data-open]").textContent = S.open;
  otherLang();
  const home = document.querySelector("[data-home]");
  home.href = lang === "en" ? "https://tutio.online/en/" : "https://tutio.online/";
  home.title = S.back;
}

/** The link to the page's other language, on the same screen. */
function otherLang() {
  const other = document.querySelector("[data-other-lang]");
  const to = lang === "en" ? "pt-BR" : "en";
  Object.assign(other, { textContent: S.other, href: `?lang=${to}${location.hash}`, hreflang: to, lang: to });
}

/** The screen's heading; signed out, the page is one narrow column in the middle. */
function heading(text, narrow = false) {
  document.querySelector("[data-heading]").textContent = text;
  document.title = `${text} | Tutio`;
  document.getElementById("main").classList.toggle("narrow", narrow);
}

/** `text` with its `{link}` as a link. */
function withLink(text, link) {
  const [before, after = ""] = text.split("{link}");
  return [before, h("a", link), after];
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

function signInScreen(message = "", mode = "password", email = "", forgot = false) {
  screenGen++;
  house = null;
  flash("");
  sideNav();
  const line = statusLine();
  if (message) say(line, message, true);
  const emailInput = input({ type: "email", autocomplete: "username", required: true, value: email });
  heading(S.signInTitle, true);
  const card = h("section", { className: "card" }, h("p", { className: "lead" }, forgot ? S.forgotLead : withLink(S.signInLead, { href: "/", text: S.appLink })));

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
      h("p", { className: "links" }, h("button", { type: "button", className: "link", text: S.forgot, onclick: () => signInScreen("", "code", emailInput.value, true) })),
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
          if (ok && forgot) history.replaceState(null, "", "#security/password");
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

/**
 * Asks for the password (or an emailed code) again, then runs `again`. `forgot`: the password is
 * what they don't know, so the code goes out at once.
 */
function reauth(again, forgot = false) {
  return new Promise((resolve) => {
    const line = statusLine();
    const pass = input({ type: "password", autocomplete: "current-password", required: true });
    const ok = h("button", { className: "btn primary", type: "submit", text: S.confirm });
    const cancel = h("button", { className: "btn", type: "button", text: S.cancel, onclick: () => dialog.close() });
    const dialog = h(
      "dialog",
      { className: "reauth", attrs: { "aria-labelledby": "reauth-title" } },
      h("h2", { id: "reauth-title", text: S.reauthTitle }),
      h("p", { className: "lead", text: forgot ? S.reauthForgot : S.reauthLead }),
    );
    const form = h(
      "form",
      {
        onsubmit: async (e) => {
          e.preventDefault();
          const done = await busy(ok, line, () => (codeMode ? account.reauthWithCode(pass.value) : account.reauth(pass.value)));
          // Cancelled while the password was being checked: the change was called off too.
          if (!done || !dialog.open) return;
          // Closed before the change runs, or a second press would run it again: the control that
          // started it shows how it goes. The `close` event comes later, with `result` set.
          dialog.close();
          result = again();
        },
      },
      field("re-pass", S.password, pass),
      line,
      h("div", { className: "row" }, ok, cancel),
    );
    let codeMode = false;
    const askCode = () => {
      codeMode = true;
      form.querySelector("label").textContent = S.code;
      Object.assign(pass, { type: "text", inputMode: "numeric", autocomplete: "one-time-code", value: "" });
    };
    const sendCode = async () => {
      const sent = await busy(codeLink, line, async () => {
        await account.requestCode(account.session?.email ?? "");
        return true;
      });
      if (!sent) return;
      askCode();
      say(line, tr("codeSent", { email: account.session?.email ?? "" }));
      codeLink.hidden = true;
      pass.focus();
    };
    const codeLink = h("button", { type: "button", className: "link", text: forgot ? S.sendAgain : S.reauthCode, onclick: sendCode });
    dialog.append(form, h("p", { className: "links" }, codeLink));
    let result;
    // Escape closes it too: whatever ends it, the page goes on without the change.
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(result);
    });
    document.body.append(dialog);
    dialog.showModal();
    pass.focus();
    if (!forgot) return;
    askCode();
    void sendCode();
  });
}

// ---- signed in ----------------------------------------------------------------------------

/** The languages Tutio speaks (`LOCALES` in packages/ui/src/lib/i18n/index.svelte.ts). */
const LOCALES = [
  ["en", "English"],
  ["pt-BR", "Português (Brasil)"],
  ["es", "Español"],
  ["fr", "Français"],
  ["de", "Deutsch"],
];
/** Audio and subtitle languages, saved with English after them (packages/ui/src/lib/langChoices.ts). */
const LANG_CHOICES = [
  ["pt-BR,pob,pt,por", "Português (Brasil)"],
  ["pt-PT,pt,por", "Português (Portugal)"],
  ["en,eng", "English"],
  ["es,spa,es-419", "Español"],
  ["fr,fre,fra", "Français"],
  ["de,ger,deu", "Deutsch"],
  ["it,ita", "Italiano"],
  ["ja,jpn", "日本語"],
  ["ko,kor", "한국어"],
  ["zh,chi,zho", "中文"],
];
const withFallback = (codes) => (codes.includes("en,eng") ? codes : `${codes},en,eng`);
const SUB_COLORS = [
  ["#FFFFFF", "colorWhite"],
  ["#FFE14D", "colorYellow"],
  ["#7FE3FF", "colorCyan"],
  ["#9BF59B", "colorGreen"],
];
/** Titles shown at a time in the history. */
const HISTORY_PAGE = 50;

/** The account as last read; the screens are drawn from it and every change is read again. */
let house = null;

const PAGES = {
  overview: { title: "navOverview", draw: overviewPage },
  security: { title: "navSecurity", draw: securityPage },
  devices: { title: "navDevices", draw: devicesPage },
  profiles: { title: "navProfiles", draw: profilesPage },
};

const profileHref = (uid, sub = "") => `#profile/${encodeURIComponent(uid)}${sub}`;

/** What the address asks for (`#security`, `#profile/<uid>/history`); anything else is the start. */
function route() {
  const [name, uid, sub] = location.hash.slice(1).split("/");
  if (name === "profile") {
    const p = house.profiles.find((x) => profileHref(x.uid) === `#profile/${uid}`);
    if (!p) return { page: "profiles", ...PAGES.profiles };
    if (sub === "history") return { page: "profiles", heading: tr("historyOf", { name: p.name }), draw: () => historyPage(p) };
    return { page: "profiles", heading: p.name, draw: () => profilePage(p) };
  }
  return Object.hasOwn(PAGES, name) ? { page: name, ...PAGES[name] } : { page: "overview", ...PAGES.overview };
}

/** Draws the screen the address asks for. */
function show() {
  const { page, title, heading: own, draw } = route();
  heading(own ?? S[title]);
  sideNav(page);
  otherLang();
  app.replaceChildren(...draw().filter(Boolean));
}

/** Goes to `hash` as if a link had been followed, with the account read again on the way. */
function go(hash, message = "") {
  history.pushState(null, "", hash);
  scrollTo(0, 0);
  return dashboard(message);
}

addEventListener("hashchange", () => {
  if (!house) return;
  if (!account.session) return signInScreen(S.err_session_expired);
  flash("");
  show();
  // The new screen starts at its top, for a screen reader and the keyboard too.
  scrollTo(0, 0);
  if (!openAsked()) document.querySelector("[data-heading]").focus({ preventScroll: true });
});

/** `#security/password` opens that form; the address goes back to the page's own. */
function openAsked() {
  const [page, form] = location.hash.slice(1).split("/");
  if (page !== "security" || !form) return false;
  history.replaceState(null, "", "#security");
  document.getElementById(`change-${form}`)?.click();
  return true;
}

function sideNav(current = null) {
  const side = document.querySelector("[data-side]");
  side.hidden = !current;
  if (!current) return side.replaceChildren();
  const out = button(S.signOut, { kind: "small" });
  out.addEventListener("click", async () => {
    out.disabled = true;
    await account.signOut();
    signInScreen();
  });
  side.setAttribute("aria-label", S.navLabel);
  side.replaceChildren(
    h(
      "ul",
      {},
      Object.entries(PAGES).map(([name, { title }]) =>
        h("li", {}, h("a", { href: `#${name}`, text: S[title], attrs: name === current ? { "aria-current": "page" } : {} })),
      ),
    ),
    h("div", { className: "who" }, h("span", { text: tr("signedInAs", { email: account.session?.email ?? "" }) }), out),
  );
  // On a phone the parts are a strip that may be wider than the screen.
  const [strip, open] = [side.firstChild, side.querySelector("[aria-current]")];
  strip.scrollLeft = open.offsetLeft - strip.offsetLeft - 20;
}

/** Reads the account again and draws the screen, with `message` over it. */
async function dashboard(message = "", bad = false) {
  const gen = ++screenGen;
  const [drawn, from] = [!!house, location.hash];
  // Reloading after a change keeps the page where it is; only the first load shows it is working.
  if (!house) {
    heading(S.heading);
    app.replaceChildren(h("p", { className: "muted loading", text: S.loading }));
  }
  let read;
  try {
    read = await account.household();
  } catch (e) {
    if (gen !== screenGen) return;
    if (signedOut(e, true)) return;
    if (drawn && location.hash !== from) return;
    flash(errorText(e), true);
    app.replaceChildren(button(S.retry, { onclick: () => dashboard() }));
    return;
  }
  if (gen !== screenGen) return;
  house = read;
  flash(message, bad);
  // Somebody who followed a link meanwhile keeps the screen they are on, and what they typed.
  if (drawn && location.hash !== from) return;
  const focused = document.activeElement?.id;
  show();
  if (openAsked()) return;
  // The button that was pressed was drawn again: the keyboard stays on it.
  if (focused) document.getElementById(focused)?.focus({ preventScroll: true });
}

function avatar(p, size = 48) {
  const el = h("span", { className: "avatar", attrs: { "aria-hidden": "true" }, text: [...p.name.trim()][0]?.toUpperCase() ?? "?" });
  // Only a colour the app could have saved; anything else keeps the default.
  if (/^#[0-9a-f]{3,8}$/i.test(p.color ?? "")) el.style.backgroundColor = p.color;
  if (size !== 48) el.style.width = el.style.height = `${size}px`;
  // The portrait the apps show, over the letter: without its file the letter stays.
  if (p.avatar) {
    const img = h("img", { alt: "", width: size, height: size, loading: "lazy", onerror: () => img.remove() });
    img.src = `/avatars/s/${p.avatar}.webp`;
    el.append(img);
  }
  return el;
}

const badges = (p) =>
  h(
    "span",
    { className: "badges" },
    p.main && h("span", { className: "badge", text: S.main }),
    p.hasPin && h("span", { className: "badge", text: S.pinBadge }),
    p.kids && h("span", { className: "badge kids", text: S.kidsBadge }),
  );

/** One line that leads somewhere. */
const linkRow = (href, text, ...start) => h("li", {}, h("a", { className: "go", href }, ...start, h("span", { className: "grow", text })));

/**
 * Something that can't be undone: a button that shows what it does and asks once more. `extra`
 * is a field to fill in first.
 */
function confirmStep(id, { open, now, extra, run }) {
  const line = statusLine();
  const act = h("button", { className: "btn danger", type: "submit", text: now });
  const start = button(open, { id, kind: "danger", onclick: () => ask(true) });
  const form = h(
    "form",
    {
      hidden: true,
      onsubmit: (e) => {
        e.preventDefault();
        void busy(act, line, run);
      },
    },
    extra,
    h("div", { className: "row" }, act, button(S.cancel, { onclick: () => ask(false) })),
  );
  function ask(on) {
    form.hidden = !on;
    start.hidden = on;
    (on ? (form.querySelector("input") ?? act) : start).focus();
  }
  return [h("div", { className: "row" }, start), form, line];
}

// ---- overview -----------------------------------------------------------------------------

function overviewPage() {
  return [
    card(
      S.whoTitle,
      house.profiles.length ? S.whoLead : S.noProfiles,
      h(
        "ul",
        { className: "faces" },
        house.profiles.map((p) => h("li", {}, h("a", { href: profileHref(p.uid) }, avatar(p, 72), h("span", { text: p.name })))),
      ),
    ),
    card(
      S.quickTitle,
      null,
      h(
        "ul",
        { className: "rows" },
        linkRow("#security/email", S.quickEmail),
        linkRow("#security/password", S.quickPassword),
        linkRow("#devices", S.quickDevices),
        linkRow("#profiles", S.quickLock),
      ),
    ),
    usageSection(),
    h("p", { className: "muted small", text: S.elsewhere }),
  ];
}

function usageSection() {
  const list = h("ul", { className: "usage" });
  const section = card(S.usageTitle, S.usageLead, list);
  section.hidden = true;
  const fmt = new Intl.NumberFormat(lang);
  account.usage().then(
    (rows) => {
      if (!rows.some(({ used, cap }) => used / cap >= 0.8)) return section.remove();
      section.hidden = false;
      for (const { table, used, cap } of rows) {
        const bar = h("span", { className: "bar" }, h("span", { className: "fill" }));
        bar.firstChild.style.width = `${Math.min(100, (used / cap) * 100)}%`;
        list.append(h("li", {}, h("span", { text: S[`usage_${table}`] ?? table }), bar, h("span", { className: "muted", text: tr("usageOf", { used: fmt.format(used), cap: fmt.format(cap) }) })));
      }
    },
    (e) => signedOut(e) || section.remove(),
  );
  return section;
}

// ---- security -----------------------------------------------------------------------------

function securityPage() {
  return [card(null, S.securityLead, emailRow(), passwordRow()), deleteSection()];
}

/** A setting changed in a form that opens under it, after `ready` has seen to its fields. */
function formRow(id, title, text, forms, line, ready = () => {}) {
  const open = button(S.change, {
    id,
    kind: "small",
    attrs: { "aria-label": title, "aria-expanded": "false" },
    onclick: () => openForm(true),
  });
  function openForm(on) {
    if (on) ready();
    for (const f of forms) f.hidden = !on || f !== forms[0];
    open.setAttribute("aria-expanded", String(on));
    open.hidden = on;
    (on ? forms[0].querySelector("input:enabled") : open).focus();
  }
  const row = h("div", { className: "block" }, h("div", { className: "setting" }, h("div", { className: "what" }, ...text), open), ...forms, line);
  return { row, close: () => openForm(false) };
}

const what = (title, hint) => [h("b", { text: title }), h("p", { className: "muted small", text: hint })];

function emailRow() {
  const line = statusLine();
  const current = account.session?.email ?? "";
  const next = input({ type: "email", autocomplete: "email", required: true });
  const send = h("button", { className: "btn primary", type: "submit", text: S.sendCodes });
  const codeField = () => input({ inputMode: "numeric", autocomplete: "off", maxLength: 10, required: true });
  const codes = [codeField(), codeField()];
  const confirm = h("button", { className: "btn primary", type: "submit", text: S.confirmEmail });
  const cancel = () => button(S.cancel, { onclick: () => close() });
  const lead = h("p", { className: "lead" });
  let asked = "";
  const codesForm = h(
    "form",
    {
      hidden: true,
      onsubmit: async (e) => {
        e.preventDefault();
        const done = await busy(confirm, line, async () => {
          // A code works once: the one already taken isn't sent again when the other was wrong.
          for (const [i, address] of [current, asked].entries()) {
            if (codes[i].disabled) continue;
            const moved = await account.confirmEmail(address, codes[i].value);
            codes[i].disabled = true;
            if (moved) return true;
          }
          throw new AccountError("code_invalid");
        });
        if (done) dashboard(tr("emailSaved", { email: account.session?.email ?? asked }));
      },
    },
    lead,
    h("div", { className: "row" }, confirm, cancel()),
  );
  const form = h(
    "form",
    {
      hidden: true,
      onsubmit: async (e) => {
        e.preventDefault();
        asked = next.value.trim();
        const sent = await busy(send, line, async () => {
          await account.requestEmailChange(asked);
          return true;
        });
        if (!sent) return;
        say(line, "");
        lead.textContent = S.emailCodesSent;
        codesForm.querySelectorAll(".field").forEach((f) => f.remove());
        lead.after(
          ...[current, asked].map((email, i) => field(`em-code-${i}`, tr("emailCodeFor", { email }), Object.assign(codes[i], { value: "", disabled: false }))),
        );
        form.hidden = true;
        codesForm.hidden = false;
        codes[0].focus();
      },
    },
    field("em-new", S.newEmail, next),
    h("div", { className: "row" }, send, cancel()),
  );
  const { row, close } = formRow("change-email", S.changeEmail, what(current, S.emailHint), [form, codesForm], line);
  return row;
}

function passwordRow() {
  const line = statusLine();
  const current = input({ type: "password", autocomplete: "current-password", required: true });
  const next = input({ type: "password", autocomplete: "new-password", minLength: 8, required: true });
  const save = h("button", { className: "btn primary", type: "submit", text: S.savePassword });
  const forgot = h("button", { type: "button", className: "link", text: S.forgotCurrent, onclick: () => reauth(askCurrent, true) });
  const known = h("div", {}, passwordField("pw-current", S.currentPassword, current), h("p", { className: "links" }, forgot));
  const byCode = h("p", { className: "muted small", text: S.passwordByCode });
  /** The current password is asked for, unless a code emailed just now stands in for it. */
  function askCurrent() {
    say(line, "");
    known.hidden = current.disabled = account.confirmedByCode();
    byCode.hidden = !known.hidden;
    (known.hidden ? next : current).focus();
  }
  const form = h(
    "form",
    {
      hidden: true,
      onsubmit: async (e) => {
        e.preventDefault();
        // The code's five minutes went by with the form open.
        if (known.hidden && !account.confirmedByCode()) {
          askCurrent();
          return say(line, S.reauthLead, true);
        }
        const done = await busy(save, line, async () => {
          await account.changePassword(current.value, next.value);
          return true;
        });
        current.value = next.value = "";
        if (!done) return;
        close();
        say(line, S.passwordSaved);
      },
    },
    known,
    byCode,
    passwordField("pw-new", S.newPassword, next),
    h("small", { className: "muted", text: S.newPasswordHint }),
    h("div", { className: "row" }, save, button(S.cancel, { onclick: () => close() })),
  );
  const { row, close } = formRow("change-password", S.changePassword, what(S.password, S.passwordHint), [form], line, askCurrent);
  return row;
}

function deleteSection() {
  const typed = input({ type: "email", autocomplete: "off", required: true });
  return dangerCard(
    S.deleteTitle,
    S.deleteLead,
    confirmStep("delete-account", {
      open: S.deleteStart,
      now: S.deleteNow,
      extra: field("del-email", tr("deleteConfirm", { email: account.session?.email ?? "" }), typed),
      run: async () => {
        await account.deleteAccount(typed.value);
        house = null;
        sideNav();
        flash("");
        heading(S.deletedTitle, true);
        app.replaceChildren(card(null, S.deleted));
      },
    }),
  );
}

function dangerCard(title, lead, children) {
  const el = card(title, lead, ...children);
  el.classList.add("danger-zone");
  return el;
}

// ---- devices ------------------------------------------------------------------------------

function devicesPage() {
  const list = h("ul", { className: "rows devices" }, h("li", { className: "muted", text: S.loading }));
  const section = card(S.devicesTitle, S.devicesLead, list);
  const when = new Intl.DateTimeFormat(lang, { dateStyle: "medium", timeStyle: "short" });
  account.devices().then(
    (rows) => {
      if (!rows) return list.replaceChildren(h("li", { className: "muted", text: S.devicesUnknown }));
      const sorted = [...rows].sort((a, b) => Number(b.current) - Number(a.current) || Date.parse(b.seen_at) - Date.parse(a.seen_at));
      list.replaceChildren(...sorted.map((d) => deviceRow(d, when)));
      if (rows.length < 2) list.append(h("li", { className: "muted", text: S.devicesNone }));
    },
    (e) => signedOut(e) || list.replaceChildren(h("li", { className: "status bad", text: errorText(e) })),
  );
  return [
    section,
    card(
      S.othersTitle,
      S.othersLead,
      ...confirmStep("sign-out-others", {
        open: S.othersTitle,
        now: S.confirm,
        run: async () => {
          await account.signOutOthers();
          await dashboard(S.othersOut);
        },
      }),
    ),
  ];
}

function deviceRow(d, when) {
  const line = statusLine();
  const { app: program, system } = deviceOf(d.user_agent);
  const name = program && system ? tr("deviceOn", { app: program, system }) : program || system || S.deviceUnknown;
  const out = button(S.deviceSignOut, { kind: "small", attrs: { "aria-label": tr("deviceSignOutOf", { device: name }) } });
  out.addEventListener("click", async () => {
    const done = await busy(out, line, async () => {
      await account.signOutDevice(d.id);
      return true;
    });
    if (done) dashboard(tr("deviceOut", { device: name }));
  });
  return h(
    "li",
    {},
    h(
      "div",
      { className: "setting" },
      h("div", { className: "what" }, h("b", { text: name }), h("p", { className: "muted small", text: tr("deviceUsed", { date: when.format(new Date(d.seen_at)) }) })),
      d.current ? h("span", { className: "badge", text: S.thisBrowser }) : out,
    ),
    line,
  );
}

// ---- profiles -----------------------------------------------------------------------------

function profilesPage() {
  const add = h("div", {});
  const full = house.profiles.length >= MAX_PROFILES;
  const open = button(S.addProfile, {
    id: "add-profile",
    onclick: () => {
      open.hidden = true;
      add.replaceChildren(newProfileForm(() => ((open.hidden = false), add.replaceChildren(), open.focus())));
      add.querySelector("input").focus();
    },
  });
  return [
    card(
      null,
      S.profilesLead,
      house.profiles.length
        ? h("ul", { className: "rows profiles" }, house.profiles.map((p) => h("li", {}, h("a", { className: "go", href: profileHref(p.uid) }, avatar(p), h("span", { className: "grow name" }, h("b", { text: p.name }), badges(p))))))
        : h("p", { className: "muted", text: S.noProfiles }),
      // Without profiles nothing was sent yet: the first device's arrive with its first sync.
      house.profiles.length > 0 && !full && h("div", { className: "row" }, open),
      full && h("p", { className: "muted small", text: tr("profileLimit", { max: MAX_PROFILES }) }),
      add,
    ),
    familySection(),
  ];
}

/** The portraits the apps offer, and the plain letter: one to choose, `value()` reads which. */
function portraits(p) {
  const name = `portrait-${p.uid ?? "new"}`;
  const options = [...Array.from({ length: AVATARS }, (_, i) => [`a${String(i + 1).padStart(2, "0")}`, tr("portraitN", { n: i + 1 })]), ["initial", S.portraitLetter]];
  const el = h(
    "fieldset",
    { className: "portraits" },
    h("legend", { text: S.portrait }),
    options.map(([id, label]) =>
      h(
        "label",
        { title: label },
        h("input", { type: "radio", name, value: id, checked: (p.avatar ?? "initial") === id, attrs: { "aria-label": label } }),
        avatar({ ...p, name: p.name || "?", avatar: id === "initial" ? null : id }, 56),
      ),
    ),
  );
  return { el, value: () => el.querySelector("input:checked")?.value ?? "initial" };
}

/** Name and portrait, for a profile that exists or a new one. */
function profileForm(p, { submit, extra, save, cancel }) {
  const line = statusLine();
  const name = input({ type: "text", autocomplete: "off", maxLength: 24, required: true, value: p.name });
  const pictures = portraits(p);
  const ok = h("button", { className: "btn primary", type: "submit", text: submit });
  return h(
    "form",
    {
      className: "wide",
      onsubmit: (e) => {
        e.preventDefault();
        void busy(ok, line, () => save({ name: name.value, avatar: pictures.value() }));
      },
    },
    field("profile-name", S.profileName, name),
    pictures.el,
    extra,
    line,
    h("div", { className: "row" }, ok, button(S.cancel, { onclick: cancel })),
  );
}

function newProfileForm(cancel) {
  // A portrait nobody at home is using yet, as the apps suggest.
  const taken = new Set(house.profiles.map((p) => p.avatar));
  const all = Array.from({ length: AVATARS }, (_, i) => `a${String(i + 1).padStart(2, "0")}`);
  const free = all.filter((a) => !taken.has(a));
  const pool = free.length ? free : all;
  const kids = toggle(false);
  const main = house.profiles.find((p) => p.main);
  const form = profileForm(
    { name: "", color: PROFILE_COLOR, avatar: pool[Math.floor(Math.random() * pool.length)] },
    {
      submit: S.createProfile,
      cancel,
      extra: setting("new-kids", S.kidsNew, S.kidsHint, kids),
      save: async ({ name, avatar }) => {
        const spoken = main?.prefs[LANG_FIELD];
        // Only a kids profile needs one: its country rates the titles (R-PROF-10).
        const starts = kids.checked ? appLanguage(spoken, lang, navigator.languages) : spoken;
        const uid = await account.createProfile({ name, avatar, kids: kids.checked, lang: starts });
        await go(profileHref(uid), tr("profileCreated", { name: name.trim() }));
      },
    },
  );
  return h("div", { className: "block" }, h("h3", { text: S.newProfile }), form);
}

function familySection() {
  const line = statusLine();
  const main = house.profiles.find((p) => p.main)?.name ?? "";
  const lock = button(house.locked ? S.turnLockOff : S.turnLockOn, { id: "family-lock", attrs: { "aria-pressed": String(house.locked) } });
  lock.addEventListener("click", async () => {
    const on = !house.locked;
    const done = await busy(lock, line, () => account.setFamilyLock(on));
    if (done) dashboard(on ? S.lockSavedOn : S.lockSavedOff);
  });
  return card(
    S.familyTitle,
    tr("familyLead", { main }),
    h("div", { className: "row" }, h("span", { className: `state ${house.locked ? "on" : ""}`, text: house.locked ? S.lockOn : S.lockOff }), lock),
    line,
  );
}

// ---- one profile --------------------------------------------------------------------------

const backTo = (href, text) => h("p", { className: "back" }, h("a", { href, text: `‹ ${text}` }));

function profilePage(p) {
  return [backTo("#profiles", S.navProfiles), whoCard(p), locksSection(p), prefsSection(p), subtitlesSection(p), historySection(p), !p.main && deleteProfileSection(p)];
}

function whoCard(p) {
  const edit = h("div", {});
  const open = button(S.edit, {
    id: "edit-profile",
    kind: "small",
    onclick: () => {
      open.hidden = true;
      edit.replaceChildren(
        profileForm(p, {
          submit: S.save,
          cancel: () => ((open.hidden = false), edit.replaceChildren(), open.focus()),
          save: async (change) => {
            await account.renameProfile(p.uid, change);
            await dashboard(S.profileSaved);
          },
        }),
      );
      edit.querySelector("input").focus();
    },
  });
  return h(
    "section",
    { className: "card" },
    h("div", { className: "who-row" }, avatar(p, 72), h("div", { className: "grow name" }, h("b", { text: p.name }), badges(p)), open),
    edit,
  );
}

/**
 * Saves a choice as it is made. The page isn't drawn again and `control` is never switched off
 * (the changes wait for one another): whoever is going down the list, or holding an arrow key,
 * keeps their place. When the last change made to it can't be saved, `back` puts it as it was,
 * and whatever follows the control hears of it as of any other change.
 */
async function savePref(p, line, control, change, back) {
  const turn = (control.turn = (control.turn ?? 0) + 1);
  flash("");
  say(line, "");
  const saved = await busy(control, line, () => account.setPrefs(p, change), true);
  if (saved) p.prefs = saved;
  if (control.turn !== turn) return;
  if (saved) return say(line, S.saved);
  back();
  control.dispatchEvent(new Event("input", { bubbles: true }));
}

/** The saved choice, if it is of the type the apps read (packages/ui/src/lib/saved.ts). */
const chosen = (p, field, type, otherwise) => (typeof p.prefs[field] === type ? p.prefs[field] : otherwise);

/** `inverse`: the switch asks the opposite of what is saved ("Show subtitles" over `subsOff`). */
function prefToggle(p, line, name, byDefault, inverse = false) {
  const read = () => chosen(p, name, "boolean", byDefault) !== inverse;
  const el = toggle(read(), () => savePref(p, line, el, { [name]: el.checked !== inverse }, () => (el.checked = read())));
  return el;
}

/** A list whose first choice, "", is the default; `read` says which one is saved. */
function prefSelect(p, line, name, options, { read, pack = (v) => v, props } = {}) {
  const el = select(options, read(), {
    ...props,
    onchange: () => savePref(p, line, el, { [name]: pack(el.value) }, () => (el.value = read())),
  });
  return el;
}

function langSelect(p, line, name, props) {
  const read = () => {
    const saved = chosen(p, name, "string", "");
    // An older app put the same Brazilian Portuguese in another order.
    const known = LANG_CHOICES.find(([codes]) => withFallback(codes) === withFallback(saved.replace("pt-BR,pt,por,pob", "pt-BR,pob,pt,por")))?.[0];
    return saved && (known ?? saved);
  };
  const options = [["", S.sameAsApp], ...LANG_CHOICES];
  // One this page doesn't offer stays as it is, and goes back as it came.
  const other = options.some(([v]) => v === read()) ? null : read();
  if (other) options.push([other, other]);
  return prefSelect(p, line, name, options, { read, pack: (v) => (v && v !== other ? withFallback(v) : v), props });
}

function prefsSection(p) {
  const line = statusLine();
  const read = () => chosen(p, LANG_FIELD, "string", "");
  const spoken = read();
  const options = [["", S.languageDefault], ...LOCALES];
  if (spoken && !LOCALES.some(([code]) => code === spoken)) options.push([spoken, spoken]);
  return card(
    S.prefsTitle,
    tr("prefsLead", { name: p.name }),
    setting("pref-lang", S.language, p.kids && S.languageKidsHint, prefSelect(p, line, LANG_FIELD, options, { read, pack: (v) => v || null })),
    setting("pref-audio", S.audioLang, null, langSelect(p, line, "audioLangs")),
    setting("pref-next", S.autoNext, S.autoNextHint, prefToggle(p, line, "autoNext", true)),
    setting("pref-skip", S.autoSkip, S.autoSkipHint, prefToggle(p, line, "autoSkip", false)),
    line,
  );
}

function subtitlesSection(p) {
  const line = statusLine();
  const sample = h("span", { text: S.subsSample });
  const range = (name, byDefault, limits, words) => {
    const read = () => String(chosen(p, name, "number", byDefault));
    const out = h("output", { className: "muted small" });
    const el = h("input", { type: "range", ...limits, value: read() });
    const tell = () => (out.textContent = words(el.valueAsNumber));
    el.addEventListener("input", tell);
    // Each press of an arrow key is a change: one save once they stop.
    let wait;
    el.addEventListener("change", () => {
      clearTimeout(wait);
      wait = setTimeout(() => savePref(p, line, el, { [name]: el.valueAsNumber }, () => (el.value = read())), 300);
    });
    tell();
    return { el, out };
  };
  const ranged = (id, label, hint, { el, out }) => {
    const row = setting(id, label, hint, el);
    const both = h("span", { className: "range" });
    row.append(both);
    both.append(el, out);
    return row;
  };
  const color = () => chosen(p, "subColor", "string", "#FFFFFF");
  const colors = h(
    "fieldset",
    { className: "colors" },
    h("legend", { text: S.subColor }),
    SUB_COLORS.map(([value, label]) => {
      const el = h("input", {
        type: "radio",
        name: "sub-color",
        value,
        checked: color() === value,
        attrs: { "aria-label": S[label] },
        onchange: () =>
          savePref(p, line, colors, { subColor: value }, () => {
            for (const c of colors.querySelectorAll("input")) c.checked = c.value === color();
          }),
      });
      const dot = h("span", {});
      dot.style.backgroundColor = value;
      return h("label", { title: S[label] }, el, dot);
    }),
  );
  const shown = prefToggle(p, line, "subsOff", false, true);
  const spoken = langSelect(p, line, "subLangs", { disabled: !shown.checked });
  const style = prefSelect(p, line, "subStyle", [["outline", S.styleOutline], ["shadow", S.styleShadow], ["box", S.styleBox]], {
    read: () => (["shadow", "box"].includes(p.prefs.subStyle) ? p.prefs.subStyle : "outline"),
  });
  const bold = prefToggle(p, line, "subBold", false);
  const size = range("subScale", 1, { min: "0.6", max: "2", step: "0.1" }, (n) => `${Math.round(n * 100)}%`);
  const height = range("subPos", 100, { min: "70", max: "100", step: "1" }, (n) => (n >= 100 ? S.subPosBottom : tr("subPosUp", { n: 100 - n })));
  /** The sample as the player draws them, from what the controls say right now. */
  const draw = () => {
    spoken.disabled = !shown.checked;
    sample.className = style.value === "outline" ? "" : style.value;
    sample.style.color = colors.querySelector(":checked")?.value ?? "";
    sample.style.fontSize = `${Math.round(20 * size.el.valueAsNumber)}px`;
    sample.style.fontWeight = bold.checked ? "750" : "550";
    sample.style.bottom = `${(100 - height.el.valueAsNumber) * 1.2 + 12}px`;
  };
  const section = card(
    S.subsTitle,
    S.subsLead,
    h("div", { className: "sample", attrs: { "aria-hidden": "true" } }, sample),
    setting("sub-show", S.subsShow, S.subsShowHint, shown),
    setting("sub-lang", S.subLang, null, spoken),
    ranged("sub-size", S.subSize, null, size),
    h("div", { className: "setting" }, colors),
    setting("sub-style", S.subStyle, null, style),
    ranged("sub-pos", S.subPos, S.subPosHint, height),
    setting("sub-bold", S.subBold, null, bold),
    line,
  );
  section.addEventListener("input", draw);
  draw();
  return section;
}

function historySection(p) {
  return card(S.historyTitle, tr("historyRow", { name: p.name }), h("div", { className: "row" }, h("a", { className: "btn", href: profileHref(p.uid, "/history"), text: S.historyOpen })));
}

function locksSection(p) {
  const line = statusLine();
  const pinForm = pinEditor(p, line);
  const change = button(p.hasPin ? S.changePin : S.setPin, {
    id: "set-pin",
    kind: "small",
    onclick: () => {
      pinForm.hidden = !pinForm.hidden;
      if (!pinForm.hidden) pinForm.querySelector("input").focus();
    },
  });
  const remove = p.hasPin && button(S.removePin, { kind: "small" });
  if (remove) {
    remove.addEventListener("click", async () => {
      const done = await busy(remove, line, () => account.setPin(p.uid, null));
      if (done) dashboard(tr("pinRemoved", { name: p.name }));
    });
  }
  const main = house.profiles.find((x) => x.main);
  // The PIN asked for on leaving a kids profile is the main one's (R-PROF-10).
  const wayOut = p.kids && !main.hasPin && h("p", { className: "muted small" }, withLink(tr("kidsNoPin", { name: p.name, link: "{link}" }), { href: profileHref(main.uid), text: main.name }));
  const kids = button(p.kids ? S.kidsOff : S.kidsOn, { id: "set-kids", kind: "small", attrs: { "aria-pressed": String(p.kids) } });
  kids.addEventListener("click", async () => {
    const done = await busy(kids, line, () => account.setKids(p.uid, !p.kids, appLanguage(main.prefs[LANG_FIELD], lang, navigator.languages)));
    if (done) dashboard(tr(p.kids ? "kidsRemoved" : "kidsSaved", { name: p.name }));
  });
  return card(
    S.locksTitle,
    null,
    h("div", { className: "setting" }, h("div", { className: "what" }, ...what(S.pinTitle, S.pinLead)), h("div", { className: "actions" }, change, remove)),
    pinForm,
    h("div", { className: "setting" }, h("div", { className: "what" }, ...what(S.kidsNew, p.main ? S.mainNoKids : S.kidsHint), wayOut), !p.main && h("div", { className: "actions" }, kids)),
    line,
  );
}

function pinEditor(p, line) {
  const box = () => input({ type: "password", inputMode: "numeric", autocomplete: "off", maxLength: 6, pattern: "[0-9]{4,6}", required: true });
  const [pin, again] = [box(), box()];
  const save = h("button", { className: "btn primary small", type: "submit", text: S.savePin });
  const form = h(
    "form",
    {
      hidden: true,
      onsubmit: async (e) => {
        e.preventDefault();
        if (pin.value !== again.value) return say(line, S.pinMismatch, true);
        const done = await busy(save, line, () => account.setPin(p.uid, pin.value));
        pin.value = again.value = "";
        if (done) dashboard(tr("pinSaved", { name: p.name }));
      },
    },
    field("pin-new", S.newPin, pin),
    field("pin-again", S.repeatPin, again),
    h("div", { className: "row" }, save, button(S.cancel, { kind: "small", onclick: () => (form.hidden = true) })),
  );
  return form;
}

function deleteProfileSection(p) {
  return dangerCard(
    S.profileDeleteTitle,
    tr("profileDeleteLead", { name: p.name }),
    confirmStep("delete-profile", {
      open: S.profileDelete,
      now: tr("profileDeleteNow", { name: p.name }),
      run: async () => {
        await account.deleteProfile(p.uid);
        await go("#profiles", tr("profileDeleted", { name: p.name }));
      },
    }),
  );
}

// ---- what a profile watched ---------------------------------------------------------------

function historyPage(p) {
  const line = statusLine();
  const list = h("ul", { className: "rows history" });
  const more = button(S.historyMore, { hidden: true });
  const tools = h("div", { className: "row", hidden: true });
  const body = h("div", {}, h("p", { className: "muted", text: S.loading }));
  const section = card(null, S.historyLead, tools, line, body);
  const clear = dangerCard(
    S.historyClear,
    tr("historyClearLead", { name: p.name }),
    confirmStep("clear-history", {
      open: S.historyClear,
      now: S.historyClearNow,
      run: async () => {
        await account.forgetWatched(p.uid);
        await dashboard(tr("historyCleared", { name: p.name }));
      },
    }),
  );
  clear.hidden = true;

  async function load() {
    const rows = await busy(more, line, () => account.watchedBy(p.uid));
    if (!rows) return body.replaceChildren(button(S.retry, { onclick: load }));
    say(line, "");
    let shown = 0;
    let titles = watchHistory(rows);
    const none = () => body.replaceChildren(h("p", { className: "muted", text: S.historyNone }));
    const page = () => {
      list.append(...titles.slice(shown, shown + HISTORY_PAGE).map(titleRow));
      shown += HISTORY_PAGE;
      more.hidden = shown >= titles.length;
    };
    const titleRow = (t) => {
      const drop = button(S.historyRemove, { kind: "small", attrs: { "aria-label": tr("historyRemoveOf", { title: t.name }) } });
      const row = h(
        "li",
        { className: "setting" },
        h("div", { className: "what" }, h("b", { text: t.name }), h("p", { className: "muted small", text: titleText(t) })),
        drop,
      );
      drop.addEventListener("click", async () => {
        const done = await busy(drop, line, async () => {
          await account.forgetWatched(p.uid, t.metaId);
          return true;
        });
        if (!done) return;
        // The keyboard goes on to the title that took its place.
        const next = (row.nextElementSibling ?? row.previousElementSibling)?.querySelector("button");
        row.remove();
        for (const kind of ["progress", "watched"]) rows[kind] = rows[kind].filter((r) => r.meta_id !== t.metaId);
        titles = titles.filter((x) => x !== t);
        shown--;
        say(line, tr("historyRemoved", { title: t.name }));
        if (titles.length) (next ?? more).focus();
        else (none(), (tools.hidden = clear.hidden = true));
      });
      return row;
    };
    if (!titles.length) return none();
    more.onclick = page;
    tools.replaceChildren(button(S.historyDownload, { kind: "small", onclick: () => download(rows) }));
    tools.hidden = clear.hidden = false;
    page();
    body.replaceChildren(list, h("div", { className: "row" }, more));
  }
  void load();
  return [backTo(profileHref(p.uid), p.name), section, clear];
}

/** "23 de dez. de 2026 · Série · 3 episódios vistos · parou em 40%". */
function titleText(t) {
  const seen = t.episodes === 1 ? S.seenEpisode : t.episodes ? tr("seenEpisodes", { n: new Intl.NumberFormat(lang).format(t.episodes) }) : t.whole ? S.seen : null;
  const stopped = t.stopped !== null && tr("stoppedAt", { percent: Math.round(t.stopped * 100) });
  return [new Intl.DateTimeFormat(lang, { dateStyle: "medium" }).format(new Date(t.at * 1000)), S[`type_${t.type}`], seen, stopped].filter(Boolean).join(" · ");
}

function download(rows) {
  const labels = { date: S.csvDate, title: S.csvTitle, episode: S.csvEpisode, type: S.csvType, state: S.csvState, seen: S.seen, types: { movie: S.type_movie, series: S.type_series } };
  const url = URL.createObjectURL(new Blob([historyCsv(rows, labels)], { type: "text/csv;charset=utf-8" }));
  h("a", { href: url, download: S.historyFile }).click();
  // The browser has started reading it by then.
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

frame();
if (!meta("tutio-sync-url") || !meta("tutio-sync-key")) flash(S.err_failed, true);
else if (account.session) dashboard();
else signInScreen();
