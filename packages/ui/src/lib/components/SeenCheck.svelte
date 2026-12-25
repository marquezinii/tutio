<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import Icon from "./Icon.svelte";

  // Over a poster's lower corner: the title was seen (R-LIB-11). Quieter than the new episode
  // badge, and the art keeps its light. Inside the card's link, so a screen reader says it.
</script>

<span class="seen"><Icon name="check" size={13} /><span class="sr">{t("action.seen")}</span></span>

<style>
  .seen {
    position: absolute;
    right: 7px;
    bottom: 7px;
    z-index: 1;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: rgba(13, 16, 25, 0.82);
    color: var(--snow);
    box-shadow:
      inset 0 0 0 1px rgba(245, 245, 245, 0.28),
      0 2px 8px rgba(0, 0, 0, 0.4);
    animation: arrive var(--t-med) var(--ease-out);
    pointer-events: none;
  }
  /* Small on busy art: the mark itself a little stronger than the app's icons. */
  .seen :global(svg) {
    stroke-width: 2.6;
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: scale(0.7);
    }
  }
  :global(html.mobile) .seen {
    right: 5px;
    bottom: 5px;
    width: 20px;
    height: 20px;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
