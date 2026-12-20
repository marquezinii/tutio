# Tutio: arquitetura e limites do sistema

Data: 2026-12-20 · Status: feito por mim no `dev` (o Felipe pediu a rodada inteira; no meio dela,
pediu que as skills fossem só referência: nada de camada, serviço ou padrão novo sem necessidade
concreta, mudanças pequenas, comportamento preservado e testado) ·
Plano: [`docs/superpowers/plans/2026-12-20-fase-5-arquitetura-limites.md`](../plans/2026-12-20-fase-5-arquitetura-limites.md) ·
Mapa vivo (em inglês, para quem programa): [`docs/architecture.md`](../../architecture.md)

## 1. Intenção

As rodadas anteriores olharam bugs (`docs/bug-hunt-2026-12.md`), fundações e testes (fases 1 e 2),
produto (fase 4) e regras de negócio (`docs/product/jornadas-regras-estados.md`). Esta olha a
**forma** do sistema: quais são as partes, quem pode depender de quem, onde mora cada regra e o que
atravessa cada fronteira. A pergunta é: **o que faz uma mudança comum tocar mais lugares do que
deveria, e o que impede que isso piore sem ninguém perceber?**

### Metas
- Cada regra de negócio tem um dono só. Hoje há uma regra com o mesmo número em sete lugares (o
  limiar de Terminado) e chaves de configuração definidas em três crates.
- As dependências entre partes formam um grafo sem ciclos, escrito num lugar só e conferido por
  teste, não por boa vontade.
- Os arquivos grandes que ainda não têm costura (o motor de torrent, 1877 linhas num arquivo só)
  ganham módulos com uma responsabilidade cada, sem mudar comportamento.
- Quem chega (pessoa ou agente) acha em uma página o mapa das partes, as regras de dependência e o
  teste que guarda cada uma.

### Não-objetivos
- Mudar o que o app faz. Toda mudança de código desta fase é refatoração com os testes de hoje
  passando e nenhuma diferença visível (uma tentativa que mudava a escolha de arquivo de torrent
  foi revertida, §4.2).
- Microsserviços, filas, event sourcing ou ferramenta de build de monorepo. A §5 explica por quê.
- TV, Play Store, cofre do sistema: continuam como estão no roadmap.

### Anti-objetivos (seria fracasso mesmo "funcionando")
- Qualquer mudança que quebre o auto-update de quem já tem o app instalado.
- Mexer no sync de forma que um aparelho já sincronizado mande ou aceite linhas diferentes.
- Uma camada de abstração (traits de repositório, "use cases") que só repasse chamadas: mais
  arquivos para ler, nenhum teste a mais.

## 2. Como foi feito

1. Três levantamentos só de leitura em paralelo: (a) `tutio-shell` e os dois apps Rust; (b)
   `tutio-core` e `supabase/`; (c) `packages/ui`, `tutio-stream` e o ferramental do monorepo.
2. As skills pedidas pelo Felipe foram usadas como lentes, não como receita: arquitetura limpa e
   hexagonal (quem depende de quem, onde ficam as portas), DDD (contextos e linguagem, já
   registrada no `GLOSSARY.md`), microsserviços (fronteiras de processo e comunicação), monorepo
   (pnpm workspaces, Turborepo/Nx), CQRS, event store e projeções (o modelo do sync) e diagramas
   Mermaid. O que cada lente concluiu está na §5.
3. Achados de severidade média ou alta foram conferidos de novo no código antes de entrar aqui.
4. Verificação de base em `ffc70d7`: `cargo clippy --workspace --all-targets -- -D warnings` ok.
5. Cada tarefa fechou com `cargo fmt --check`, clippy do workspace com `-D warnings`, os testes
   do crate tocado e, na UI, `pnpm check` (0 erros) e `pnpm test:ui` (206). No fim, a bateria
   inteira do `CLAUDE.md` (372 testes Rust, 206 de UI, 20 fluxos e2e, 107 de scripts) e o
   `live_sync -- --ignored` contra `pnpm supabase start` (10 de 10). O clippy
   cruzado do Android (`--target aarch64-linux-android`) não roda nesta máquina (o `aws-lc-sys`
   não compila sem o ambiente do `tauri android build`); o código só de Android não foi tocado e
   o CI roda esse clippy.
6. Uma revisão final achou três problemas, corrigidos antes do push: o ADR ganhou o número 0004
   (era 0005, pulando um); o job `tooling` do CI, que roda o teste de limites, não rodava quando os
   arquivos que ele guarda mudavam (agora roda, e um teste confere); e a troca do leitor de
   episódio mudava comportamento (revertida, §4.2).

Os diagramas usam só `flowchart` e `sequenceDiagram`, que o GitHub desenha. Não havia `mmdc` em
`C:\Tools` para validá-los localmente; a sintaxe foi mantida no subconjunto mais simples.

## 3. O sistema hoje

### 3.1 Processos e fronteiras (mapa de contexto)

Não há serviços nossos rodando em servidor além do Worker do site e do Supabase. As fronteiras
reais são **processos e IPC**:

```mermaid
flowchart LR
    subgraph device["Aparelho (um processo do app)"]
        ui["WebView<br/>packages/ui (Svelte)"]
        shell["tutio-shell<br/>comandos Tauri, AppState"]
        core["tutio-core<br/>add-ons, biblioteca, sync, SQLite"]
        stream["tutio-stream<br/>librqbit + HTTP 127.0.0.1"]
        player["tutio-player (libmpv, Windows)<br/>ou plugin Kotlin Media3 (Android)"]
        ui -- "invoke / eventos" --> shell
        shell --> core
        shell --> stream
        shell -- "trait Player" --> player
        player -- "HTTP Range + token" --> stream
    end
    core -- "HTTPS (protocolo Stremio)" --> addons["Add-ons de terceiros"]
    core -- "HTTPS" --> tmdb["TMDB"]
    core -- "HTTPS (GoTrue + PostgREST)" --> supa["Supabase<br/>Postgres + RLS + gatilhos<br/>edge function tutio-signup"]
    shell -- "HTTPS (feed assinado)" --> site["tutio.online (Worker)<br/>e GitHub Releases"]
    stream -- "BitTorrent" --> peers["Pares"]
```

Relações entre contextos (vocabulário de DDD):

| De → para | Tipo de relação | Onde está o contrato |
|---|---|---|
| UI → shell | Cliente/fornecedor, contrato publicado | `packages/ui/src/lib/commands.ts` (mapa tipado) + `commands.test.ts` (nomes iguais nos dois lados) |
| shell → apps | Plugin (porta e adaptador) | `Platform`, `Player`, `update::Updater` em `crates/tutio-shell` |
| core → add-ons | Camada anticorrupção | `addon.rs` normaliza manifestos e URLs; `types.rs` é o modelo do protocolo |
| core → Supabase | Núcleo compartilhado (regras repetidas nos dois lados) | `sync/wire.rs` ↔ `supabase/migrations` (limites, desempate, cascata) |
| core → TMDB | Conformista com disjuntor | `tmdb.rs`; o disjuntor está no shell (§4.3) |
| app → feed de update | Contrato assinado (minisign, SHA-256 do APK) | `scripts/*-feed.mjs`, `docs/releasing.md` |

### 3.2 Crates e pacotes

```mermaid
flowchart TB
    desktop["apps/desktop"] --> shell["tutio-shell"]
    desktop --> player["tutio-player"]
    android["apps/android"] --> shell
    shell --> core["tutio-core"]
    shell --> stream["tutio-stream"]
    ui["packages/ui"] -. "build embutido (frontendDist)" .-> desktop
    ui -. "build embutido (frontendDist)" .-> android
```

O grafo de crates é limpo: `tutio-core` não conhece Tauri nem os outros crates, e `tutio-stream`
e `tutio-player` não conhecem ninguém. Nada conferia isso até esta fase (§4.6).

### 3.3 Dentro do `tutio-core`

```mermaid
flowchart LR
    subgraph antes["Antes (ffc70d7)"]
        s1["store"] -- "ACCOUNT_PREFIX" --> y1["sync"]
        y1 -- "SQL em impl Store" --> s1
        y1 -- "iso8601_secs" --> i1["import"]
        i1 --> s1
        s1 -- "History, LinkStat" --> a1["autopick"]
    end
    subgraph depois["Depois (fase 5)"]
        k2["keys"]
        c2["clock"]
        s2["store"] --> k2
        y2["sync"] --> s2
        y2 --> k2
        y2 --> c2
        i2["import"] --> s2
        i2 --> c2
        s2 --> a2["autopick"]
    end
```

## 4. Achados por área

Formato: **severidade** · onde · achado → correção · esforço (P/M/G).
✔ = feito nesta fase, com o commit.

### 4.1 Dono de cada chave de configuração

- **média** ✔ `fba0817` · `tutio-core/src/store/settings.rs:21`, `store/mod.rs:29-31`, `sync/wire.rs:109-112`,
  `sync/outbox.rs:320`, `sync/account.rs:25,61-62`, `tutio-shell/src/state.rs:60`,
  `commands/playback/subtitles.rs:22-24` · As chaves da tabela `settings` têm três donos. `store`
  importa `ACCOUNT_PREFIX` de `sync` (ciclo `store ↔ sync`); `is_device_secret` sabe que `sync.`
  é segredo; `'account.%'` aparece como literal em SQL duas vezes; `sync::account` apaga
  `subs.choice.%` e `active_profile`, chaves que só o shell define; `ADDONS_LOCKED` mora no shell.
  Uma chave renomeada num lugar deixa de ser apagada, sincronizada ou protegida no outro, sem
  erro de compilação → módulo `tutio_core::keys` dono de todas as chaves e prefixos; `store`,
  `sync` e o shell importam de lá; o SQL recebe o prefixo como parâmetro. No mesmo commit,
  `tutio_core::clock` junta o `now()` repetido e os formatos de data, e o `sync` deixa de usar o
  `import`. A chave `update.feed` fica no app Android, único que a lê. `live_sync` rodou contra o
  backend local (§2) · P

### 4.2 Uma regra, um lugar

- **registrado (feito e revertido: `812957b`, `76d0529`)** ·
  `tutio-shell/src/commands/playback/play.rs:312-318` vs `tutio-core/src/autopick/mod.rs:319-327` ·
  Dois leitores de temporada/episódio, que parecem a mesma regra e não são. O do núcleo responde
  "qual é a estrutura de temporadas desta série" (ids Kitsu sem temporada, temporada até 100). O do
  shell responde "que padrão procurar no nome dos arquivos de um pacote de torrent": pega as duas
  últimas partes do id, e com isso acha `S01E05` para `kitsu:44:1:5` e temporadas por ano. Trocar
  um pelo outro tirou a dica nesses casos (mudança de comportamento), e a troca foi revertida. Fica
  como está; um nome mais claro para o do shell, quando ele for mexido · P
- **baixa** ✔ `3cb14ed` · `progress.rs:44,65,67,131,197,205` e `model.rs:55` · O limiar de **Terminado**
  (0,92) está como literal em seis SQL e uma função → uma constante `FINISHED_AT`, ligada ao SQL
  como parâmetro · P
- **baixa** ✔ `a088fa0` · `routes/detail/[type]/[id]/+page.svelte:71-73` · Lista de temporadas refeita com
  sentinela 999, enquanto `lib/episodes.ts:seasonList` usa `MAX_SAFE_INTEGER` (uma série com
  temporada 1000+ ou negativa ficava em outra ordem no detalhe e no player) → usar `seasonList` · P
- **baixa** ✔ `a088fa0` · `commands/sync.rs:131` e `:411` · O evento `sync-changed` sai com um
  relatório num lugar e vazio no outro; nenhuma tela lê o conteúdo → sempre vazio. Um mapa tipado
  de eventos chegou a ser planejado e saiu: sem conteúdo para tipar, seria abstração sem uso · P
- **registrado para depois** · três tabelas de idioma (`subtitles.rs:base_lang`,
  `autopick::language_group`, `prefs.rs:default_langs`) e a regra de senha `< 8` escrita duas vezes
  em `commands/sync.rs:225,326` (ver §7).

### 4.3 Direção das dependências dentro do shell

- **média** ✔ `6b628dc` · `tutio-shell/src/state.rs:49,54,197` · `AppState`, que todos os comandos usam,
  importa tipos de dentro de `commands` (`localize::Breaker`, `localize::PARALLEL`,
  `sources::SourceCache`). A camada de baixo conhece a de cima: mexer num comando pode quebrar o
  estado do app → `Breaker` e `PARALLEL` vão para um módulo `tmdb_gate` do shell; `SourceCache`
  vai para um módulo `sources_cache` do shell (usa `Instant` e é cache de aparelho: não entra no
  `autopick`, que é puro); `state.rs` e `lib.rs` deixam de citar `crate::commands`, e um teste
  confere · P
- **média (registrado)** · `state.rs:13-55` · `AppState` tem 21 campos públicos com sete
  responsabilidades (dados, perfil ativo, motor de torrent, player, sync, TMDB, cache de fontes)
  e regras de negócio dentro (trava da família, perfil principal, add-ons padrão). Dividir em
  `Playback`, `SyncState` e `Localizer` toca todos os comandos → §7.

### 4.4 Regras de negócio nos comandos Tauri

O levantamento achou ~900 linhas de regra dentro de `crates/tutio-shell/src/commands`, a maior
parte sem teste porque depende de `tauri::State`. As maiores: `backup::merge_people` (95, com
teste), `playback::subtitles::addon_subtitles` (130, sem), `playback::prefs::apply_player_prefs`
(120, sem), `localize` (disjuntor, chaves de cache, ~90), `sync::run_sync` e `sync_sign_out` (~130,
sem). Também chamam helpers uns dos outros (`backup → addons`, `sync → backup`,
`sources → playback::prefs`), sinal de serviços que faltam.

- **média (registrado)** → regra pura vai para o `tutio-core` (ou para uma função pura no shell
  quando é tradução para o mpv), e o comando fica com: ler argumentos, chamar, responder. Feito
  aos poucos, junto com a próxima mudança de comportamento em cada área (§7). Esta fase faz só a
  trava da família (§4.1 leva `ADDONS_LOCKED` ao núcleo).

### 4.5 Motor de torrent num arquivo só

- **média** ✔ `8cc5784` · `crates/tutio-stream/src/lib.rs` (1877 linhas, 22 testes) · Fonte
  (magnet), ciclo do motor, sessão do librqbit, armazenamento seguro, escolha de arquivo e servidor
  HTTP no mesmo arquivo. Quem conserta a escolha de arquivo de um pacote lê o servidor de Range
  junto → módulos `source`, `storage`, `select` e `server`, cada um com seus testes; o motor e a
  sessão ficam no `lib.rs` (dividem estado privado, e separá-los pediria abrir esse estado). A API
  pública (`StreamEngine`, `TorrentSource`, `FileHint`, `OpenedStream`, `clear_cache`) não muda;
  conferido que só os `use` mudaram, nenhum corpo · M

### 4.6 Limites conferidos por teste

- **média** ✔ `a880334` · Nada impede que `tutio-core` ganhe uma dependência de Tauri, que `tutio-stream`
  passe a depender do núcleo, ou que o shell dependa do player do Windows. Os dois
  `tauri.conf.json` repetem o bloco `build` e a CSP de sete diretivas, e nada confere que ficam
  iguais → `scripts/architecture.test.mjs` (roda com `node --test "scripts/*.test.mjs"`, já no CI):
  arestas permitidas entre crates, `state.rs`/`lib.rs` sem `crate::commands`, `build` e CSP iguais
  nos dois apps · P

### 4.7 Monorepo e CI

- **média** ✔ `a880334` · `.github/workflows/ci.yml:90-96` · O filtro `ui` não inclui os arquivos Rust que o
  `commands.test.ts` lê (`generate_handler!` do shell e dos apps). Um comando novo só no Rust pula
  a conferência de nomes até chegar na `main` → incluir `crates/tutio-shell/src/lib.rs` e
  `apps/*/src-tauri/src/lib.rs` no filtro `ui` · P
- **baixa (registrado)** · Os apps não declaram `@tutio/ui` no `package.json`; chegam à UI por
  `beforeBuildCommand` e `frontendDist`. Funciona porque o Tauri chama o build certo; declarar
  mudaria o lockfile e as regras de release sem ganho hoje → fica documentado em
  `docs/architecture.md`.
- **baixa (registrado)** · O parser de `generate_handler!` existe quatro vezes (dois `build.rs`,
  `scripts/commands.test.mjs`, `lib/commands.test.ts`) · §7.

### 4.8 Atualizador: código repetido entre os apps

- **média (registrado)** · `apps/desktop/src-tauri/src/download.rs:44-186` vs
  `apps/android/src-tauri/src/update.rs:94-120,324-480` · Download retomável com Range,
  `NoSpace`, `content_range`, contagem de downloads recusados, folga de disco (128 MB vs 32 MB) e o
  portão "assistindo / rede medida" quase iguais nos dois apps → um módulo compartilhado em
  `tutio-shell::update`. **Não entra nesta fase**: o anti-objetivo número um é nunca quebrar o
  auto-update, e o Android não dá para testar ponta a ponta aqui (§7).

### 4.9 Núcleo: sync tabela por tabela

- **média (registrado)** · `sync/apply.rs:136-264`, `sync/outbox.rs:82-424`, `sync/mod.rs:70-72,
  326-426`, `sync/account.rs:12-27,103-107`, `store/mod.rs:68-111` · Cada tabela sincronizada é
  conhecida em oito lugares, com o tipo como texto (`"library"`); `apply_library`, `apply_progress`
  e `apply_watched` têm o mesmo esqueleto → um descritor por tabela (`enum Kind` com chave, coluna
  de data e ordem de paginação). Fica para depois (§7): o sync é o ponto mais sensível do app e a
  mudança pede uma rodada do `live_sync` com o backend local.
- **baixa (registrado)** · `sync` escreve SQL direto em `impl Store` espalhado por quatro arquivos;
  `Store` é um tipo concreto sem trait. Está certo para hoje (ADR 0004): o sync precisa de
  transações que atravessam tabelas, e um trait só repetiria os métodos.

## 5. O que cada lente concluiu

**Arquitetura limpa / hexagonal.** O desenho já é de portas e adaptadores onde vale a pena: a UI
fala com um contrato (`commands.ts`), cada app pluga player e atualizador por trait (`Player`,
`Updater`, `Platform`), e o núcleo não conhece Tauri. Onde a regra ainda não respeita as camadas
é dentro do shell (§4.3, §4.4). Não vale criar trait para o `Store` nem "casos de uso" que só
repassam: há um banco só (SQLite), e os testes do núcleo já rodam com o banco em memória, sem
Docker. Decisão registrada no ADR 0004.

**DDD.** Os contextos são os do `GLOSSARY.md`: Família (perfis, conta, trava), Add-ons e o que dão
(catálogos, títulos, fontes, legendas), Reprodução (modo automático, troca de fonte, histórico das
fontes), Histórico (progresso, visto, biblioteca, continuar assistindo) e Movimento de dados (sync,
importação, backup, atualização). O glossário continua só com vocabulário de quem usa: nenhum
termo técnico desta fase entra nele. A camada anticorrupção do protocolo Stremio (`addon.rs`,
`types.rs`) está bem posta; o vazamento é a URL de add-on com chave pessoal, já registrado.

**Microsserviços.** Não há o que separar em serviços: é um app local-first de um processo, e o
custo fixo tem de ser zero (N-8). As fronteiras que importam são de processo (§3.1) e cada uma tem
o padrão de resiliência certo: tempo limite e teto de 16 MiB nos add-ons, disjuntor no TMDB,
sync que tenta de novo no ciclo seguinte sem perder o que não subiu, feed com espelho (site e GitHub) no atualizador, porta aleatória e
token no servidor de torrent. Nada novo a criar; o mapa fica em `docs/architecture.md`.

**CQRS, event store e projeções.** O sync manda **estado de linha** com `dirty` e lápides, não
eventos, e decide conflito pela linha mais nova (ADR 0003). "Continuar assistindo" é uma projeção
calculada na leitura (uma consulta sobre `progress` e `watched`), sem tabela própria. Um log de
eventos daria histórico e replay que ninguém usa, cresceria sem fim numa conta grátis de 500 MB e
pediria versionamento de evento entre apps de versões diferentes. A conclusão entra em "Opções
consideradas" do ADR 0003, sem ADR novo. O que o sync já tem dos padrões: cursor persistido por
tabela (checkpoint), aplicação idempotente (upsert que não grava se nada mudou), compare-and-set
ao limpar `dirty`.

**Monorepo.** pnpm workspaces + `cargo` workspace + filtros de caminho no CI bastam para dois apps,
uma UI e quatro crates. Turborepo ou Nx trariam uma ferramenta a mais para fixar versão, cache que
o CI já tem (`rust-cache`, store do pnpm) e mais uma lista de caminhos para manter igual ao
`SHARED`. Os furos reais são os da §4.7.

## 6. Abordagens consideradas

| | Abordagem | Prós | Contras | Decisão |
|---|---|---|---|---|
| **A** | **Limites primeiro**: um dono por regra e por chave, ciclo do núcleo desfeito, dependências conferidas por teste, motor de torrent em módulos; o que é grande e arriscado fica registrado com o porquê | Cada tarefa é pequena e reversível, nenhuma muda o que o sync manda, e o teste de limites impede regressão | `AppState`, comandos gordos e o descritor do sync continuam como estão | **Escolhida** |
| B | Reforma do shell: dividir `AppState`, levar toda regra dos comandos para o núcleo | Resolve §4.3 e §4.4 de uma vez | Toca os 65 comandos, sem testes nos que mais mudam; risco alto para pouco ganho visível | Descartada por ora |
| C | Camadas formais (traits de repositório, casos de uso, crate de domínio puro para wasm) | Prepara Tizen/webOS | Abstração sem segundo adaptador; TV está parada | Descartada até a fase de TV |

## 7. Depois (registrado, com o motivo)

- **Descritor de tabela do sync** (`enum Kind`, §4.9): alto valor, mas o sync é o ponto mais
  sensível e a mudança pede `live_sync` com o backend local.
- **Download compartilhado do atualizador** (§4.8): nunca quebrar o auto-update vem antes; o
  Android precisa de teste num aparelho.
- **Dividir `AppState`** em `Playback`, `SyncState` e `Localizer` (§4.3): toca todos os comandos.
- **Tirar a regra dos comandos** (§4.4): ranking de legendas, `merge_people`, `apply_player_prefs`
  como função pura, `run_sync`/`sync_sign_out`. Junto com a próxima mudança em cada área.
- **Uma tabela de idiomas e uma regra de senha** (§4.2).
- **Um só leitor de `generate_handler!`** (§4.7).
- **Trait para o `Store`, `Error` sem reqwest/rusqlite, crate puro para wasm**: fase de TV.

## 8. Decisões tomadas por mim (revisáveis)

- A rodada segue sem parada para aprovação do plano: o Felipe pediu a rodada inteira e o push.
- `keys` é um módulo do `tutio-core` (não um crate): as chaves são dados do banco do núcleo; o
  shell só as usa.
- `SourceCache` fica no shell: usa relógio de parede e é cache de aparelho; o `autopick` continua
  sem IO nem relógio, o que o deixa pronto para wasm.
- O teste de limites é um script Node, não um teste Rust: precisa ler `Cargo.toml`,
  `tauri.conf.json` e fontes de vários crates, e já há um runner (`node --test`) no CI.
- Um ADR novo (0004, "regras no núcleo, o shell é adaptador, sem trait de repositório"); a
  decisão sobre eventos vai para o ADR 0003, que já trata do sync.
