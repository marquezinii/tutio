// A locked profile's PIN as the screens handle it. The rule (4 to 6 digits, a pause after 5
// wrong ones) is the core's (crates/tutio-core/src/store/pin.rs): the backend refuses with
// `pin_required`, `pin_wrong` or `pin_wait:<seconds>`, and these read those answers. Leaving a kids
// profile with no PIN to ask, it refuses with `grown_up_required`: numbers written out, which a
// small child can't read, are typed in digits (R-PROF-10).

/** What a refusal to switch profiles asks for, or null when it is about something else. */
export type PinAnswer = { kind: "grownUp" } | { kind: "required" } | { kind: "wrong" } | { kind: "wait"; seconds: number };

export function pinAnswer(error: unknown): PinAnswer | null {
  const text = String(error instanceof Error ? error.message : error);
  if (text.includes("grown_up_required")) return { kind: "grownUp" };
  if (text.includes("pin_required")) return { kind: "required" };
  if (text.includes("pin_wrong")) return { kind: "wrong" };
  const wait = text.match(/pin_wait:(\d+)/);
  if (wait) return { kind: "wait", seconds: Math.max(1, Number(wait[1])) };
  return null;
}

/** Keeps what can be part of a PIN as it is typed: digits, at most six. */
export function pinInput(raw: string): string {
  return raw.replace(/\D/g, "").slice(0, 6);
}

/** Four numbers from 1 to 9 for a grown-up to type. */
export const exitNumbers = (): number[] => Array.from({ length: 4 }, () => 1 + Math.floor(Math.random() * 9));

/** A PIN is ready to be checked: 4 to 6 digits. */
export function pinReady(pin: string): boolean {
  return /^\d{4,6}$/.test(pin);
}
