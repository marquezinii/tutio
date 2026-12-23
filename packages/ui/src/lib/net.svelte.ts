// Whether this device has a network at all, as the browser says it: "no" is certain (nothing will
// answer), "yes" promises nothing (`navigator.onLine`).

export const net = $state({ online: typeof navigator === "undefined" || navigator.onLine !== false });

if (typeof window !== "undefined") {
  addEventListener("online", () => (net.online = true));
  addEventListener("offline", () => (net.online = false));
}

/** From a component: `again` runs when the internet comes back, for what failed without it. */
export function onBack(again: () => void) {
  $effect(() => {
    addEventListener("online", again);
    return () => removeEventListener("online", again);
  });
}
