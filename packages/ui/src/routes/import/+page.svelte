<script lang="ts">
  import { page } from "$app/state";
  import { t } from "#lib/i18n/index.svelte.ts";
  import ImportPanel from "#lib/components/ImportPanel.svelte";
</script>

<svelte:head><title>{t("import.title")} | Tutio</title></svelte:head>

<div class="page imp">
  <h1 class="page-title">{t("import.title")}</h1>
  <p class="lead muted">{t("import.lead")}</p>
  <ImportPanel list={page.url.searchParams.get("from") === "list"} />
</div>

<style>
  .imp {
    max-width: 860px;
  }
  .lead {
    margin: -12px 0 28px;
    max-width: 62ch;
    font-size: 15px;
  }
</style>
