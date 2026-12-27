import { onBackButtonPress } from "@tauri-apps/api/app";
import { inTauri } from "./api";
import { isAndroid } from "./platform";

/** What Back closes now, the last one opened first. */
const open: (() => void)[] = [];
let listening: ReturnType<typeof listen> | null = null;
const listen = () => onBackButtonPress(() => open.at(-1)?.()).catch(() => null);

/**
 * The phone's Back closes what is open over the page (a dialog, a sheet), not the page under it.
 * Call it when it opens; call what it returns when it closes, however that happened: while
 * anything listens, the app no longer goes back by itself.
 */
export function closeOnBack(close: () => void): () => void {
  if (!inTauri || !isAndroid) return () => {};
  open.push(close);
  listening ??= listen();
  return () => {
    const at = open.lastIndexOf(close);
    if (at >= 0) open.splice(at, 1);
    if (open.length || !listening) return;
    const last = listening;
    listening = null;
    last.then((l) => l?.unregister()).catch(() => {});
  };
}
