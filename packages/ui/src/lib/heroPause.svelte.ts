/**
 * Whether the home hero holds its slide: while the mouse is over it, while keyboard focus is
 * in it (someone reading or about to press), while the window is hidden, or while the hero is
 * scrolled out of sight (its progress bar would keep the page drawing frames nobody sees). Each
 * reason is kept apart, so one ending doesn't resume the rotation while another still holds it.
 *
 * Touch never pauses it: a tap sends pointer events of type "touch" and focuses the button it
 * hit, and on a phone nothing moves that focus away again, so the rotation would stop for good.
 * Focus only counts when it came from the keyboard (the page asks `:focus-visible`).
 */
export class HeroPause {
  #hover = $state(false);
  #keyFocus = $state(false);
  #hidden = $state(false);
  #offscreen = $state(false);

  /** Nobody can see it. */
  get unseen(): boolean {
    return this.#hidden || this.#offscreen;
  }

  get paused(): boolean {
    return this.#hover || this.#keyFocus || this.unseen;
  }

  pointerEnter(pointerType: string) {
    if (pointerType === "mouse") this.#hover = true;
  }

  pointerLeave(pointerType: string) {
    if (pointerType === "mouse") this.#hover = false;
  }

  /** Focus moved to something in the hero; `fromKeyboard`: it shows as `:focus-visible`. A
   * tap or click after keyboard focus lets the rotation go on. */
  focusIn(fromKeyboard: boolean) {
    this.#keyFocus = fromKeyboard;
  }

  /** Focus moved away from something in the hero; `leftHero`: to somewhere outside it. */
  focusOut(leftHero: boolean) {
    if (leftHero) this.#keyFocus = false;
  }

  visibility(hidden: boolean) {
    this.#hidden = hidden;
  }

  /** Whether any of the hero is on the screen (`false`: scrolled past it). */
  inView(visible: boolean) {
    this.#offscreen = !visible;
  }
}
