<script lang="ts">
  import { type LogoLook, readLogo, readableLogo } from "#lib/logoLook.ts";

  // A title's logo over its artwork. Dark letters are turned light and transparent margins left
  // out, so it can be read and lines up with the text under it (lib/logoLook.ts). It shows once
  // that is known: a black logo never flashes first.
  // Sized by the page: `--logo-w` and `--logo-h` are the most it may take, `--logo-x` the side it
  // keeps to (left unless said).
  // `onshown`: it is on screen (until then its page may write the name out).
  let { src, alt, onerror, onshown }: { src: string; alt: string; onerror: () => void; onshown?: (src: string) => void } = $props();

  // Asked with CORS first, to read its pixels; a site that doesn't allow it shows the logo as it is.
  let refused = $state<string | null>(null);
  const plain = $derived(refused === src);
  let shown = $state<{ src: string; look: LogoLook | null } | null>(null);
  const look = $derived(shown?.src === src ? shown.look : null);

  function arrived(e: Event) {
    shown = { src, look: plain ? null : readLogo(e.currentTarget as HTMLImageElement) };
    onshown?.(src);
  }
  function failed() {
    if (plain) onerror();
    else refused = src;
  }
</script>

{#key `${src}|${plain}`}
  <img
    class:shown={shown?.src === src}
    class:dark={look?.dark}
    style:object-view-box={look?.margins ? `inset(${look.margins.map((m) => `${m}%`).join(" ")})` : undefined}
    src={plain ? src : readableLogo(src)}
    crossorigin={plain ? undefined : "anonymous"}
    {alt}
    onload={arrived}
    onerror={failed}
  />
{/key}

<style>
  img {
    --lift: drop-shadow(0 4px 24px rgba(0, 0, 0, 0.45));
    max-width: min(var(--logo-w, 460px), 100%);
    max-height: var(--logo-h, 160px);
    object-fit: contain;
    object-position: var(--logo-x, left) bottom;
    filter: var(--lift);
    opacity: 0;
    transition: opacity var(--t-med) ease;
  }
  img.shown {
    opacity: 1;
  }
  /* Black to white, and a coloured detail keeps its hue. */
  img.dark {
    filter: invert(1) hue-rotate(180deg) var(--lift);
  }
</style>
