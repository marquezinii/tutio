<script lang="ts">
  import { t, tn } from "#lib/i18n/index.svelte.ts";
  import type { Saga } from "#lib/types.ts";
  import Icon from "./Icon.svelte";
  import PosterCard from "./PosterCard.svelte";
  import Shelf from "./Shelf.svelte";

  /**
   * The films of a saga in the order they came out (R-DESC-12), under a line that says where the
   * person is in it: a check on the ones seen, a filled number on the one to watch next. The film
   * whose page this is has a frame, and is no link.
   */
  let { saga }: { saga: Saga } = $props();

  const uid = $props.id();
  const total = $derived(saga.parts.length);
  // Hard spaces: a long name takes the lines, never its count.
  const note = $derived(
    (saga.seen.length ? t("saga.seen", { seen: saga.seen.length, n: total }) : tn("saga.count", total)).replaceAll(" ", "\u00a0"),
  );
  const steps = $derived(
    saga.parts.map((film, i) => ({
      film,
      n: i + 1,
      seen: saga.seen.includes(film.id),
      here: film.id === saga.current,
      next: film.id === saga.next,
    })),
  );
  const label = (s: (typeof steps)[number]) =>
    s.here ? t("saga.current") : s.next ? t("saga.next") : (s.film.releaseInfo ?? "");

  // The row opens on this page's film, in the middle when it can. Only the row moves: the page
  // stays where the person is reading.
  let list: HTMLElement;
  const current = $derived(saga.current);
  $effect(() => {
    const here = current && list.querySelector<HTMLElement>(".here");
    const row = list.closest<HTMLElement>(".scroll-x");
    if (here && row) row.scrollTo({ left: here.offsetLeft - (row.clientWidth - here.offsetWidth) / 2, behavior: "instant" });
  });
</script>

<div class="saga">
  <Shelf title={saga.name} {note}>
    <ol bind:this={list}>
      {#each steps as step (step.film.id)}
        <li class:seen={step.seen} class:here={step.here} class:next={step.next}>
          <p class="step" id={`${uid}-${step.n}`}>
            <span class="node" aria-hidden="true">
              {#if step.seen}<Icon name="check" size={14} />{:else}{step.n}{/if}
            </span>
            <span class="unseen">{t("saga.position", { n: step.n, total })}{step.seen ? `, ${t("action.seen")}` : ""}{label(step) ? ", " : ""}</span>
            {#key label(step)}<span class="label">{label(step)}</span>{/key}
          </p>
          <PosterCard meta={step.film} current={step.here} about={`${uid}-${step.n}`} />
        </li>
      {/each}
    </ol>
  </Shelf>
</div>

<style>
  .saga {
    --node: 24px;
    --under: 12px;
    animation: arrive 420ms var(--ease-out) both;
  }
  /* Gone back to, the page is as it was left: nothing arrives. */
  :global(main.came-back) .saga {
    animation: none;
  }
  /* Its real height from the start, not the shelf's guess for a row off the screen: names here
     take one line or three, and what is under it must not move once it is drawn. */
  .saga :global(.shelf) {
    content-visibility: visible;
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  /* The shelf lays out its children; a list only says to a screen reader that they are one. */
  ol {
    display: contents;
    list-style: none;
  }
  li {
    position: relative;
    flex: 0 0 auto;
    width: var(--poster-w);
  }
  .step {
    display: flex;
    align-items: center;
    gap: 8px;
    height: var(--node);
    margin: 0 0 var(--under);
    font-size: 12.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--slate);
    white-space: nowrap;
  }
  .node {
    flex: none;
    display: grid;
    place-items: center;
    width: var(--node);
    height: var(--node);
    border-radius: 50%;
    box-shadow: inset 0 0 0 1.5px var(--ink-4);
    font-size: 12px;
    font-weight: 700;
    color: var(--slate-2);
    transition:
      background var(--t-med) var(--ease-out),
      box-shadow var(--t-med) var(--ease-out),
      color var(--t-med) var(--ease-out);
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    animation: show var(--t-med) var(--ease-out);
  }
  @keyframes show {
    from {
      opacity: 0;
    }
  }
  /* The line to the next film, across the gap between two posters: lit behind what was seen. */
  li:not(:last-child) .step::after {
    content: "";
    flex: 1 0 0;
    height: 2px;
    margin-right: -6px;
    border-radius: 2px;
    background: var(--ink-4);
    transition: background var(--t-med) var(--ease-out);
  }
  li.seen .step::after {
    background: var(--slate);
  }
  .seen .node {
    background: var(--ink-4);
    color: var(--snow);
  }
  .here .step {
    color: var(--snow);
  }
  .here:not(.seen) .node {
    box-shadow: inset 0 0 0 1.5px var(--snow);
    color: var(--snow);
  }
  .next .step {
    color: var(--snow);
  }
  .next .node {
    background: var(--snow);
    box-shadow: none;
    color: var(--ink);
  }
  /* This page's film: the frame other posters get under the mouse, always, and nothing to press. */
  li.here :global(.card .art) {
    transform: none;
  }
  li.here :global(.card .art::before) {
    opacity: 1;
  }
  li.here :global(.card .name) {
    color: var(--snow);
  }
  /* The films of a saga begin alike: what tells them apart is at the end of the name, on the
     third line in some languages ("Harry Potter e as Relíquias da Morte: Parte 1"). */
  li :global(.card .name) {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    line-height: 1.35;
    white-space: normal;
    text-wrap: pretty;
  }
  /* The arrows stay beside the posters, however long the names are. */
  .saga :global(.edge) {
    bottom: auto;
    height: calc(var(--node) + var(--under) + var(--poster-w) * 1.5);
  }
  /* Read out, not drawn: the line already shows it. */
  .unseen {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  :global(html.mobile) .saga {
    --node: 22px;
    --under: 10px;
  }
  :global(html.mobile) .step {
    gap: 6px;
    font-size: 12px;
  }
</style>
