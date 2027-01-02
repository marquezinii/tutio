import { describe, expect, it } from "vitest";
import { exitNumbers, pinAnswer, pinInput, pinReady } from "./pin";

describe("PIN answers from the backend", () => {
  it("reads each refusal", () => {
    expect(pinAnswer(new Error("pin_required"))).toEqual({ kind: "required" });
    expect(pinAnswer("pin_wrong")).toEqual({ kind: "wrong" });
    expect(pinAnswer("pin_wait:30")).toEqual({ kind: "wait", seconds: 30 });
    expect(pinAnswer("pin_wait:0")).toEqual({ kind: "wait", seconds: 1 });
    expect(pinAnswer("grown_up_required")).toEqual({ kind: "grownUp" });
    expect(pinAnswer("profile not found")).toBeNull();
  });

  it("asks a grown-up for four numbers that have a word of one digit", () => {
    for (let i = 0; i < 200; i++) expect(exitNumbers().join("")).toMatch(/^[1-9]{4}$/);
  });

  it("keeps digits only, six at most, and checks four to six", () => {
    expect(pinInput("12a3 4")).toBe("1234");
    expect(pinInput("12345678")).toBe("123456");
    expect(pinReady("123")).toBe(false);
    expect(pinReady("1234")).toBe(true);
    expect(pinReady("123456")).toBe(true);
    expect(pinReady("12a4")).toBe(false);
  });
});
