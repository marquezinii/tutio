/** What a set of add-on answers amounts to, so a page never calls a failure "nothing found". */
export type Outcome = "found" | "empty" | "failed";

export function outcome(results: ({ status: "ok"; data: unknown[] } | { status: "err" })[]): Outcome {
  if (results.some((r) => r.status === "ok" && r.data.length > 0)) return "found";
  if (results.length > 0 && results.every((r) => r.status === "err")) return "failed";
  return "empty";
}
