# Security policy

Tutio handles people's accounts, their family's viewing history and the add-on addresses they
install, so security reports are welcome and taken seriously.

## Reporting a vulnerability

Please **don't open a public issue** for a security problem. Report it privately instead:

- On GitHub: the repository's **Security** tab › **Report a vulnerability** (private
  vulnerability reporting), when it is enabled.
- Otherwise by email to **contato@tutio.online**, with "security" in the subject.

Tell us what you found, how to reproduce it and what an attacker could do with it. You'll get
an answer within a week. Once a fix ships, we'll credit you in the release notes if you'd like.

## What's in scope

- The Windows and Android apps (this repository).
- The sync backend: the database rules and functions in `supabase/`.
- The website and its download links (`site/`).

Add-ons are third-party services that Tutio talks to; problems in a specific add-on belong to
its authors.

## Supported versions

Only the latest release gets fixes. Both apps update themselves, so installed copies move to
the fixed version on their own.

---

**Português:** não abra uma issue pública para falhas de segurança. Reporte em particular pela
aba **Security** do repositório (quando estiver ativa) ou pelo e-mail **contato@tutio.online**,
com "segurança" no assunto. Resposta em até uma semana.
