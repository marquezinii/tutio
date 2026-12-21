<script lang="ts">
  import { avatarArt, avatarSrc } from "#lib/avatars.ts";

  let {
    name,
    color,
    avatar = null,
    size = 32,
  }: { name: string; color: string; avatar?: string | null; size?: number } = $props();
  const art = $derived(avatarArt(avatar));
  // The first character as people see it: "😀 Kids" or "👨‍👩‍👧 Home" must not split an emoji
  // into half a surrogate pair.
  const segmenter = typeof Intl.Segmenter === "function" ? new Intl.Segmenter() : null;
  const first = (s: string) => (segmenter ? segmenter.segment(s)[Symbol.iterator]().next().value?.segment : [...s][0]);
  const initial = $derived((first(name.trim()) ?? "?").toUpperCase());
</script>

{#if art}
  <span class="avatar art" style:--c={art.bg} style:--s={`${size}px`} aria-hidden="true">
    <img src={avatarSrc(art.id, size)} width={size} height={size} alt="" draggable="false" decoding="async" />
  </span>
{:else}
  <span class="avatar" style:--c={color} style:--s={`${size}px`} aria-hidden="true">{initial}</span>
{/if}

<style>
  .avatar {
    position: relative;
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
    background: var(--c);
  }
  .art img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    user-select: none;
  }
  /* A hairline of light on the rim, like the edge of a glossy tile. */
  .avatar::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.14);
    pointer-events: none;
  }
</style>
