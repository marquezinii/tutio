// The account page's logic, without the page: signing in (password or emailed code), keeping
// the session in sessionStorage, and the writes. Some only this page makes (R-SYNC-13: a
// profile's PIN and kids mark, the family add-on lock, the email and password, which devices stay
// signed in, deleting the account); the rest the apps make too (profiles, each person's
// preferences, what they watched). It talks to the sync server as the app does
// (crates/tutio-core/src/sync/auth.rs and rest.rs), and its writes follow sync's row versioning
// (docs/domain-model.md, supabase/migrations/20261220000000_profile_pin.sql) so devices pick them
// up on their next pull and an old device's push can't undo them.
//
// Nothing here touches the DOM: the browser passes its own fetch, sessionStorage, clock and
// WebCrypto, and the tests (scripts/account-page.test.mjs) pass fakes.

/** Rounds for new PINs: `PIN_ITERATIONS` in crates/tutio-core/src/store/pin.rs. */
export const PIN_ITERATIONS = 100000;
/** Random salt bytes for a new PIN (the app accepts 8 to 64). */
export const PIN_SALT_BYTES = 16;
/** A PIN as typed: 4 to 6 ASCII digits (`is_pin` in pin.rs). */
export const PIN_PATTERN = /^[0-9]{4,6}$/;

/** The account settings this page reads (crates/tutio-core/src/keys.rs). */
export const MAIN_PROFILE_KEY = "account.owner";
export const FAMILY_LOCK_KEY = "account.addons_locked";
/** Each profile's preferences are the setting with this name and its uid (`PROFILE_PREFS_PREFIX`). */
export const PROFILE_PREFS_PREFIX = "account.prefs.";
/**
 * What follows a person to every device (R-SET-6): `PROFILE_FIELDS` in
 * crates/tutio-core/src/store/prefs.rs, and the language next to them.
 */
export const PROFILE_FIELDS = [
  "audioLangs",
  "subLangs",
  "subsOff",
  "subScale",
  "subColor",
  "subStyle",
  "subPos",
  "subBold",
  "autoNext",
  "autoSkip",
];
/** The language Tutio speaks to a profile, in the same object. */
export const LANG_FIELD = "lang";

/** How long each title was watched (R-LIB-14): settings under this name, each device's own. */
export const VIEWING_PREFIX = "account.viewing.";
/** Erasing it is a seen mark deleted under this and a title's id, or `*` (store/viewing.rs). */
export const VIEWING_ERASED = "viewing|";

/** Profiles an account may have, and the longest name (`MAX_PROFILES`, `MAX_PROFILE_NAME`). */
export const MAX_PROFILES = 8;
export const MAX_PROFILE_NAME = 48;
/** The colour behind a letter nobody chose one for (`PROFILE_COLOR` in store/household.rs). */
export const PROFILE_COLOR = "#8CA0C8";

/**
 * What goes blank in a row that is deleted, as in a device's own deletions (`outbox` in
 * crates/tutio-core/src/sync/outbox.rs): others only need its ids and date to learn of it. The
 * server blanks the titles' names and posters by itself (`tutio_hollow_deleted`), not the rest. A
 * profile's PIN and kids mark aren't here: they stay, or one brought back would come open
 * (supabase/migrations/20261222000000_deleted_profile_keeps_its_locks.sql).
 */
const BLANKS = {
  profiles: { name: "-", color: "#000000", avatar: null },
  progress: { meta_id: "", meta_type: "", name: "", poster: null, background: null, position_secs: 0, duration_secs: 0 },
  watched: { meta_id: "", meta_type: "", name: "", marked_at: 0 },
};

/** Rows asked for at a time: PostgREST answers at most a thousand. */
const PAGE = 1000;

/** A sign-in older than this asks for the password again before a household change. */
export const REAUTH_AFTER_SECS = 5 * 60;
/** The token is refreshed from this long before it expires (`Session::needs_refresh`). */
export const REFRESH_WITHIN_SECS = 120;
/** GoTrue keeps passwords with bcrypt: at most 72 bytes (`MAX_PASSWORD_BYTES` in auth.rs). */
export const MAX_PASSWORD_BYTES = 72;
export const MIN_PASSWORD_CHARS = 8;

/** Where the session lives in sessionStorage: closing the tab ends it. */
export const SESSION_KEY = "tutio.account";
/** Which session this page opened last, in localStorage: its id alone, which opens nothing. */
export const LAST_SESSION_KEY = "tutio.account.last";

/** The live-row caps per account (supabase/migrations): what "storage used" is measured against. */
export const USAGE_TABLES = [
  ["library", 20000],
  ["progress", 20000],
  ["watched", 20000],
  ["list_items", 20000],
];

/** A refusal the page has a sentence for; `code` names it. */
export class AccountError extends Error {
  constructor(code, detail) {
    super(detail ? `${code}: ${detail}` : code);
    this.code = code;
  }
}

/** Whether `pin` is a PIN as typed. */
export function isPin(pin) {
  return typeof pin === "string" && PIN_PATTERN.test(pin);
}

function base64(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s);
}

/**
 * The stored form of `pin` (docs/domain-model.md): `pbkdf2-sha256$<iterations>$<salt>$<hash>`,
 * PBKDF2-HMAC-SHA256 over the digits as UTF-8, salt and 32-byte hash in standard base64.
 */
export async function hashPin(pin, { subtle, salt, iterations = PIN_ITERATIONS }) {
  if (!isPin(pin)) throw new AccountError("pin_invalid");
  const key = await subtle.importKey("raw", new TextEncoder().encode(pin), "PBKDF2", false, ["deriveBits"]);
  const bits = await subtle.deriveBits({ name: "PBKDF2", hash: "SHA-256", salt, iterations }, key, 256);
  return `pbkdf2-sha256$${iterations}$${base64(salt)}$${base64(new Uint8Array(bits))}`;
}

/**
 * Why a new password can't be used, or null: at least 8 characters and at most 72 bytes
 * (`check_new_password` in auth.rs; an accented letter takes two bytes).
 */
export function passwordProblem(password) {
  if ([...password].length < MIN_PASSWORD_CHARS) return "weak_password";
  if (new TextEncoder().encode(password).length > MAX_PASSWORD_BYTES) return "password_too_long";
  return null;
}

/** How many illustrated portraits the apps ship (`AVATARS` in packages/ui/src/lib/avatars.ts). */
export const AVATARS = 42;

/**
 * The portrait a profile shows, or null for the plain letter: `profileAvatar` in
 * packages/ui/src/lib/avatars.ts, so the page shows the face the apps show.
 */
export function profileAvatar(avatar, uid) {
  if (avatar === "initial") return null;
  const picked = /^a(\d\d)$/.exec(avatar ?? "");
  if (picked && Number(picked[1]) >= 1 && Number(picked[1]) <= AVATARS) return avatar;
  let h = 2166136261;
  for (let i = 0; i < uid.length; i++) h = Math.imul(h ^ uid.charCodeAt(i), 16777619);
  return `a${String(((h >>> 0) % AVATARS) + 1).padStart(2, "0")}`;
}

/** A profile name as the apps keep it: trimmed, cut at the longest, "" for none (`profile_name`). */
export function profileName(raw) {
  return [...String(raw ?? "").trim()].slice(0, MAX_PROFILE_NAME).join("").trimEnd();
}

/** The object a saved setting holds; empty when it holds something else, as the apps read it. */
export function savedObject(raw) {
  try {
    const value = JSON.parse(raw ?? "{}");
    return typeof value === "object" && value !== null && !Array.isArray(value) ? value : {};
  } catch {
    return {};
  }
}

/** What an access token says of itself (the server is who checks it); {} when it can't be read. */
export function tokenClaims(token) {
  try {
    return savedObject(atob(token.split(".")[1].replaceAll("-", "+").replaceAll("_", "/")));
  } catch {
    return {};
  }
}

/**
 * A row of the time watched (`pack` in crates/tutio-core/src/viewing.rs) without what `uid` spent
 * on `metaId`, or on anything (null). Null when it has none of it, or a newer app laid it out.
 */
export function withoutViewing(value, uid, metaId = null) {
  const row = savedObject(value);
  const days = row.v === 1 ? row.p?.[uid] : null;
  if (!days) return null;
  const at = row.t.findIndex((title) => title[0] === metaId);
  const has = ([title]) => metaId === null || title === at;
  if (!days.some(([, lines]) => lines.some(has))) return null;
  const left = days.map(([day, lines]) => [day, lines.filter((l) => !has(l))]).filter(([, lines]) => lines.length);
  if (left.length) row.p[uid] = left;
  else delete row.p[uid];
  // The titles nobody has any more go too; the lines name the others by their place.
  const lines = Object.values(row.p).flatMap((all) => all.flatMap(([, l]) => l));
  if (!lines.length) return "";
  const kept = [...new Set(lines.map(([title]) => title))].sort((a, b) => a - b);
  row.t = kept.map((i) => row.t[i]);
  for (const line of lines) line[0] = kept.indexOf(line[0]);
  return JSON.stringify(row);
}

/** Profiles in the household's order (`PROFILE_ORDER` in store/household.rs: position, uid). */
export function sortProfiles(profiles) {
  return [...profiles].sort((a, b) => a.position - b.position || (a.uid < b.uid ? -1 : a.uid > b.uid ? 1 : 0));
}

/**
 * The main profile's uid (`main_profile_id` in store/household.rs): the account's choice when it
 * is one of the live profiles, else the first in the household's order.
 */
export function mainProfileUid(profiles, owner) {
  if (owner && profiles.some((p) => p.uid === owner)) return owner;
  return sortProfiles(profiles)[0]?.uid ?? null;
}

/** A server error as a code the page can explain (`auth_error` in auth.rs, trimmed). */
export function errorCode(status, body) {
  let v = null;
  try {
    v = JSON.parse(body);
  } catch {
    // Not JSON: told by the status alone.
  }
  const code = v?.error_code ?? (typeof v?.code === "string" ? v.code : null);
  const message = String(v?.msg ?? v?.message ?? v?.error_description ?? v?.error ?? "").toLowerCase();
  switch (code) {
    case "invalid_credentials":
      return "invalid_credentials";
    case "otp_expired":
    case "otp_disabled":
    case "invalid_otp":
      return "code_invalid";
    case "over_email_send_rate_limit":
    case "over_request_rate_limit":
      return "too_many_requests";
    case "weak_password":
      return "weak_password";
    case "same_password":
      return "same_password";
    case "email_address_invalid":
      return "invalid_email";
    case "email_exists":
      return "email_exists";
    case "validation_failed":
      if (message.includes("password")) return message.includes("long") ? "password_too_long" : "weak_password";
      if (message.includes("email")) return "invalid_email";
      return "failed";
    case "refresh_token_not_found":
    case "refresh_token_already_used":
    case "session_not_found":
    case "session_expired":
    case "user_not_found":
    case "bad_jwt":
      return "session_expired";
  }
  if (message.includes("invalid login credentials")) return "invalid_credentials";
  if (message.includes("row limit reached for profiles")) return "profile_limit";
  if (status === 401 || status === 403) return "session_expired";
  if (status === 429) return "too_many_requests";
  return "failed";
}

/**
 * The account's client. `config` holds the server (`url`, the public `key`) and what the page
 * runs on: `fetch`, `storage` (sessionStorage), `local` (localStorage), `now()` in Unix seconds
 * and `crypto`.
 */
export class Account {
  constructor({ url, key, fetch, storage, local, now, crypto }) {
    this.url = url.replace(/\/+$/, "");
    this.key = key;
    this.fetch = fetch;
    this.storage = storage;
    this.local = local;
    this.now = now ?? (() => Math.floor(Date.now() / 1000));
    this.crypto = crypto;
  }

  // ---- the session ----------------------------------------------------------------

  /** The saved session, or null. */
  get session() {
    try {
      const s = JSON.parse(this.storage.getItem(SESSION_KEY) ?? "null");
      return s && typeof s.accessToken === "string" ? s : null;
    } catch {
      return null;
    }
  }

  save(session) {
    if (session) this.storage.setItem(SESSION_KEY, JSON.stringify(session));
    else this.storage.removeItem(SESSION_KEY);
  }

  /** True when the last password or code was typed more than five minutes ago. */
  needsReauth() {
    const s = this.session;
    return !s || this.now() - s.authAt > REAUTH_AFTER_SECS;
  }

  /**
   * True when what opened this session in the last five minutes was an emailed code: the server
   * says so in the token (`amr`), and one that doesn't tell counts as a password.
   */
  confirmedByCode() {
    const { amr } = tokenClaims(this.session?.accessToken);
    return !this.needsReauth() && Array.isArray(amr) && amr.some((by) => by?.method === "otp");
  }

  async request(path, { method = "GET", token, body, prefer } = {}) {
    const headers = { apikey: this.key };
    if (token) headers.Authorization = `Bearer ${token}`;
    if (body !== undefined) headers["Content-Type"] = "application/json";
    if (prefer) headers.Prefer = prefer;
    let res;
    try {
      res = await this.fetch(`${this.url}/${path}`, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    } catch (e) {
      throw new AccountError("network", e?.message);
    }
    return res;
  }

  /** The body of a successful answer, or the server's refusal as an AccountError. */
  async read(res) {
    const text = await res.text();
    if (!res.ok) throw new AccountError(errorCode(res.status, text), `${res.status}`);
    if (!text) return null;
    try {
      return JSON.parse(text);
    } catch (e) {
      throw new AccountError("failed", e?.message ?? "invalid JSON");
    }
  }

  /** A token answer as the session kept; `authAt` moves only when a secret was typed. */
  toSession(t, authAt) {
    return {
      accessToken: t.access_token,
      refreshToken: t.refresh_token,
      expiresAt: this.now() + Number(t.expires_in ?? 3600),
      userId: t.user?.id ?? "",
      email: t.user?.email ?? "",
      authAt,
    };
  }

  async passwordGrant(email, password) {
    const res = await this.request("auth/v1/token?grant_type=password", { method: "POST", body: { email, password } });
    return this.read(res);
  }

  async signIn(email, password) {
    return this.open(await this.passwordGrant(email.trim(), password));
  }

  /**
   * Keeps the session just signed in to. A closed tab forgets its own without telling the server,
   * which would list it as a device for good: the last one this page opened here ends now.
   */
  open(t) {
    const s = this.toSession(t, this.now());
    this.save(s);
    const last = this.local?.getItem(LAST_SESSION_KEY);
    const id = this.rememberLast(s);
    // Best effort: a server from before it can't, and one already gone is nothing to do.
    if (id && last && last !== id) this.requestEnd(last, s).catch(() => {});
    return s;
  }

  /** The id of `session`, kept for the next sign-in to end; undefined when it can't be told. */
  rememberLast(session) {
    const id = tokenClaims(session.accessToken).session_id;
    if (id) this.local?.setItem(LAST_SESSION_KEY, id);
    return id;
  }

  /**
   * Email a sign-in code. Never makes an account (`create_user: false`); an address without one
   * is answered "sent" too, so the page can't be asked who uses Tutio (auth.rs
   * `request_sign_in_code`).
   */
  async requestCode(email) {
    const res = await this.request("auth/v1/otp", { method: "POST", body: { email: email.trim(), create_user: false } });
    if (res.ok) return;
    const text = await res.text();
    let v = null;
    try {
      v = JSON.parse(text);
    } catch {
      // Not JSON.
    }
    const noAccount = res.status === 422 && (v?.error_code === "otp_disabled" || String(v?.msg ?? "").includes("Signups not allowed"));
    if (noAccount) return;
    throw new AccountError(errorCode(res.status, text), `${res.status}`);
  }

  async verifyCode(email, code) {
    const res = await this.request("auth/v1/verify", {
      method: "POST",
      body: { type: "email", email: email.trim(), token: code.replace(/\s+/g, "") },
    });
    return this.read(res);
  }

  async signInWithCode(email, code) {
    return this.open(await this.verifyCode(email, code));
  }

  /** Same account again, by its password: a fresh `authAt` for a household change. */
  async reauth(password) {
    const s = this.session;
    if (!s) throw new AccountError("session_expired");
    const t = await this.passwordGrant(s.email, password);
    return this.adoptReauth(s, t);
  }

  /** Same account again, by an emailed code (for whoever signs in that way). */
  async reauthWithCode(code) {
    const s = this.session;
    if (!s) throw new AccountError("session_expired");
    const t = await this.verifyCode(s.email, code);
    return this.adoptReauth(s, t);
  }

  adoptReauth(old, t) {
    if (t.user?.id !== old.userId) throw new AccountError("session_expired", "another account");
    const s = this.toSession(t, this.now());
    this.save(s);
    this.rememberLast(s);
    // The one it replaces would stay in the account's list of devices for good.
    void this.endSession(old);
    return s;
  }

  /** Signs `session` out on the server. Best effort: the tab forgot it either way. */
  async endSession(session) {
    try {
      await this.request("auth/v1/logout?scope=local", { method: "POST", token: session.accessToken });
    } catch {
      // Without an answer, the server lets the token run out.
    }
  }

  /** The session with a token good for two more minutes at least, refreshed if needed. */
  async fresh() {
    const s = this.session;
    if (!s) throw new AccountError("session_expired");
    if (s.expiresAt - this.now() >= REFRESH_WITHIN_SECS) return s;
    // Deduplicate concurrent refreshes (e.g. `household()` calling `get()` in parallel):
    // Supabase rotates refresh tokens on first use, so a second request with the same token
    // would fail and clear the session.
    if (this._refreshing) return this._refreshing;
    const tokenUsed = s.refreshToken;
    const run = (async () => {
      const res = await this.request("auth/v1/token?grant_type=refresh_token", {
        method: "POST",
        body: { refresh_token: tokenUsed },
      });
      try {
        const t = await this.read(res);
        // Do not resurrect a session if the user signed out while refresh was in flight. If they
        // typed their password again meanwhile (reauth), that newer session is the one to use.
        const now = this.session;
        if (now?.refreshToken !== tokenUsed) {
          if (now?.userId === s.userId) return now;
          throw new AccountError("session_expired");
        }
        const next = { ...this.toSession(t, s.authAt), email: t.user?.email ?? s.email };
        this.save(next);
        return next;
      } catch (e) {
        // Typing the password again ended the session this was refreshing: the newer one is good.
        const now = this.session;
        if (now && now.refreshToken !== tokenUsed && now.userId === s.userId) return now;
        if (
          now?.refreshToken === tokenUsed &&
          (e.code === "session_expired" || e.code === "invalid_credentials")
        ) {
          this.save(null);
        }
        throw e.code === "invalid_credentials" ? new AccountError("session_expired") : e;
      }
    })();
    this._refreshing = run;
    try {
      return await run;
    } finally {
      if (this._refreshing === run) this._refreshing = null;
    }
  }

  /** Throws `reauth_needed` when the sign-in is too old for a household change. */
  requireRecent() {
    if (this.needsReauth()) throw new AccountError("reauth_needed");
  }

  /** Ends this tab's session only (`scope=local`: the family's devices stay signed in). */
  async signOut() {
    const s = this.session;
    this.save(null);
    this.local?.removeItem(LAST_SESSION_KEY);
    if (s) await this.endSession(s);
  }

  // ---- reading the household ------------------------------------------------------

  async get(path) {
    const s = await this.fresh();
    return this.read(await this.request(path, { token: s.accessToken }));
  }

  /** Every row `path` finds, a page at a time (`order` must leave no ties, or pages overlap). */
  async getAll(path, order) {
    const all = [];
    for (;;) {
      const rows = await this.get(`${path}&order=${order}&limit=${PAGE}&offset=${all.length}`);
      all.push(...rows);
      if (rows.length < PAGE) return all;
    }
  }

  /** The account's live profiles (household order), what each one chose, and which one is main. */
  async household() {
    const [rows, settings] = await Promise.all([
      this.get(
        "rest/v1/profiles?select=uid,name,color,avatar,position,pin,kids&deleted=eq.false&order=position.asc,uid.asc",
      ),
      // Not the time watched: up to half a megabyte this page shows nothing of.
      this.get(`rest/v1/settings?select=key,value,updated_at&key=like.account.*&key=not.like.${VIEWING_PREFIX}*`),
    ]);
    const setting = (key) => settings.find((r) => r.key === key);
    const profiles = sortProfiles(
      rows.map((r) => ({
        uid: r.uid,
        name: r.name,
        color: r.color,
        avatar: profileAvatar(r.avatar, r.uid),
        position: Number(r.position) || 0,
        hasPin: typeof r.pin === "string" && r.pin !== "",
        kids: r.kids === true,
        prefs: savedObject(setting(PROFILE_PREFS_PREFIX + r.uid)?.value),
      })),
    );
    const lock = setting(FAMILY_LOCK_KEY);
    const mainUid = mainProfileUid(profiles, setting(MAIN_PROFILE_KEY)?.value ?? null);
    for (const p of profiles) {
      p.main = p.uid === mainUid;
      // The app never follows a kids mark on the main profile (`is_kids`): shown as it acts.
      if (p.main) p.kids = false;
    }
    return { email: this.session?.email ?? "", profiles, mainUid, locked: lock?.value === "1", lockUpdatedAt: Number(lock?.updated_at ?? 0) };
  }

  /** What `uid` watched on every device: its places in videos and its seen marks, as rows. */
  async watchedBy(uid) {
    const own = `profile_uid=eq.${encodeURIComponent(uid)}&deleted=eq.false`;
    const [progress, watched] = await Promise.all([
      this.getAll(
        `rest/v1/progress?select=video_id,meta_id,meta_type,name,position_secs,duration_secs,updated_at&${own}`,
        "updated_at.desc,video_id.asc",
      ),
      this.getAll(`rest/v1/watched?select=item_id,meta_id,meta_type,name,marked_at&${own}`, "marked_at.desc,item_id.asc"),
    ]);
    return { progress, watched };
  }

  /**
   * The devices signed in to the account (`tutio_sessions`, supabase/migrations), this tab
   * included; null on a server that doesn't tell yet.
   */
  async devices() {
    const s = await this.fresh();
    const res = await this.request("rest/v1/rpc/tutio_sessions", { method: "POST", token: s.accessToken, body: {} });
    if (res.status === 404) return null;
    return this.read(res);
  }

  /** Live rows per synced table, against the account's caps: what the account takes up. */
  async usage() {
    const s = await this.fresh();
    return Promise.all(
      USAGE_TABLES.map(async ([table, cap]) => {
        const res = await this.request(`rest/v1/${table}?select=user_id&deleted=eq.false&limit=1`, {
          method: "HEAD",
          token: s.accessToken,
          prefer: "count=exact",
        });
        if (!res.ok) throw new AccountError(errorCode(res.status, ""), `${res.status}`);
        const total = Number(String(res.headers.get("content-range") ?? "").split("/")[1]);
        return { table, used: Number.isFinite(total) ? total : 0, cap };
      }),
    );
  }

  // ---- the writes -----------------------------------------------------------------

  /**
   * Change only `change`'s columns of one live profile. `updated_at` stays as it is, so a
   * device's pending edit of the name still lands; the server moves `synced_at`, which is how
   * devices pick the change up. A profile deleted meanwhile is `profile_gone`.
   */
  async patchProfile(uid, change) {
    this.requireRecent();
    const s = await this.fresh();
    const res = await this.request(`rest/v1/profiles?uid=eq.${encodeURIComponent(uid)}&deleted=eq.false`, {
      method: "PATCH",
      token: s.accessToken,
      prefer: "return=representation",
      body: change,
    });
    const rows = await this.read(res);
    if (!Array.isArray(rows) || rows.length !== 1) throw new AccountError("profile_gone");
    return rows[0];
  }

  /** Set (a 4-6 digit PIN) or remove (null) a profile's PIN. The PIN never leaves the browser. */
  async setPin(uid, pin) {
    if (pin === null) return this.patchProfile(uid, { pin: null });
    if (!isPin(pin)) throw new AccountError("pin_invalid");
    const salt = this.crypto.getRandomValues(new Uint8Array(PIN_SALT_BYTES));
    const hash = await hashPin(pin, { subtle: this.crypto.subtle, salt });
    return this.patchProfile(uid, { pin: hash });
  }

  /** Mark a profile as a kids profile or not. Never the main profile, which speaks for the household.
   * One that chose no language gets `lang`: devices rate its titles by it, and would otherwise each
   * go by their own. */
  async setKids(uid, kids, lang) {
    this.requireRecent();
    if (kids) {
      const { mainUid, profiles } = await this.household();
      if (uid === mainUid) throw new AccountError("main_profile");
      const chosen = profiles.find((p) => p.uid === uid)?.prefs[LANG_FIELD];
      if (lang && typeof chosen !== "string") {
        await this.writeSetting(PROFILE_PREFS_PREFIX + uid, (raw) => JSON.stringify({ [LANG_FIELD]: lang, ...savedObject(raw) }));
      }
    }
    return this.patchProfile(uid, { kids: kids === true });
  }

  /**
   * One of the account's settings, from what the server holds (`change` gets it, or null).
   * Devices take a setting only when it is newer than theirs and the server drops an older write
   * without a word, so the row is dated after both this clock and the server's copy, and read
   * back: a device that wrote between the read and the write wins that race, and the write is
   * tried once more, over what that device wrote.
   */
  async writeSetting(key, change) {
    const path = `rest/v1/settings?select=value,updated_at&key=eq.${encodeURIComponent(key)}`;
    for (let attempt = 0; attempt < 2; attempt++) {
      const known = (await this.get(path))?.[0];
      const value = change(known?.value ?? null);
      const updatedAt = Math.max(this.now(), Number(known?.updated_at ?? 0) + 1);
      const s = await this.fresh();
      await this.read(
        // The row as a device's push sends it (`SettingRow` in sync/wire.rs), upserted the same way.
        await this.request("rest/v1/settings", {
          method: "POST",
          token: s.accessToken,
          prefer: "resolution=merge-duplicates,return=minimal",
          body: [{ key, value, updated_at: updatedAt }],
        }),
      );
      const row = (await this.get(path))?.[0];
      if (row && row.value === value && Number(row.updated_at) >= updatedAt) return { value, updatedAt: Number(row.updated_at) };
    }
    throw new AccountError("setting_race");
  }

  /** The family add-on lock: the `account.addons_locked` row, "1" or "0". */
  async setFamilyLock(on) {
    this.requireRecent();
    return this.writeSetting(FAMILY_LOCK_KEY, () => (on ? "1" : "0"));
  }

  /**
   * Changes some of what a profile chose (R-SET-6): `null` takes a choice out, back to its
   * default. What this page doesn't know about, a newer app's choices, stays. The changes go one
   * after another: two at once would each write over the other's.
   */
  setPrefs(profile, changes) {
    const run = async () => {
      // The language's country rates a kids profile's titles (R-PROF-10): asked for as the kids
      // mark is, so whoever finds the page open can't loosen it.
      if (profile.kids && LANG_FIELD in changes) this.requireRecent();
      const saved = await this.writeSetting(PROFILE_PREFS_PREFIX + profile.uid, (raw) => {
        const prefs = { ...savedObject(raw), ...changes };
        for (const [field, value] of Object.entries(prefs)) if (value === null) delete prefs[field];
        return JSON.stringify(prefs);
      });
      return savedObject(saved.value);
    };
    const turn = (this.prefsTurn ?? Promise.resolve()).then(run, run);
    this.prefsTurn = turn;
    return turn;
  }

  /**
   * A change the apps make too (name, portrait, deleting): unlike a PIN it has a date, and the
   * newest one wins on every device, so it is dated after the server's copy.
   */
  async editProfile(uid, change) {
    const own = `uid=eq.${encodeURIComponent(uid)}&deleted=eq.false`;
    for (let attempt = 0; attempt < 2; attempt++) {
      const known = (await this.get(`rest/v1/profiles?select=updated_at&${own}`))?.[0];
      if (!known) break;
      const s = await this.fresh();
      const rows = await this.read(
        await this.request(`rest/v1/profiles?${own}`, {
          method: "PATCH",
          token: s.accessToken,
          prefer: "return=representation",
          body: { ...change, updated_at: Math.max(this.now(), Number(known.updated_at) + 1) },
        }),
      );
      // None: a device changed it between the read and the write, or deleted it. Asked again.
      if (rows?.length === 1) return rows[0];
    }
    throw new AccountError("profile_gone");
  }

  /** The profile's name and portrait ("a01"…, or "initial" for the plain letter). */
  async renameProfile(uid, { name, avatar }) {
    const kept = profileName(name);
    if (!kept) throw new AccountError("name_empty");
    return this.editProfile(uid, { name: kept, avatar });
  }

  /**
   * A new profile, in `lang` from its first launch, or in whatever each device speaks without one
   * (R-SET-1: it takes only a language that was chosen). The language goes first: without the
   * profile it is a row nobody reads. Returns its uid.
   */
  async createProfile({ name, avatar, kids = false, lang }) {
    this.requireRecent();
    const kept = profileName(name);
    if (!kept) throw new AccountError("name_empty");
    const { profiles } = await this.household();
    if (profiles.length >= MAX_PROFILES) throw new AccountError("profile_limit");
    // As the apps make one: 16 random bytes, in hexadecimal.
    const uid = [...this.crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, "0")).join("");
    if (lang) await this.writeSetting(PROFILE_PREFS_PREFIX + uid, () => JSON.stringify({ [LANG_FIELD]: lang }));
    const s = await this.fresh();
    await this.read(
      await this.request("rest/v1/profiles", {
        method: "POST",
        token: s.accessToken,
        prefer: "return=minimal",
        body: [
          {
            uid,
            name: kept,
            color: PROFILE_COLOR,
            avatar,
            position: Math.max(-1, ...profiles.map((p) => p.position)) + 1,
            kids,
            updated_at: this.now(),
            deleted: false,
          },
        ],
      }),
    );
    return uid;
  }

  /**
   * Delete a profile and what it kept (the server marks its library, lists and history deleted
   * with it, `tutio_profile_cascade`). Never the main one (R-PROF-3).
   */
  async deleteProfile(uid) {
    this.requireRecent();
    const { mainUid } = await this.household();
    if (uid === mainUid) throw new AccountError("main_profile_delete");
    await this.editProfile(uid, { ...BLANKS.profiles, deleted: true });
    await this.cutViewing(await this.viewingRows(), uid, null, this.now());
  }

  /**
   * Takes a title out of what `uid` watched, on every device; without `metaId`, all of it. The
   * rows stay as deletion marks, blank but for their ids, dated after each of them, which is how a
   * device learns of it; one watched again meanwhile is newer and stays.
   */
  async forgetWatched(uid, metaId = null) {
    if (metaId === null) this.requireRecent();
    const title = metaId === null ? "" : `&meta_id=eq.${encodeURIComponent(metaId)}`;
    const own = `profile_uid=eq.${encodeURIComponent(uid)}&deleted=eq.false${title}`;
    // First: a title still on the page is one that can be tried again when this fails.
    await this.forgetViewing(uid, metaId);
    await this.forgetStopped(uid, own);
    for (const table of ["progress", "watched"]) {
      const newest = (await this.get(`rest/v1/${table}?select=updated_at&${own}&order=updated_at.desc&limit=1`))?.[0];
      if (!newest) continue;
      const s = await this.fresh();
      await this.read(
        await this.request(`rest/v1/${table}?${own}`, {
          method: "PATCH",
          token: s.accessToken,
          prefer: "return=minimal",
          body: { ...BLANKS[table], deleted: true, updated_at: Math.max(this.now(), Number(newest.updated_at) + 1) },
        }),
      );
    }
  }

  /**
   * A video stopped near its end has no seen mark here while Trakt and SIMKL have it as watched:
   * without the mark's deletion too, a device's next import would bring the title back (R-TRK-4,
   * `forget_title` in store/progress.rs).
   */
  async forgetStopped(uid, own) {
    const [stopped, seen] = await Promise.all([
      this.getAll(`rest/v1/progress?select=video_id,updated_at&${own}`, "updated_at.desc,video_id.asc"),
      this.getAll(`rest/v1/watched?select=item_id&${own}`, "item_id.asc"),
    ]);
    const marked = new Set(seen.map((r) => r.item_id));
    const rows = stopped
      .filter((r) => !marked.has(r.video_id))
      .map((r) => ({ profile_uid: uid, item_id: r.video_id, ...BLANKS.watched, updated_at: Math.max(this.now(), Number(r.updated_at) + 1), deleted: true }));
    for (let i = 0; i < rows.length; i += PAGE) await this.upsert("watched", rows.slice(i, i + PAGE));
  }

  /**
   * Takes the same out of the time watched (`forget_viewing` in store/viewing.rs): a mark tells
   * each device to erase its own, dated after every row there is, and the rows here change now.
   */
  async forgetViewing(uid, metaId) {
    const item = VIEWING_ERASED + (metaId ?? "*");
    const [rows, marks] = await Promise.all([
      this.viewingRows(),
      this.get(`rest/v1/watched?select=updated_at&profile_uid=eq.${encodeURIComponent(uid)}&item_id=eq.${encodeURIComponent(item)}`),
    ]);
    const at = Math.max(this.now(), ...[...rows, ...marks].map((r) => Number(r.updated_at) + 1));
    // A deletion as a device's push sends it (sync/outbox.rs).
    await this.upsert("watched", [{ profile_uid: uid, item_id: item, ...BLANKS.watched, updated_at: at, deleted: true }]);
    await this.cutViewing(rows, uid, metaId, at + 1);
  }

  viewingRows() {
    return this.get(`rest/v1/settings?select=key,value,updated_at&key=like.${VIEWING_PREFIX}*&deleted=eq.false`);
  }

  /** Writes back the `rows` that change without what `uid` watched, `at` the earliest. */
  async cutViewing(rows, uid, metaId, at) {
    const cut = rows.flatMap(({ key, value, updated_at }) => {
      const left = withoutViewing(value, uid, metaId);
      return left === null ? [] : [{ key, value: left, updated_at: Math.max(at, Number(updated_at) + 1), deleted: left === "" }];
    });
    if (cut.length) await this.upsert("settings", cut);
  }

  async upsert(table, rows) {
    const s = await this.fresh();
    await this.read(
      await this.request(`rest/v1/${table}`, { method: "POST", token: s.accessToken, prefer: "resolution=merge-duplicates,return=minimal", body: rows }),
    );
  }

  /** Signs one device out of the account; what is already on it stays there. */
  async signOutDevice(id) {
    this.requireRecent();
    await this.read(await this.requestEnd(id, await this.fresh()));
  }

  requestEnd(id, session) {
    return this.request("rest/v1/rpc/tutio_end_session", { method: "POST", token: session.accessToken, body: { p_session: id } });
  }

  /** Signs every other device out, keeping this tab in. */
  async signOutOthers() {
    this.requireRecent();
    const s = await this.fresh();
    await this.read(await this.request("auth/v1/logout?scope=others", { method: "POST", token: s.accessToken }));
  }

  /**
   * Asks for the account to move to another address. Nothing changes until the codes emailed to
   * both (`double_confirm_changes` in supabase/config.jsonc) come back in `confirmEmail`.
   */
  async requestEmailChange(email) {
    this.requireRecent();
    const s = await this.fresh();
    await this.read(await this.request("auth/v1/user", { method: "PUT", token: s.accessToken, body: { email: email.trim() } }));
  }

  /**
   * One of the two codes, typed for the address it was sent to. True once the account has moved:
   * the server answers the second code with a session under the new address.
   */
  async confirmEmail(address, code) {
    const res = await this.request("auth/v1/verify", {
      method: "POST",
      body: { type: "email_change", email: address.trim(), token: code.replace(/\s+/g, "") },
    });
    const t = await this.read(res);
    if (!t?.access_token) return false;
    const old = this.session;
    if (!old) throw new AccountError("session_expired");
    this.adoptReauth(old, t);
    return true;
  }

  /**
   * A new password, after the current one is typed again (and checked by signing in with it). For
   * whoever forgot it, a code emailed just now stands in: reading that inbox is all a password
   * reset asks for too.
   */
  async changePassword(current, next) {
    const problem = passwordProblem(next);
    if (problem) throw new AccountError(problem);
    const s = this.confirmedByCode() ? await this.fresh() : await this.reauth(current);
    const res = await this.request("auth/v1/user", { method: "PUT", token: s.accessToken, body: { password: next } });
    await this.read(res);
  }

  /**
   * Delete the account and everything the server keeps for it (`delete_my_account`). The page
   * asks for the account's email to be typed first; `typed` is checked here too.
   */
  async deleteAccount(typed) {
    this.requireRecent();
    const s = await this.fresh();
    if (String(typed ?? "").trim().toLowerCase() !== s.email.toLowerCase()) throw new AccountError("confirm_mismatch");
    const res = await this.request("rest/v1/rpc/delete_my_account", { method: "POST", token: s.accessToken, body: {} });
    await this.read(res);
    this.save(null);
    this.local?.removeItem(LAST_SESSION_KEY);
  }
}
