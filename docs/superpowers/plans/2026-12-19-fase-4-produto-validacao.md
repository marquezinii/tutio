# Fase 4: produto e validação — plano de implementação

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

> **Estado (2026-12-19):** aprovado pelo Felipe; tarefas 1 a 6 feitas no `dev`. Faltam as
> ações do Felipe (deploy do site, descrição do repositório, convites da tarefa 6) e o
> fechamento da tarefa 7 em 2027-01-31. As tarefas marcadas **(Felipe)** são ações externas que só
> ele faz: divulgação, configurações do GitHub, deploy do site.

**Goal:** Descobrir se alguém além do mantenedor quer o Tutio, com mensagem única, um canal de
retorno sem conta GitHub e contagem agregada de instalações ativas, sem rastrear ninguém.

**Architecture:** Nada novo dentro do app além de um link de e-mail. A contagem acontece no Worker
de `tutio.online`, que já serve os feeds de atualização: um ponto de dado por pedido de feed, só
com a plataforma. O Android passa a perguntar ao feed de `tutio.online` e ao do GitHub e fica com o mais novo
(ajuste da revisão de segurança: um espelho velho não segura atualização). Um script local lê sinais públicos do GitHub.

**Tech Stack:** Svelte 5 + vitest (UI), Rust + wiremock (Android updater, shell), Cloudflare
Worker + `node --test` (site), Node script com `gh` (sinais).

**Spec:** [`docs/superpowers/specs/2026-12-19-objetivo-produto-requisitos-design.md`](../specs/2026-12-19-objetivo-produto-requisitos-design.md)

## Global Constraints

- Nenhum dado que identifique pessoa ou aparelho sai do app (N-7): sem IP, cookie, ID, URL de
  add-on ou e-mail da conta em nada que esta fase grava ou envia.
- Custo fixo zero (N-8): nada que exija plano pago da Cloudflare, do GitHub ou do Supabase.
- A atualização nunca quebra para quem já tem o app (N-9): o GitHub continua como reserva de todo
  feed.
- Textos de interface passam por `t("…")` nos cinco idiomas (en, pt-BR, es, fr, de);
  `node --test scripts/i18n.test.mjs` verde.
- Nenhum texto (README, site, app, roteiro de teste) cita add-on de pirataria pelo nome.
- Endereço de contato: `contato@tutio.online` (já público no site). Nunca o e-mail pessoal do
  mantenedor.
- Código, comentários e mensagens de commit em inglês; trailer
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Trabalho no `dev`; nunca merge na
  `main` (publica release).
- Deploy do site é manual e só com o OK do Felipe (`node site/build.mjs`, depois
  `pnpm wrangler deploy`).

## Review Focus

1. **Feed de `tutio.online` fora do ar ou devolvendo HTML/502** → o Android cai para o GitHub e a
   atualização segue (Task 3, teste `falls_back_to_github_when_first_feed_fails`).
2. **Worker sem o binding de Analytics Engine** (plano grátis sem o recurso, ou deploy antes da
   configuração) → o feed continua servido normalmente, sem erro (Task 2, teste
   `feed works without the analytics binding`).
3. **Falha ao gravar o ponto de dado** (`writeDataPoint` lança) → o feed continua servido (Task 2,
   teste `a failing data point never breaks the feed`).
4. **`open_link` recebendo `mailto:` de outro endereço ou com cabeçalhos extras** (`?bcc=`,
   `to=`) → recusado (Task 1, teste `mailto_only_to_our_address`).
5. **Versão ou plataforma com caracteres especiais no corpo do e-mail** → corpo codificado, link
   abre (Task 1, teste `encodes version and platform`).

---

### Task 1: Relatar um problema por e-mail (P-2)

**Files:**
- Create: `packages/ui/src/lib/feedback.ts`, `packages/ui/src/lib/feedback.test.ts`
- Modify: `crates/tutio-shell/src/commands/app.rs` (validação de link)
- Modify: `packages/ui/src/routes/+layout.svelte` (`openOutside` aceita o `mailto:` nosso)
- Modify: `packages/ui/src/routes/settings/+page.svelte` (seção `#sobre`, ao lado de `settings.reportBug`)
- Modify: `packages/ui/src/lib/i18n/{en,pt-BR,es,fr,de}.ts`

**Interfaces:**
- Produces: `export const CONTACT = "contato@tutio.online"`;
  `export function feedbackMailto(info: { version: string; platform: "windows" | "android" | "web"; os: string }): string` em `feedback.ts`.
- Produces (Rust): `pub(crate) fn link_allowed(url: &str) -> bool` em `commands/app.rs`;
  `open_link` passa a chamar essa função no lugar da checagem inline.

- [ ] **Step 1: Testes do Rust** em `commands/app.rs` (`#[cfg(test)]`):
  - `https_links_still_open`: `link_allowed("https://github.com/marquezinii/tutio")` é `true`.
  - `mailto_only_to_our_address`: `true` para `mailto:contato@tutio.online?subject=a&body=b`;
    `false` para `mailto:outro@x.com`, `mailto:contato@tutio.online?bcc=x@y.z`,
    `mailto:contato@tutio.online?to=x@y.z`, `mailto:contato@tutio.online,x@y.z`, `file:///c:/`,
    `http://tutio.online`.
- [ ] **Step 2:** `cargo test -p tutio-shell link_allowed` → FAIL (função não existe).
- [ ] **Step 3:** Implementar `link_allowed`: https com host (regra atual) **ou** `mailto:` cujo
  caminho é exatamente `contato@tutio.online` e cujas chaves de query são só `subject` e `body`.
- [ ] **Step 4:** `cargo test -p tutio-shell` → PASS.
- [ ] **Step 5: Testes da UI** em `feedback.test.ts`:
  - `starts with our address`: resultado começa com `mailto:contato@tutio.online?subject=`.
  - `encodes version and platform`: com `version: "1.2.2026"`, `platform: "android"`,
    `os: "Android 14 & co"`, o corpo decodificado contém `1.2.2026`, `android` e
    `Android 14 & co`, e o link não contém `&` cru dentro do valor do corpo.
  - `carries nothing else`: o corpo decodificado não contém `http` nem `@` além do endereço de
    destino.
- [ ] **Step 6:** `pnpm test:ui -- feedback` → FAIL.
- [ ] **Step 7:** Implementar `feedbackMailto` com `encodeURIComponent`; assunto e corpo vêm de
  `t("feedback.subject")` e `t("feedback.body", { version, platform, os })`. O corpo tem as
  três linhas de contexto e as perguntas "O que aconteceu?" e "O que você esperava?".
- [ ] **Step 8:** Em `+layout.svelte`, `openOutside` também envia ao `api.openLink` links
  `a[target=_blank]` que começam com `mailto:contato@tutio.online`. Em Configurações › Sobre, um
  botão `t("settings.reportByEmail")` com `href={feedbackMailto(…)}` e `target="_blank"`, ao lado
  do link do GitHub (que fica).
- [ ] **Step 9:** Chaves `feedback.subject`, `feedback.body` e `settings.reportByEmail` nos cinco
  idiomas. `node --test scripts/i18n.test.mjs`, `pnpm test:ui`, `pnpm check` → verdes, 0 erros.
- [ ] **Step 10:** Conferir no app de desktop (`pnpm dev`): o botão abre o cliente de e-mail com
  assunto e corpo preenchidos. No Android, conferir no emulador (`apps/android/README.md`).
- [ ] **Step 11:** Commit (`feat: report a problem by email from Settings`).

### Task 2: Contagem agregada de pedidos de feed no Worker (P-3, servidor)

**Files:**
- Modify: `site/worker.js`, `site/wrangler.jsonc`, `scripts/site-worker.test.mjs`
- Modify: `site/build.mjs` (texto da política de privacidade, pt-BR e en)

**Interfaces:**
- Produces: binding opcional `env.FEEDS` (Workers Analytics Engine, dataset `tutio_feeds`).
  Um ponto por pedido de feed: `{ blobs: [platform], indexes: [platform] }`, com `platform` em
  `"windows" | "android"`. Nada mais: nem IP, nem user-agent, nem país, nem horário além do que
  a própria plataforma registra.

- [ ] **Step 1: (Felipe, antes do deploy)** confirmar no painel da Cloudflare que o Workers
  Analytics Engine está disponível no plano grátis da conta. Se não estiver, parar esta tarefa e
  registrar na spec (D-6).
- [ ] **Step 2: Testes** em `scripts/site-worker.test.mjs`:
  - `feed requests are counted by platform`: com `env.FEEDS` falso, `/latest.json` grava um
    ponto `{ blobs: ["windows"], indexes: ["windows"] }` e `/latest-android.json` grava
    `["android"]`.
  - `points carry nothing that identifies a device`: com pedido trazendo `CF-Connecting-IP`,
    `User-Agent` e `cf.country`, o ponto gravado é exatamente o do teste acima.
  - `downloads and pages are not counted`: `/download`, `/` e `/privacidade` não gravam nada.
  - `feed works without the analytics binding`: sem `env.FEEDS`, `/latest.json` responde 200.
  - `a failing data point never breaks the feed`: `writeDataPoint` que lança → resposta 200.
- [ ] **Step 3:** `node --test scripts/site-worker.test.mjs` → FAIL.
- [ ] **Step 4:** Em `worker.js`, ao servir um feed com sucesso, chamar
  `env.FEEDS?.writeDataPoint(…)` dentro de `try/catch`. Em `wrangler.jsonc`,
  `"analytics_engine_datasets": [{ "binding": "FEEDS", "dataset": "tutio_feeds" }]`.
- [ ] **Step 5:** Na política de privacidade (`site/build.mjs`, pt-BR e en), um parágrafo: o site
  conta quantas vezes por dia o app pergunta se há versão nova, separado por Windows e Android,
  sem guardar endereço IP nem nada que identifique o aparelho.
- [ ] **Step 6:** `node --test "scripts/*.test.mjs"` e `node site/build.mjs` → verdes.
- [ ] **Step 7:** Commit (`feat(site): count updater feed requests per platform, nothing else`).
- [ ] **Step 8: (Felipe)** deploy do site com `pnpm wrangler deploy` e, um dia depois, uma
  consulta SQL do Analytics Engine (`SELECT blob1, count() … GROUP BY blob1`) para ver a linha de
  base.

### Task 3: Android lê o feed em tutio.online primeiro (P-3, cliente)

**Files:**
- Modify: `apps/android/src-tauri/src/update.rs`, `apps/android/src-tauri/src/updater.rs`

**Interfaces:**
- Produces: `pub const FEED_URLS: [&str; 2] = ["https://tutio.online/latest-android.json", "https://github.com/marquezinii/tutio/releases/latest/download/latest-android.json"];`
  (substitui `FEED_URL`) e
  `pub async fn fetch_first(client: &reqwest::Client, urls: &[String]) -> anyhow::Result<Feed>`:
  tenta cada URL em ordem com o `fetch` atual e devolve o primeiro feed válido; o erro final
  diz todas as URLs que falharam.
- Consumes: `update::fetch(client, url)` (existente). `updater.rs::feed_url` vira
  `feed_urls(app) -> Vec<String>`: o `update.feed` de debug, quando definido, é a única URL.

- [ ] **Step 1: Testes** (wiremock, como `feed_is_read`):
  - `first_feed_wins`: dois servidores com feeds válidos diferentes → devolve o do primeiro.
  - `falls_back_to_github_when_first_feed_fails`: primeiro responde 502, depois HTML, depois
    JSON quebrado (três casos) → devolve o do segundo.
  - `all_feeds_failing_is_an_error`: os dois respondem 404 → erro que cita as duas URLs.
  - `feed_urls_are_ours`: `FEED_URLS[0]` começa com `https://tutio.online/` e `FEED_URLS[1]`
    com `https://github.com/marquezinii/tutio/`.
- [ ] **Step 2:** `cargo test -p tutio-android fetch_first` → FAIL.
- [ ] **Step 3:** Implementar `fetch_first` e trocar o uso em `updater.rs`.
- [ ] **Step 4:** `cargo test -p tutio-android`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all --check` → verdes.
- [ ] **Step 5:** Commit (`feat(android): read the update feed from tutio.online first, GitHub as fallback`).
  O push no `dev` gera o APK de teste; conferir num aparelho que "Procurar atualizações" ainda
  funciona.

### Task 4: Script de sinais do produto (P-5)

**Files:**
- Create: `scripts/product-signals.mjs`, `scripts/product-signals.test.mjs`
- Create: `scripts/fixtures/product-signals/releases.json` (resposta gravada, anonimizada)

**Interfaces:**
- Produces: `export function summarize(releases: object[], repo: { stargazers_count: number }, issues: object[], owner: string): { releases: { tag: string; installers: number; apks: number }[]; stars: number; outsideIssues: number }`.
  A CLI (`node scripts/product-signals.mjs`) busca os dados com `gh api` e imprime uma tabela.

- [ ] **Step 1: Testes:**
  - `counts only installers and APKs`: assets `*-setup.exe`, `*.apk`, `latest.json`,
    `latest-android.json`, `*.sig` → só os dois primeiros somam.
  - `outside issues exclude the owner and bots`: issues de `marquezinii`, `dependabot[bot]` e
    `alguem` → `outsideIssues === 1`.
  - `pull requests are not issues`: item com `pull_request` não conta.
- [ ] **Step 2:** `node --test scripts/product-signals.test.mjs` → FAIL.
- [ ] **Step 3:** Implementar `summarize` e a CLI (`gh api repos/marquezinii/tutio/releases`,
  `…/tutio`, `…/issues?state=all`). Não grava nada em disco.
- [ ] **Step 4:** `node --test "scripts/*.test.mjs"` → verde; rodar a CLI uma vez e conferir que
  imprime a tabela.
- [ ] **Step 5:** Commit (`feat(scripts): product-signals summary from public GitHub data`).

### Task 5: Mensagem única (P-1)

**Files:**
- Modify: `README.md`, `README.pt-BR.md`, `site/build.mjs`

- [ ] **Step 1:** Fixar as três razões, na ordem: (1) toca sozinho e troca de link quando falha;
  (2) configure uma vez para a família inteira; (3) leve no PC e no celular. Título: a promessa da
  spec (seção 2.2) em cada idioma.
- [ ] **Step 2:** README en e pt-BR: subtítulo e "Why Tutio" seguem as três razões, nessa ordem,
  citando Windows e Android. O resto do README não muda.
- [ ] **Step 3:** Site (`site/build.mjs`, pt-BR e en): `h1` e subtítulo com a promessa; os três
  primeiros blocos com as três razões; junto do botão de download, uma frase sobre o aviso do
  Windows (o FAQ já explica) e uma sobre a permissão do Android; "Continua de onde parou, em
  qualquer computador" passa a dizer "em qualquer aparelho".
- [ ] **Step 4:** `node site/build.mjs` e `node --test scripts/site-worker.test.mjs` → verdes;
  `grep -ri "só windows\|windows only\|for windows" README*.md site/build.mjs` → nada.
- [ ] **Step 5:** Commit (`docs: one message across README and site`).
- [ ] **Step 6: (Felipe)** descrição do repositório no GitHub com a mesma promessa (hoje diz "for
  Windows") e deploy do site.

### Task 6: Roteiro de teste com pessoas de fora (P-4)

**Files:**
- Create: `docs/product/teste-com-usuarios.md`

- [ ] **Step 1:** Escrever o roteiro com: convite curto (o que é, que é alfa, que é grátis, como
  instalar e o aviso que vai aparecer); cinco tarefas (instalar; criar conta e importar do
  Stremio ou adicionar um add-on; criar um perfil para outra pessoa; assistir algo do começo e
  parar no meio; continuar em outro aparelho); e cinco perguntas, feitas depois de duas semanas
  (ainda usa? onde assiste? o que quebrou? o que fez falta? usaria no lugar do que usava?).
  Respostas por e-mail para `contato@tutio.online`. Nenhum add-on citado pelo nome.
- [ ] **Step 2:** Revisar contra as Global Constraints (sem add-on pelo nome, sem e-mail pessoal).
- [ ] **Step 3:** Commit (`docs(product): outside tester script`).
- [ ] **Step 4: (Felipe)** escolher e convidar 5 a 10 pessoas (D-2) e anotar a data de início.

### Task 7: Fechamento da fase (seção 8 da spec)

- [ ] **Step 1:** Em 2027-01-31 (ou quando as duas semanas da rodada de teste acabarem), rodar
  `node scripts/product-signals.mjs`, a consulta do Analytics Engine e a contagem agregada de
  contas de sync, e juntar as respostas dos testadores.
- [ ] **Step 2:** Escrever `docs/product/resultado-fase-4.md` com os números (agregados) e qual
  ramo do critério de decisão da spec valeu.
- [ ] **Step 3:** Abrir a próxima rodada de produto a partir desse ramo: desenho da TV (D-3),
  lacunas F-11 a F-13 na ordem dos pedidos, ou revisão do posicionamento.
