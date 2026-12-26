/**
 * An add-on's own settings page (keys, providers, languages), as Stremio opens it:
 * `…/manifest.json` → `…/configure`, in the system browser. It hands back a new address,
 * installed here like any other. `address` is an installed add-on's, or what a person typed.
 * Null when there is none to open: only https.
 */
export function setupPage(address: string): string | null {
  const typed = address.trim().replace(/^stremio:/, "https:");
  try {
    const u = new URL(typed.includes("://") ? typed : `https://${typed}`);
    if (u.protocol !== "https:") return null;
    u.pathname = u.pathname.replace(/\/(manifest\.json|configure)?\/?$/, "") + "/configure";
    return u.toString();
  } catch {
    return null;
  }
}
