<script lang="ts">
  // The third-party notices, shipped inside the app (this page's code is only loaded here).
  import notices from "../../../../../../THIRD_PARTY_NOTICES.md?raw";
  import { t } from "#lib/i18n/index.svelte.ts";
  import Icon from "#lib/components/Icon.svelte";
</script>

<div class="page">
  <a class="btn small" href="/settings#sobre"><Icon name="back" size={16} />{t("common.back")}</a>
  <h1>{t("settings.notices")}</h1>
  <pre>{notices}</pre>
</div>

<style>
  .page {
    max-width: 1000px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 16px;
  }
  h1 {
    font-size: 28px;
  }
  pre {
    width: 100%;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-size: 13px;
    line-height: 1.5;
    color: var(--muted, #b8bcc6);
  }
</style>
