/** The answer if it comes within `ms`, else `null` (it goes on by itself). */
export function soon<T>(answer: Promise<T>, ms: number): Promise<T | null> {
  let timer: ReturnType<typeof setTimeout>;
  const late = new Promise<null>((r) => (timer = setTimeout(() => r(null), ms)));
  return Promise.race([answer.catch(() => null), late]).finally(() => clearTimeout(timer));
}
