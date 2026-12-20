# Fase 5: arquitetura e limites — plano de implementação

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Estado (2026-12-20):** feito por mim no `dev`, na mesma sessão, a pedido do Felipe (rodada
> inteira e push, sem PR). Commits: 1 `fba0817`, 2 `3cb14ed`, 3 `812957b` (revertido em `76d0529`: mudava a escolha
> de arquivo do torrent; ver spec §4.2), 4 `6b628dc`,
> 5 `8cc5784`, 6 `a880334`, 7 `a088fa0`, 8 o commit de documentação. Desvios do plano, pela
> orientação do Felipe no meio da rodada (skills como referência, sem abstração nova sem
> necessidade): a Tarefa 5 deixou motor e sessão no `lib.rs`; a Tarefa 7 não criou o mapa tipado de
> eventos. `UPDATE_FEED` ficou no app Android. `live_sync` rodou (10/10) contra o backend local.

**Goal:** Um dono por regra e por chave de configuração, grafo de dependências sem ciclos e
conferido por teste, e o motor de torrent em módulos, sem mudar o que o app faz.

**Architecture:** Refatorações pequenas, cada uma coberta pelos testes de hoje. Um módulo
`tutio_core::keys` passa a ser o dono das chaves de `settings`; um módulo `tutio_core::clock`, do
relógio; o shell deixa de ter estado que depende de comandos; um teste Node confere as arestas
entre crates e as partes iguais dos dois `tauri.conf.json`.

**Tech Stack:** Rust (tutio-core, tutio-shell, tutio-stream), Svelte 5 + vitest, `node --test`,
GitHub Actions (filtros de caminho).

**Spec:** [`docs/superpowers/specs/2026-12-20-arquitetura-limites-design.md`](../specs/2026-12-20-arquitetura-limites-design.md)

## Global Constraints

- Nenhuma mudança de comportamento.
- O sync manda e aceita exatamente as mesmas linhas: SQL com o mesmo significado, chaves com o
  mesmo texto. `cargo test -p tutio-core` (inclui `tests/sync_offline.rs`) verde; o
  `live_sync -- --ignored` roda se o Docker subir o backend local, e o commit diz se rodou.
- `autopick` continua sem IO e sem relógio; se for tocado, `autopick_eval` verde e `v1.rs`
  intocado.
- Código, comentários e mensagens de commit em inglês; trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Trabalho no `dev`; só `git push`.
- Antes de cada commit: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, `cargo test --workspace`; com UI tocada, `pnpm check` e `pnpm test:ui`; com scripts
  ou workflow tocados, `node --test "scripts/*.test.mjs"` e `actionlint`.

## Review Focus

- Um aparelho já sincronizado que atualiza: as chaves `account.*`, `sync.cursor.*`,
  `sync.joined.*`, `sync.pending_addons.*` têm o mesmo texto de antes → teste de igualdade de
  texto em `keys` (Tarefa 1).
- Sair da conta apaga exatamente o que apagava (`subs.choice.*`, `active_profile`, cursores) →
  o teste existente de `forget_account` continua verde sem edição (Tarefa 1).
- Um progresso exatamente em 92% conta como **Terminado** no SQL e no Rust → teste de fronteira
  em `progress.rs` (Tarefa 2).
- Pacote de temporada com `kitsu:ID:S:E` ou temporada por ano continua achando o episódio pelo
  nome do arquivo → a Tarefa 3 quebrava isso e foi revertida.
- Código só de Android que cita os módulos movidos → `cargo clippy -p tutio-android` e o grep da
  Tarefa 4.

---

### Task 1: `tutio_core::keys` é dono das chaves de configuração

**Files:**
- Create: `crates/tutio-core/src/keys.rs`
- Modify: `crates/tutio-core/src/lib.rs`, `store/mod.rs:29-31`, `store/settings.rs:21`,
  `sync/wire.rs:109-112`, `sync/mod.rs:110-117,179,237,322`, `sync/outbox.rs:320`,
  `sync/account.rs:25,60-62`, `sync/apply.rs:7`
- Modify (shell): `state.rs:60,134-176`, `commands/addons.rs:180`, `commands/backup.rs:335-339`,
  `commands/playback/subtitles.rs:22-24`, `commands/playback/prefs.rs:76,110`, e os demais
  `setting("…")` do shell

**Interfaces:**
- Produces: `pub mod keys` com `ACCOUNT_PREFIX = "account."`, `OWNER = "account.owner"`,
  `ADDONS_LOCKED = "account.addons_locked"`, `ACTIVE_PROFILE = "active_profile"`,
  `SYNC_PREFIX = "sync."`, `SYNC_SESSION`, `SYNC_URL`, `SYNC_KEY`, `SUBS_CHOICE_PREFIX =
  "subs.choice."`, `PLAYER`, `LANGUAGE`; `fn cursor(user, table) -> String`,
  `fn joined(user) -> String`, `fn pending_addons(user) -> String`, `fn subs_choice(profile: i64)
  -> String`, `fn is_account(key) -> bool`, `fn is_device_secret(key) -> bool`.
  `sync::{ACCOUNT_PREFIX, OWNER_KEY}` e `store::is_device_secret` continuam exportados (reexport)
  para não quebrar quem usa.

- [ ] **Step 1:** teste `keys::tests::texts_stay_what_devices_already_store` com os textos acima e
  `cursor("u","library") == "sync.cursor.u.library"`, `joined("u") == "sync.joined.u"`,
  `pending_addons("u") == "sync.pending_addons.u"`, `subs_choice(3) == "subs.choice.3"`.
- [ ] **Step 2:** criar `keys.rs`; `store`, `sync` e o shell passam a importar dele; o SQL de
  `outbox.rs:320`, `account.rs:25` e `account.rs:60-62` recebe os prefixos como parâmetro
  (`LIKE ?1 || '%'`). `store` deixa de citar `crate::sync`.
- [ ] **Step 3:** `crate::clock` (novo, `crates/tutio-core/src/clock.rs`) recebe `now() -> i64`
  (hoje repetido em `store/mod.rs:50` e `sync/mod.rs:36`), `iso8601_secs` (de `import.rs:474`,
  que o reexporta) e `iso_from_secs` (de `sync/rest.rs:15`), com os testes deles; `sync` deixa de
  citar `crate::import`.
- [ ] **Step 4:** `cargo test -p tutio-core` e `cargo test -p tutio-shell` verdes, sem editar
  testes de comportamento.
- [ ] **Step 5:** commit `Core: one owner for setting keys and the clock; no store-sync cycle`.

### Task 2: limiar de Terminado num lugar só

**Files:** Modify `crates/tutio-core/src/store/model.rs:55`, `store/progress.rs:44-205`.

**Interfaces:** Produces `pub const FINISHED_AT: f64 = 0.92` em `store::model`, usada por
`Progress::finished` e ligada aos seis SQL como parâmetro nomeado.

- [ ] **Step 1:** teste `progress::tests::exactly_the_threshold_counts_as_finished`: posição
  92/100 → some de "continuar assistindo" e ganha visto; 91,9/100 → fica.
- [ ] **Step 2:** trocar os literais; rodar `cargo test -p tutio-core`.
- [ ] **Step 3:** commit `Core: the finished threshold is one constant`.

### Task 3: um leitor de temporada e episódio (revertida)

**Files:** Modify `crates/tutio-shell/src/commands/playback/play.rs:99,312-342`.

**Interfaces:** Consumes `tutio_core::autopick::episode_of(&str) -> Option<(u32, u32)>`.

- [ ] **Step 1:** o teste `reads_season_and_episode_from_the_video_id` passa a esperar
  `kitsu:1376:12 → None` e chama a função do núcleo.
- [ ] **Step 2:** apagar `season_episode`; `FileHint.episode` vem de `episode_of`.
- [ ] **Step 3:** commit `Shell: read episodes with the core's parser`.

### Task 4: o estado do shell não depende de comandos

**Files:**
- Create: `crates/tutio-shell/src/tmdb_gate.rs` (`Breaker`, `PARALLEL`, com os testes do
  disjuntor), `crates/tutio-shell/src/sources_cache.rs` (`SourceCache`, com seus testes)
- Modify: `state.rs`, `lib.rs`, `commands/localize.rs`, `commands/sources.rs`

- [ ] **Step 1:** mover os tipos e testes sem mudar corpo; comandos importam dos módulos novos.
- [ ] **Step 2:** `grep -n "crate::commands" crates/tutio-shell/src/state.rs` vazio.
- [ ] **Step 3:** clippy do workspace e `cargo clippy -p tutio-android --target
  aarch64-linux-android` (PowerShell, `env.ps1`) verdes; commit
  `Shell: app state no longer reaches into commands`.

### Task 5: `tutio-stream` em módulos

**Files:** Create `crates/tutio-stream/src/{source,storage,select,server}.rs`;
Modify `lib.rs` (fica com o motor e a sessão do librqbit, que dividem estado privado).

**Interfaces:** API pública inalterada: `StreamEngine`, `TorrentSource`, `FileHint`,
`OpenedStream`, `clear_cache`. Itens internos usados entre módulos viram `pub(crate)`.

- [ ] **Step 1:** mover cada bloco com seus testes; nenhum corpo muda.
- [ ] **Step 2:** `cargo test -p tutio-stream` com os mesmos 22 testes;
  `cargo build -p tutio-stream --examples`.
- [ ] **Step 3:** commit `Stream: split the engine into modules`.

### Task 6: limites conferidos por teste e filtro do CI

**Files:** Create `scripts/architecture.test.mjs`; Modify `.github/workflows/ci.yml` (filtro `ui`).

- [ ] **Step 1:** testes:
  `crates_depend_only_along_allowed_edges` (core sem `tauri` e sem `tutio-*`; stream e player sem
  `tutio-*`; shell sem `tutio-player`; apps só nos crates previstos),
  `app_state_does_not_use_commands` (`state.rs`, `lib.rs`, `tmdb_gate.rs`, `sources_cache.rs`),
  `core_modules_without_cycles` (`store/**` não cita `crate::sync` nem `crate::import`),
  `both_apps_share_build_and_csp` (blocos `build` e `app.security.csp` iguais),
  `ui_filter_covers_command_lists` (o filtro `ui` cobre `crates/tutio-shell/src/lib.rs` e
  `apps/*/src-tauri/src/lib.rs`).
- [ ] **Step 2:** rodar e ver o último falhar; incluir os caminhos no filtro `ui`.
- [ ] **Step 3:** `node --test "scripts/*.test.mjs"` e `actionlint` verdes; commit
  `Scripts: check crate edges, shared app config and the ui filter`.

### Task 7: UI, um dono para temporadas e eventos tipados

**Files:** Modify `packages/ui/src/routes/detail/[type]/[id]/+page.svelte:71-73`,
`crates/tutio-shell/src/commands/sync.rs:131`.

**Interfaces:** nenhuma nova (o mapa tipado de eventos saiu do plano: nenhuma tela lê o conteúdo).

- [ ] **Step 1:** detalhe usa `seasonList(meta.videos)`.
- [ ] **Step 2:** `sync-changed` sai sem conteúdo nos dois pontos.
- [ ] **Step 3:** `pnpm check` 0 erros, `pnpm test:ui`, clippy; commit
  `UI: one season order; sync-changed has one shape`.

### Task 8: documentação e decisões

**Files:** Create `docs/architecture.md`, `docs/adr/0004-rules-live-in-the-core-the-shell-adapts.md`;
Modify `docs/adr/0003-…md` (opção considerada: log de eventos), `CONTRIBUTING.md`,
`CONTRIBUTING.pt-BR.md`, `CLAUDE.md` ("Current plan" e mapa), a spec (✔ com commits).

- [ ] **Step 1:** escrever; conferir links relativos.
- [ ] **Step 2:** commit `Docs: architecture map, boundaries and the phase 5 round`.
- [ ] **Step 3:** `gitleaks git --redact .`, depois `git push` no `dev`.
