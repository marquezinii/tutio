/** `text` as a number of 32 bits (FNV-1a): the same on every launch and every device, and nothing
 * leads back from it to the text. The portrait of a profile that chose none hangs on it
 * (`profileAvatar`): another formula would change everybody's. */
export function hash(text: string): number {
  let h = 2166136261;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 16777619);
  return h >>> 0;
}
