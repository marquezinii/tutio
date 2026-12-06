<script lang="ts">
  import { avatarArt } from "$lib/avatars";

  let {
    name,
    color,
    avatar = null,
    size = 32,
  }: { name: string; color: string; avatar?: string | null; size?: number } = $props();
  const art = $derived(avatarArt(avatar));
  const initial = $derived((name.trim()[0] ?? "?").toUpperCase());
</script>

{#if art}
  <span class="avatar art" class:person={art.id.startsWith("p-")} style:--c={art.bg} style:--s={`${size}px`} aria-hidden="true">
    <svg viewBox="0 0 100 100" width={size} height={size}>{@html art.svg}</svg>
  </span>
{:else}
  <span class="avatar" style:--c={color} style:--s={`${size}px`} aria-hidden="true">{initial}</span>
{/if}

<style>
  .avatar {
    width: var(--s);
    height: var(--s);
    flex: 0 0 auto;
    display: inline-grid;
    place-items: center;
    overflow: hidden;
    border-radius: 30%;
    background: linear-gradient(150deg, color-mix(in srgb, var(--c) 100%, white 12%), color-mix(in srgb, var(--c) 70%, black));
    color: #0d1019;
    font-family: var(--font-display);
    font-weight: 700;
    font-size: calc(var(--s) * 0.46);
    line-height: 1;
  }
  .art {
    background: radial-gradient(circle at 30% 25%, color-mix(in srgb, var(--c) 100%, white 22%), var(--c) 70%);
  }
  .art svg {
    display: block;
    transform: translateY(6%) scale(0.92);
  }
  /* People are busts: sit them on the bottom edge and a little closer. */
  .person svg {
    transform: translateY(4%) scale(1.12);
  }
</style>
