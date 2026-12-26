<script lang="ts">
  import type { Snippet } from "svelte";
  import { api } from "#lib/api.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import { isKids } from "#lib/session.svelte.ts";

  /**
   * Around a page's "there is nothing here": a kids profile whose age ratings can't be checked is
   * told that instead, since its titles are only hidden (R-PROF-10). Asked as it appears, and
   * again when what the page found (`about`) is another answer.
   */
  let { about, children }: { about?: unknown; children: Snippet } = $props();
  const reason = (_about: unknown) => (isKids() ? api.kidsStatus().then((s) => s.blocked, () => null) : null);
</script>

{#await reason(about) then blocked}
  {#if blocked}
    <div>
      <h2>{t("kids.blockedTitle")}</h2>
      <p class="muted">{t(`kids.blocked.${blocked}`)}</p>
    </div>
  {:else}
    {@render children()}
  {/if}
{/await}

<style>
  h2 {
    margin: 0 0 10px;
    font-size: 24px;
  }
  p {
    margin: 0;
    max-width: 52ch;
  }
</style>
