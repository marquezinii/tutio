import { describe, expect, it, vi } from "vitest";
import { sendToPlayer } from "./playerSend";

const flush = () => new Promise((r) => setTimeout(r, 0));

describe("changes sent to the player", () => {
  it("a_failure_is_told", async () => {
    const tell = vi.fn();
    sendToPlayer(Promise.reject(new Error("command player_set failed")), tell);
    await flush();
    expect(tell).toHaveBeenCalledTimes(1);
  });

  // A volume tick while the player is still being built: the next tick, or the player's own
  // report once it runs, sets the slider right. Nothing to tell.
  it("a_step_while_the_player_is_starting_is_dropped_quietly", async () => {
    const tell = vi.fn();
    sendToPlayer(Promise.reject("player_busy"), tell, true);
    await flush();
    expect(tell).not.toHaveBeenCalled();
  });

  it("a_one_off_change_while_the_player_is_starting_is_told", async () => {
    const tell = vi.fn();
    sendToPlayer(Promise.reject("player_busy"), tell);
    await flush();
    expect(tell).toHaveBeenCalledWith("player_busy");
  });

  it("a_step_that_fails_for_another_reason_is_told", async () => {
    const tell = vi.fn();
    sendToPlayer(Promise.reject(new Error("mpv died")), tell, true);
    await flush();
    expect(tell).toHaveBeenCalledTimes(1);
  });

  it("a_change_that_works_tells_nothing", async () => {
    const tell = vi.fn();
    sendToPlayer(Promise.resolve(), tell);
    await flush();
    expect(tell).not.toHaveBeenCalled();
  });

  // The volume shown runs ahead of the player: a step that didn't land is taken back, told or not.
  it("a_step_that_did_not_land_is_undone_even_when_not_told", async () => {
    const tell = vi.fn();
    const undo = vi.fn();
    sendToPlayer(Promise.reject("player_busy"), tell, true, undo);
    sendToPlayer(Promise.reject(new Error("mpv died")), tell, true, undo);
    sendToPlayer(Promise.resolve(), tell, true, undo);
    await flush();
    expect(undo).toHaveBeenCalledTimes(2);
    expect(tell).toHaveBeenCalledTimes(1);
  });
});
