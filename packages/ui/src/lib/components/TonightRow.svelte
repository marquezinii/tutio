<script lang="ts">
  import { lengthText } from "#lib/forYou.svelte.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { TIMES } from "#lib/tonight.svelte.ts";

  /** Home's way to "Tonight": the question, and the time there is as its answer. */
</script>

<nav class="tonight" aria-labelledby="tonight-lead">
  <h2 id="tonight-lead"><a href="/tonight">{t("tonight.lead")}</a></h2>
  <div class="times scroll-x">
    {#each TIMES as minutes (minutes)}
      <a class="time" href={`/tonight?time=${minutes}`}>{lengthText(minutes)}</a>
    {/each}
    <a class="time" href="/tonight?time=any">{t("tonight.noLimit")}</a>
  </div>
</nav>

<style>
  .tonight {
    display: flex;
    align-items: center;
    gap: 10px 22px;
    padding: 0 var(--gutter);
    margin-bottom: 34px;
  }
  h2 {
    flex: none;
    font-size: 21px;
  }
  .times {
    display: flex;
    gap: 8px;
    padding: 3px;
  }
  .time {
    flex: none;
    height: 38px;
    padding: 0 16px;
    border-radius: 999px;
    background: rgba(245, 245, 245, 0.1);
    font-size: 14px;
    font-weight: 600;
    line-height: 38px;
    transition:
      background var(--t-fast),
      transform var(--t-fast) var(--ease-out);
  }
  .time:hover {
    background: rgba(245, 245, 245, 0.2);
  }
  .time:active {
    transform: scale(0.96);
  }
  /* Phones: the question over its answers, which share the width. */
  :global(html.mobile) .tonight {
    flex-direction: column;
    align-items: stretch;
    margin-bottom: 28px;
  }
  :global(html.mobile) .times {
    margin: 0 calc(-1 * var(--gutter));
    padding: 2px var(--gutter);
  }
  :global(html.mobile) .time {
    flex: 1 0 auto;
    height: 44px;
    padding: 0 14px;
    line-height: 44px;
    text-align: center;
  }
</style>
