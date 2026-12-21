# Rodada de funcionalidades (2026-12-20)

Escolhidas pelo Felipe em 2026-12-20, numa lista de sugestões tiradas do código. Esta nota
coordena quem faz o quê e o que espera por ele; as regras de cada função ficam em
`docs/product/jornadas-regras-estados.md`, no commit que as cria.

Nota: a fase 4 (`2026-12-19-fase-4-produto-validacao.md`) pedia validar antes de construir. O
Felipe decidiu seguir com estas funções em paralelo à rodada de testes com usuários.

## Funções, arquivos e lotes

| # | Função | Onde mexe | Depende de | Lote |
|---|---|---|---|---|
| 1 | Atraso de legenda e áudio | player (UI), `tutio-player`, `PlayerPlugin.kt`, `subfiles.rs` | nada | A (player) |
| 2 | Picture-in-picture (Android) | `MainActivity`, manifesto, `PlayerPlugin.kt`, `Rules.kt`, UI do player | nada | A (player) |
| 3 | Pular abertura e recapitulação | player; capítulos do arquivo + AniSkip para anime (desligável) | lote A do player | A (player, depois de 1 e 2) |
| 4 | Calendário de próximos episódios | `tutio-core`, `browse.rs`, nova tela | nada | A (descoberta) |
| 5 | Aviso de episódio novo (selo no app) | `tutio-core`, cards | 4 | A (descoberta) |
| 6 | Página de ator e diretor | `tmdb.rs`, `tmdb_gate.rs`, detalhe | nada | A (descoberta) |
| 7 | Primeira abertura guiada | `Welcome.svelte`, layout, Configurações | nada | A (primeira abertura) |
| 8 | PIN por perfil (F-11) | `profiles` local e Supabase, `household.rs`, sync, backup | migração | B (schema, em série) |
| 9 | Perfil infantil (F-11) | `profiles`, TMDB (classificação), filtros | 8 | B |
| 10 | Listas personalizadas | tabelas novas locais e Supabase, sync, backup, limites | 9 | B |
| 11 | Convidar parente (entrar com código por e-mail) | `auth.rs`, template de e-mail, `config.jsonc`, UI | 10 | B |
| 12 | Apoio voluntário (D-7) | `FUNDING.yml`, Configurações › Sobre | nada | feito no `dev` |
| 13 | Trakt (F-12, F-13) | novo; troca de token pelo Worker (segredo) | apps criados pelo Felipe; deploy do Worker | C (por último) |
| 14 | SIMKL | novo | app criado pelo Felipe | C |
| 15 | Discord "Assistindo" (desktop, opcional) | desktop | app criado pelo Felipe | C |
| 16 | Minha conta no site (estilo Netflix) | `site/`, Worker, app (link e saída dos editores) | lote B | D (depois do B) |

A 16 entrou no meio da rodada: PIN, perfil infantil, trava de add-ons, senha e exclusão de conta
são gerenciados só no site; o app só os aplica. Desenho:
[`specs/2026-12-20-conta-no-site-design.md`](../specs/2026-12-20-conta-no-site-design.md).

Também entraram: **Tutio no navegador** (estudo no commit `f6b3f86`, só no histórico; desenho em
[`specs/2026-12-20-tutio-no-navegador-design.md`](../specs/2026-12-20-tutio-no-navegador-design.md),
com as fases começando depois de juntar os ramos desta rodada) e a decisão de domínios
([ADR 0007](../../adr/0007-the-site-and-the-app-live-on-separate-hosts.md)): `tutio.online` é o
site público, feito para buscadores e respostas de IA; `app.tutio.online` é a conta e o app web,
fora dos índices. O lote D também gera um `llms.txt` no site, com o resumo do produto para os
mecanismos de resposta.

Pontos de atrito entre ramos: os cinco arquivos de `i18n` (cada ramo põe suas chaves num bloco
com prefixo próprio), `keys.rs` e `CHANGELOG.md`. Só o lote B mexe em schema: as migrações locais
e as do Supabase são só de acréscimo, e dois ramos acrescentando ao mesmo tempo colidiriam.

## O que espera pelo Felipe

- **Deploy do Supabase** (lote B): migrações de PIN, perfil infantil e listas; template e
  configuração do código por e-mail. Preparado e testado no stack local; vai ao ar só com o OK
  dele (comandos no topo de `docs/releasing.md`).
- **Integrações** (lote C): criar os apps no Trakt, no SIMKL e no Discord e cadastrar os IDs como
  secrets do CI; o segredo do Trakt fica no Worker de `tutio.online` (deploy manual).
- **Apoio**: confirmar que o perfil do GitHub Sponsors está aprovado e que o usuário do Ko-fi é
  `tutio`.
