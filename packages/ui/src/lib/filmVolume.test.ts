import { expect, it } from "vitest";
import { filmVolume, tryVolume } from "./filmVolume.svelte";

it("a_volume_counts_as_set_only_when_it_stays", async () => {
  await tryVolume({ volume: 1 });
  expect(filmVolume.fixed).toBe(false);
  // iOS up to 14: always 1.
  await tryVolume(Object.defineProperty({ volume: 1 }, "volume", { get: () => 1, set: () => {} }));
  expect(filmVolume.fixed).toBe(true);
  await tryVolume({ volume: 1 });
  expect(filmVolume.fixed).toBe(false);
  // Since then: what was set, for a moment.
  let now = 1;
  await tryVolume({
    get volume() {
      return now;
    },
    set volume(to) {
      now = to;
      queueMicrotask(() => (now = 1));
    },
  });
  expect(filmVolume.fixed).toBe(true);
});
