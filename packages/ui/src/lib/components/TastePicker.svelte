<script lang="ts">
  import { api } from "#lib/api.ts";
  import { t, tn } from "#lib/i18n/index.svelte.ts";
  import { localized, onVisible, request } from "#lib/localize.svelte.ts";
  import type { MetaPreview, TasteMark } from "#lib/types.ts";
  import { artCandidates } from "#lib/ui.svelte.ts";
  import Icon from "./Icon.svelte";

  /**
   * "Titles you like" (R-DESC-8): what the page goes by before there is a history, and a way
   * to correct it later, with the titles refused so far. Each choice is saved as it is made.
   */
  let {
    enough,
    ondone,
    onerror,
    onempty,
  }: {
    /** Picks needed before suggestions make sense (0 with a history). */
    enough: number;
    ondone: () => void;
    onerror: (text: string) => void;
    /** No add-on gave a title to pick. */
    onempty: () => void;
  } = $props();

  let titles = $state.raw<MetaPreview[] | null>(null);
  let marks = $state.raw<TasteMark[]>([]);
  // Which of a poster's addresses is being tried, per title.
  let tries = $state<Record<string, number>>({});

  const asMeta = (m: TasteMark): MetaPreview => ({
    id: m.metaId,
    type: m.metaType,
    name: m.name,
    poster: m.poster,
    genres: [],
  });
  const liked = $derived(new Set(marks.filter((m) => m.opinion === "like").map((m) => m.metaId)));
  const refused = $derived(marks.filter((m) => m.opinion === "notInterested"));
  const missing = $derived(Math.max(0, enough - liked.size));
  const nameOf = (m: MetaPreview) => localized(m)?.name ?? m.name;
  const posterOf = (m: MetaPreview) => {
    const own = localized(m)?.poster;
    return [...(own ? [own] : []), ...artCandidates(m.poster, m.id)][tries[m.id] ?? 0];
  };

  $effect(() => {
    let gone = false;
    const starters = api.tasteStarters().catch(() => [] as MetaPreview[]);
    const said = api.tasteMarks().catch(() => [] as TasteMark[]);
    Promise.all([starters, said]).then(([offered, before]) => {
      if (gone) return;
      marks = before;
      // Earlier picks first: they stay where they can be taken back.
      const mine = before.filter((m) => m.opinion === "like").map(asMeta);
      const known = new Set(mine.map((m) => m.id));
      titles = [...mine, ...offered.filter((m) => !known.has(m.id))];
      if (titles.length === 0) onempty();
    });
    return () => (gone = true);
  });

  // A tap answers at once; one that couldn't be saved goes back and says so.
  async function toggle(m: MetaPreview) {
    const on = liked.has(m.id);
    const old = marks.find((x) => x.metaId === m.id);
    const without = () => marks.filter((x) => x.metaId !== m.id);
    marks = on
      ? without()
      : [{ metaId: m.id, metaType: m.type, name: m.name, poster: m.poster, opinion: "like", markedAt: 0 }, ...without()];
    try {
      await (on ? api.tasteUnmark(m.id) : api.tasteMark(m, "like"));
    } catch {
      marks = old ? [old, ...without()] : without();
      onerror(t("forYou.saveFailed"));
    }
  }

  let refusedList = $state<HTMLElement>();
  async function allow(m: TasteMark, at: number) {
    try {
      await api.tasteUnmark(m.metaId);
    } catch {
      onerror(t("forYou.saveFailed"));
      return;
    }
    marks = marks.filter((x) => x.metaId !== m.metaId);
    // Its button is gone: the next one takes the focus.
    requestAnimationFrame(() => {
      const left = refusedList?.querySelectorAll<HTMLElement>("button");
      if (left?.length) left[Math.min(at, left.length - 1)].focus();
    });
  }
</script>

<div class="picks">
  {#if titles === null}
    {#each Array(18) as _, i (i)}<div class="ph skeleton"></div>{/each}
  {:else}
    {#each titles as m (m.id)}
      {@const on = liked.has(m.id)}
      {@const poster = posterOf(m)}
      <button
        class="pick"
        class:on
        aria-pressed={on}
        aria-label={nameOf(m)}
        title={nameOf(m)}
        onclick={() => toggle(m)}
        use:onVisible={() => request(m)}
      >
        {#if poster}
          <img src={poster} alt="" loading="lazy" decoding="async" onerror={() => (tries[m.id] = (tries[m.id] ?? 0) + 1)} />
        {:else}
          <span class="fallback">{nameOf(m)}</span>
        {/if}
        <span class="tick" aria-hidden="true"><Icon name="check" size={22} /></span>
      </button>
    {/each}
  {/if}
</div>

<div class="bar">
  <button class="btn primary" onclick={ondone} disabled={missing > 0}>
    {missing > 0 ? tn("forYou.toGo", missing) : t("forYou.show")}
  </button>
</div>

{#if refused.length}
  <section class="refused">
    <h2>{t("forYou.notInterested")}</h2>
    <p class="muted">{t("forYou.refusedText")}</p>
    <ul bind:this={refusedList}>
      {#each refused as m, i (m.metaId)}
        {@const name = nameOf(asMeta(m))}
        <li use:onVisible={() => request(asMeta(m))}>
          <span>{name}</span>
          <button class="btn small" onclick={() => allow(m, i)} aria-label={t("forYou.allowNamed", { title: name })}>
            {t("forYou.allow")}
          </button>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .picks {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--poster-w), 1fr));
    gap: 16px;
  }
  :global(html.mobile) .picks {
    grid-template-columns: repeat(auto-fill, minmax(clamp(80px, 27vw, 132px), 1fr));
    gap: 10px;
  }
  .ph,
  .pick {
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-m);
  }
  .pick {
    position: relative;
    padding: 0;
    overflow: hidden;
    background: var(--ink-3);
    transition: transform var(--t-fast) var(--ease-out);
  }
  .pick:active {
    transform: scale(0.97);
  }
  .pick img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: filter var(--t-fast);
  }
  .pick::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 3px var(--snow);
    opacity: 0;
    transition: opacity var(--t-fast);
  }
  .pick.on::after,
  .pick:focus-visible::after {
    opacity: 1;
  }
  .pick:hover img {
    filter: brightness(0.82);
  }
  .pick.on img {
    filter: brightness(0.5);
  }
  .tick {
    position: absolute;
    inset: 0;
    margin: auto;
    width: 44px;
    height: 44px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--snow);
    color: var(--ink);
    opacity: 0;
    transform: scale(0.8);
    transition:
      opacity var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .pick.on .tick {
    opacity: 1;
    transform: none;
  }
  .fallback {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 12px;
    font-weight: 600;
    color: var(--slate-2);
  }
  /* In reach however long the grid, and gone once past it. */
  .bar {
    position: sticky;
    bottom: calc(var(--bottomnav-h) + 18px);
    z-index: 5;
    display: flex;
    justify-content: center;
    margin-top: 28px;
    pointer-events: none;
  }
  .bar .btn {
    height: 50px;
    padding: 0 30px;
    pointer-events: auto;
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.55);
  }
  .bar .btn:disabled {
    opacity: 1;
    background: var(--ink-4);
    color: var(--slate-2);
  }
  .refused {
    margin-top: 40px;
    max-width: 720px;
  }
  .refused h2 {
    font-size: 21px;
  }
  .refused p {
    margin: 6px 0 12px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 56px;
    border-top: 1px solid var(--line);
  }
  li span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  :global(html.mobile) li .btn {
    height: 44px;
  }
</style>
