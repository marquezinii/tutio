// Built-in profile avatars: flat, friendly characters drawn on a 100×100 grid.
// Inline SVG keeps them crisp at any size and costs no network request.

export interface AvatarArt {
  id: string;
  bg: string;
  svg: string;
}

const eyes = (y = 50, dx = 14, r = 5, c = "#151821") =>
  `<circle cx="${50 - dx}" cy="${y}" r="${r}" fill="${c}"/><circle cx="${50 + dx}" cy="${y}" r="${r}" fill="${c}"/>` +
  `<circle cx="${50 - dx + 1.6}" cy="${y - 1.8}" r="${r * 0.34}" fill="#fff"/><circle cx="${50 + dx + 1.6}" cy="${y - 1.8}" r="${r * 0.34}" fill="#fff"/>`;
const cheeks = (y = 62, dx = 24, c = "#ff8fa3") =>
  `<ellipse cx="${50 - dx}" cy="${y}" rx="6" ry="3.6" fill="${c}" opacity=".55"/><ellipse cx="${50 + dx}" cy="${y}" rx="6" ry="3.6" fill="${c}" opacity=".55"/>`;
const smile = (y = 64, w = 7, c = "#151821") =>
  `<path d="M${50 - w} ${y}q${w} ${w * 0.9} ${w * 2} 0" fill="none" stroke="${c}" stroke-width="3" stroke-linecap="round"/>`;

const ANIMALS: AvatarArt[] = [
  {
    id: "cat",
    bg: "#f2b880",
    svg: `<path d="M22 40 26 14l20 16zM78 40 74 14 54 30z" fill="#e89a5a"/><path d="M27 34 29 21l10 9zM73 34l-2-13-10 9z" fill="#ffc9b0"/>
      <ellipse cx="50" cy="56" rx="32" ry="28" fill="#e89a5a"/>${eyes(52, 13, 5.5)}
      <path d="M46 60h8l-4 4z" fill="#d45d7a"/><path d="M50 64v3m0 0q-4 4-8 1m8-1q4 4 8 1" fill="none" stroke="#151821" stroke-width="2.4" stroke-linecap="round"/>
      <path d="M14 58h14M15 64l13-2M86 58H72M85 64l-13-2" stroke="#7a4a26" stroke-width="2" stroke-linecap="round"/>`,
  },
  {
    id: "dog",
    bg: "#c8a27a",
    svg: `<ellipse cx="24" cy="44" rx="11" ry="20" fill="#7a5233" transform="rotate(18 24 44)"/><ellipse cx="76" cy="44" rx="11" ry="20" fill="#7a5233" transform="rotate(-18 76 44)"/>
      <ellipse cx="50" cy="54" rx="28" ry="28" fill="#f3dcc0"/><ellipse cx="62" cy="44" rx="10" ry="9" fill="#e2c09a"/>${eyes(48, 12, 5)}
      <ellipse cx="50" cy="62" rx="7" ry="5" fill="#151821"/><path d="M50 67v4m0 0q-5 4-9 0m9 0q5 4 9 0" fill="none" stroke="#151821" stroke-width="2.4" stroke-linecap="round"/>
      <path d="M46 72q4 8 8 0" fill="#ff7f8e"/>`,
  },
  {
    id: "fox",
    bg: "#f5c26b",
    svg: `<path d="M18 46 24 12l24 22zM82 46 76 12 52 34z" fill="#e8662f"/><path d="M25 36l3-15 11 10zM75 36l-3-15-11 10z" fill="#3a2418"/>
      <path d="M18 46q2 34 32 40 30-6 32-40-10-14-32-14T18 46z" fill="#e8662f"/>
      <path d="M22 58q14 0 28 28 14-28 28-28-6 24-28 28-22-4-28-28z" fill="#fff6ea"/>${eyes(52, 15, 4.6)}
      <ellipse cx="50" cy="70" rx="5" ry="3.6" fill="#151821"/>`,
  },
  {
    id: "panda",
    bg: "#9fd3a8",
    svg: `<circle cx="24" cy="26" r="11" fill="#1d2027"/><circle cx="76" cy="26" r="11" fill="#1d2027"/>
      <circle cx="50" cy="54" r="32" fill="#fbfbf8"/><ellipse cx="36" cy="51" rx="9" ry="11" fill="#1d2027" transform="rotate(20 36 51)"/>
      <ellipse cx="64" cy="51" rx="9" ry="11" fill="#1d2027" transform="rotate(-20 64 51)"/><circle cx="37" cy="50" r="3.6" fill="#fff"/><circle cx="63" cy="50" r="3.6" fill="#fff"/>
      <ellipse cx="50" cy="64" rx="5" ry="3.6" fill="#1d2027"/>${smile(68, 5)}${cheeks(66, 22)}`,
  },
  {
    id: "bear",
    bg: "#a7c4e8",
    svg: `<circle cx="25" cy="27" r="12" fill="#8b5a3c"/><circle cx="75" cy="27" r="12" fill="#8b5a3c"/><circle cx="25" cy="27" r="6" fill="#c98f6b"/><circle cx="75" cy="27" r="6" fill="#c98f6b"/>
      <circle cx="50" cy="54" r="32" fill="#8b5a3c"/><ellipse cx="50" cy="66" rx="15" ry="11" fill="#d9a882"/>${eyes(48, 13, 5)}
      <ellipse cx="50" cy="61" rx="6" ry="4.4" fill="#2a1a12"/>${smile(68, 5, "#2a1a12")}`,
  },
  {
    id: "rabbit",
    bg: "#f6b6c8",
    svg: `<ellipse cx="36" cy="22" rx="8" ry="22" fill="#fbf5f2"/><ellipse cx="64" cy="22" rx="8" ry="22" fill="#fbf5f2"/>
      <ellipse cx="36" cy="22" rx="4" ry="16" fill="#ffb3c6"/><ellipse cx="64" cy="22" rx="4" ry="16" fill="#ffb3c6"/>
      <ellipse cx="50" cy="60" rx="30" ry="27" fill="#fbf5f2"/>${eyes(56, 13, 5)}${cheeks(66, 21)}
      <path d="M46 63h8l-4 4z" fill="#ff7f9e"/><path d="M50 67q-4 4-7 1m7-1q4 4 7 1" fill="none" stroke="#151821" stroke-width="2.2" stroke-linecap="round"/>
      <rect x="46.5" y="69" width="7" height="6" rx="1.5" fill="#fff" stroke="#e7d9d4"/>`,
  },
  {
    id: "owl",
    bg: "#b9a6e0",
    svg: `<path d="M20 30 30 18l8 12zM80 30 70 18l-8 12z" fill="#6b4b8a"/><ellipse cx="50" cy="56" rx="32" ry="30" fill="#7b5aa0"/>
      <ellipse cx="50" cy="68" rx="18" ry="16" fill="#cbb7e6"/><circle cx="36" cy="46" r="13" fill="#fff"/><circle cx="64" cy="46" r="13" fill="#fff"/>
      <circle cx="37" cy="47" r="7" fill="#151821"/><circle cx="63" cy="47" r="7" fill="#151821"/><circle cx="39" cy="45" r="2.4" fill="#fff"/><circle cx="65" cy="45" r="2.4" fill="#fff"/>
      <path d="M45 56h10l-5 8z" fill="#f2a23c"/>`,
  },
  {
    id: "frog",
    bg: "#8fd0e8",
    svg: `<circle cx="32" cy="34" r="14" fill="#6cc24a"/><circle cx="68" cy="34" r="14" fill="#6cc24a"/><circle cx="32" cy="34" r="9" fill="#fff"/><circle cx="68" cy="34" r="9" fill="#fff"/>
      <circle cx="33" cy="35" r="5" fill="#151821"/><circle cx="67" cy="35" r="5" fill="#151821"/>
      <ellipse cx="50" cy="62" rx="34" ry="24" fill="#6cc24a"/><path d="M28 64q22 18 44 0" fill="none" stroke="#2f6b25" stroke-width="3.4" stroke-linecap="round"/>
      ${cheeks(62, 26, "#ff9db0")}<circle cx="45" cy="54" r="1.6" fill="#2f6b25"/><circle cx="55" cy="54" r="1.6" fill="#2f6b25"/>`,
  },
  {
    id: "penguin",
    bg: "#9ec5f0",
    svg: `<ellipse cx="50" cy="56" rx="32" ry="32" fill="#1f2433"/><path d="M28 60q0-26 22-26t22 26q0 24-22 24T28 60z" fill="#fbfbf8"/>
      <path d="M50 34q-10 0-14 10 14-4 14 6 0-10 14-6-4-10-14-10z" fill="#1f2433"/>${eyes(52, 11, 4.6)}
      <path d="M43 60h14l-7 7z" fill="#f2a23c"/>${cheeks(64, 19)}`,
  },
  {
    id: "koala",
    bg: "#c9d8a6",
    svg: `<circle cx="22" cy="38" r="16" fill="#a6aab5"/><circle cx="78" cy="38" r="16" fill="#a6aab5"/><circle cx="22" cy="38" r="9" fill="#e9dce8"/><circle cx="78" cy="38" r="9" fill="#e9dce8"/>
      <ellipse cx="50" cy="56" rx="29" ry="28" fill="#b8bcc6"/>${eyes(50, 13, 4.6)}
      <ellipse cx="50" cy="63" rx="7.5" ry="10" fill="#3a3d48"/>${smile(76, 4)}`,
  },
  {
    id: "lion",
    bg: "#f3a85e",
    svg: `<circle cx="50" cy="52" r="38" fill="#b8642a"/><g fill="#d07a35"><circle cx="20" cy="38" r="10"/><circle cx="80" cy="38" r="10"/><circle cx="16" cy="58" r="10"/><circle cx="84" cy="58" r="10"/><circle cx="28" cy="78" r="10"/><circle cx="72" cy="78" r="10"/><circle cx="34" cy="20" r="10"/><circle cx="66" cy="20" r="10"/></g>
      <circle cx="50" cy="54" r="25" fill="#f6c98a"/>${eyes(50, 10, 4.4)}<path d="M45 58h10l-5 5z" fill="#6b3a1f"/>
      <path d="M50 63v3m0 0q-5 4-8 0m8 0q5 4 8 0" fill="none" stroke="#6b3a1f" stroke-width="2.4" stroke-linecap="round"/>`,
  },
  {
    id: "monkey",
    bg: "#e8c07a",
    svg: `<circle cx="20" cy="50" r="11" fill="#8a5a3a"/><circle cx="80" cy="50" r="11" fill="#8a5a3a"/><circle cx="20" cy="50" r="6" fill="#f0c9a0"/><circle cx="80" cy="50" r="6" fill="#f0c9a0"/>
      <circle cx="50" cy="50" r="30" fill="#8a5a3a"/><path d="M28 50q0-14 11-14 7 0 11 6 4-6 11-6 11 0 11 14 0 24-22 26-22-2-22-26z" fill="#f0c9a0"/>
      ${eyes(50, 10, 4.4)}<circle cx="46" cy="62" r="1.8" fill="#6b3a1f"/><circle cx="54" cy="62" r="1.8" fill="#6b3a1f"/>${smile(67, 7, "#6b3a1f")}`,
  },
  {
    id: "robot",
    bg: "#9fb0c8",
    svg: `<path d="M50 12v12" stroke="#3d4659" stroke-width="3.4"/><circle cx="50" cy="11" r="5" fill="#ff6b6b"/>
      <rect x="18" y="24" width="64" height="56" rx="16" fill="#e7ecf3"/><rect x="26" y="34" width="48" height="28" rx="10" fill="#26303f"/>
      <circle cx="39" cy="48" r="6" fill="#5ee0c9"/><circle cx="61" cy="48" r="6" fill="#5ee0c9"/>
      <rect x="36" y="68" width="28" height="5" rx="2.5" fill="#9aa6b8"/><rect x="10" y="44" width="8" height="18" rx="4" fill="#9aa6b8"/><rect x="82" y="44" width="8" height="18" rx="4" fill="#9aa6b8"/>`,
  },
  {
    id: "alien",
    bg: "#b4a0f0",
    svg: `<path d="M34 22 26 8M66 22l8-14" stroke="#5ac46b" stroke-width="3.4" stroke-linecap="round"/><circle cx="26" cy="8" r="4.5" fill="#5ac46b"/><circle cx="74" cy="8" r="4.5" fill="#5ac46b"/>
      <path d="M50 20c22 0 32 16 32 32 0 20-18 34-32 34S18 72 18 52c0-16 10-32 32-32z" fill="#7cdc8a"/>
      <ellipse cx="37" cy="52" rx="9" ry="12" fill="#151821" transform="rotate(-24 37 52)"/><ellipse cx="63" cy="52" rx="9" ry="12" fill="#151821" transform="rotate(24 63 52)"/>
      <circle cx="35" cy="48" r="2.6" fill="#fff"/><circle cx="61" cy="48" r="2.6" fill="#fff"/>${smile(70, 5)}`,
  },
  {
    id: "ghost",
    bg: "#7fa3d8",
    svg: `<path d="M22 86V48c0-18 12-30 28-30s28 12 28 30v38l-7-6-7 6-7-6-7 6-7-6-7 6-7-6z" fill="#fbfbff"/>
      <ellipse cx="40" cy="48" rx="5.4" ry="7" fill="#151821"/><ellipse cx="60" cy="48" rx="5.4" ry="7" fill="#151821"/>
      <ellipse cx="50" cy="63" rx="5" ry="6" fill="#151821"/>${cheeks(57, 19)}`,
  },
  {
    id: "dino",
    bg: "#f0b0a0",
    svg: `<path d="M30 22l6-10 6 10 6-12 6 12 6-10 6 10" fill="#3f9f6b"/>
      <path d="M20 54c0-20 14-34 32-34s30 14 30 30v8c0 14-12 24-30 24S20 72 20 54z" fill="#58c08a"/>
      <ellipse cx="54" cy="68" rx="24" ry="12" fill="#a6e6c2"/>${eyes(44, 13, 5)}
      <circle cx="44" cy="62" r="1.8" fill="#2c6b48"/><circle cx="56" cy="62" r="1.8" fill="#2c6b48"/>${smile(70, 9)}`,
  },
];

import { PEOPLE } from "./avatars-people";

/** People first, then the animal friends. */
export const AVATARS: AvatarArt[] = [...PEOPLE, ...ANIMALS];

export function avatarArt(id: string | null | undefined): AvatarArt | undefined {
  return id ? AVATARS.find((a) => a.id === id) : undefined;
}
