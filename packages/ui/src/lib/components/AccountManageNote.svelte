<script lang="ts">
  import { api } from "#lib/api.ts";
  import { t } from "#lib/i18n/index.svelte.ts";
  import Icon from "./Icon.svelte";

  // PINs and kids profiles are set on the account's web page, never in the app (the app only
  // enforces them). Without an account they don't exist, so nothing is shown.
  const ACCOUNT_PAGE = "https://tutio.online/account";

  let signedIn = $state(false);
  $effect(() => {
    api.syncStatus().then(
      (s) => (signedIn = !!s.email),
      () => {},
    );
  });
</script>

{#if signedIn}
  <p class="manage">
    <span>{t("account.manageText")}</span>
    <button class="btn small" onclick={() => api.openLink(ACCOUNT_PAGE)}><Icon name="external" size={16} />{t("account.manageLink")}</button>
  </p>
{/if}

<style>
  .manage {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
    margin: 4px 0 14px;
    color: var(--slate-2);
    font-size: 14px;
  }
</style>
