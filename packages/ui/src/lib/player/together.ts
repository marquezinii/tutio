// An invite is a point on a shared timeline, never a source or a command.
// Only standard IMDb video IDs can be shared. No arbitrary add-on identifiers.
export const shareable = (video: string) => /^tt\d{1,12}(?::\d{1,5}:\d{1,6})?$/.test(video);

export function invitation(video: string, position: number, now: number) {
  return shareable(video) ? ["TUTIO1", video, Math.floor(position), Math.ceil(now / 1000) + 60].join("/") : "";
}

export function timeline(code: string, video: string, duration: number, now: number) {
  const parts = code.trim().split("/");
  if (parts.length !== 4 || parts[0] !== "TUTIO1" || !shareable(video) || parts[1] !== video ||
      !/^\d{1,6}$/.test(parts[2]) || !/^\d{10}$/.test(parts[3])) return null;
  const seconds = now / 1000 - Number(parts[3]);
  const position = Number(parts[2]) + Math.max(0, seconds);
  if (seconds < -120 || seconds > 86400 || !(position < duration)) return null;
  return { position, remaining: Math.max(0, Math.ceil(-seconds)) };
}
