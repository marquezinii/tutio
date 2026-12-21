<script lang="ts">
  import { locale, t } from "#lib/i18n/index.svelte.ts";

  // "By creating an account you agree to the Terms and the Privacy policy", with links to
  // tutio.online in the reader's language (word order differs, so the sentence is split here).
  const pt = $derived(locale() === "pt-BR");
  const terms = $derived(pt ? "https://tutio.online/termos" : "https://tutio.online/en/terms");
  const privacy = $derived(pt ? "https://tutio.online/privacidade" : "https://tutio.online/en/privacy");
  const parts = $derived(t("sync.agree").split(/(\{terms\}|\{privacy\})/));
</script>

<p class="legal">
  {#each parts as part, i (i)}
    {#if part === "{terms}"}<a href={terms} target="_blank" rel="noreferrer">{t("sync.terms")}</a>
    {:else if part === "{privacy}"}<a href={privacy} target="_blank" rel="noreferrer">{t("sync.privacy")}</a>
    {:else}{part}{/if}
  {/each}
</p>

<style>
  .legal {
    margin: 4px 0 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--slate);
  }
  a {
    color: var(--slate-2);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  a:hover {
    color: var(--snow);
  }
</style>
