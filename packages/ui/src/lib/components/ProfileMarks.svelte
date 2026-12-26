<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import type { Profile } from "#lib/types.ts";
  import Icon from "./Icon.svelte";

  /** What the account's page set on a profile, beside its name: a child's, locked with a PIN. */
  let { profile }: { profile: Profile } = $props();
</script>

{#if profile.kids}<span class="kids">{t("kids.badge")}</span>{/if}{#if profile.locked}<span class="lock" role="img" aria-label={t("pin.locked")}><Icon name="lock" size={14} /></span>{/if}

<style>
  .kids {
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.12);
    font-size: 0.75em;
    vertical-align: 1px;
  }
  .lock {
    display: inline-flex;
    margin-left: 6px;
    vertical-align: -1px;
    opacity: 0.75;
  }
</style>
