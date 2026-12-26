# Contribuindo com o Tutio

Valeu por ajudar! O Tutio é uma interface e um núcleo em Rust compartilhados por vários apps,
então a maioria das mudanças mexe numa pasta só. Esta página diz qual.

> English: [CONTRIBUTING.md](CONTRIBUTING.md)

## Onde fica cada coisa

| Você quer mudar… | Procure em | Confira com |
|---|---|---|
| Telas, layout, textos, traduções | `packages/ui` | `pnpm check`, `pnpm test:ui`, `pnpm --filter @tutio/ui e2e`, `pnpm ui:dev` |
| Como funcionam addons, catálogos, fontes, biblioteca ou sincronização | `crates/tutio-core` | `cargo test -p tutio-core` |
| Qual fonte o modo automático toca primeiro | `crates/tutio-core/src/autopick` ([docs/autopick.md](docs/autopick.md)) | `cargo test -p tutio-core --test autopick_eval -- --nocapture` |
| Como os filmes soam (modos de som, volume acima de 100%) | `crates/tutio-core/src/sound.json`, `crates/tutio-player/src/sound.rs`, `SoundDsp.kt` no Android, `packages/ui/src/lib/player/soundDsp.ts` ([docs/som.md](docs/som.md)) | `cargo test --release -p tutio-player --test sound -- --nocapture --test-threads 1` (Windows) |
| O que uma busca mostra primeiro | `crates/tutio-core/src/relevance.rs` | `cargo test -p tutio-core --test search_eval -- --nocapture` |
| O que o Descobrir sugere, e por quê | `crates/tutio-core/src/taste`, `for_you.rs` ([docs/descobrir.md](docs/descobrir.md)) | `cargo test -p tutio-core --test taste_eval -- --nocapture` |
| Streaming de torrent | `crates/tutio-stream` | `cargo test -p tutio-stream` |
| Comandos que a interface chama, estado do app, sync em segundo plano | `crates/tutio-shell` | `cargo clippy -p tutio-shell` |
| Algo só do Windows (vídeo com libmpv, atualizador, instalador, janela) | `apps/desktop` | `pnpm dev` |
| Algo só do Android (vídeo com Media3, barras do sistema, botão voltar) | `apps/android` | `pnpm android:dev`, `cargo test -p tutio-android`, `gradlew :app:testUniversalDebugUnitTest` (em `src-tauri/gen/android`) |
| Tutio no navegador (comandos, worker, build) | `crates/tutio-web`, `apps/web` | `cargo test -p tutio-web`, `node apps/web/build.mjs` e depois `pnpm --filter @tutio/ui e2e:web` e `node apps/web/serve.mjs` (precisa do alvo wasm32, do clang e do wasm-bindgen: veja `apps/web/build.mjs`) |
| TVs | `apps/tv` (ainda não começou: abra uma issue antes) | |
| tutio.online | `site` | `node site/build.mjs`, `node --test scripts/site-worker.test.mjs` |
| A página da conta (app.tutio.online) | `site/app` | `node --test scripts/account-page.test.mjs`; ao vivo: `the_account_page_writes_reach_devices_and_survive_old_pushes`, em `live_sync.rs` |

Como as peças se encaixam:

```
packages/ui (Svelte) ──invoke──► crates/tutio-shell ──► tutio-core, tutio-stream
                                        ▲
              apps/desktop ─────────────┤  cada app traz seu player de vídeo,
              apps/android ─────────────┘  seus comandos e plugins
```

- A interface é a mesma em todo app. Estilos só de celular ficam sob `html.mobile`;
  `layout.mobile` (`#lib/layout.svelte.ts`) diz o mesmo para o código, e `#lib/platform.ts` diz
  onde a página está rodando (`isAndroid`).
- A tela do player fala o vocabulário do mpv (`set_property`, `command`). Cada app traduz isso
  para o seu motor pelo trait `Player` em `crates/tutio-shell/src/player.rs`, então troca
  automática de fonte, legendas, próximo episódio e progresso funcionam em todo lugar.
- Um comando que só um app tem (as barras do sistema no Android) mora naquele app e é registrado
  pelo `tutio_shell::Platform`. O atualizador de cada app também entra por ali
  (`Platform::updater`, o trait `tutio_shell::update::Updater`); a agenda e os comandos dos Ajustes
  são os mesmos.

Quem pode depender de quem, onde mora cada tipo de regra e os testes que guardam esses limites:
[docs/architecture.md](docs/architecture.md) (em inglês).

Antes de mudar como algo se comporta, leia a regra em
[docs/product/jornadas-regras-estados.md](docs/product/jornadas-regras-estados.md) (jornadas,
regras de negócio e estados) e use as palavras do [GLOSSARY.md](GLOSSARY.md). Como cada
conceito é identificado, que regra garante o quê e o nome dele no banco, no servidor de sync e no
arquivo de backup: [docs/domain-model.md](docs/domain-model.md) (em inglês). Nomes gravados (uma
tabela, uma chave de configuração, um campo do backup) nunca mudam; os nomes no código seguem o
glossário ([ADR 0005](docs/adr/0005-stored-names-stay-the-code-speaks-the-glossary.md)).

## Preparando o ambiente

Rust, Node e pnpm, nas versões que o repositório fixa, para o seu build bater com o do CI:
`rust-toolchain.toml` (o rustup instala sozinho no primeiro comando `cargo`), `.node-version`
(lido por fnm, nvm-windows, Volta e outros) e `packageManager` no `package.json`
(`npm i -g pnpm@<essa versão>`). No Windows, também o 7-Zip, para o `scripts/fetch-libmpv.ps1`.
Depois, na raiz do repositório:

```bash
pnpm install
pnpm ui:dev        # a interface no navegador; com ?mobile na URL vira o layout de celular
pnpm dev           # o app de Windows (rode scripts/fetch-libmpv.ps1 uma vez antes)
pnpm android:dev   # Android: veja apps/android/README.md (SDK, NDK e JDK 21)
```

Quase todo trabalho de interface dá para fazer só com `pnpm ui:dev`: ali um substituto responde no
lugar do Rust (`packages/ui/src/lib/mock.ts`), e `?seed` na URL abre como alguém que já usa o Tutio,
com fontes para tocar.

O núcleo também compila para navegadores (a versão web). O CI verifica; para fazer na sua
máquina, adicione o target uma vez (`rustup target add wasm32-unknown-unknown`) e aponte o
compilador C para um clang que gere wasm (o SQLite é C). Depois passe o clippy e rode o
`tests/wasm.rs` no Node com o `wasm-bindgen-test-runner` (`cargo install wasm-bindgen-cli` na
versão do `wasm-bindgen` que está no `Cargo.lock`):

```bash
export CC_wasm32_unknown_unknown=clang AR_wasm32_unknown_unknown=llvm-ar
cargo clippy -p tutio-core --target wasm32-unknown-unknown -- -D warnings
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
  cargo test -p tutio-core --target wasm32-unknown-unknown --test wasm
```

Mexendo em sincronização ou em `supabase/`? `pnpm supabase start` sobe o backend localmente no
Docker, com as migrações aplicadas (a versão da CLI do Supabase está fixada no `package.json`).
Os testes de ponta a ponta da sincronização rodam contra ele; veja o topo de
`crates/tutio-core/tests/live_sync.rs`. O CI faz o mesmo quando o servidor ou o código da
sincronização mudam.

## Antes de abrir um pull request

- Abra contra a branch `dev`. A `main` é o que as pessoas usam: o merge nela publica uma versão
  ([docs/releasing.md](docs/releasing.md)).
- Um assunto por pull request. Um bug no Android e uma configuração nova são dois PRs.
- Rode as verificações das pastas que você mexeu (tabela acima). O CI roda só os jobs do que
  mudou, então uma correção no Android não espera o build do Windows.
- Interface: o CI também a abre num navegador de verdade, sobre o mesmo substituto
  (`packages/ui/e2e`). Para rodar esses fluxos, uma vez só
  `pnpm --filter @tutio/ui exec playwright install --only-shell chromium`, e depois
  `pnpm --filter @tutio/ui e2e` (com o nome de um arquivo, roda só ele).
- Rust: `cargo fmt --all` e `cargo clippy --workspace --all-targets -- -D warnings`. Num clone
  novo, o `--workspace` precisa antes de `pwsh scripts/fetch-libmpv.ps1` e
  `pnpm --filter @tutio/ui build`, porque inclui o app de Windows; ou passe só os crates que você
  mexeu (`-p tutio-core`).
- Textos que a pessoa vê passam por `t("...")` nas cinco línguas
  (`packages/ui/src/lib/i18n`). Só inglês já serve para começar; avise no PR.
  `node --test scripts/i18n.test.mjs` lista textos faltando e `{placeholders}` diferentes.
- Mudou um comando que a interface chama, ou um struct que ele recebe ou devolve? Rode
  `node scripts/command-types.mjs` e depois `pnpm check`: ele diz onde os tipos da interface não
  batem mais.
- Capturas de tela ajudam muito em qualquer coisa visual, no celular e no computador se os dois mudaram.
- Nunca suba URLs de addon com chaves pessoais, chaves de assinatura ou arquivos `.env`.

## Relatando bugs

Use o formulário de issue e escolha a plataforma. Por favor não cole URLs de addons: elas
costumam ter chaves pessoais.

## Licença

Ao contribuir você concorda que seu trabalho é publicado sob GPL-3.0-or-later, como o resto
do Tutio.
