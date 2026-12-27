<script lang="ts">
  import { layout } from "#lib/layout.svelte.ts";
  import { largerArt, stretched } from "#lib/wideArt.ts";

  /**
   * The artwork behind the top of a page, filling the box it is in. The file the add-on names comes
   * first; where it is stretched, a larger one of the same picture is laid over it once ready.
   */
  let {
    src,
    show = true,
    wait = false,
    priority = "high",
  }: {
    src: string;
    /** Off: loaded and out of sight, as the titles beside the highlight's. */
    show?: boolean;
    /** Nobody is looking at it: the larger file isn't asked for. */
    wait?: boolean;
    priority?: "high" | "low";
  } = $props();

  let img = $state<HTMLImageElement>();
  let loaded = $state<string | null>(null);
  // Gone with the title: decoded, it takes about 30 MB.
  let larger = $state<string | null>(null);
  let asked = "";
  $effect(() => {
    if (!show || loaded !== src) {
      asked = "";
      larger = null;
    } else if (!wait && asked !== src) {
      asked = src;
      const of = src;
      if (worthMore()) largerArt(of).then((url) => asked === of && (larger = url));
    }
  });
  /** Not on a phone, nor for who asked the browser to save data. */
  function worthMore() {
    const { connection } = navigator as Navigator & { connection?: { saveData?: boolean } };
    return !layout.mobile && !connection?.saveData && !!img && stretched(img, devicePixelRatio);
  }
</script>

{#key src}
  <img bind:this={img} class:show={show && loaded === src} {src} alt="" decoding="async" fetchpriority={priority} onload={() => (loaded = src)} />
{/key}
{#if larger}<img class="larger" src={larger} alt="" crossorigin="anonymous" decoding="async" />{/if}

<style>
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 20%;
    opacity: 0;
    transition: opacity var(--t-slow) ease;
  }
  .show {
    opacity: 1;
  }
  .larger {
    opacity: 1;
    animation: appear var(--t-med) ease;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
</style>
