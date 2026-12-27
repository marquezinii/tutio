// Builds the auth email templates in supabase/templates from one layout and the copy
// below. Each email picks the account's language from user_metadata.locale (set by the
// app), falling back to English. Run: node scripts/email-templates.mjs
import { writeFileSync } from "node:fs";

const LANGS = ["pt-BR", "es", "fr", "de"]; // English is the fallback branch

const COPY = {
  // Sign-up: the account is created only once this code is typed in the app.
  invite: {
    en: {
      title: "Your code to create your Tutio account",
      intro: "Someone (hopefully you) is creating a Tutio account with {{ .Email }}. Type this code in the app to finish:",
      expiry: "The code works for 15 minutes.",
      ignore: "Didn't ask for it? Ignore this email: no account is created without the code.",
    },
    "pt-BR": {
      title: "Seu código para criar a conta do Tutio",
      intro: "Alguém (esperamos que você) está criando uma conta do Tutio com {{ .Email }}. Digite este código no app para concluir:",
      expiry: "O código vale por 15 minutos.",
      ignore: "Não foi você? Ignore este e-mail: nenhuma conta é criada sem o código.",
    },
    es: {
      title: "Tu código para crear tu cuenta de Tutio",
      intro: "Alguien (esperamos que tú) está creando una cuenta de Tutio con {{ .Email }}. Escribe este código en la app para terminar:",
      expiry: "El código vale durante 15 minutos.",
      ignore: "¿No lo pediste? Ignora este correo: no se crea ninguna cuenta sin el código.",
    },
    fr: {
      title: "Votre code pour créer votre compte Tutio",
      intro: "Quelqu'un (vous, espérons-le) crée un compte Tutio avec {{ .Email }}. Saisissez ce code dans l'application pour terminer :",
      expiry: "Le code est valable 15 minutes.",
      ignore: "Ce n'était pas vous ? Ignorez cet e-mail : aucun compte n'est créé sans le code.",
    },
    de: {
      title: "Dein Code für dein Tutio-Konto",
      intro: "Jemand (hoffentlich du) erstellt ein Tutio-Konto mit {{ .Email }}. Gib diesen Code in der App ein, um fertig zu werden:",
      expiry: "Der Code gilt 15 Minuten.",
      ignore: "Das warst nicht du? Ignoriere diese E-Mail: Ohne den Code wird kein Konto erstellt.",
    },
  },
  // "Get a code by email instead" (R-SYNC-12): signs a device in to an existing account. It
  // never creates one (the app asks with create_user: false).
  magic_link: {
    en: {
      title: "Your code to sign in to Tutio",
      intro: "Someone (hopefully you or your family) wants to sign a device in to the Tutio account {{ .Email }}. Type this code on that device:",
      expiry: "The code works once, for 15 minutes.",
      ignore: "Didn't ask for it? Ignore this email: nobody signs in without the code, and your password stays the same.",
    },
    "pt-BR": {
      title: "Seu código para entrar no Tutio",
      intro: "Alguém (esperamos que você ou sua família) quer entrar com um aparelho na conta do Tutio {{ .Email }}. Digite este código nesse aparelho:",
      expiry: "O código vale uma vez, por 15 minutos.",
      ignore: "Não foi você? Ignore este e-mail: ninguém entra sem o código, e sua senha continua a mesma.",
    },
    es: {
      title: "Tu código para entrar en Tutio",
      intro: "Alguien (esperamos que tú o tu familia) quiere entrar con un dispositivo en la cuenta de Tutio {{ .Email }}. Escribe este código en ese dispositivo:",
      expiry: "El código sirve una vez, durante 15 minutos.",
      ignore: "¿No lo pediste? Ignora este correo: nadie entra sin el código, y tu contraseña no cambia.",
    },
    fr: {
      title: "Votre code pour vous connecter à Tutio",
      intro: "Quelqu'un (vous ou un proche, espérons-le) veut connecter un appareil au compte Tutio {{ .Email }}. Saisissez ce code sur cet appareil :",
      expiry: "Le code ne sert qu'une fois, pendant 15 minutes.",
      ignore: "Ce n'était pas vous ? Ignorez cet e-mail : personne ne se connecte sans le code, et votre mot de passe ne change pas.",
    },
    de: {
      title: "Dein Code für die Anmeldung bei Tutio",
      intro: "Jemand (hoffentlich du oder deine Familie) möchte ein Gerät beim Tutio-Konto {{ .Email }} anmelden. Gib diesen Code auf diesem Gerät ein:",
      expiry: "Der Code gilt einmal, 15 Minuten lang.",
      ignore: "Das warst nicht du? Ignoriere diese E-Mail: Ohne den Code meldet sich niemand an, und dein Passwort bleibt gleich.",
    },
  },
  recovery: {
    en: {
      title: "Your code to set a new password",
      intro: "Someone (hopefully you) asked to set a new password for the Tutio account {{ .Email }}. Type this code in the app:",
      expiry: "The code works for 15 minutes.",
      ignore: "Didn't ask for it? Ignore this email: your password stays the same.",
    },
    "pt-BR": {
      title: "Seu código para criar uma nova senha",
      intro: "Alguém (esperamos que você) pediu para criar uma nova senha na conta do Tutio {{ .Email }}. Digite este código no app:",
      expiry: "O código vale por 15 minutos.",
      ignore: "Não foi você? Ignore este e-mail: sua senha continua a mesma.",
    },
    es: {
      title: "Tu código para crear una contraseña nueva",
      intro: "Alguien (esperamos que tú) pidió crear una contraseña nueva para la cuenta de Tutio {{ .Email }}. Escribe este código en la app:",
      expiry: "El código vale durante 15 minutos.",
      ignore: "¿No lo pediste? Ignora este correo: tu contraseña no cambia.",
    },
    fr: {
      title: "Votre code pour créer un nouveau mot de passe",
      intro: "Quelqu'un (vous, espérons-le) a demandé un nouveau mot de passe pour le compte Tutio {{ .Email }}. Saisissez ce code dans l'application :",
      expiry: "Le code est valable 15 minutes.",
      ignore: "Ce n'était pas vous ? Ignorez cet e-mail : votre mot de passe ne change pas.",
    },
    de: {
      title: "Dein Code für ein neues Passwort",
      intro: "Jemand (hoffentlich du) möchte ein neues Passwort für das Tutio-Konto {{ .Email }} festlegen. Gib diesen Code in der App ein:",
      expiry: "Der Code gilt 15 Minuten.",
      ignore: "Das warst nicht du? Ignoriere diese E-Mail: Dein Passwort bleibt gleich.",
    },
  },
  // The account page's change of address: one code to each address, so neither a stolen session
  // nor a typing mistake is enough to move the account. The same email goes to both.
  email_change: {
    en: {
      title: "Your code to change your Tutio email",
      intro: "Someone (hopefully you) wants the Tutio account {{ .Email }} to use {{ .NewEmail }} from now on. Each address got its own code. Type this one on the account page:",
      expiry: "The code works once, for 15 minutes.",
      ignore: "Didn't ask for it? Ignore this email: nothing changes without both codes. If the account is yours, change its password.",
    },
    "pt-BR": {
      title: "Seu código para trocar o e-mail do Tutio",
      intro: "Alguém (esperamos que você) quer que a conta do Tutio {{ .Email }} passe a usar {{ .NewEmail }}. Cada endereço recebeu o seu código. Digite este na página da conta:",
      expiry: "O código vale uma vez, por 15 minutos.",
      ignore: "Não foi você? Ignore este e-mail: nada muda sem os dois códigos. Se a conta é sua, troque a senha.",
    },
    es: {
      title: "Tu código para cambiar el correo de Tutio",
      intro: "Alguien (esperamos que tú) quiere que la cuenta de Tutio {{ .Email }} pase a usar {{ .NewEmail }}. Cada dirección recibió su código. Escribe este en la página de la cuenta:",
      expiry: "El código sirve una vez, durante 15 minutos.",
      ignore: "¿No lo pediste? Ignora este correo: nada cambia sin los dos códigos. Si la cuenta es tuya, cambia la contraseña.",
    },
    fr: {
      title: "Votre code pour changer l'e-mail de votre compte Tutio",
      intro: "Quelqu'un (vous, espérons-le) veut que le compte Tutio {{ .Email }} utilise désormais {{ .NewEmail }}. Chaque adresse a reçu son code. Saisissez celui-ci sur la page du compte :",
      expiry: "Le code ne sert qu'une fois, pendant 15 minutes.",
      ignore: "Ce n'était pas vous ? Ignorez cet e-mail : rien ne change sans les deux codes. Si le compte est le vôtre, changez son mot de passe.",
    },
    de: {
      title: "Dein Code, um die E-Mail-Adresse bei Tutio zu ändern",
      intro: "Jemand (hoffentlich du) möchte, dass das Tutio-Konto {{ .Email }} künftig {{ .NewEmail }} verwendet. Jede Adresse hat ihren eigenen Code bekommen. Gib diesen auf der Kontoseite ein:",
      expiry: "Der Code gilt einmal, 15 Minuten lang.",
      ignore: "Das warst nicht du? Ignoriere diese E-Mail: Ohne beide Codes ändert sich nichts. Wenn das Konto dir gehört, ändere das Passwort.",
    },
  },
  password_changed: {
    en: {
      title: "Your password was changed",
      intro: "The password for the Tutio account {{ .Email }} was just changed.",
      expiry: "If it was you, there's nothing else to do.",
      ignore: "If it wasn't, open Tutio, choose \"Forgot your password?\" and set a new one right away.",
    },
    "pt-BR": {
      title: "Sua senha foi alterada",
      intro: "A senha da conta do Tutio {{ .Email }} acabou de ser alterada.",
      expiry: "Se foi você, não precisa fazer mais nada.",
      ignore: "Se não foi, abra o Tutio, escolha \"Esqueceu a senha?\" e crie uma nova agora.",
    },
    es: {
      title: "Tu contraseña cambió",
      intro: "La contraseña de la cuenta de Tutio {{ .Email }} acaba de cambiar.",
      expiry: "Si fuiste tú, no tienes que hacer nada más.",
      ignore: "Si no fuiste tú, abre Tutio, elige \"¿Olvidaste tu contraseña?\" y crea una nueva ahora.",
    },
    fr: {
      title: "Votre mot de passe a été modifié",
      intro: "Le mot de passe du compte Tutio {{ .Email }} vient d'être modifié.",
      expiry: "Si c'était vous, il n'y a rien d'autre à faire.",
      ignore: "Sinon, ouvrez Tutio, choisissez « Mot de passe oublié ? » et créez-en un nouveau tout de suite.",
    },
    de: {
      title: "Dein Passwort wurde geändert",
      intro: "Das Passwort für das Tutio-Konto {{ .Email }} wurde gerade geändert.",
      expiry: "Wenn du das warst, musst du nichts weiter tun.",
      ignore: "Wenn nicht, öffne Tutio, wähle „Passwort vergessen?“ und lege sofort ein neues fest.",
    },
  },
};

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
// Template actions ({{ .Email }}) must survive escaping.
const text = (s) => esc(s).replace(/\{\{ \.(New)?Email \}\}/g, "<b>$&</b>");

function body(c, withCode) {
  const code = withCode
    ? `<tr><td style="padding:8px 0 6px">
          <div style="display:inline-block;padding:16px 26px;border-radius:14px;background:#0d1019;color:#f5f5f5;font:700 32px/1 'Segoe UI',Roboto,Helvetica,Arial,sans-serif;letter-spacing:8px">{{ .Token }}</div>
        </td></tr>`
    : "";
  return `<tr><td style="padding:0 0 12px;font:650 22px/1.3 'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#0d1019">${esc(c.title)}</td></tr>
        <tr><td style="padding:0 0 18px;font:400 15px/1.6 'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#3a4152">${text(c.intro)}</td></tr>
        ${code}
        <tr><td style="padding:12px 0 0;font:400 14px/1.6 'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#3a4152">${esc(c.expiry)}</td></tr>
        <tr><td style="padding:18px 0 0;font:400 13px/1.6 'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#848b9d">${esc(c.ignore)}</td></tr>`;
}

function build(kind, withCode) {
  const copy = COPY[kind];
  const branches = LANGS.map((l, i) => `{{ ${i ? "else if" : "if"} eq $l "${l}" }}\n        ${body(copy[l], withCode)}`).join("\n        ");
  return `{{ $l := or .Data.locale "en" }}<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="color-scheme" content="light"></head>
<body style="margin:0;padding:0;background:#eef0f4">
  <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:#eef0f4">
    <tr><td align="center" style="padding:40px 16px">
      <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:480px">
        <tr><td style="padding:0 4px 18px;font:700 24px/1 'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#0d1019;letter-spacing:-0.5px">Tutio</td></tr>
        <tr><td style="padding:34px 32px;border-radius:18px;background:#ffffff">
          <table role="presentation" width="100%" cellpadding="0" cellspacing="0">
        ${branches}
        {{ else }}
        ${body(copy.en, withCode)}
        {{ end }}
          </table>
        </td></tr>
        <tr><td style="padding:18px 4px 0;font:400 12px/1.6 'Segoe UI',Roboto,Helvetica,Arial,sans-serif;color:#848b9d">Tutio &mdash; <a href="https://tutio.online" style="color:#848b9d">tutio.online</a></td></tr>
      </table>
    </td></tr>
  </table>
</body>
</html>
`;
}

writeFileSync("supabase/templates/invite.html", build("invite", true));
writeFileSync("supabase/templates/recovery.html", build("recovery", true));
writeFileSync("supabase/templates/magic_link.html", build("magic_link", true));
writeFileSync("supabase/templates/email_change.html", build("email_change", true));
writeFileSync("supabase/templates/password_changed.html", build("password_changed", false));
console.log("supabase/templates: invite.html, recovery.html, magic_link.html, email_change.html, password_changed.html");
