/**
 * Saved preferences that a page edits: nothing is saved until the saved copy has been read
 * (or turned out unreadable), so a quick tap can't overwrite it with the defaults. A read the
 * app didn't answer doesn't count: the saved copy may be fine, and saving then would replace
 * it with the defaults. Callers read it again before saving (`toggleHomeRow`). For a setting
 * edited field by field, `editablePrefs` below does all of it.
 */
export function settledStore<T>(load: () => Promise<T>, save: (value: T) => Promise<void>) {
  let settled = false;
  let loading: Promise<T> | null = null;
  return {
    get settled() {
      return settled;
    },
    /** One read at a time: a call while one is running gets that one. */
    load(): Promise<T> {
      if (loading) return loading;
      settled = false;
      loading = load()
        .then(
          (value) => {
            settled = true;
            return value;
          },
          (e) => {
            // Saved but not readable (bad JSON): nothing to keep, the defaults may replace it.
            if (e instanceof SyntaxError) settled = true;
            throw e;
          },
        )
        .finally(() => {
          loading = null;
        });
      return loading;
    },
    /** False (and nothing saved) while the saved copy hasn't been read. */
    async save(value: T): Promise<boolean> {
      if (!settled) return false;
      await save(value);
      return true;
    },
  };
}

/** Keep read-modify-write operations on one setting in order, even after a failed write. */
export function inOrder() {
  let tail = Promise.resolve();
  return function run<T>(operation: () => Promise<T>): Promise<T> {
    const result = tail.then(operation);
    tail = result.then(() => {}, () => {});
    return result;
  };
}

/**
 * A device setting edited one field at a time but saved as one object. Share the initial read,
 * apply edits immediately and write snapshots in order. Each snapshot includes earlier edits:
 * only the last outstanding write can roll the screen back to the last successful one.
 * `write` is also given what is saved by then, for a setting that saves only what changed.
 */
export function editablePrefs<T extends object>(
  current: T,
  defaults: T,
  read: () => Promise<Partial<T>>,
  write: (prefs: T, saved: T) => Promise<void>,
  apply: () => void = () => {},
) {
  const run = inOrder();
  let confirmed = { ...defaults };
  let ready = false;
  let loading: Promise<void> | null = null;
  let latest = 0;
  let newest: Promise<boolean>;

  function show(value: T) {
    for (const key of Object.keys(current) as (keyof T)[]) {
      if (!Object.hasOwn(value, key)) delete current[key];
    }
    Object.assign(current, value);
    apply();
  }

  function load() {
    return (loading ??= run(async () => {
      try {
        confirmed = { ...defaults, ...(await read()) };
      } catch (e) {
        // Malformed JSON may be replaced. A transient failure must preserve the saved copy.
        if (!(e instanceof SyntaxError)) {
          ready = false;
          apply();
          return;
        }
        confirmed = { ...defaults };
      }
      ready = true;
      show(confirmed);
    }).finally(() => {
      loading = null;
    }));
  }

  async function save(patch: Partial<T>): Promise<boolean> {
    if (loading || !ready) await load();
    if (!ready) return false;
    const turn = ++latest;
    const next = { ...current, ...patch };
    show(next);
    return (newest = run(async () => {
      await write(next, confirmed);
      confirmed = next;
      return true;
    }).catch((e) => {
      // A later save carries this change too: how that one ends is how this one does.
      if (turn !== latest) return newest;
      show(confirmed);
      throw e;
    }));
  }

  return { load, save };
}
