import { beforeEach, expect, it, vi } from "vitest";

let press: (() => void) | null = null;
const unregister = vi.fn(async () => void (press = null));
const onBackButtonPress = vi.fn(async (cb: () => void) => {
  press = cb;
  return { unregister };
});
vi.mock("@tauri-apps/api/app", () => ({ onBackButtonPress }));
vi.mock("./api", () => ({ inTauri: true }));
vi.mock("./platform", () => ({ isAndroid: true }));

const { closeOnBack } = await import("./back");
const tick = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => vi.clearAllMocks());

it("back_closes_only_what_is_on_top_and_goes_back_to_the_app_after", async () => {
  const guide = vi.fn();
  const pin = vi.fn();
  const guideClosed = closeOnBack(guide);
  const pinClosed = closeOnBack(pin);
  await tick();
  press?.();
  expect(pin).toHaveBeenCalledTimes(1);
  expect(guide).not.toHaveBeenCalled();
  pinClosed();
  press?.();
  expect(guide).toHaveBeenCalledTimes(1);
  expect(onBackButtonPress).toHaveBeenCalledTimes(1);
  guideClosed();
  await tick();
  // While anything listens the app no longer goes back by itself: nothing may stay listening.
  expect(unregister).toHaveBeenCalledTimes(1);
  expect(press).toBeNull();
});

it("closed_before_the_listener_is_there_leaves_nothing_behind", async () => {
  closeOnBack(vi.fn())();
  await tick();
  expect(unregister).toHaveBeenCalledTimes(1);
});
