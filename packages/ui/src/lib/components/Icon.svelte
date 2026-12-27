<script lang="ts">
  // Minimal inline icon set (24px grid, stroke-based) — no icon font, no extra requests.
  const paths: Record<string, string> = {
    home: "M3 10.5 12 3l9 7.5V20a1 1 0 0 1-1 1h-5v-6h-6v6H4a1 1 0 0 1-1-1z",
    person: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4.5 20.5c.8-3.6 3.8-5.5 7.5-5.5s6.7 1.9 7.5 5.5",
    // The people in a title.
    people:
      "M9 5a3.2 3.2 0 1 0 0 6.4A3.2 3.2 0 0 0 9 5zM3 19c.6-3.1 2.9-4.7 6-4.7s5.4 1.6 6 4.7M15.5 5.3a3.2 3.2 0 0 1 0 5.8M17.4 14.7c2 .7 3.2 2.1 3.6 4.3",
    compass: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm3.5 5.5-2 5-5 2 2-5z",
    search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zm9 16-4.2-4.2",
    library: "M5 4h4v16H5zM13 4l4 1 3 15-4 1z",
    // A title put in a list; the shelf above is the library.
    lists: "M4 6h14M4 12h9M4 18h7M17.5 13.5v7M14 17h7",
    import: "M12 4v11M7.5 10.5 12 15l4.5-4.5M5 20h14",
    addons: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM16.5 13v7M13 16.5h7",
    settings:
      "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zm8 3-2-1 .3-2.2-1.6-1.6L14.5 7.5 13.5 5.5h-3L9.5 7.5 7.3 7.2 5.7 8.8 6 11l-2 1 2 1-.3 2.2 1.6 1.6 2.2-.3 1 2h3l1-2 2.2.3 1.6-1.6L18 13z",
    play: "M7 4.5v15l13-7.5z",
    pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
    back: "M15 5l-7 7 7 7",
    close: "M6 6l12 12M18 6 6 18",
    minimize: "M6 12h12",
    maximize: "M6 6h12v12H6z",
    // The same window over the one it goes back to, as Windows draws it.
    restore: "M5 9h10v10H5zM9 9V5h10v10h-4",
    plus: "M12 5v14M5 12h14",
    minus: "M5 12h14",
    // Picture-in-picture: a screen with a small window in its corner.
    pip: "M3 5h18v14H3zM12.5 12h6v4.5h-6z",
    check: "M5 12.5l4.5 4.5L19 7",
    trash: "M5 7h14M9 7V4h6v3M7 7l1 13h8l1-13",
    volume: "M4 9v6h4l5 4V5L8 9zM16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11",
    mute: "M4 9v6h4l5 4V5L8 9zM16 9l5 6M21 9l-5 6",
    fullscreen: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
    shrink: "M9 4v5H4M15 4v5h5M20 15h-5v5M4 15h5v5",
    subtitles: "M3 6h18v12H3zM7 12h4M13 12h4M7 15h7",
    forward: "M13 6l6 6-6 6M5 6l6 6-6 6",
    rewind: "M11 6l-6 6 6 6M19 6l-6 6 6 6",
    next: "M6 5.5v13l9-6.5zM18 5v14",
    speed: "M4.5 17a8 8 0 1 1 15 0M12 13l3.5-4",
    copy: "M9 9h10v11H9zM5 15V4h10",
    sort: "M7 4v16M4 17l3 3 3-3M17 20V4M14 7l3-3 3 3",
    history: "M4 12a8 8 0 1 0 2.4-5.7M4 4v4h4M12 8v4l3 2",
    sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4",
    star: "M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z",
    sources: "M12 4 3 8.5l9 4.5 9-4.5zM3 13l9 4.5 9-4.5M3 17l9 4.5 9-4.5",
    // A series' episodes: a card with the season's others stacked behind it.
    episodes: "M4 9.5h16V20H4zM6.5 6.5h11M9 3.5h6",
    bolt: "M13 3 5 14h6l-1 7 8-11h-6z",
    film: "M4 5h16v14H4zM8 5v14M16 5v14M4 9.5h4M4 14.5h4M16 9.5h4M16 14.5h4",
    // The followed series' episodes by day.
    calendar: "M4 6h16v14H4zM4 10.5h16M8.5 3.5v5M15.5 3.5v5",
    // Opens outside Tutio (the browser, YouTube's app).
    external: "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6",
    // Seen, for a whole title (an episode's is a check).
    eye: "M3 12c1.5-3 4.6-6 9-6s7.5 3 9 6c-1.5 3-4.6 6-9 6s-7.5-3-9-6zM12 9.2a2.8 2.8 0 1 0 0 5.6 2.8 2.8 0 0 0 0-5.6z",
    // From the start: an arrow back around to it.
    restart: "M4.5 12a7.5 7.5 0 1 0 2.4-5.5M4.5 4v4.5H9",
    // Not interested: an eye crossed out.
    hide: "M4 4l16 16M10.3 6.2A9 9 0 0 1 12 6c4.7 0 8 4 9 6a14 14 0 0 1-2.4 3.2M6.6 7.8C4.8 9 3.6 10.8 3 12c1 2 4.3 6 9 6 1.6 0 3-.4 4.2-1.1M10 10a2.8 2.8 0 0 0 4 4",
    // Adjust: two sliders.
    tune: "M4 8h7M17 8h3M14 5.2a2.8 2.8 0 1 0 0 5.6 2.8 2.8 0 0 0 0-5.6zM4 16h3M13 16h7M10 13.2a2.8 2.8 0 1 0 0 5.6 2.8 2.8 0 0 0 0-5.6z",
    // Tonight: a crescent moon.
    moon: "M20 14.2A8.3 8.3 0 1 1 9.8 4a6.6 6.6 0 0 0 10.2 10.2z",
    // Surprise me: two paths crossing.
    shuffle: "M3 7h3.2c1.4 0 2.6.7 3.4 1.8l4.8 6.4A4.2 4.2 0 0 0 17.8 17H21M3 17h3.2c1.4 0 2.6-.7 3.4-1.8M14.4 8.8A4.2 4.2 0 0 1 17.8 7H21M18.5 4.5 21 7l-2.5 2.5M18.5 14.5 21 17l-2.5 2.5",
    lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
    info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v5M12 7.5v.5",
    left: "M14.5 5.5 8 12l6.5 6.5",
    right: "M9.5 5.5 16 12l-6.5 6.5",
    // Brand play: the rounded triangle from the Tutio mark.
    tplay: "M7.5 5.2c0-1.3 1.4-2.1 2.5-1.4l9.6 6.4c1 .7 1 2.2 0 2.9L10 19.4c-1.1.7-2.5-.1-2.5-1.4z",
  };
  let { name, size = 20, fill = false }: { name: string; size?: number; fill?: boolean } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill={fill ? "currentColor" : "none"}
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={paths[name] ?? ""} />
</svg>
