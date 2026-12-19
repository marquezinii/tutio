/**
 * Switches the app to `code` and saves it, so the screen and the saved choice never disagree:
 * the screen switches first (its messages can fail to load) and only a switch that worked is
 * saved; if saving fails, the screen goes back to `was`. True when both happened. Saving first
 * once left the screen in the old language while the next start opened in the new one.
 */
export async function switchLanguage<L extends string>(
  code: L,
  was: L,
  show: (l: L) => Promise<void>,
  save: (l: L) => Promise<unknown>,
): Promise<boolean> {
  try {
    await show(code);
  } catch {
    return false;
  }
  try {
    await save(code);
    return true;
  } catch {
    // `was` is on screen already, its messages loaded: going back can't fail on them.
    await show(was);
    return false;
  }
}
