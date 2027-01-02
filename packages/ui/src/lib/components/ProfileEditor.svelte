<script lang="ts">
  import type { Snippet } from "svelte";
  import { api } from "#lib/api.ts";
  import { AVATARS, INITIAL_AVATAR } from "#lib/avatars.ts";
  import { errorTextOr, t } from "#lib/i18n/index.svelte.ts";
  import { PROFILE_COLORS, loadProfiles, session } from "#lib/session.svelte.ts";
  import type { Profile } from "#lib/types.ts";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";

  /**
   * Name, portrait and colour of one profile (`profile`), or of a new one (`null`). Used by
   * Settings › Profiles and the first-launch guide. `canDelete`: what the core allows
   * (store/household.rs); `onclose` runs after a save, a delete or Cancel; `note` goes under the
   * name, where it is seen before the long list of avatars. The buttons stay in view,
   * `--editor-foot` above the edge.
   */
  let {
    profile,
    canDelete = false,
    tile = 60,
    onclose,
    note,
  }: { profile: Profile | null; canDelete?: boolean; tile?: number; onclose: () => void; note?: Snippet } = $props();

  /** A new profile starts on a portrait nobody at home is using yet. */
  function suggestAvatar(): string {
    const taken = new Set(session.profiles.map((p) => p.avatar));
    const free = AVATARS.filter((a) => !taken.has(a.id));
    const pool = free.length ? free : AVATARS;
    return pool[Math.floor(Math.random() * pool.length)].id;
  }

  // The editor opens on one profile and is remounted for another (`{#key}` where it is used).
  // svelte-ignore state_referenced_locally
  let draftName = $state(profile?.name ?? "");
  // svelte-ignore state_referenced_locally
  let draftColor = $state(profile?.color ?? PROFILE_COLORS[session.profiles.length % PROFILE_COLORS.length]);
  // svelte-ignore state_referenced_locally
  let draftAvatar = $state<string>(profile?.avatar ?? suggestAvatar());
  let error = $state<string | null>(null);
  let armed = $state(false);
  // One click, one profile: a second one before the answer would create it twice.
  let busy = $state(false);

  /** The account's page, a click away, shows the profile as it is now (R-SYNC-1). Signed out, the
   * sync refuses and nothing is lost. */
  const toAccount = () => void api.syncNow().catch(() => {});

  async function save() {
    if (busy) return;
    busy = true;
    error = null;
    try {
      if (!profile) await api.createProfile(draftName, draftColor, draftAvatar);
      else await api.updateProfile(profile.id, draftName, draftColor, draftAvatar);
      toAccount();
      await loadProfiles();
      onclose();
    } catch (e) {
      error = errorTextOr(e, "err.unexpected");
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!profile || busy) return;
    // First click arms, second click deletes: no blocking dialog.
    if (!armed) {
      armed = true;
      return;
    }
    busy = true;
    try {
      await api.deleteProfile(profile.id);
      toAccount();
      await loadProfiles();
      onclose();
    } catch (e) {
      error = errorTextOr(e, "err.unexpected");
    } finally {
      busy = false;
    }
  }
</script>

<div
  class="editor"
  role="group"
  aria-label={profile ? t("onboarding.editProfile", { name: profile.name }) : t("settings.addProfile")}
  tabindex="-1"
>
  <div class="preview">
    <Avatar name={draftName || "?"} color={draftColor} avatar={draftAvatar} size={96} />
  </div>
  <div class="fields">
    <label for="pname">{t("settings.name")}</label>
    <input id="pname" class="field" bind:value={draftName} maxlength="24" placeholder={t("settings.namePlaceholder")}
      onkeydown={(e) => e.key === "Enter" && draftName.trim() && save()} />
    {@render note?.()}

    <span class="lbl">{t("settings.avatar")}</span>
    <div class="avatars" role="radiogroup" aria-label={t("settings.avatar")}>
      {#each AVATARS as a, i (a.id)}
        {@const label = t("settings.avatarN", { n: i + 1 })}
        <button role="radio" aria-checked={draftAvatar === a.id} aria-label={label} title={label} class:on={draftAvatar === a.id} onclick={() => (draftAvatar = a.id)}>
          <Avatar name={draftName || "?"} color={draftColor} avatar={a.id} size={tile} />
        </button>
      {/each}
      <button role="radio" aria-checked={draftAvatar === INITIAL_AVATAR} class:on={draftAvatar === INITIAL_AVATAR} onclick={() => (draftAvatar = INITIAL_AVATAR)} title={t("settings.initial")} aria-label={t("settings.initial")}>
        <Avatar name={draftName || "?"} color={draftColor} size={tile} />
      </button>
    </div>

    {#if draftAvatar === INITIAL_AVATAR}
      <span class="lbl">{t("settings.color")}</span>
      <div class="swatches" role="radiogroup" aria-label={t("settings.color")}>
        {#each PROFILE_COLORS as c, i (c)}
          {@const label = t("settings.colorN", { n: i + 1 })}
          <button role="radio" aria-checked={draftColor === c} aria-label={label} title={label} class:on={draftColor === c} style:background={c} onclick={() => (draftColor = c)}></button>
        {/each}
      </div>
    {/if}

    {#if error}<p class="err">{error}</p>{/if}
    <div class="row">
      <button class="btn primary" onclick={save} disabled={busy || !draftName.trim()}>
        {profile ? t("common.save") : t("settings.createProfile")}
      </button>
      <button class="btn" onclick={onclose}>{t("common.cancel")}</button>
      {#if profile && canDelete}
        <button class="btn danger" class:armed onclick={remove} disabled={busy}>
          <Icon name="trash" size={16} />{armed ? t("settings.confirmDelete", { name: profile.name }) : t("settings.deleteProfile")}
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .editor {
    display: flex;
    gap: 24px;
    padding: 20px;
    border-radius: var(--radius-m);
    background: var(--ink-3);
  }
  .editor:focus {
    outline: none;
  }
  .preview {
    flex: 0 0 auto;
  }
  .fields {
    flex: 1;
    min-width: 0;
    /* Not a grid: some browsers hold a sticky row (the buttons) inside its own cell. */
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .fields label,
  .lbl {
    font-size: 13px;
    font-weight: 650;
    color: var(--slate-2);
  }
  .lbl {
    margin-top: 6px;
  }
  .fields .field {
    width: min(360px, 100%);
    background: var(--ink-2);
  }
  .avatars {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .avatars button {
    padding: 4px;
    border-radius: 23px;
    transition:
      transform var(--t-fast) var(--ease-out),
      box-shadow var(--t-fast);
  }
  .avatars button:hover {
    transform: translateY(-2px) scale(1.04);
  }
  .avatars button:active {
    transform: scale(0.94);
  }
  .avatars button.on {
    box-shadow: 0 0 0 2.5px var(--snow);
  }
  .swatches {
    display: flex;
    gap: 8px;
  }
  .swatches button {
    width: 30px;
    height: 30px;
    border-radius: 30%;
    transition: transform var(--t-fast) var(--ease-out);
  }
  .swatches button.on {
    box-shadow:
      0 0 0 2px var(--ink-3),
      0 0 0 4px var(--snow);
  }
  .swatches button:active {
    transform: scale(0.9);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    /* Always in reach, under more portraits than fit on a phone. */
    position: sticky;
    bottom: var(--editor-foot, var(--bottomnav-h));
    z-index: 1;
    margin: 10px 0 -20px;
    padding: 14px 0;
    border-top: 1px solid var(--line);
    border-radius: 0 0 var(--radius-m) var(--radius-m);
    background: var(--ink-3);
  }
  .err {
    color: var(--danger);
    margin: 0;
  }
  @media (max-width: 760px) {
    .editor {
      flex-direction: column;
    }
    .row {
      margin-inline: -20px;
      padding-inline: 20px;
    }
  }
</style>
