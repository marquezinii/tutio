<script lang="ts">
  import type { MetaPreview } from "#lib/types.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { localized } from "#lib/localize.svelte.ts";
  import Icon from "./Icon.svelte";
  import PosterCard from "./PosterCard.svelte";

  /** A suggested title: its poster, and "not interested" in its corner (R-DESC-8). */
  let { meta, onrefuse }: { meta: MetaPreview; onrefuse: (m: MetaPreview) => void } = $props();
  const label = $derived(t("forYou.notInterestedIn", { title: localized(meta)?.name ?? meta.name }));
</script>

<div class="suggestion" data-suggestion={meta.id}>
  <PosterCard {meta} />
  <button class="hide" onclick={() => onrefuse(meta)} aria-label={label} title={t("forYou.notInterested")}>
    <span><Icon name="hide" size={16} /></span>
  </button>
</div>

<style>
  .suggestion {
    position: relative;
    flex: 0 0 auto;
  }
  /* A 30px mark in a target a thumb can hit, in the poster's corner. */
  .hide {
    position: absolute;
    top: 0;
    right: 0;
    z-index: 3;
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    padding: 0;
    opacity: 0;
    transition: opacity var(--t-fast);
  }
  .hide span {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: rgba(13, 16, 25, 0.78);
    color: var(--snow);
    transition: background var(--t-fast);
  }
  .hide:hover span {
    background: var(--ink);
  }
  .suggestion:hover .hide,
  .suggestion:focus-within .hide {
    opacity: 1;
  }
  .hide:focus-visible {
    outline-offset: -4px;
    border-radius: 50%;
  }
  /* No hover to reveal it: always there, quieter. */
  @media (hover: none) {
    .hide {
      opacity: 1;
    }
    .hide span {
      width: 28px;
      height: 28px;
      background: rgba(13, 16, 25, 0.62);
      color: #dfe2e8;
    }
  }
</style>
