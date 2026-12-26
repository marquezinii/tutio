<script lang="ts">
  import { tick } from "svelte";
  import { t } from "#lib/i18n/index.svelte.ts";
  import type { MetaPreview } from "#lib/types.ts";
  import Icon from "./Icon.svelte";
  import PosterCard from "./PosterCard.svelte";

  // A title of the watch history (R-LIB-10): when it was last watched, and taking it out, which
  // asks first. The keyboard goes along: on the question's way out, and back to where it was.
  let { meta, name, when, onforget }: { meta: MetaPreview; name: string; when: string | null; onforget: () => void } = $props();
  const warning = $props.id();
  let asking = $state(false);
  let opener = $state<HTMLButtonElement>();

  async function leave() {
    asking = false;
    await tick();
    opener?.focus();
  }
</script>

<div class="activity">
  <PosterCard {meta} />
  {#if when}<small class="muted">{when}</small>{/if}
  {#if asking}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div onkeydown={(e) => e.key === "Escape" && void leave()}>
      <p id={warning}>{t("history.warning")}</p>
      <button class="danger" onclick={onforget}>{t("common.remove")}</button>
      <button {@attach (el) => el.focus()} aria-describedby={warning} onclick={leave}>{t("common.cancel")}</button>
    </div>
  {:else}
    <button bind:this={opener} data-forget class="muted" aria-label={t("history.forget", { name })} onclick={() => (asking = true)}>
      <Icon name="trash" size={14} />
      {t("common.remove")}
    </button>
  {/if}
</div>

<style>
  .activity {
    min-width: 0;
    font-size: 14px;
  }
  small {
    display: block;
    margin-top: 4px;
    font-size: 13px;
  }
  p {
    margin: 6px 0;
  }
  button {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 9px 10px 9px 0;
    /* Focused below the edge, it comes up clear of a phone's bottom bar. */
    scroll-margin-bottom: calc(var(--bottomnav-h, 0px) + 16px);
  }
  .danger {
    color: var(--danger);
  }
  :global(html.mobile) button {
    min-height: 44px;
  }
</style>
