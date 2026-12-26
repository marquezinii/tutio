<script lang="ts">
  // Settings › Connected services: Trakt and SIMKL for the active profile (R-TRK-*). Hidden
  // when the build can reach neither (no client id) and for a kids profile: the backend then
  // lists nothing. Connecting shows a short code to type on the service's site, as on a TV.
  import { api } from "#lib/api.ts";
  import type { ConnectCode, TrackerInfo, TrackerService } from "#lib/commands.ts";
  import { errorTextOr, locale, t, timeAgo } from "#lib/i18n/index.svelte.ts";
  import { busyWhileOpen } from "#lib/idle.svelte.ts";
  import { session } from "#lib/session.svelte.ts";
  import Icon from "./Icon.svelte";

  // `shown` tells the page around it, which lists the section in its menu only then.
  let { shown = $bindable(false) }: { shown?: boolean } = $props();
  let services = $state<TrackerInfo[]>([]);
  $effect(() => {
    shown = services.length > 0;
  });
  let connecting = $state<{ service: TrackerService; code: ConnectCode } | null>(null);
  // The code is typed on another screen: "who's watching?" must not take this one's place.
  $effect(() => (connecting ? busyWhileOpen() : undefined));
  // The last question got no answer: asked again until the code runs out.
  let retrying = $state(false);
  let busy = $state<string | null>(null);
  let message = $state<{ service: TrackerService; text: string; error?: boolean } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let connectGen = 0;

  const NAMES: Record<TrackerService, string> = { trakt: "Trakt", simkl: "SIMKL" };
  const name = (service: TrackerService) => NAMES[service];
  // "Trakt or SIMKL": the ones this version reaches.
  const offered = $derived(new Intl.ListFormat(locale(), { type: "disjunction" }).format(services.map((s) => name(s.service))));

  let refreshGen = 0;
  /** False when a newer one took its place meanwhile, or the page was left. */
  async function refresh() {
    const gen = ++refreshGen;
    const list = await api.trackersStatus().catch(() => []);
    if (gen !== refreshGen) return false;
    services = list;
    return true;
  }

  // Again when the profile changes: each profile has its own connections.
  $effect(() => {
    void session.active;
    stop();
    refresh().then((fresh) => fresh && goOn());
    return () => {
      refreshGen++;
      stop();
    };
  });

  function stop() {
    connectGen++;
    clearTimeout(timer);
    connecting = null;
    retrying = false;
  }

  /** A code shown before the page was left, or Tutio closed, may have been typed since. */
  function goOn() {
    const waiting = services.find((s) => s.connecting);
    if (waiting?.connecting && !connecting && !busy) waitFor(waiting.service, waiting.connecting);
  }

  function waitFor(service: TrackerService, code: ConnectCode) {
    connecting = { service, code };
    poll(service, code.interval, Date.now() + code.expiresIn * 1000, connectGen);
  }

  async function connect(service: TrackerService) {
    stop();
    const gen = connectGen;
    message = null;
    busy = service;
    try {
      const code = await api.trackerConnect(service);
      if (gen === connectGen) waitFor(service, code);
    } catch (e) {
      if (gen === connectGen) message = { service, text: errorTextOr(e, "err.bad_answer"), error: true };
    } finally {
      // Whatever stopped it meanwhile, nothing else could start: the buttons wait for `busy`.
      busy = null;
    }
  }

  /** Ask every `every` seconds whether the code was typed, until it runs out at `until`. No answer
   * is not the end of it: on a phone the network can go while the browser is in front. */
  function poll(service: TrackerService, every: number, until: number, gen: number) {
    timer = setTimeout(async () => {
      if (gen !== connectGen || connecting?.service !== service) return;
      if (Date.now() > until) {
        cancel(t("services.expired"));
        return;
      }
      try {
        const state = await api.trackerPoll(service);
        // Connected is connected, even when the person left this page or gave up as the answer
        // came: the history there comes in all the same.
        if (state !== "connected" && (gen !== connectGen || connecting?.service !== service)) return;
        retrying = false;
        if (state === "pending") poll(service, every, until, gen);
        else if (state === "slowDown") poll(service, every + 5, until, gen);
        else if (state === "connected") {
          if (connecting?.service === service) connecting = null;
          void refresh();
          // The first import, with its counts or its error, as "Import now" does it.
          await importNow(service, t("services.done", { service: name(service) }));
        } else cancel(state === "denied" ? t("services.denied", { service: name(service) }) : t("services.expired"), true);
      } catch {
        if (gen !== connectGen || connecting?.service !== service) return;
        retrying = true;
        poll(service, every, until, gen);
      }
    }, every * 1000);
  }

  /** Stop waiting for the code; `why` says why, `ended` when the backend already let it go. */
  function cancel(why: string | null = null, ended = false) {
    const service = connecting?.service;
    stop();
    if (service && !ended) api.trackerCancel(service).catch(() => {});
    if (service && why) message = { service, text: why, error: true };
  }

  /** `saying`: what stands beside the service while its history comes in. */
  async function importNow(service: TrackerService, saying: string | null = null) {
    busy = service;
    message = saying ? { service, text: saying } : null;
    try {
      const n = await api.trackerImport(service);
      message = { service, text: t("services.imported", { watched: n.watched, progress: n.progress }) };
    } catch (e) {
      message = { service, text: errorTextOr(e, "err.bad_answer"), error: true };
    } finally {
      busy = null;
      await refresh();
    }
  }

  async function disconnect(service: TrackerService) {
    busy = service;
    message = null;
    try {
      await api.trackerDisconnect(service);
    } catch (e) {
      message = { service, text: errorTextOr(e, "err.bad_answer"), error: true };
    } finally {
      busy = null;
      await refresh();
    }
  }
</script>

{#if services.length}
  <section id="servicos">
    <header>
      <h2>{t("services.title")}</h2>
      <p>{t("services.text", { services: offered })}</p>
    </header>
    <ul>
      {#each services as s (s.service)}
        <li class="service">
          <div class="line">
            <span class="dot" class:off={!s.connected} class:err={s.needsReconnect} aria-hidden="true"></span>
            <div class="who">
              <b>{name(s.service)}</b>
              <span>
                {#if s.needsReconnect}{t("services.needsReconnect", { service: name(s.service) })}
                {:else if s.connected}{s.user ? t("services.connectedAs", { user: s.user }) : t("services.connected")}{s.importedAt
                    ? ` · ${t("services.lastImport", { when: timeAgo(s.importedAt) })}`
                    : ""}
                {:else}{t("services.notConnected")}{/if}
              </span>
            </div>
            {#if connecting?.service === s.service}
              <button class="btn small" onclick={() => cancel()}>{t("common.cancel")}</button>
            {:else if !s.connected || s.needsReconnect}
              <button class="btn small primary" onclick={() => connect(s.service)} disabled={busy !== null}>
                {s.needsReconnect ? t("services.reconnect") : t("services.connect")}
              </button>
            {/if}
            {#if s.connected && connecting?.service !== s.service}
              {#if !s.needsReconnect}
                <button class="btn small" onclick={() => importNow(s.service)} disabled={busy !== null}>
                  {busy === s.service ? t("services.importing") : t("services.importNow")}
                </button>
              {/if}
              <button
                class="btn small"
                onclick={() => disconnect(s.service)}
                disabled={busy !== null}
                title={t("services.disconnectHint", { service: name(s.service) })}>{t("services.disconnect")}</button
              >
            {/if}
          </div>
          {#if s.connected && s.leftOut > 0}
            <p class="note">{t("services.leftOut", { n: s.leftOut, service: name(s.service) })}</p>
          {/if}
          {#if connecting?.service === s.service}
            <div class="code" role="status">
              <p>{t("services.codeIntro", { url: connecting.code.verificationUrl })}</p>
              <output class="big" aria-label={connecting.code.userCode}>{connecting.code.userCode}</output>
              <div class="row">
                <button class="btn small" onclick={() => connecting && api.openLink(connecting.code.verificationUrl).catch(() => {})}>
                  <Icon name="external" size={16} />{t("services.openSite", { service: name(s.service) })}
                </button>
                <span class="muted small">
                  {retrying ? t("services.retrying", { service: name(s.service) }) : t("services.waiting")}
                </span>
              </div>
            </div>
          {/if}
          {#if message?.service === s.service}
            <p class="note" class:err={message.error} role={message.error ? "alert" : "status"}>{message.text}</p>
          {/if}
        </li>
      {/each}
    </ul>
    {#if services.some((s) => s.service === "trakt")}
      <p class="note">{t("services.traktNotice")}</p>
    {/if}
  </section>
{/if}

<style>
  section {
    padding: 24px;
    border-radius: var(--radius-l);
    background: var(--ink-2);
    margin-bottom: 16px;
    scroll-margin-top: calc(var(--topbar-h) + 16px);
  }
  header {
    margin-bottom: 18px;
  }
  h2 {
    font-size: 20px;
  }
  header p {
    margin: 4px 0 0;
    color: var(--slate);
    font-size: 14px;
    max-width: 70ch;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 10px;
  }
  .service {
    padding: 14px 16px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
  }
  .line {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px 14px;
  }
  .dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: 0 0 0 4px rgba(107, 212, 154, 0.15);
  }
  .dot.off {
    background: var(--slate-2);
    box-shadow: none;
  }
  .dot.err {
    background: var(--danger);
    box-shadow: 0 0 0 4px rgba(240, 122, 122, 0.15);
  }
  .who {
    flex: 1 1 200px;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .who span {
    font-size: 13px;
    color: var(--slate-2);
  }
  /* Over this section's own `.small`. */
  .btn.small {
    font-size: 13.5px;
  }
  .code {
    margin-top: 14px;
  }
  .code p {
    margin: 0 0 8px;
    font-size: 14px;
    color: var(--slate);
    overflow-wrap: anywhere;
  }
  .big {
    display: block;
    font-size: 34px;
    font-weight: 750;
    letter-spacing: 0.12em;
    font-variant-numeric: tabular-nums;
    user-select: all;
  }
  .row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 10px;
  }
  .small {
    font-size: 12.5px;
  }
  .note {
    margin: 10px 0 0;
    font-size: 13.5px;
    color: var(--slate);
  }
  .note.err {
    color: var(--danger);
  }
</style>
