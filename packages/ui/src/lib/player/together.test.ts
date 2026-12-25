import { expect, it } from "vitest";
import { invitation, timeline } from "./together";

const now = 1_800_000_000_000;
const id = "tt1234567:1:3";
const invite = invitation(id, 30.5, now);

it("aligns the host and a late arrival to the same timeline", () => {
  expect(timeline(invite, id, 600, now)).toEqual({ position: 30, remaining: 60 });
  expect(timeline(invite, id, 600, now + 60000)).toEqual({ position: 30, remaining: 0 });
  expect(timeline(invite, id, 600, now + 75000)).toEqual({ position: 45, remaining: 0 });
});

it("rejects a different episode, arbitrary URLs, expired sessions and implausible times", () => {
  expect(timeline(invite, "tt1234567:1:4", 600, now)).toBeNull();
  expect(invitation("https://example.invalid", 0, now)).toBe("");
  expect(timeline(invite + "/extra", id, 600, now)).toBeNull();
  expect(timeline(invite, id, 600, now + 700000)).toBeNull();
  expect(timeline(invite, id, 600, now - 200000)).toBeNull();
});
