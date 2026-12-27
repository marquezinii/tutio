<script lang="ts">
  import { t } from "#lib/i18n/index.svelte.ts";
  import { playAuto, resume } from "#lib/playback.svelte.ts";
  import type { MetaPreview, Progress } from "#lib/types.ts";
  import Icon from "./Icon.svelte";

  /**
   * "Watch" where a title is offered (R-PLAY-22): a film plays at once, a series opens on its
   * episodes. Where it can't play at once, a film opens its page at the sources.
   */
  let {
    meta,
    name,
    now,
    at = null,
    size = 18,
  }: {
    meta: MetaPreview;
    /** The title as it is shown. */
    name: string;
    /** Films play at once here (`PlaysNow`). */
    now: boolean;
    /** Where the person is in it: Watch goes on from there. */
    at?: Progress | null;
    size?: number;
  } = $props();

  const page = $derived(`/detail/${encodeURIComponent(meta.type)}/${encodeURIComponent(meta.id)}`);
  const isFilm = $derived(meta.type === "movie");
  // Any other id is looked up by the title's page (ADR 0006).
  const plays = $derived(isFilm && now && /^tt\d+$/.test(meta.id));
  const href = $derived(at ? `${page}?video=${encodeURIComponent(at.videoId)}` : isFilm && !now ? `${page}?pick=1` : page);
  const text = $derived(
    at && at.positionSecs > 0
      ? t("tonight.continue")
      : meta.type === "series" && !at
        ? t("tonight.episodes")
        : t("action.watch"),
  );

  function watch(e: MouseEvent) {
    // A new tab or window is the browser's to open.
    if (e.ctrlKey || e.metaKey || e.shiftKey || e.button !== 0) return;
    if (at) {
      if (resume(at)) e.preventDefault();
    } else if (plays) {
      e.preventDefault();
      playAuto(meta, meta.id);
    }
  }
</script>

<a class="btn primary" {href} onclick={watch} aria-label={`${text}: ${name}`}>
  <Icon name="tplay" {size} fill />{text}
</a>
