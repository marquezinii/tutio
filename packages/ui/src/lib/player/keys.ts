// The player's keyboard (and remote) shortcuts, as a table from key to action. The page
// carries the actions out; keeping the decision here lets it be tested and reused.

type PlayerAction =
  | { kind: "toggle" }
  | { kind: "seek"; by: number }
  | { kind: "jump"; fraction: number }
  | { kind: "volume"; by: number }
  | { kind: "mute" }
  | { kind: "subtitles" }
  | { kind: "speed"; by: 1 | -1 }
  | { kind: "subDelay"; by: 1 | -1 }
  | { kind: "skip" }
  | { kind: "nextEpisode" }
  | { kind: "fullscreen" }
  | { kind: "diagnostics" }
  | { kind: "closeMenu" }
  | { kind: "closeCard" }
  | { kind: "back" };

export interface KeyContext {
  /** Seconds an arrow or J/L moves (Settings → seek step). */
  step: number;
  /** Length of the title in seconds; 0 while unknown. */
  duration: number;
  menuOpen: boolean;
  /** The next episode is offered, over the credits or counting down at the end. */
  cardOpen?: boolean;
  fullscreen: boolean;
  /** Focus is on a button: Space presses it. */
  onButton: boolean;
  /** F11 is the app's (Windows). In a browser it is the browser's own full screen. */
  f11: boolean;
}

interface KeyLike {
  key: string;
  shiftKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

export function playerKeyAction(e: KeyLike, ctx: KeyContext): PlayerAction | null {
  // Ctrl+F, Alt+←… belong to the system and the window, not to the player.
  if (e.ctrlKey || e.metaKey || e.altKey) return null;
  // An open menu (tracks, speed, episodes, cast) owns the keyboard: typing a digit while picking an
  // episode must not jump the film, nor M mute it. Esc closes the menu.
  if (ctx.menuOpen) return e.key === "Escape" ? { kind: "closeMenu" } : null;
  // 1…9 jump to 10%…90% of the title, 0 back to the start (as on YouTube).
  if (/^[0-9]$/.test(e.key)) return ctx.duration > 0 ? { kind: "jump", fraction: Number(e.key) / 10 } : null;
  switch (e.key) {
    case " ":
      return ctx.onButton ? null : { kind: "toggle" };
    case "k":
    case "K":
      return { kind: "toggle" };
    case "ArrowRight":
      return { kind: "seek", by: e.shiftKey ? 60 : ctx.step };
    case "ArrowLeft":
      return { kind: "seek", by: e.shiftKey ? -60 : -ctx.step };
    case "l":
    case "L":
      return { kind: "seek", by: ctx.step };
    case "j":
    case "J":
      return { kind: "seek", by: -ctx.step };
    case "ArrowUp":
      return { kind: "volume", by: 5 };
    case "ArrowDown":
      return { kind: "volume", by: -5 };
    case "m":
    case "M":
      return { kind: "mute" };
    case "c":
    case "C":
      return { kind: "subtitles" };
    case ">":
      return { kind: "speed", by: 1 };
    case "<":
      return { kind: "speed", by: -1 };
    // Subtitles earlier / later by a step (lib/player/delay.ts), as in mpv. Audio delay has no
    // key: mpv's is Ctrl + / -, which change the size of the interface (lib/windowInput.ts).
    case "z":
    case "Z":
      return { kind: "subDelay", by: -1 };
    case "x":
    case "X":
      return { kind: "subDelay", by: 1 };
    // "Skip intro / recap / credits" while its button shows (S, as on Netflix).
    case "s":
    case "S":
      return { kind: "skip" };
    case "N":
      return e.shiftKey ? { kind: "nextEpisode" } : null;
    case "f":
    case "F":
      return { kind: "fullscreen" };
    // The technical panel (PlaybackDiagnostics.svelte), as in mpv.
    case "i":
    case "I":
      return { kind: "diagnostics" };
    case "F11":
      return ctx.f11 ? { kind: "fullscreen" } : null;
    case "Escape":
      if (ctx.cardOpen) return { kind: "closeCard" };
      return ctx.fullscreen ? { kind: "fullscreen" } : { kind: "back" };
  }
  return null;
}
