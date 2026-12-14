// Built-in profile avatars: illustrated portraits shipped with the app in `static/avatars`.
// Each one comes in two sizes, so a row of small tiles never decodes the big pictures.

export interface AvatarArt {
  /** Stored on the profile and synced: never rename one that has shipped. */
  id: string;
  /** Backdrop colour of the picture: shown while it loads and used for the tile's glow. */
  bg: string;
}

const art = (list: string): AvatarArt[] =>
  list.split(" ").map((entry) => {
    const [id, bg] = entry.split(":");
    return { id, bg: `#${bg}` };
  });

export const AVATARS: AvatarArt[] = art(
  "a01:ee3d2c a02:ca0512 a03:9419d0 a04:0a237b a05:d0100f a06:fdaf02 a07:b71216 a08:fdad01 a09:027a71 a10:8f07ed a11:6f107c a12:70ca93 " +
    "a13:8740df a14:fec40b a15:f5604a a16:1387ed a17:b073f1 a18:4dc365 a19:f97999 a20:9228ad a21:40abf8 a22:fda516 " +
    "a23:feae0d a24:8b3ee2 a25:fc6c92 a26:118efb a27:fe7d0a a28:1eadb3 a29:bd86ec a30:5da954 a31:d83139 a32:2a47b0 " +
    "a33:feb22b a34:863fef a35:fc554f a36:03b9a9 a37:1f78f0 a38:a04ce8 a39:fd740e a40:fd4e8a a41:94d846 a42:2862f1",
);

/** Stored when someone picks the plain letter on a colour on purpose. */
export const INITIAL_AVATAR = "initial";

const BY_ID = new Map(AVATARS.map((a) => [a.id, a]));

export function avatarArt(id: string | null | undefined): AvatarArt | undefined {
  return id ? BY_ID.get(id) : undefined;
}

/**
 * The avatar a profile shows. Until somebody picks one (new, imported or synced profiles, and
 * avatars from older versions), the profile gets a picture drawn from its uid: random from
 * one profile to the next, but the same on every launch and every device.
 */
export function profileAvatar(avatar: string | null | undefined, uid: string): string {
  if (avatar === INITIAL_AVATAR || (avatar && BY_ID.has(avatar))) return avatar;
  let h = 2166136261;
  for (let i = 0; i < uid.length; i++) h = Math.imul(h ^ uid.charCodeAt(i), 16777619);
  return AVATARS[(h >>> 0) % AVATARS.length].id;
}

/** Picture for a tile `size` CSS pixels wide: the 128px file covers small tiles on dense screens. */
export function avatarSrc(id: string, size: number): string {
  return size <= 64 ? `/avatars/s/${id}.webp` : `/avatars/${id}.webp`;
}
