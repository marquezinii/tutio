<script lang="ts">
  // Playback Diagnostics (R-PLAY-29): what plays, how it is decoded and how it arrives, over the film
  // and once a second, for whoever wants to know why it stutters. Asks only while it is open.
  import { getVersion } from "@tauri-apps/api/app";
  import { api } from "#lib/api.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { touchPlayer } from "#lib/layout.svelte.ts";
  import { PAST, type Seen, type Stats, diagnose, points, remember } from "#lib/player/diagnostics.ts";
  import Icon from "./Icon.svelte";

  let { source, sound, say, onclose }: Pick<Seen, "source" | "sound"> & {
    /** A word over the picture. */
    say: (icon: string, text: string, ms?: number) => void;
    onclose: () => void;
  } = $props();

  let stats = $state.raw<Stats>({});
  let speeds = $state.raw<number[]>([]);
  let ahead = $state.raw<number[]>([]);
  let size = $state.raw<[number, number]>([0, 0]);
  let version = $state("");
  const lines = $derived(diagnose(stats, { source, sound, size, version }, speeds, ahead));
  const HEIGHT = 14;

  $effect(() => {
    // A browser has none to give.
    getVersion().then((v) => (version = v)).catch(() => {});
    let timer: ReturnType<typeof setTimeout> | undefined;
    let gone = false;
    // The next question waits for the answer: a player busy opening a film may take its time.
    const look = async () => {
      const told = await api.playerStats().catch(() => []);
      if (gone) return;
      stats = Object.fromEntries(told.map((s) => [s.name, s.value]));
      speeds = remember(speeds, stats["cache-speed"]);
      ahead = remember(ahead, stats["demuxer-cache-duration"]);
      size = [innerWidth * devicePixelRatio, innerHeight * devicePixelRatio];
      timer = setTimeout(look, 1000);
    };
    void look();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });

  function copy() {
    navigator.clipboard.writeText(lines.map((l) => `${t(l.label)}: ${l.value}`).join("\n")).then(
      () => say("copy", t("share.copied")),
      () => say("info", t("diag.copyFailed"), 2500),
    );
  }
</script>

<section class={{ touch: touchPlayer }} aria-label={t("diag.title")}>
  <header>
    <h2>{t("diag.title")}</h2>
    <button onclick={copy} aria-label={t("diag.copy")} title={t("diag.copy")}><Icon name="copy" size={15} /></button>
    <button onclick={onclose} aria-label={t("win.close")} title={t("win.close")}><Icon name="close" size={15} /></button>
  </header>
  <dl>
    {#each lines as line (line.label)}
      <dt>{t(line.label)}</dt>
      <dd>
        {#if line.past}
          <span class="now">{line.value}</span>
          <svg viewBox="0 0 {PAST - 1} {HEIGHT}" preserveAspectRatio="none" aria-hidden="true"><polyline points={points(line.past, HEIGHT)} /></svg>
        {:else}{line.value}{/if}
      </dd>
    {/each}
  </dl>
</section>

<style>
  /* Clicks, the wheel and a phone's gestures go through to the film: only its buttons are its own. */
  section {
    position: absolute;
    top: calc(var(--topbar-h) + 60px);
    left: 24px;
    /* Under the menus and "Skip intro", over the picture's own clicks. */
    z-index: 1;
    max-width: min(520px, calc(100vw - 48px));
    padding: 6px 14px 12px;
    border-radius: var(--radius-m);
    background: var(--glass);
    backdrop-filter: blur(16px);
    font-size: 12.5px;
    line-height: 1.55;
    pointer-events: none;
  }
  header {
    display: flex;
    align-items: center;
    margin-right: -8px;
  }
  h2 {
    flex: 1;
    margin: 0 24px 0 0;
    font-family: var(--font-ui);
    font-size: 12.5px;
    font-weight: 650;
  }
  button {
    width: 32px;
    height: 32px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    color: var(--slate-2);
    pointer-events: auto;
    transition:
      background var(--t-fast),
      color var(--t-fast);
  }
  button:hover {
    color: var(--snow);
    background: rgba(245, 245, 245, 0.12);
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0 14px;
    margin: 0;
  }
  dt {
    color: var(--slate-2);
  }
  dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  /* The graph stays where it is, whatever the number. */
  .now {
    display: inline-block;
    min-width: 76px;
  }
  svg {
    width: 120px;
    height: 14px;
    vertical-align: -2px;
    overflow: visible;
    /* The minute still to fill. */
    border-bottom: 1px solid rgba(245, 245, 245, 0.2);
  }
  polyline {
    fill: none;
    stroke: var(--snow);
    stroke-width: 1.5;
    stroke-linejoin: round;
    vector-effect: non-scaling-stroke;
  }
  .touch {
    top: calc(max(12px, var(--safe-top)) + 52px);
    left: max(14px, var(--safe-left));
    /* The controls in the middle of a phone stay in sight, over it. */
    z-index: auto;
    max-width: calc(100vw - 28px);
  }
  .touch button {
    width: 44px;
    height: 44px;
  }
  /* A phone on its side: it ends above the buttons at the foot. */
  @media (max-height: 500px) {
    section {
      padding-block: 0 6px;
      font-size: 11px;
      line-height: 1.35;
    }
  }
</style>
