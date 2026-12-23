# Dependências, licenças e cadeia de suprimentos — auditoria de 2026-12-23

Base: `dev` em `7c93af0` (`7c93af0f2dfa715a87b74a48a14c82198fdea737`), em branch e
worktree próprios. O inventário abaixo é o estado depois das correções deste pull request.
Valores de avisos são os que as bases consultadas publicavam em 2026-12-23.

## Resumo

| Área | Situação encontrada | Situação depois deste PR |
| --- | --- | --- |
| Rust (Cargo.lock) | `ringbuf` 0.4.8 com RUSTSEC-2026-0293 (double free/use-after-free); 4 avisos de manutenção | 0 vulnerabilidades; 4 avisos de manutenção permanecem |
| npm (pnpm-lock.yaml) | 0 avisos em 138 versões resolvidas | 0 avisos em 137 versões resolvidas; 137 assinaturas verificadas |
| Android, código que vai no app | 15 avisos OSV em Jackson e Guava | **permanecem**; correção exige sair do Jackson 2.13.5 fixado por compatibilidade com Android 7 |
| Ferramentas de build Android | 23 avisos distintos no total; 8 no classpath de plugins, 6 só no `androidLintTool` | **permanecem**; são ferramentas de build, não código do APK |
| Licenças | Avisos omitiam `devalue` (MIT) e 79 dos 90 artefatos Maven do runtime Android | Cobertura corrigida; nenhuma licença desconhecida ou incompatível |
| GitHub Actions | 10 referências externas fixadas por SHA | Todos os 10 commits conferem com a tag indicada e com a última release |
| Integridade de download | Gradle sem soma SHA-256; libmpv já tinha | `distributionSha256Sum` fixado para o Gradle; libmpv continua verificado por SHA-256 |

## Vulnerabilidades e avisos

### Rust

`cargo audit 0.23.0` (base RustSec) encontrou 1 vulnerabilidade e 4 avisos de crate sem
manutenção:

- **RUSTSEC-2026-0293** — `ringbuf` 0.4.8, double free/use-after-free em `Consumer::skip` e
  `Consumer::clear` quando o `Drop` de um elemento entra em pânico. Entra por
  `librqbit` → `librqbit-utp` 0.7.0 → `ringbuf` 0.4.8. A versão 0.7.0 é a última publicada e
  ainda pede `ringbuf` 0.4; a correção está no `main` do `librqbit-utp`, commit
  `f119a999657d66fe2c2322613428241ce8a69f23` (muda a exigência para 0.5.2; o API usado não
  mudou). O `Cargo.toml` da raiz fixa esse commit em `[patch.crates-io]` e o lock resolve
  `ringbuf` 0.5.3. Remover o patch quando uma versão publicada de `librqbit-utp` pedir
  `ringbuf` ≥ 0.5.2.
- **RUSTSEC-2026-0543** — `chrono` 0.4.46 sem manutenção. É dependência ativa de runtime por
  `librqbit-dht` → `librqbit` → `tutio-stream`; a 0.4.46 é a última publicada e continua
  marcada. Não há CVE atribuída neste aviso. A troca depende do `librqbit-dht`.
- **RUSTSEC-2026-0370, 0371 e 0372** — `zvariant` 5.15.1, `zbus_names` 4.3.5 e
  `zvariant_derive` 5.15.1 sem manutenção. Aparecem no `Cargo.lock` por
  `tauri-plugin-opener` → `zbus`, mas não são selecionados no grafo ativo de
  `cargo tree --target all`; não entram no binário. O caminho de migração é o `zbus` 6.

Depois do patch, `cargo audit` retorna 0 vulnerabilidades e os mesmos 4 avisos. A consulta
OSV aos 645 crates externos do lock confirmou apenas esses 4 avisos e nenhum outro achado.
Todos os 645 declaram licença no `cargo metadata`.

### npm / pnpm

`pnpm audit` (pnpm 12.30.1) não encontrou aviso nas 138 versões resolvidas na base nem nas
137 depois das atualizações; `pnpm audit signatures` verificou 137 de 137 assinaturas de
registro. `pnpm audit deprecations` e `pnpm audit engines` retornaram listas vazias. A
consulta OSV às mesmas 137 versões do `pnpm-lock.yaml` (incluindo binários opcionais de
outras plataformas) também retornou 0 achados.

Nenhum pacote instalado em `node_modules/.pnpm` tem `preinstall`, `install` ou
`postinstall`. O único script que o `pnpm install --frozen-lockfile` executou foi o `prepare`
do workspace (`svelte-kit sync || echo ''`). Não há, portanto, script de dependência a
bloquear; `--ignore-scripts` é viável para instalar, mas não é necessário.

### Android: código que vai no APK

O grafo real foi resolvido com Gradle 9.9.4 para `universalReleaseRuntimeClasspath`; o
conjunto de módulos é idêntico ao de `arm64ReleaseRuntimeClasspath` (96 coordenadas, 90
artefatos `aar`/`jar`/`bundle`; as outras 6 são BOMs/metadados com packaging `pom`).
A consulta OSV aos 96 módulos encontrou **15 avisos em 3 bibliotecas**, todas no APK:

- `jackson-databind` 2.13.5 — 11 avisos (`GHSA-3wrr-7qpf-2prh`, `GHSA-5gvw-p9qm-jgwh`,
  `GHSA-5jmj-h7xm-6q6v`, `GHSA-cxp5-3px4-pw24`, `GHSA-gx83-3vf8-gh7j`,
  `GHSA-hgj6-7826-r7m5`, `GHSA-j3rv-43j4-c7qm`, `GHSA-rmj7-2vxq-3g9f`,
  `GHSA-vvgp-rfg2-7rr6`, `GHSA-wjgm-6hv5-3cvf`, `GHSA-wv8q-qhhj-9h54`);
- `jackson-core` 2.13.5 — 3 avisos (`GHSA-7hhh-6rmp-j9qf`, `GHSA-h46c-h94j-95f3`,
  `GHSA-r7wm-3cxj-wff9`);
- `guava` 33.3.1-android — 1 aviso (`GHSA-xxph-c9ww-hj94`).

Os avisos incluem DoS por JSON aninhado ou tokens malformados, resolução DNS/SSRF e
bypasses de `PolymorphicTypeValidator`/`@JsonView`. A exploração depende do recurso do
Jackson usado pelo chamador (tipagem polimórfica, certos tipos como `InetAddress`, JSON
profundo); não foi feita prova de explorabilidade no app. O Jackson entra pelo runtime do
Tauri para Android; o `app/build.gradle.kts` força 2.13.5 porque o comentário registra que
Tauri pede 2.15 e que 2.14+ quebra no Android 7 com `BootstrapMethodError`. A linha 2.13
não tem correção publicada para esses avisos. As versões corrigidas citadas pelo OSV vão
até 2.22.3 (algumas exigem 2.18.9/2.18.11/2.21.7), e `guava` pede ≥ 33.7.2-android.

**Ação:** tratar como bloqueio de upgrade, não como risco aceito em silêncio. Testar uma
linha corrigida do Jackson (ou reativar o bridge sem Jackson) contra Android 7 real,
avaliando dessugaring de biblioteca do Android e o limite mínimo de API; só então remover
o `resolutionStrategy.force` e atualizar as outras bibliotecas Jackson. Subir o Guava pode
ser uma mudança separada, com o mesmo teste em aparelho. Até lá, não expor JSON de origem
não confiável a caminhos de desserialização polimórfica do app.

### Android: ferramentas de build

A união de todas as configurações de `:app:dependencies` totalizou 195 coordenadas Maven;
o classpath de plugins (`buildEnvironment`) acrescentou 110. Nesses dois escopos, fora do
runtime, há 8 avisos distintos além dos 15 acima:

- só no `androidLintTool` do AGP 9.5.2: `commons-lang3` 3.16.0 (`GHSA-j288-q9x7-2f5v`),
  `httpclient` 4.5.6 (`GHSA-7r82-7xv7-xcpj`), `bcpkix-jdk18on` e `bcprov-jdk18on` 1.80.2
  (`GHSA-wg6q-6289-32hp`, `GHSA-9pwp-9qqc-pr26`, `GHSA-cggx-vw4r-j93f`,
  `GHSA-qp49-qgx5-5m26`); o `guava` 33.4.0-jre do lint repete o aviso do Guava;
- no classpath de plugins, via `bundletool` 1.18.3 puxado pelo AGP: `jose4j` 0.9.5
  (`GHSA-3677-xxcr-wjqv`, corrigido em 0.9.6) e `jdom2` 2.0.6
  (`GHSA-2363-cqg2-863c`, corrigido em 2.0.6.1).

No total são 23 avisos GHSA distintos no inventário Gradle (15 de runtime + 8 só de
ferramentas). Nenhum escopo de teste/build entra no APK. O AGP resolve esse grafo; forçar
versões transitivas sem build e teste de aparelho só desloca o risco. Ação: atualizar o AGP
quando houver release que traga as correções do lint/bundletool e repetir esta varredura;
as versões diretas foram conferidas pelo `:app:dependencies`.

## Licenças

- **Rust:** `cargo deny check licenses` com uma allowlist explícita para as licenças
  permissivas e fracamente copyleft presentes (0BSD, Apache-2.0, Apache-2.0 WITH
  LLVM-exception, BSD-2/3-Clause, BSL-1.0, CC0-1.0, CDLA-Permissive-2.0, GPL-3.0-or-later,
  ISC, LGPL-2.1-or-later, MIT, MIT-0, MPL-2.0, Unicode-3.0, Unlicense, Zlib) terminou com
  **0 erros, 0 avisos, 611 notas**. Há 5 crates MPL-2.0 (`cssparser`, `cssparser-macros`,
  `dtoa-short`, `option-ext`, `selectors`); LGPL-2.1-or-later só aparece como alternativa
  em `r-efi`. Não há AGPL, SSPL, BUSL ou licença não declarada. As licenças são compatíveis
  com o GPL-3.0-or-later do projeto; o aviso de terceiros continua sendo a fonte para o
  texto de cada uma.
- **JavaScript do app:** o build de produção foi gerado com `vite build --sourcemap` e os
  mapas mostraram código de `@sveltejs/kit`, `svelte`, `devalue`, `hls.js` e
  `@tauri-apps/api` (além dos arquivos de fonte do `@fontsource-variable/outfit`). O
  `THIRD_PARTY_NOTICES.md` listava só os quatro primeiros (Svelte e SvelteKit eram
  adicionados à mão) e **omitia `devalue` 6.0.4, MIT**, puxado pelo SvelteKit e empacotado
  na página. O gerador agora lê também esse pacote do `pnpm licenses list`. O aviso final
  tem: OFL-1.1 (fonte Outfit), MIT (SvelteKit, Svelte, `devalue`), Apache-2.0 OR MIT
  (`@tauri-apps/api`) e Apache-2.0 (`hls.js`).
- **Android:** o gerador anterior lia só as 11 linhas `implementation(...)`. O APK leva
  também os transitivos Maven: são **90 artefatos de runtime**, dos quais 88 Apache-2.0,
  1 GPL-3.0 com FFmpeg embutido (`org.jellyfin.media3:media3-ffmpeg-decoder`) e 1
  MIT OR Apache-2.0 (`org.rustls:rustls-platform-verifier`). Novo arquivo
  `scripts/third-party-android.json` guarda o snapshot resolvido (biblioteca, versão,
  licença); `scripts/third-party-android.mjs` o regenera a partir do Gradle e dos POMs
  (inclusive POM pai), sem internet além do próprio Gradle. O `THIRD_PARTY_NOTICES.md`
  agora lista os 90 e o teste exige a versão declarada em cada `implementation(...)`.
  `androidLintTool` e plugins de build não são empacotados e ficam fora da tabela.
- **npm, incluindo ferramentas de desenvolvimento:** 82 versões instaladas, licenças MIT
  (66), Apache-2.0 (9), Apache-2.0 OR MIT (1), MPL-2.0 (2: `lightningcss` e o binário
  Windows), ISC (1), BSD-2-Clause (1), BSD-3-Clause (1) e OFL-1.1 (1). Nenhuma licença
  ausente ou proibida; as MPL são só de ferramentas de build. O inventário de runtime +
  código empacotado está no `THIRD_PARTY_NOTICES.md`.
- **Binários externos:** `libmpv` vem do build LGPL do `zhongfly/mpv-winbuild`, com tag,
  arquivo e SHA-256 fixados em `scripts/fetch-libmpv.ps1`; o script confere o hash antes de
  extrair. O FFmpeg desse build é LGPL-2.1-or-later, e o decoder Jellyfin do Android é
  GPL-3.0 com FFmpeg; os dois estão declarados nas duas seções de vídeo do aviso. O wrapper
  Gradle 9.9.4 agora fixa `distributionSha256Sum` (valor oficial de
  `services.gradle.org/distributions/gradle-9.9.4-bin.zip.sha256`).

## Atualizações e compatibilidade

**Aplicadas:**

- Cargo: `base64` 0.22.1 → 0.23.1 e `windows` 0.62.2 → 0.101.0 (0.x é mudança de API; os
  PRs Dependabot #21 e #20 já tinham compilado e passado nos jobs de código; o deste PR
  revalidou com clippy/testes locais). `cargo update` ainda subiu 63 pacotes existentes,
  adicionou 14 e removeu 3, incluindo `tokio` 1.55.0, `thiserror` 2.0.24 e as famílias de
  TLS/HTTP/zip. `cargo outdated` depois lista só dois majors diretos:
  `rusqlite` 0.43.0 → 0.44.0 e `sqlite-wasm-rs` 0.6.3 → 0.7.1, ambos na camada de banco
  (SQLite bundled/wasm); ficam para um PR próprio com testes de banco e wasm, sem aviso de
  segurança conhecido que exija a pressa. A linha `cargo-minor` do Dependabot foi útil para
  o restante.
- pnpm: `packageManager` 12.26.0 → 12.30.1. Atualizações dentro das faixas, com lock
  regenerado: `@sveltejs/adapter-static` 4.0.1 → 4.0.2, `@sveltejs/kit` 3.5.3 → 3.6.0,
  `@sveltejs/vite-plugin-svelte` 7.3.3 → 7.4.0, `svelte` 5.61.1 → 5.63.0, `svelte-check`
  4.8.1 → 4.8.2, `vite` 8.4.4 → 8.4.5. O pnpm 12.30.1 aplica idade mínima de release: o
  SvelteKit 3.7.0, publicado em 22/12 às 22:26 UTC, ficou de fora e o pnpm chegaria a
  gravar uma exclusão em `pnpm-workspace.yaml`; a exclusão foi descartada e ficou 3.6.0.
  Os dois pacotes que continuam "desatualizados" são deliberados: `@playwright/test` fica
  em 1.64.1 porque os navegadores de `C:\Tools` são dessa versão, e `typescript` fica em
  6.0.3 porque 7.1.2 é major novo de ferramenta de checagem.
- Dependabot: o grupo `npm-minor` não respeitava o `ignore` do Playwright e o PR #22 o
  arrastou para 1.66.1. O grupo ganhou `exclude-patterns: ["@playwright/test"]`; o ignore
  continua.

**Avaliadas e não aplicadas:**

- **TypeScript 7.1.2:** o PR Dependabot #23 compila o app, mas falha no job de interface:
  o `svelte-check` 4.8.2 informa que o TypeScript 7 é suporte experimental e exige
  `@sveltejs/ts-content-mapper` mais `contentMappers` no `tsconfig`; sem isso nenhum `.svelte`
  entra no programa. A migração pede esse pacote novo e validação completa de
  `svelte-check`; não é uma troca de pin segura neste PR.
- **Jackson/Guava/Gradle toolchain:** análise acima; a compatibilidade com Android 7 é a
  restrição que impede o bump automático.
- **PRs Dependabot abertos:** #20 (`windows`) e #21 (`base64`) estão absorvidos nas
  mudanças locais; #22 (`npm-minor`) incluía o Playwright vetado e só svelte; #23
  (TypeScript) está bloqueado pela migração acima. Fechar ou rebaseá-los fica para o
  mantenedor depois de decidir o merge deste PR.

## GitHub Actions e fontes

- 10 referências externas distintas (`actions/checkout`, `setup-node`, `setup-java`,
  `cache/restore`, `cache/save`, `upload-artifact`, `download-artifact`,
  `pnpm/action-setup`, `Swatinem/rust-cache`, `dorny/paths-filter`), todas em SHA de 40
  caracteres com a tag no comentário. As consultas à API do GitHub confirmaram que cada SHA
  é o commit da tag indicada e que a tag era a última release em 2026-12-23. As duas
  entradas de cache apontam para o mesmo commit de `actions/cache` v6.1.0.
- Toolchains fixadas: Rust 1.100.1 (`rust-toolchain.toml`), Node 26 (`.node-version`), pnpm
  12.30.1 (`packageManager`), Gradle 9.9.4 (wrapper + SHA-256), AGP 9.5.2 e plugin Kotlin
  2.5.0 no Gradle, e versões do Supabase CLI/wrangler nos scripts da raiz.
- Fontes de pacotes: crates.io no Cargo (uma exceção deliberada: o patch git de
  `librqbit-utp` no commit acima), registro npm no pnpm, Google Maven/Maven Central e um
  repositório Maven do rustls hospedado no GitHub no Gradle.

## Limites da sessão

- O `supply-chain-risk-auditor` foi executado em 2026-12-23T21:40Z para os manifestos npm
  antes das atualizações: `packages/ui` com 13 dependências diretas e `apps/desktop` com
  `@tauri-apps/cli` (1). Ele **não lê `pnpm-lock.yaml`**; os avisos de versão desse
  relatório são, em 11 das 13 do UI, contra a última release e não contra o lock. O
  relatório foi usado para sinais de registro/Scorecard (por exemplo: 12/13 do UI com
  proveniência, 12/13 com política de segurança; `@tauri-apps/api` com Binary-Artifacts
  7/10, `@playwright/test` 6/10 e `vite` 0/10; 0/13 com script de instalação sinalizado;
  concentração de publicador só avaliável em 1/13, pois os demais publicam por CI com
  proveniência). Esses critérios não julgam o código do app e "não avaliável" não é limpo.
  As conclusões de versão instalada vêm de `pnpm audit`, OSV e das assinaturas acima.
- O relatório do skill era de antes das atualizações de pnpm; para os números finais
  valem os comandos reexecutados nesta branch. O auditor não cobre Cargo nem Maven; essas
  partes foram medidas separadamente.
- Vulnerabilidades aqui são avisos publicados nas bases, não prova de explorabilidade no
  Tutio. Não houve teste em aparelho Android 7, nem análise dinâmica, nem revisão manual do
  código-fonte das dependências em busca de código malicioso. Os avisos de Android não foram
  escondidos por allowlist.
- `pnpm-lock.yaml` passou a ter dois documentos YAML depois do 12.30.1 (o primeiro só com
  as dependências do próprio gerenciador). Qualquer parser externo deste lock deve ler os
  dois; a consulta OSV final feita para esta sessão leu 137 versões nos dois.

## Evidências reproduzíveis

```text
cargo audit --json                         0 vulnerabilidades, 4 avisos de manutenção
cargo deny --config <deny-audit.toml> check licenses -s
                                               licenses ok: 0 errors, 0 warnings, 611 notes
cargo metadata --format-version 1 --locked     652 pacotes (645 externos), 0 sem licença
cargo outdated --workspace --root-deps-only    rusqlite 0.44.0 e sqlite-wasm-rs 0.7.1 restantes
pnpm audit --json                             0 avisos, metadata.vulnerabilities todas 0
pnpm audit signatures                         138 antes / 137 depois, todas verificadas
pnpm audit deprecations --json                []
pnpm audit engines --json                     []
pnpm --filter @tutio/ui check                  0 errors, 136 warnings
pnpm --filter @tutio/ui test                   59 files, 394 tests passed
pnpm --filter @tutio/ui e2e                    151 passed (2.7m)
node --test scripts/third-party-notices.test.mjs
                                              6 testes, 6 passed
node --test "scripts/*.test.mjs"               157 tests, 157 passed
node scripts/third-party-notices.mjs --check   current
cargo fmt --all --check                        exit 0
cargo clippy --workspace --all-targets --locked -- -D warnings   exit 0
cargo test --workspace --locked                28 suites, 781 passed, 0 failed, 36 ignored
actionlint                                     exit 0
:app:dependencies --configuration universalReleaseRuntimeClasspath   96 módulos, 90 artefatos
:app:dependencies (todas as configurações)     195 coordenadas únicas
buildEnvironment (classpath de plugins)        110 coordenadas únicas
OSV: 645 Cargo + 137 npm; Maven: 96 runtime, 195 (todas as configurações do app) e 110 (buildscript)
GitHub API: 10/10 SHAs correspondem à tag; tags = última release
```

Os 36 testes Rust ignorados são os marcados no código (`#[ignore]`: integrações com TMDB,
Supabase local, avaliações lentas e um teste que precisa de filme), não falhas. Na primeira
execução de `cargo test`, concorrente com o Playwright, o teste de tempo
`sync::tests::echoed_rows_apply_quickly_on_a_big_store` marcou 514 ms contra o limite de
500 ms; ele passou isolado e na segunda execução completa, já sem a carga do navegador.

Os relatórios crus desta sessão (JSON do OSV, `cargo audit`, `pnpm audit`, relatório
renderizado do skill e logs do Gradle) ficaram fora do repositório, no diretório temporário
da sessão; o que precisa permanecer está neste documento e nos testes/geradores versionados.
