import { api, listen } from "./api";
import { sourceMode } from "./playback.svelte";
import { nothingPlays } from "./sources";

/**
 * Whether "Watch" plays a film at once where titles are offered (R-PLAY-22): sources are chosen
 * by the app, and an add-on gives them. Made while its component is set up.
 */
export class PlaysNow {
  #found = $state(true);

  constructor() {
    $effect(() => {
      const read = () =>
        api.addons().then(
          (all) => (this.#found = !nothingPlays(all)),
          () => {},
        );
      read();
      const off = listen("addons-changed", read);
      return () => {
        off.then((f) => f());
      };
    });
  }

  get films(): boolean {
    return this.#found && sourceMode() === "auto";
  }
}
