<script lang="ts">
  import { t } from "$lib/i18n/index.svelte";
  import { goto } from "$app/navigation";
  import { markChosen, session, switchProfile } from "$lib/session.svelte";
  import Avatar from "./Avatar.svelte";

  async function pick(id: number) {
    await switchProfile(id);
    goto("/", { replaceState: true });
  }

  function manage() {
    markChosen();
    goto("/settings#perfis");
  }
</script>

<div class="gate" role="dialog" aria-modal="true" aria-labelledby="gate-title">
  <h1 id="gate-title">{t("profile.whoIsWatching")}</h1>
  <ul>
    {#each session.profiles as p (p.id)}
      <li>
        <button onclick={() => pick(p.id)}>
          <Avatar name={p.name} color={p.color} avatar={p.avatar} size={132} />
          <span>{p.name}</span>
        </button>
      </li>
    {/each}
  </ul>
  <button class="btn" onclick={manage}>{t("profile.manage")}</button>
</div>

<style>
  .gate {
    position: fixed;
    inset: 0;
    z-index: 40;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 40px;
    padding: var(--topbar-h) var(--gutter) 40px;
    background: radial-gradient(ellipse at 50% 30%, var(--ink-3), var(--ink) 70%);
    animation: in 320ms var(--ease-out) both;
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: scale(1.03);
    }
  }
  h1 {
    font-size: clamp(32px, 3.4vw, 48px);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 28px;
  }
  li button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    color: var(--slate-2);
    font-size: 17px;
    font-weight: 600;
    transition: color var(--t-fast);
  }
  li button :global(.avatar) {
    transition:
      transform var(--t-med) var(--ease-out),
      box-shadow var(--t-med) var(--ease-out);
  }
  li button:hover,
  li button:focus-visible {
    color: var(--snow);
  }
  li button:hover :global(.avatar),
  li button:focus-visible :global(.avatar) {
    transform: scale(1.06);
    box-shadow: 0 0 0 3px var(--snow);
  }
  li button:active :global(.avatar) {
    transform: scale(0.98);
  }
</style>
