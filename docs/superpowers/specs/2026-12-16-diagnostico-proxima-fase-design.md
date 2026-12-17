# Tutio: diagnóstico do projeto e desenho da próxima fase

Data: 2026-12-16 · Status: proposta para revisão do Felipe · Branch: `dev` (a partir de `6b268df`)
Plano da fase 1: [`docs/superpowers/plans/2026-12-16-fase-1-fundacoes.md`](../plans/2026-12-16-fase-1-fundacoes.md)

## 1. Intenção

Depois de duas rodadas de caça a bugs (`docs/bug-hunt-2026-12.md`), o Tutio funciona no Windows e
no Android. Esta rodada olha o projeto inteiro com outra pergunta: **o que precisa mudar para que
as próximas fases (mais gente usando, TVs, talvez Play Store) não fiquem caras nem arriscadas?**

Não é uma terceira caça a bugs. Os bugs que apareceram estão aqui porque mudam prioridades, mas o
foco é estrutura, testes, segurança, operação, desempenho e contexto para quem programa (pessoas
e agentes).

### Metas desta fase
- Nenhuma mudança de lado de cliente perde preferências, progresso ou dados de sync por um erro
  silencioso.
- O CI pega o que hoje só pega quem roda os comandos à mão (i18n, clippy do Android, workflows).
- A cadeia de release e o repositório público ficam endurecidos (actions fixadas, permissões mínimas,
  chave do updater fixada no workflow).
- O servidor de sync aguenta contas grandes sem travar uma tabela para sempre.

### Não-objetivos
- Começar o app de TV. Esta fase só não pode fechar esse caminho.
- Reescrever telas ou mudar o visual.
- Play Store (depende de decisão do Felipe, seção 6).

### Anti-objetivos (seria fracasso mesmo "funcionando")
- Uma mudança que quebre o auto-update de quem já tem o app instalado.
- Um refactor grande sem testes antes, que troque bugs conhecidos por desconhecidos.
- Qualquer custo mensal novo.

## 2. Como o diagnóstico foi feito

1. Todas as verificações do `CLAUDE.md`, rodadas localmente em `6b268df`.
2. Quatro revisões só de leitura em paralelo: (a) `tutio-core`, `tutio-stream`, `tutio-player`,
   `supabase`; (b) `tutio-shell`, `apps/desktop`, `apps/android`, `apps/tv`; (c) `packages/ui`;
   (d) CI, release, scripts, site, docs e contexto.
3. Os achados de severidade alta ou média que mudam a ordem do trabalho foram conferidos de novo
   no código antes de entrar aqui. O que não deu para confirmar está marcado **a verificar**.

### Resultado das verificações (local, Windows)

| Verificação | Resultado |
|---|---|
| `cargo fmt --all --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace` | ok: 92 passam, 3 ignorados (`tests/live_sync.rs`, precisam de backend) |
| `pnpm check` | ok: 239 arquivos, 0 erros, 0 avisos |
| `node --test scripts/` | ok: 20 testes |

Testes por parte: tutio-core 58 (56 + 2 de cliente), tutio-android 19, tutio-stream 7,
tutio-shell 5, tutio-player 3, apps/desktop 0, Kotlin 0, `packages/ui` 0 (só checagem de tipos).

### Tamanho dos arquivos que mais pesam

| Arquivo | Linhas |
|---|---|
| `crates/tutio-core/src/sync.rs` | 2331 |
| `crates/tutio-shell/src/commands.rs` | 2081 |
| `crates/tutio-core/src/store.rs` | 1315 |
| `packages/ui/src/routes/settings/+page.svelte` | 1258 |
| `packages/ui/src/routes/player/+page.svelte` | 1116 |
| `packages/ui/src/routes/detail/[type]/[id]/+page.svelte` | 1098 |
| `apps/android/.../PlayerPlugin.kt` | 730 |

## 3. Visão geral

O projeto está saudável para o tamanho: tudo verde, arquitetura clara (uma UI, um núcleo Rust,
um trait `Player` por plataforma), CSP restrita, todo HTTP saindo pelo Rust, RLS em todas as
tabelas, release automático com verificação de assinatura. Os riscos estão em quatro lugares:

1. **Erros silenciosos que apagam estado**: preferências que voltam ao padrão por um campo
   inválido; linhas órfãs e tabelas que param de subir no servidor de sync.
2. **CI e cadeia de suprimentos**: checagens que o `CLAUDE.md` exige mas o CI não roda; actions de
   terceiros fixadas por tag rodando ao lado de segredos de assinatura.
3. **Falta de testes onde a lógica é mais densa**: a UI não tem nenhum teste; o sync de rede só
   tem testes que exigem backend ao vivo.
4. **Arquivos grandes demais** para revisar ou mudar com segurança, e que são justamente os que a
   TV vai precisar mexer (player, teclas, plataforma).

## 4. Achados por área

Formato: **severidade** · onde · achado → correção · esforço (P/M/G).
✔ = conferido de novo no código para este documento.

### 4.1 Sync, servidor e núcleo (`tutio-core`, `supabase`)

- **alta** ✔ `28bbda0` · `supabase/migrations/20261206000000_tutio_sync.sql:143-154` e
  `20261216000000_ties_purge_signup.sql:25-39` · `tutio_row_cap` é `after insert ... for each row`
  e, a cada linha, apaga tombstones velhos e faz `count(*)` sobre todas as linhas do usuário. Um
  push de 500 linhas numa conta com 20 mil são 500 varreduras. O primeiro sync depois de
  `mark_all_dirty` pode estourar o tempo limite e a tabela nunca mais sobe → trigger `for each
  statement` com `referencing new table`, purga e contagem uma vez por lote · M
- **média** ✔ `28bbda0`, `d9987dd` · `crates/tutio-core/src/store.rs:465-470` · Apagar um perfil apaga localmente os
  filhos (library, progress, watched) e só manda tombstone do perfil. No servidor as linhas filhas
  ficam vivas para sempre: contam no teto de 20 mil e todo aparelho novo baixa e descarta →
  trigger no servidor que marca os filhos como `deleted` quando o perfil é marcado · P
- **média** ✔ `06a1b26` · `progress` e `watched` crescem sem poda; ao passar de 20 mil linhas vivas, o lote
  inteiro é recusado e a tabela para de subir → podar progress terminado que já tem marca de
  visto · P-M
- **média** ✔ `06a1b26` · `sync_once` segura o `Mutex<Store>` durante toda a aplicação do pull, sem
  `prepare_cached`; os comandos da UI ficam esperando → statements em cache, `spawn_blocking` · P-M
- **média** ✔ `06a1b26` · `store.rs:721` `continue_watching` faz `MAX` correlacionado por `meta_id` sem índice
  que o cubra → índice `progress(profile_id, meta_id, updated_at)` · P
- **média** ✔ `1c00498` · `crates/tutio-core/src/addon.rs:171` · Resposta de add-on lida inteira com
  `res.bytes()`, sem teto de tamanho; só o timeout de 8 s limita. Com `panic = "abort"`, uma
  alocação gigante fecha o app → recusar `Content-Length` grande e cortar a leitura em 16 MiB · P
- **média** · Cota de e-mail compartilhada: o teto global é 500 cadastros/dia e a contagem por
  rede usa IPv6 /64, fácil de rodar. Se a cota do Resend acabar, a recuperação de senha de todo
  mundo para também (**a verificar**: a cota grátis atual do Resend) → captcha Turnstile no
  cadastro e na recuperação, teto global ≤ cota de e-mail, IPv6 por /48 · P-M
- **baixa-média** ✔ `1ed163c` · `supabase/config.jsonc:274` · `otp_expiry: 3600` com 6 dígitos vale em
  produção → 10 a 15 min · P
- **média (privacidade)** ✔ `93b405a` · URLs de add-on com chaves de debrid sobem em texto puro para
  `addons.transport_url`; a sessão fica em texto puro em `sync.session` → documentar agora,
  avaliar o cofre do sistema depois · P/G (documentado no README; o cofre fica para "Depois")
- **baixa** ✔ `175828c`, `6080b00` · Divisão proposta de `sync.rs`: `wire` (1-262), `outbox` (265-660), `apply`
  (663-930), `account` (931-1076), `auth` (1080-1374), `rest` (1376-1474), `mod` (1476-1724), com
  os testes indo junto. `store.rs`: `migrations`, `model`, um arquivo por tabela. Cinco blocos
  quase iguais em `apply_*` pedem um enum `Kind` · M
- **baixa** ✔ `912eedf` · Testes que faltam: paginação keyset, cursor, falha parcial do push e os ramos de
  `sync_once` só existem em `live_sync.rs` (`#[ignore]`, nunca rodam no CI). `wiremock` já é
  dependência de dev → testes offline · M
- **baixa (latente)** ✔ `38a78fc` · rustls compila com `ring` e `aws-lc-rs` e ninguém chama
  `install_default`. Hoje o reqwest escolhe o provedor; uma chamada sem provedor vira pânico e
  abort → fixar um provedor · P
- **a verificar** ✔ `93b405a` · o player não define `ytdl=no`; confirmar o padrão do libmpv usado.
  (Agora define `ytdl=no`.)
- **Itens da lista "Left as they are" (todos continuam valendo)**: corrida de open/close de
  torrent (`tutio-stream/src/lib.rs:286-292`, `350-367`, P); motor de torrent desligado depois de
  instalador que falha (`shutdown()` é terminal, M); add-on sincronizado com URL não normalizada
  (normalizar em `apply_addons`, P). ✔ `eeece61` (as duas do torrent), `80564d8` (URL).

### 4.2 Shell, desktop e Android (`tutio-shell`, `apps/*`)

- **alta** ✔ `7be1b97` · `crates/tutio-shell/src/commands.rs:944-955` · `player_prefs` faz
  `serde_json::from_str(..).ok().unwrap_or_default()`. Um campo com tipo inesperado faz **todas**
  as preferências voltarem ao padrão, sem log (volume, legendas, política de torrent, qualidade)
  → ler campo a campo, tolerando o que não entende, e logar o erro · P
- **média** ✔ `e2ba878` · `commands.rs:595-611` · `setting_get`/`setting_set` aceitam qualquer chave: a
  página lê `sync.session` (token de atualização) e grava `sync.url`, `sync.key` e
  `active_profile` sem passar pelas regras de `sync_configure` e `profile_switch`. A UI não usa
  isso e não há `{@html}`, então o risco é baixo hoje → recusar chaves de `is_device_secret` · P
- **média** ✔ `b675bd8` · `apps/desktop/src-tauri/src/updater.rs:60-78` · `take()` tira o update pendente
  antes do download; uma falha de rede não o devolve e "tentar de novo" dá `no_pending_update` →
  devolver ao `Pending` em erro · P
- **média** ✔ `cb172ef`, `4774a94` · `crates/tutio-shell/src/lib.rs:117,148` · Se `AppState::init` falhar (banco
  corrompido, disco cheio), o `expect` aborta e o app fecha sem aviso em toda abertura → diálogo
  nativo com o erro e caminho de recuperação · P-M
- **média** · `PlayerPlugin.kt:452-456` · Cada leva de legendas de add-on recria a source do
  ExoPlayer e rebufferiza no meio do filme → anexar legendas antes do `prepare` · M
- **média** ✔ `681ea09` · `AndroidManifest.xml:10` · `allowBackup="false"` não cobre a transferência entre
  aparelhos no Android 12+; o token de sync pode migrar → `dataExtractionRules` excluindo tudo · P
- **baixa** ✔ `38a78fc` · `file_paths.xml:3` `external-path "."` expõe o armazenamento externo inteiro ao
  FileProvider. O arquivo vem do modelo do Tauri e o `RustWebChromeClient` gerado usa esse
  caminho no seletor de arquivos (`getExternalFilesDir(PICTURES)`) → restringir a esse diretório
  sem quebrar o seletor; conferir num aparelho · P
- **baixa** · Os `build.rs` não definem `AppManifest`, então os ~58 comandos ficam todos
  disponíveis para a janela → allowlist · M
- **baixa** ✔ `cb172ef` · Sync a cada 120 s continua com o app em segundo plano no Android; o ticker do player
  manda eventos a cada 500 ms mesmo pausado · P
- **baixa** ✔ `b4687ee` · Divisão proposta de `commands.rs` em `commands/{addons, browse, app, profiles,
  library, settings, backup, playback/{prefs, play, subtitles, guards}, sync}` usando as divisões
  de seção que já existem; `apply_player_prefs` vira função pura testável · M
- **baixa** · Duplicação: limpeza "parar player + desligar torrent" (desktop `updater.rs:83-89` e
  `lib.rs:164-170`), tipos de update repetidos em desktop e Android, `tauri.conf.json` quase
  iguais · P
- **"Left as they are"**: `profile_update` sem checagem de dono (`commands.rs:432`, P);
  `dubbed_hint` com "french" (`commands.rs:1030`, P); `configChanges` sem
  `fontWeightAdjustment|grammaticalGender` (P). ✔ `cb172ef` (dono e dublagem), `681ea09` (configChanges).
- **a verificar** ✔ `684770a`: alinhamento de 16 KB no APK **arm64** do CI (o x86_64 local está ok) e versão
  do NDK, que hoje é "a mais nova" e não fixa.

### 4.3 Interface (`packages/ui`)

- **alta** ✔ `54ba7ac` · Nenhum teste. Primeiros testes de maior valor são funções puras: `streamKey` (precisa
  bater com o `u32::MAX` do Rust), `episodeOf`, `formatTime`, `artCandidates`, `matchLocale`,
  `errorText`, `t` com placeholders, `buildRows` → vitest · P
- **média** ✔ `a368dcd` · `lib/types.ts`/`lib/api.ts` espelham o Rust à mão, com os nomes dos comandos como
  strings soltas. Já há divergência (`proxyHeaders`, `trailerStreams`, `configurationRequired`) e
  o `mock.ts` não cobre 14 comandos → mapa tipado `{comando: {args, retorno}}` em `invoke`
  primeiro (P); gerar tipos com ts-rs depois (M)
- **média** ✔ `11ddcd7` · `lib/i18n/index.svelte.ts:71` `formatDate` sem `timeZone: "UTC"`: uma data à
  meia-noite UTC aparece um dia antes no Brasil (**a verificar** o formato que o Cinemeta manda) · P
- **média** ✔ `ff8eada` · Sem plural: "(s)" em `en.ts:183,235` e "1 titles" → `Intl.PluralRules` · M
- **média** ✔ `11ddcd7` · `search/+page.svelte:78-82`: sem rede ou com todos os add-ons falhando, a busca diz
  "nada encontrado" (mesma classe de bug corrigida na lista de add-ons) · P
- **média** ✔ `11ddcd7` · `lib/api.ts:58-68` `cached()` nunca remove entradas vencidas; o Explorar cresce sem
  virtualização nem `content-visibility` → LRU com teto, `content-visibility` · P-M
- **média (acessibilidade)** ✔ `ff8eada`, `fca5c43` · Diálogos com `aria-modal` sem prender o foco (`ProfileGate`,
  `Welcome`, `UpdateDialog`); `role="menu"` sem setas nem Esc (`TitleBar:84`); Espaço no player
  bloqueia botões (`player:607`) · P-M
- **baixa** ✔ `11ddcd7` · `settings` começa com prefs `{}`; uma mudança antes de carregar grava por cima de
  tudo · P
- **baixa** ✔ `11ddcd7`, `54ba7ac` · Gêneros crus em inglês no `Hero` e no detalhe; `episodeOf("kitsu:42:5")` vira T42 E5;
  View Transitions ignoram "movimento reduzido" · P
- **Estrutura** (parcial ✔ `fca5c43`: `episodes.ts`, `keys.ts`, store `playerPrefs`; os componentes por seção ficam para depois): `settings` → um componente por seção + `ProfileEditor`; `player` →
  `lib/player/attempts.ts`, `keys.ts`, `TrackMenu`, `UpNext`, `Gestures`; `detail` →
  `EpisodeList`, `SourceList`, `lib/episodes.ts` (a lógica de próximo episódio está duplicada no
  player). Preferências do player carregadas em três lugares → um store `playerPrefs` · G
- **Ok**: bundle pequeno (~22 kB gzip de runtime, idiomas sob demanda, mock fora do build),
  `$effect` limpam o que abrem.

### 4.4 CI, release, site e repositório

- **alta** ✔ `71dd179` · `.github/workflows/ci.yml:86,116` · `scripts/i18n.test.mjs` não roda no CI, embora
  o `CLAUDE.md` exija. `node site/build.mjs` também não → incluir · P
- **alta** ✔ `71dd179` · `ci.yml:142-169` · O job Android só roda `cargo test -p tutio-android`: sem `fmt`,
  sem clippy no app Android nem nos trechos `cfg(target_os = "android")` do shell · P
- **alta** ✔ `989d8db` · Actions de terceiros fixadas por tag (`dorny/paths-filter@v3`,
  `Swatinem/rust-cache@v2`, `pnpm/action-setup@v4`) e `dtolnay/rust-toolchain@stable` (branch)
  rodam nos jobs com `TAURI_SIGNING_PRIVATE_KEY` e o keystore → fixar por SHA,
  `persist-credentials: false` no checkout do release · P
- **média** ✔ `71dd179` · `ci.yml` só limita permissões no job `changes` (linha 29); os outros jobs herdam o
  padrão do repositório (**a verificar** se o padrão é escrita) → `permissions: contents: read` no
  topo · P
- **média** ✔ `d7119f7` · Filtros de caminho do CI não batem com a lista `SHARED` de `release-plan.mjs:29-40`
  (`assets/app-icons/**`, `package.json`, `pnpm-workspace.yaml`): o portão "CI passou" do release
  pode aprovar um app cujo build não rodou → derivar da mesma lista e testar · P
- **média** ✔ `7387ce3`, `1ed163c` · Chave minisign do updater lida do commit (`scripts/desktop-feed.mjs:17`), não fixada
  no workflow como o certificado do APK ("Left as they are", continua valendo) → pubkey no `env`
  de `release.yml` · P
- **média** · Todo push no `dev` assina o APK com a chave de produção: qualquer artefato de dev é
  uma atualização válida sobre o app público → decisão do Felipe (seção 6) · M
- **média** · Sem Dependabot/Renovate, `cargo-deny`, `cargo audit` ou `pnpm audit`. Estado de
  alertas, secret scanning, branch protection e relato privado de vulnerabilidade no GitHub **a
  verificar** pelo Felipe nas configurações · P-M
- **alta (licença)** ✔ `0200760` · O instalador leva o `libmpv` (LGPL, com FFmpeg) sem o texto da licença,
  sem o LICENSE do Tutio e sem avisos das crates MIT/Apache; o APK leva o decodificador ffmpeg do
  Media3 (**a verificar** a licença desse pacote) → `THIRD_PARTY_NOTICES` gerado (`cargo-about`,
  `pnpm licenses`) e exposto em Configurações › Sobre · M
- **média** ✔ `1ed163c` · Sem plano de rollback documentado (o updater nunca faz downgrade: só dá para
  consertar para a frente) → seção "Se uma release sair quebrada" em `docs/releasing.md` · P
- **média** ✔ `684770a` · Medição: `scripts/android-measure.ps1` mede o primeiro quadro, não a home
  interativa (o app já loga `startup stage=home ms=…`); o CI não mede tamanho de APK (meta 25 MB)
  nem de instalador (meta 45 MB) → ler a linha do logcat; trava de tamanho no CI · P
- **baixa** ✔ `d8a6998` · Site: `/download/` e `/download/android/` (com barra final) dão 404 em produção;
  os links que o site usa, sem barra, funcionam → incluir as duas formas em `run_worker_first` · P
- **baixa** ✔ `1ed163c` · Site sem HSTS e com `'unsafe-inline'` em `script-src`; FAQ ainda diz "só Windows" ·
  P
- **Docs fora de sincronia** ✔ `1ed163c`: README diz "for Windows" com badge só de Windows e "~200 MB de RAM"
  (meta ≤150 MB); roadmap mostra o Android como experimental; a spec e o plano do Android estavam
  como rascunho e citam `apps/tutio`, que nunca existiu (corrigido neste commit com uma nota no
  topo) · P
- **Higiene** ✔ `1ed163c`: sem `SECURITY.md`, sem changelog (notas de release não listam mudanças), modelo de
  PR sem `site`/`supabase`/CI · P

### 4.5 Prontidão para TV

- **alta** · `packages/ui/src/lib/platform.ts:2-4` · Qualquer user-agent Android vira `isMobile`;
  uma TV receberia o layout de celular, a barra de baixo e os gestos → modo `isTV` / `html.tv` · P
- **alta** · Não há navegação por foco (D-pad) fora do player, e no player as setas sempre buscam
  ou mudam o volume; sem Enter, `MediaPlayPause` nem as teclas de voltar de Tizen/webOS → camada
  de navegação espacial; `keys.ts` extraído do player é o primeiro passo · G
- **alta (Android TV)** · Manifest sem `LEANBACK_LAUNCHER`, `android:banner` e
  `uses-feature leanback/touchscreen required=false` · P
- **média** · Interface pequena para 10 pés (textos de 13 px, pôsteres de até 186 px) · M
- **média** · `fits_on_disk` exige o arquivo inteiro + 1 GB livre: um TV box de 8-16 GB não toca
  4K por torrent · P
- **média** · Sem MediaSession (teclas de mídia, "tocando agora") · M
- **Tizen/webOS** (sem o núcleo Rust nativo): o `api.ts` já é o ponto de corte, mas o player, as
  configurações e a barra de título importam `@tauri-apps` direto. O núcleo depende de SQLite em C
  e de um `Store` síncrono sem trait; torrent é impossível no navegador → extrair um crate puro
  (tipos, URLs, pontuação do autopick) que compile para wasm, quando chegar a hora · G

### 4.6 Contexto para agentes

- **média** · `CLAUDE.md` mandava usar `actionlint`, que não está instalado nem em `C:\Tools`;
  omitia `verify-minisign.test.mjs`; não dizia que `clippy --workspace` precisa do libmpv baixado
  e da UI compilada; não dizia que site e Supabase têm deploy manual (corrigido neste commit).
- **média** · Pegadinhas que só existiam em notas privadas: APK de debug de ~1 GB, `.so` velho
  em `jniLibs` que incha o APK, `supabase/.temp/*-version` que impede o `supabase start` (movido
  para o repo neste commit).
- **baixa** · `.claude/launch.json` sem rastreio (fica a critério do Felipe versionar).

## 5. Abordagens consideradas para a próxima fase

| | Abordagem | Prós | Contras | Decisão |
|---|---|---|---|---|
| **A** | **Fundações primeiro**: fase 1 curta com os achados de alta severidade e esforço pequeno (erros silenciosos, CI, cadeia de suprimentos, servidor de sync); depois testes e divisão de arquivos; depois TV | Cada passo é pequeno, revisável e reduz risco do seguinte; a divisão de arquivos acontece já com testes por baixo | A TV demora mais a começar | **Escolhida** |
| B | Refatoração grande primeiro (dividir `sync.rs`, `commands.rs` e as três páginas) | Código mais fácil de mexer cedo | Mexe nos arquivos mais densos sem testes de UI nem de sync offline; mistura riscos; não corrige nada que o usuário sente | Descartada |
| C | TV primeiro (modo `isTV`, foco espacial, leanback) | Abre o próximo mercado | Constrói em cima de páginas de 1100 linhas sem testes e de um CI com lacunas; a TV vai precisar de `keys.ts` e `attempts.ts` extraídos de qualquer jeito | Descartada por ora |

**Por que A:** os itens da fase 1 são quase todos de esforço P, tiram riscos que o usuário sente
(preferências zeradas, sync travado) ou que custam caro se acontecerem (ação comprometida
assinando release). A fase 2 dá os testes que tornam a divisão de arquivos segura, e a fase 3
(TV) reaproveita essa divisão.

## 6. Decisões que só o Felipe pode tomar

Até ele responder, o plano segue o padrão indicado em cada uma.

1. **Chave de assinatura dos APKs do `dev`.** Hoje é a de produção. Opções: manter e documentar o
   risco (padrão, custo zero) ou criar uma chave e um `applicationId` de dev (`app.tutio.android.dev`),
   o que deixa os dois apps lado a lado no celular mas exige um segredo novo no GitHub.
2. **Captcha (Cloudflare Turnstile, grátis) no cadastro e na recuperação de senha.** Padrão: fica
   para a fase 2, depois de conferir a cota real de e-mail.
3. **Play Store.** Exige AAB, provavelmente um flavor sem o atualizador próprio, e a troca de
   assinatura quebra a atualização entre o APK avulso e a loja (**a verificar** as regras atuais
   da Play). Padrão: fora do roadmap até ele pedir.
4. **Ordem das TVs.** Padrão: Android TV primeiro (mesmo app, só manifesto e foco), Tizen/webOS
   depois.
   **Resposta do Felipe (2026-12-17): TV não é agora.** A fase 3 fica parada até ele pedir.
5. **Configurações do GitHub** (só ele pode mudar): ruleset na `main` exigindo CI verde,
   Dependabot alerts, secret scanning, push protection, relato privado de vulnerabilidade,
   "Actions podem aprovar PRs" desligado.

## 7. Fases

### Fase 1 — Fundações (plano detalhado pronto)
Erros silenciosos e segurança no cliente, CI completo, cadeia de suprimentos, servidor de sync que
aguenta contas grandes. Plano: `docs/superpowers/plans/2026-12-16-fase-1-fundacoes.md`.

### Fase 2 — Testes e estrutura (plano a escrever quando a fase 1 fechar)
1. Testes offline do sync de rede com `wiremock` (paginação, cursor, falha parcial, ramos de
   `sync_once`).
2. Mapa tipado de comandos em `api.ts`; depois tipos gerados com ts-rs.
3. Dividir `sync.rs`, `store.rs` e `commands.rs` nas costuras da seção 4.
4. Extrair do player `attempts.ts` e `keys.ts`; do detalhe `episodes.ts`; store `playerPrefs`.
5. Fluxo Maestro de fumaça no Android (abrir → home → detalhe → play) e Playwright contra o mock.
6. Poda de progress/watched, `prepare_cached` no sync, índice de `continue_watching`.
7. `THIRD_PARTY_NOTICES` no instalador, no APK e em Configurações › Sobre.
8. Acessibilidade: foco preso nos diálogos, menus com setas e Esc, plural com `Intl.PluralRules`.
9. Docs: README (Android, RAM medida), FAQ do site, `SECURITY.md`, rollback em `releasing.md`.

### Fase 3 — TV (parada: o Felipe disse em 2026-12-17 que TV não é agora)
Modo `isTV`, navegação espacial, escala 10 pés, manifesto leanback e banner, MediaSession, regra
de disco para aparelhos pequenos. Precisa de um documento de design próprio com o Felipe
(decisão 4).

### Depois
Play Store (decisão 3), cofre do sistema para a sessão e chaves de debrid, crate puro para wasm
(Tizen/webOS).

## 8. Decisões tomadas por mim (revisáveis)

- Ordem das fases (abordagem A) e o corte da fase 1: severidade alta ou média **e** esforço P,
  mais o gatilho do servidor (M) porque trava o sync de contas grandes.
- A divisão de arquivos grandes fica para a fase 2, depois dos testes.
- Preferências do player: em vez de falhar inteiras, cada campo inválido cai no padrão sozinho e
  o erro vai para o log.
- `setting_get`/`setting_set` recusam as mesmas chaves que o backup já trata como segredo
  (`is_device_secret`), sem criar lista nova.
- Teto de 16 MiB para respostas de add-on (catálogos grandes do Cinemeta ficam bem abaixo disso).
- O gatilho de teto passa a valer por comando, não por linha; a purga de tombstones velhos roda
  uma vez por lote no mesmo gatilho, sem `pg_cron` (nenhuma extensão nova em produção).
- Neste commit só entram documentos e contexto; nenhuma correção de código.

## 9. Deixado para quem implementar

- Nomes internos de funções e testes além dos fixados no plano.
- Como dividir cada página em componentes, dentro das costuras propostas.
