/** The answer to a player change made while the player is still being built (desktop's
 * sync commands don't wait for it: crates/tutio-shell `player_now`). */
const isStarting = (e: unknown) => String(e).includes("player_busy");

/**
 * Sends a change to the player from a key, a tap or a slider without waiting for it, and
 * passes a failure to `tell` (a short message on the picture). `undo`, on any failure: puts
 * back a control the page moved ahead of the player.
 *
 * `step`: one of many quick steps (a volume or brightness tick, a slider being dragged). While
 * the player is still starting those are dropped on purpose (only undone): the next step lands
 * once it runs, and a message per tick would only flicker. Anything else that fails is told,
 * `player_busy` included.
 */
export function sendToPlayer(call: Promise<unknown>, tell: (e: unknown) => void, step = false, undo?: () => void): void {
  call.catch((e) => {
    undo?.();
    if (step && isStarting(e)) return;
    tell(e);
  });
}
