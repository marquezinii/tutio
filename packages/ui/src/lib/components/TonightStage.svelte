<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api } from "#lib/api.ts";
  import { closeOnBack } from "#lib/back.ts";
  import type { NameOf } from "#lib/forYou.svelte.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { localized } from "#lib/localize.svelte.ts";
  import type { TonightPick } from "#lib/types.ts";
  import { artCandidates, calm } from "#lib/ui.svelte.ts";
  import Icon from "./Icon.svelte";
  import TonightCard from "./TonightCard.svelte";

  /**
   * "Surprise me": the posters of what fits run by and stop on one, with its reason. It never
   * starts playing by itself, and with less motion there is no run: the answer is just there.
   */
  let {
    from,
    draw,
    nameOf,
    now,
    direct,
    onclose,
  }: {
    /** The titles it may stop on. */
    from: TonightPick[];
    draw: () => TonightPick | null;
    nameOf: NameOf;
    now: number;
    direct: boolean;
    onclose: () => void;
  } = $props();

  const RUN_MS = 1250;
  /** Posters that go by before the one it stops on, and the ones seen past it. */
  const BEFORE = 14;
  const AFTER = 6;
  /** Somebody asking for one after another isn't about to play each of them. */
  const SETTLED_MS = 1500;

  let chosen = $state.raw<TonightPick | null>(null);
  let reel = $state.raw<TonightPick[]>([]);
  let running = $state(false);
  let stage: HTMLElement;
  let strip = $state<HTMLElement>();
  let run: Animation | undefined;

  async function another() {
    const next = draw();
    if (!next) return onclose();
    run?.cancel();
    const others = from.filter((p) => p.meta.id !== next.meta.id);
    if (calm() || others.length < 2) {
      chosen = next;
      return;
    }
    // Every poster once before one comes again, from a place that isn't always the same.
    const start = Math.floor(Math.random() * others.length);
    const at = (i: number) => others[(start + i) % others.length];
    reel = [...Array(BEFORE).keys()].map(at).concat(next, [...Array(AFTER).keys()].map((i) => at(BEFORE + i)));
    running = true;
    await tick();
    const stop = strip?.children[BEFORE] as HTMLElement | undefined;
    if (!strip || !stop) return void ((chosen = next), (running = false));
    const middle = strip.parentElement!.clientWidth / 2;
    const to = middle - (stop.offsetLeft + stop.offsetWidth / 2);
    const mine = (run = strip.animate([{ transform: `translateX(${middle}px)` }, { transform: `translateX(${to}px)` }], {
      duration: RUN_MS,
      easing: "cubic-bezier(0.16, 0.72, 0.14, 1)",
      fill: "forwards",
    }));
    try {
      await mine.finished;
    } catch {
      // Another run, or the stage was left.
      return;
    }
    stop.classList.add("stopped");
    await new Promise((r) => setTimeout(r, 320));
    if (run !== mine) return;
    // The button that asked for it went away with the last answer: the focus goes to this one.
    const lost = document.activeElement === document.body;
    [chosen, running] = [next, false];
    await tick();
    if (lost) stage?.querySelector<HTMLElement>(".primary")?.focus({ preventScroll: true });
  }

  onMount(() => {
    another();
    const off = closeOnBack(onclose);
    return () => {
      off();
      run?.cancel();
      run = undefined;
    };
  });

  // The one it stopped on is likely to be played: its sources are looked for meanwhile.
  $effect(() => {
    if (!chosen || running || !direct) return;
    const video = chosen.resume?.videoId ?? (chosen.meta.type === "movie" ? chosen.meta.id : null);
    if (!video || chosen.resume?.stream) return;
    const kind = chosen.meta.type;
    const timer = setTimeout(() => void api.prefetchSources(kind, video), SETTLED_MS);
    return () => clearTimeout(timer);
  });

  const nameFor = (p: TonightPick) => localized(p.meta)?.name ?? p.meta.name;
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape" && !e.defaultPrevented) onclose();
  }}
/>

<section class="stage" bind:this={stage} aria-label={t("tonight.surprise")}>
  <p class="status" role="status">
    {#if running}{t("tonight.choosing")}{:else if chosen}{t("tonight.chosen")}: {nameFor(chosen)}{/if}
  </p>
  {#if running}
    <div class="reel" aria-hidden="true">
      <div class="strip" bind:this={strip}>
        {#each reel as p, i (i)}
          {@const poster = artCandidates(localized(p.meta)?.poster ?? p.meta.poster, p.meta.id)[0]}
          <div class="frame">
            <span>{nameFor(p)}</span>
            {#if poster}<img src={poster} alt="" onerror={(e) => ((e.currentTarget as HTMLElement).hidden = true)} />{/if}
          </div>
        {/each}
      </div>
    </div>
  {:else if chosen}
    {#key chosen.meta.id}
      <div class="answer">
        <TonightCard pick={chosen} label={t("tonight.chosen")} {nameOf} {now} {direct} wide>
          {#if from.length > 1}
            <button class="btn glass" onclick={another}><Icon name="shuffle" size={18} />{t("tonight.another")}</button>
          {/if}
          <button class="btn glass" onclick={onclose}>{t("tonight.back")}</button>
        </TonightCard>
      </div>
    {/key}
  {/if}
</section>

<style>
  .stage {
    height: 100%;
  }
  .status {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .answer {
    height: 100%;
    animation: settle 520ms var(--ease-out) both;
  }
  @keyframes settle {
    from {
      opacity: 0;
      transform: scale(0.975);
    }
  }
  .reel {
    display: flex;
    align-items: center;
    height: 100%;
    margin: 0 calc(-1 * var(--gutter));
    overflow: hidden;
    mask-image: linear-gradient(to right, transparent, #000 22%, #000 78%, transparent);
  }
  .strip {
    display: flex;
    gap: 18px;
    will-change: transform;
  }
  .frame {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    height: min(320px, 44vh);
    aspect-ratio: 2 / 3;
    padding: 12px;
    overflow: hidden;
    border-radius: var(--radius-m);
    background: var(--ink-3);
    color: var(--slate-2);
    font-weight: 600;
    text-align: center;
    transition: transform var(--t-med) var(--ease-out);
  }
  .frame img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .frame:global(.stopped) {
    transform: scale(1.08);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.6);
  }
</style>
