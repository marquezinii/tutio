/**
 * The address an "Install" button on the web asked for (a `stremio://` link opened with the
 * Windows app, R-ADD-2), from the layout, which hears it, to the Add-ons page, which shows it for
 * the person to confirm.
 */
export const addonLink = $state<{ asked: string | null }>({ asked: null });
