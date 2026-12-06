<script lang="ts" module>
  // Report the launch time once, the first time Home has its hero.
  let reported = false;
</script>

<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { api, listen } from "$lib/api";
  import CatalogRow from "$lib/components/CatalogRow.svelte";
  import Hero from "$lib/components/Hero.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ResumeCard from "$lib/components/ResumeCard.svelte";
  import Shelf from "$lib/components/Shelf.svelte";
  import type { CatalogRef, MetaPreview, Progress } from "$lib/types";

  let catalogs = $state<CatalogRef[] | null>(null);
  let resume = $state<Progress[]>([]);
  let featured = $state<MetaPreview[]>([]);
  let importHint = $state(false);

  async function load() {
    const [all, cw, home] = await Promise.all([
      api.board().catch(() => [] as CatalogRef[]),
      api.continueWatching().catch(() => [] as Progress[]),
      api.homePrefs().catch(() => ({ hidden: [] as string[] })),
    ]);
    const hidden = new Set(home.hidden ?? []);
    const board = all.filter((c) => !hidden.has(`${c.transportUrl}|${c.type}|${c.id}`));
    catalogs = board;
    resume = cw;
    // The hero shows the top of the first catalog that has wide artwork.
    for (const c of board.slice(0, 3)) {
      const items = await api.catalog(c).catch(() => [] as MetaPreview[]);
      const wide = items.filter((m) => m.background).slice(0, 6);
      if (wide.length) {
        featured = wide;
        if (!reported) {
          reported = true;
          requestAnimationFrame(() => api.appReady("home"));
        }
        break;
      }
    }
  }

  // First run with Nuvio installed: offer to bring the data over, once.
  async function checkImportHint() {
    const [dismissed, sources, cw] = await Promise.all([
      api.setting("import_hint_dismissed"),
      api.importSources(),
      api.continueWatching(),
    ]);
    importHint = !dismissed && !!sources.nuvio?.length && cw.length === 0;
  }

  function dismissHint() {
    importHint = false;
    api.setSetting("import_hint_dismissed", "1");
  }

  $effect(() => {
    checkImportHint().catch(() => {});
    load();
    // The default addon is installed in the background on first launch.
    const off = listen("addons-changed", load);
    // Another device changed progress, library or add-ons: refresh the rows.
    const offSync = listen("sync-changed", load);
    return () => {
      off.then((f) => f());
      offSync.then((f) => f());
    };
  });
</script>

{#if catalogs !== null && catalogs.length === 0}
  <div class="welcome">
    <img src="/brand/mark-dark-bg.png" alt="" width="80" height="80" />
    <h1>{t("home.welcome")}</h1>
    <p class="muted">{t("home.welcomeText")}</p>
    <div class="welcome-actions">
      <a class="btn primary" href="/addons">{t("home.installAddon")}</a>
      <a class="btn" href="/import">{t("home.importOther")}</a>
    </div>
  </div>
{:else}
  <Hero items={featured} />

  <div class="rows">
    {#if importHint}
      <aside class="hint">
        <div>
          <b>{t("home.nuvioFound")}</b>
          <span>{t("home.nuvioFoundText")}</span>
        </div>
        <a class="btn primary" href="/import">{t("home.import")}</a>
        <button class="icon-btn" onclick={dismissHint} aria-label={t("common.dismiss")}><Icon name="close" size={18} /></button>
      </aside>
    {/if}
    {#if resume.length}
      <Shelf title={t("home.continue")} tall>
        {#each resume as p (p.videoId)}
          <ResumeCard item={p} onremove={() => api.removeProgress(p.metaId).then(load)} />
        {/each}
      </Shelf>
    {/if}

    {#each catalogs ?? [] as catalog (`${catalog.transportUrl}|${catalog.type}|${catalog.id}`)}
      <CatalogRow {catalog} />
    {/each}
  </div>
{/if}

<style>
  /* Rows tuck up under the hero's fade, like a billboard. */
  .rows {
    position: relative;
    margin-top: -56px;
    padding-bottom: 48px;
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 16px;
    margin: 0 var(--gutter) 34px;
    padding: 16px 16px 16px 22px;
    border-radius: var(--radius-l);
    background: rgba(28, 33, 48, 0.82);
    backdrop-filter: blur(16px);
    box-shadow: inset 0 0 0 1px var(--line);
  }
  .hint div {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .hint span {
    color: var(--slate-2);
    font-size: 13.5px;
  }
  .welcome {
    height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 0 var(--gutter);
    text-align: center;
  }
  .welcome h1 {
    font-size: 40px;
    margin-top: 10px;
  }
  .welcome p {
    margin: 0 0 10px;
    font-size: 16px;
  }
  .welcome-actions {
    display: flex;
    gap: 10px;
  }
</style>
