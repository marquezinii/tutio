// People avatars: a varied cast of skin tones, hair, ages and styles, drawn on the same
// 100×100 grid and flat style as the animal avatars.
import type { AvatarArt } from "./avatars";

const SKIN = {
  light: ["#f7d9c4", "#e9bfa3"],
  warm: ["#efc39d", "#dba57c"],
  medium: ["#c98e62", "#b07648"],
  brown: ["#8d5a3b", "#774a2e"],
  deep: ["#5e3a24", "#4d2f1c"],
} as const;

interface Person {
  skin: readonly [string, string];
  shirt: string;
  back?: string; // hair (or hood) drawn behind the head
  front?: string; // hair, glasses, beard drawn over the face
  eyes?: string;
  mouth?: string;
}

function person({ skin: [s, shade], shirt, back = "", front = "", eyes, mouth }: Person): string {
  return (
    back +
    `<path d="M16 100c3-19 16-27 34-27s31 8 34 27z" fill="${shirt}"/>` +
    `<rect x="43" y="60" width="14" height="16" rx="6" fill="${shade}"/>` +
    `<circle cx="30" cy="48" r="4.5" fill="${shade}"/><circle cx="70" cy="48" r="4.5" fill="${shade}"/>` +
    `<ellipse cx="50" cy="45" rx="20" ry="22" fill="${s}"/>` +
    (eyes ??
      `<circle cx="42.5" cy="47" r="2.7" fill="#1d1f27"/><circle cx="57.5" cy="47" r="2.7" fill="#1d1f27"/>` +
        `<circle cx="43.4" cy="46.1" r=".9" fill="#fff"/><circle cx="58.4" cy="46.1" r=".9" fill="#fff"/>`) +
    `<ellipse cx="37" cy="54" rx="3.6" ry="2.2" fill="#ff8f8f" opacity=".35"/><ellipse cx="63" cy="54" rx="3.6" ry="2.2" fill="#ff8f8f" opacity=".35"/>` +
    (mouth ?? `<path d="M44.5 56q5.5 4.6 11 0" fill="none" stroke="#5a2d22" stroke-width="2.2" stroke-linecap="round"/>`) +
    front
  );
}

export const PEOPLE: AvatarArt[] = [
  {
    id: "p-tomas",
    bg: "#7fb4e6",
    svg: person({
      skin: SKIN.deep,
      shirt: "#2f5d9a",
      front: `<path d="M30 40c0-14 9-20 20-20s20 6 20 20c-3-6-9-9-20-9s-17 3-20 9z" fill="#1b1410"/>
        <path d="M33 56c2 9 9 13 17 13s15-4 17-13c-3 4-9 6-17 6s-14-2-17-6z" fill="#1b1410"/>`,
      mouth: `<path d="M45 57q5 3.4 10 0" fill="none" stroke="#f3e3d8" stroke-width="2" stroke-linecap="round"/>`,
    }),
  },
  {
    id: "p-lucas",
    bg: "#9ad1b8",
    svg: person({
      skin: SKIN.light,
      shirt: "#e07a5f",
      front: `<path d="M29 42c-2-15 8-24 21-24 12 0 22 7 21 22-3-7-8-11-14-12 1 3 0 5-2 6-1-4-5-6-10-6-7 0-12 5-16 14z" fill="#f2c94c"/>`,
    }),
  },
  {
    id: "p-aisha",
    bg: "#f4b183",
    svg: person({
      skin: SKIN.brown,
      shirt: "#7b5ea7",
      back: `<g fill="#20140e"><circle cx="50" cy="34" r="25"/><circle cx="29" cy="46" r="13"/><circle cx="71" cy="46" r="13"/><circle cx="34" cy="26" r="12"/><circle cx="66" cy="26" r="12"/><circle cx="27" cy="60" r="9"/><circle cx="73" cy="60" r="9"/></g>`,
      front: `<path d="M31 38c4-11 11-15 19-15s15 4 19 15c-6-5-12-7-19-7s-13 2-19 7z" fill="#20140e"/>
        <circle cx="30" cy="56" r="2.4" fill="#f2c94c"/><circle cx="70" cy="56" r="2.4" fill="#f2c94c"/>`,
    }),
  },
  {
    id: "p-sofia",
    bg: "#c9b6f2",
    svg: person({
      skin: SKIN.warm,
      shirt: "#3f8f7e",
      back: `<path d="M26 44c0-17 10-27 24-27s24 10 24 27v34H26z" fill="#6b3f26"/>`,
      front: `<path d="M30 44c1-14 9-21 20-21 9 0 16 5 19 13-8 1-17-2-23-8-3 8-9 13-16 16z" fill="#6b3f26"/>`,
    }),
  },
  {
    id: "p-mei",
    bg: "#f2a7b8",
    svg: person({
      skin: SKIN.light,
      shirt: "#264653",
      back: `<path d="M27 46c0-18 10-28 23-28s23 10 23 28v14c-4 2-8 2-11 0V44H38v16c-3 2-7 2-11 0z" fill="#121212"/>`,
      front: `<path d="M29 40c1-12 9-19 21-19s20 7 21 19c-5-3-11-4-21-4s-16 1-21 4z" fill="#121212"/>`,
      eyes: `<path d="M39.5 47q3 2 6 0M54.5 47q3 2 6 0" fill="none" stroke="#1d1f27" stroke-width="2.4" stroke-linecap="round"/>`,
    }),
  },
  {
    id: "p-rafael",
    bg: "#ffd27f",
    svg: person({
      skin: SKIN.medium,
      shirt: "#3d405b",
      front: `<path d="M30 40c0-13 8-20 20-20 13 0 21 8 20 20-4-5-10-8-20-8s-16 3-20 8z" fill="#241a14"/>
        <g fill="none" stroke="#1d1f27" stroke-width="2"><circle cx="42.5" cy="47" r="6"/><circle cx="57.5" cy="47" r="6"/><path d="M48.5 47h3M30 45l6.5 1M70 45l-6.5 1"/></g>
        <path d="M36 57c3 8 8 11 14 11s11-3 14-11c-4 3-9 4-14 4s-10-1-14-4z" fill="#241a14" opacity=".9"/>`,
    }),
  },
  {
    id: "p-dona",
    bg: "#a8dadc",
    svg: person({
      skin: SKIN.light,
      shirt: "#b5838d",
      back: `<circle cx="50" cy="20" r="10" fill="#d9d9de"/>`,
      front: `<path d="M30 42c0-14 9-21 20-21s20 7 20 21c-3-7-10-11-20-11s-17 4-20 11z" fill="#d9d9de"/>
        <path d="M38 41q4.5-2 9 0M53 41q4.5-2 9 0" fill="none" stroke="#9a8f8f" stroke-width="1.6" stroke-linecap="round"/>`,
    }),
  },
  {
    id: "p-benedito",
    bg: "#bfd7a5",
    svg: person({
      skin: SKIN.deep,
      shirt: "#6d6875",
      front: `<path d="M31 38c2-11 10-16 19-16s17 5 19 16c-5-4-12-6-19-6s-14 2-19 6z" fill="#cfcfd4"/>
        <path d="M32 54c1 11 9 17 18 17s17-6 18-17c-4 5-10 7-18 7s-14-2-18-7z" fill="#cfcfd4"/>`,
      mouth: `<path d="M45 58q5 3 10 0" fill="none" stroke="#3a2418" stroke-width="2" stroke-linecap="round"/>`,
    }),
  },
  {
    id: "p-amira",
    bg: "#e9c46a",
    svg: person({
      skin: SKIN.warm,
      shirt: "#2a9d8f",
      back: `<path d="M22 60c0-28 12-44 28-44s28 16 28 44v40H22z" fill="#2a9d8f"/>`,
      front: `<path d="M30 46c0-15 9-24 20-24s20 9 20 24c-2-10-10-16-20-16s-18 6-20 16z" fill="#2a9d8f"/>
        <path d="M30 46c0 14 8 26 20 26s20-12 20-26" fill="none" stroke="#21867a" stroke-width="2"/>`,
    }),
  },
  {
    id: "p-davi",
    bg: "#90c2f0",
    svg: person({
      skin: SKIN.medium,
      shirt: "#f4a261",
      front: `<path d="M28 38c1-12 10-19 22-19s21 7 22 19z" fill="#e63946"/><path d="M50 38h28c0 4-3 6-7 6H50z" fill="#c1121f"/>
        <circle cx="50" cy="19" r="3" fill="#c1121f"/>`,
      mouth: `<path d="M44 55q6 6 12 0z" fill="#5a2d22"/>`,
    }),
  },
  {
    id: "p-zuri",
    bg: "#ffb4a2",
    svg: person({
      skin: SKIN.brown,
      shirt: "#e76f51",
      back: `<g fill="#1a110b"><path d="M27 44c0-17 10-27 23-27s23 10 23 27z"/>
        <rect x="24" y="40" width="7" height="44" rx="3.5"/><rect x="32" y="44" width="6" height="40" rx="3"/>
        <rect x="62" y="44" width="6" height="40" rx="3"/><rect x="69" y="40" width="7" height="44" rx="3.5"/></g>`,
      front: `<path d="M30 40c3-11 11-17 20-17s17 6 20 17c-6-5-12-7-20-7s-14 2-20 7z" fill="#1a110b"/>`,
    }),
  },
  {
    id: "p-ruiva",
    bg: "#b8c0ff",
    svg: person({
      skin: SKIN.light,
      shirt: "#588157",
      back: `<path d="M24 50c0-20 11-32 26-32s26 12 26 32c0 12-4 20-8 24H32c-4-4-8-12-8-24z" fill="#c45a2c"/>`,
      front: `<path d="M30 42c2-13 10-19 20-19 9 0 17 5 20 15-7-1-15-5-20-10-4 7-11 12-20 14z" fill="#c45a2c"/>
        <g fill="#c98a5f" opacity=".6"><circle cx="38" cy="52" r=".9"/><circle cx="41" cy="54" r=".9"/><circle cx="36" cy="55" r=".9"/><circle cx="62" cy="52" r=".9"/><circle cx="59" cy="54" r=".9"/><circle cx="64" cy="55" r=".9"/></g>`,
    }),
  },
];
