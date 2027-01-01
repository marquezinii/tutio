<script lang="ts">
  // A source add-on's health on this device: a line that is always there and, opened, the figures of
  // the last week and the last month day by day (R-ADD-12).
  import { healthDay, healthFigures, healthLine, healthMonth, healthTone } from "#lib/addonHealth.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import type { AddonHealth } from "#lib/types.ts";

  let { health, open = $bindable(false) }: { health: AddonHealth; open?: boolean } = $props();

  // The day under the pointer, or the one the arrow keys are at; on a touch screen, the last one
  // under the finger, which hides it.
  let pointed = $state<number | null>(null);
  const today = $derived(health.days.length - 1);
  function point(e: PointerEvent & { currentTarget: HTMLElement }) {
    const { left, width } = e.currentTarget.getBoundingClientRect();
    const day = Math.floor(((e.clientX - left) / width) * health.days.length);
    pointed = Math.min(Math.max(day, 0), today);
  }
  function step(e: KeyboardEvent) {
    const at = pointed ?? today;
    const to = { ArrowLeft: at - 1, ArrowDown: at - 1, ArrowRight: at + 1, ArrowUp: at + 1, Home: 0, End: today }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    pointed = Math.min(Math.max(to, 0), today);
  }
  const used = $derived(health.days.some((d) => d.asked));
</script>

<details bind:open>
  <summary><span class="dot {healthTone(health)}" aria-hidden="true"></span>{healthLine(health)}</summary>
  <div class="more">
    {#if health.asked}
      <h3>{t("addons.health.week")}</h3>
      <dl>
        {#each healthFigures(health) as [name, value] (name)}
          <div><dt>{name}</dt><dd>{value}</dd></div>
        {/each}
      </dl>
    {/if}
    {#if used}
      <h3>{t("addons.health.month")}</h3>
      <div
        class="days"
        role="slider"
        tabindex="0"
        aria-label={healthMonth(health.days)}
        aria-valuemin={1}
        aria-valuemax={today + 1}
        aria-valuenow={(pointed ?? today) + 1}
        aria-valuetext={healthDay(health.days, pointed ?? today)}
        onkeydown={step}
        onfocus={() => (pointed ??= today)}
        onblur={() => (pointed = null)}
        onpointerdown={point}
        onpointermove={point}
        onpointerleave={(e) => e.pointerType === "mouse" && (pointed = null)}
      >
        {#each health.days as day, i (i)}
          <span class={["day", pointed === i && "pointed"]}>
            {#if day.asked > day.answered}<i class="failed" style:flex-grow={day.asked - day.answered}></i>{/if}
            {#if day.answered}<i class="answered" style:flex-grow={day.answered}></i>{/if}
            {#if !day.asked}<i class="none"></i>{/if}
          </span>
        {/each}
      </div>
      <p class="key" aria-hidden="true">
        {#if pointed !== null}
          {healthDay(health.days, pointed)}
        {:else}
          <span><i class="answered"></i>{t("addons.health.keyAnswered")}</span>
          <span><i class="failed"></i>{t("addons.health.keyFailed")}</span>
        {/if}
      </p>
    {/if}
    <p class="note">{t("addons.health.private")}</p>
  </div>
</details>

<style>
  details {
    margin-top: 10px;
    font-size: 13px;
    color: var(--slate-2);
  }
  summary {
    cursor: pointer;
    width: fit-content;
    border-radius: 6px;
  }
  /* A finger needs more to land on. */
  @media (pointer: coarse) {
    details {
      margin-top: 0;
    }
    summary {
      padding: 12px 0;
    }
  }
  .dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin: 0 7px 0 4px;
    border-radius: 50%;
    background: var(--slate);
  }
  .dot.ok {
    background: var(--ok);
  }
  .dot.bad {
    background: var(--danger);
  }
  /* Neither well nor badly: a ring. */
  .dot.so-so {
    background: none;
    box-shadow: inset 0 0 0 2px var(--snow);
  }
  .more {
    max-width: 440px;
    padding-top: 4px;
  }
  h3 {
    margin: 14px 0 6px;
    font-size: 12.5px;
    font-weight: 650;
    color: var(--snow);
  }
  dl {
    margin: 0;
    display: grid;
    gap: 5px;
  }
  dl div {
    display: flex;
    justify-content: space-between;
    gap: 16px;
  }
  dd {
    margin: 0;
    text-align: right;
    color: var(--snow);
    font-variant-numeric: tabular-nums;
    /* One trouble to a line. */
    white-space: pre-line;
  }
  .days {
    display: flex;
    height: 32px;
    /* A finger along the strip goes from day to day; up and down it still scrolls the page. */
    touch-action: pan-y;
  }
  /* Each day is a full column to point at; the bar in it is thinner. */
  .day {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
    padding: 0 1px;
  }
  .day i {
    flex: 0 0 0;
    width: min(100%, 9px);
    border-radius: 2px;
  }
  .day .none {
    height: 2px;
    flex-basis: 2px;
    background: var(--ink-4);
  }
  .day.pointed i {
    filter: brightness(0.75);
  }
  .answered {
    background: var(--snow);
  }
  .failed {
    background: var(--danger);
  }
  .key {
    display: flex;
    gap: 16px;
    min-height: 1.4em;
    margin: 6px 0 0;
    font-size: 12.5px;
  }
  .key i {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 6px;
    border-radius: 2px;
  }
  .note {
    margin: 12px 0 0;
    font-size: 12.5px;
    color: var(--slate);
  }
</style>
