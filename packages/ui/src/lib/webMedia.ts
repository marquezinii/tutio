// What the system shows of the film playing in a browser (Media Session): the lock screen, the
// notification, the keyboard's and headphones' keys, the picture-in-picture window's buttons.
// The place in the film the browser reads from the `<video>` by itself.

export interface NowPlaying {
  title: string;
  /** The series, for an episode. */
  show?: string;
  poster?: string | null;
}

/** What the system's controls do; null takes a button away (no next episode). */
export type Controls = { [A in MediaSessionAction]?: MediaSessionActionHandler | null };

/** Hands the film and its controls to the system. The cleanup takes both back. */
export function showToSystem(film: NowPlaying, controls: Controls): () => void {
  const session = typeof navigator === "undefined" ? undefined : navigator.mediaSession;
  if (!session || typeof MediaMetadata === "undefined") return () => {};
  const set = (action: string, handler: MediaSessionActionHandler | null) => {
    try {
      session.setActionHandler(action as MediaSessionAction, handler);
    } catch {
      // A control this browser doesn't know: the others still work.
    }
  };
  session.metadata = new MediaMetadata({
    title: film.title,
    artist: film.show ?? "",
    artwork: film.poster ? [{ src: film.poster }] : [],
  });
  for (const [action, handler] of Object.entries(controls)) set(action, handler ?? null);
  return () => {
    session.metadata = null;
    for (const action of Object.keys(controls)) set(action, null);
  };
}
