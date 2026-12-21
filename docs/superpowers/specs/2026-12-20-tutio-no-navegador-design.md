# Tutio no navegador

Data: 2026-12-20 · Status: pedido pelo Felipe em 2026-12-20; desenho após o estudo de viabilidade ·
Branch: `dev`
Estudo de viabilidade: ramo `spike/web` (`spikes/web/README.md`, `core-wasm32.patch`), que não é
código de produto. Hospedagem: [ADR 0007](../../adr/0007-the-site-and-the-app-live-on-separate-hosts.md).

## 1. O que é

O mesmo Tutio, aberto em `app.tutio.online` sem instalar nada. Igual aos apps, ele não hospeda
nem guarda vídeo: os vídeos vêm das fontes dos add-ons da conta, e o site serve só o programa
vazio (ADR 0001). Biblioteca, perfis, "Continuar assistindo" e add-ons vêm da conta pelo sync
(ADR 0002, ADR 0003).

**O que não dá para fazer no navegador, e por quê:**

| Não toca | Motivo |
|---|---|
| Torrent | O navegador não abre conexões com os peers (o WebTorrent só alcança peers WebRTC). Quem baixa hoje é o motor embutido no app |
| Fontes `notWebReady` ou que precisam de cabeçalhos (`proxyHeaders`) | O `<video>` não envia cabeçalhos |
| Fontes `http://` (fora de loopback) e hosts que são um IP | Conteúdo misto, bloqueado numa página https |
| Áudio AC-3, E-AC-3, DTS, TrueHD | Nenhum navegador desktop decodifica (caniuse, MDN) |
| HEVC sem decodificador de hardware | O Chrome no Windows exige hardware |

O modo automático já escolhe entre as fontes. No navegador ele passa a escolher só entre as que
este navegador toca. Se não sobrar nenhuma, a tela diz isso e oferece os apps.

## 2. Arquitetura (opção A do estudo)

```
app.tutio.online (estático, Cloudflare)
 ├─ packages/ui (a mesma interface Svelte)
 │    └─ api.ts: Tauri │ mock │ web  ← terceiro backend, tipado pelo mesmo mapa `Commands`
 └─ worker dedicado
      └─ tutio-web (wasm) ── tutio-core (wasm32) ── SQLite (sqlite-wasm-rs, OPFS sahpool)
```

- **Uma cópia das regras.** O `tutio-core` compila para `wasm32-unknown-unknown`, e o
  `autopick_eval` continua guardando a escolha de fonte. Portar para TypeScript foi descartado:
  violaria o ADR 0004 e duplicaria cerca de 2,3 mil linhas de autopick sem avaliação comum.
- **O core roda num worker dedicado**, porque é o único lugar onde o OPFS funciona. A UI conversa
  com ele por `postMessage`. Um Web Lock garante um dono por navegador: uma segunda aba fala com o
  mesmo worker ou espera, nunca abre o banco em paralelo.
- **`tutio-web`** é um crate novo, o equivalente do `tutio-shell` para o navegador: expõe os
  comandos do mapa `Commands` (cerca de 45) e adapta Tauri para a web (abaixo). As regras que
  ainda moram em comandos do shell (ranking de legendas, junção de perfis na importação, add-on
  reconfigurado substituindo a cópia) **vão para o core antes**, senão ficariam duplicadas. Isso
  já era pendência da fase 5 (seção 7 de `2026-12-20-arquitetura-limites-design.md`).
- **Player:** um adaptador de `<video>` que emite os mesmos `PlayerEvent` do mpv
  (`mockPlayer.ts` já prova esse encaixe). As legendas são baixadas pelo core, convertidas de
  SRT para WebVTT e entregues como `blob:`. O `<video>` não leva `crossorigin`, senão todo host de
  vídeo precisaria de CORS. A troca de faixa de áudio dentro do arquivo fica fora (está desligada
  por padrão no Chrome).
- **O que é só do Tauri e vira outra coisa:**

| Hoje | Na web |
|---|---|
| Controles da janela (`TitleBar`) | Escondidos; tela cheia pela Fullscreen API |
| `getVersion` | Constante do build |
| Atualizador | Não existe: cada deploy já é a versão nova |
| `open_link` | `window.open` |
| Backup (exportar e restaurar) | Download de Blob e `<input type=file>` |
| Importar do Nuvio | Indisponível (lê arquivos locais) |
| Importar do Stremio | Funciona (CORS aberto) |
| Estatísticas de torrent | Não se aplica |
| Margens do aparelho | `env(safe-area-inset-*)` |

## 3. A regra nova: "toca neste navegador"

Fica em `tutio-core` (ADR 0004), com testes: `browser_playable(stream, caps)`.
- `caps` são dados que a UI mede uma vez, com `canPlayType` e MediaCapabilities, e passa ao core.
- Rejeita torrent e magnet, `notWebReady`, `proxyHeaders`, `http://` fora de loopback e hosts que
  são um IP.
- Lê o contêiner do caminho da URL ou de `behaviorHints.filename`, e os codecs do rótulo da fonte
  ("x265/HEVC", "AV1", "10bit", "DTS", "TrueHD", "AC3/EAC3/DD+/Atmos"), reusando `traits.rs`.
- Tira o que `caps` diz que este navegador não decodifica. Se ainda assim o `<video>` falhar
  (`MEDIA_ERR_SRC_NOT_SUPPORTED`), o player passa para a próxima fonte, como já faz.
- O `autopick_eval` ganha noites "navegador", para medir quantas vezes sobra uma fonte tocável.

## 4. Hospedagem, sessão e segurança

- **CSP do app** (no host `app.tutio.online`; a página da conta mantém a sua, estrita):
  `default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self';
  connect-src 'self' https:; img-src 'self' https: data: blob:; media-src 'self' https: blob:;
  frame-src https://www.youtube-nocookie.com; frame-ancestors 'none'`. Sem script inline e sem
  `http:`. O `connect-src` precisa aceitar `https:` porque os add-ons são instalados pelo usuário
  e cada um está num host diferente. **Como ficou (fase 1):** o SvelteKit começa a página com um
  script inline, que entra pelo hash (`'sha256-…'`, calculado no build por `site/app/build.mjs`);
  `style-src` aceita inline porque o Svelte escreve atributos `style`; o servidor de sync entra
  pelo nome no `connect-src`. A página da conta, no mesmo host, troca a CSP pela dela
  (`! Content-Security-Policy` no `_headers`): cada endereço sai com uma só.
- **Sessão:** como na Netflix, o navegador continua conectado. O token de renovação fica no banco
  do worker, como nos apps. "Sair" apaga o banco OPFS inteiro, que guarda URLs de add-on (às vezes
  com chave pessoal). Os add-ons são da conta, então voltam no próximo login. A página da conta
  continua pedindo a senha de novo antes de ações sensíveis (PIN, exclusão).
- **Não definir User-Agent** nas requisições do wasm: no Firefox isso força um preflight que
  alguns add-ons não respondem.
- **Conteúdo misto:** os 121 add-ons da coleção pública do Stremio são https. O impacto fica nos
  add-ons próprios ou de rede local, que não funcionam no navegador, e a tela de add-ons explica
  isso.
- **`tutio-signup`:** a função não respondia ao preflight (405) nem mandava CORS. O lote B
  corrigiu e já está no ar: em 2026-12-21 o preflight de `https://app.tutio.online` volta 204 com
  `Access-Control-Allow-Origin`.
- **Chave do TMDB:** os apps já a embutem. **Decidido (2026-12-20, mantenedor):** a versão web
  leva a mesma chave no bundle, sem passar pelo Worker. Ela é só de leitura, como a dos apps,
  que já qualquer um extrai de um APK. Se o TMDB algum dia pedir outra coisa, as chamadas passam
  pelo Worker sem mudar a interface.

## 5. Fases

| Fase | Entrega | Estimativa (semanas de trabalho focado) |
|---|---|---|
| 0 | Core compilando para wasm32 atrás de `cfg`: hora (`web-time`), timers (`futures-timer` com `select`), reqwest sem `timeout`/`chunk`, `Store::open` sem WAL nem backup em arquivo, `cargo check` do wasm32 no CI. As regras restantes saem do shell para o core | 2–3 |
| 1 | `tutio-web` + worker + dono único + backend web no `api.ts`: entrar, catálogos, detalhes, biblioteca, "Continuar assistindo" e sync, **sem tocar** | 2–3 |
| 2 | Player `<video>`, legendas VTT, `browser_playable`, progresso sincronizado | 2–3 |
| 3 | hls.js e, opcionalmente, mandar a fonte para o app do PC aberto | 1–2 |

**Fase 0, o que sobrou e fechou em 2026-12-21:** todo pedido HTTP do core leva limite de tempo
também no navegador (`rt::Limited`, conferido por `tests/no_native_only_time.rs`); o TMDB como os
apps o pedem (fila, pausa depois de falhas, cache, títulos traduzidos, trailers, pessoa, filtro
infantil) saiu do shell para `tutio_core::tmdb_service`; o lado do aparelho no sync (servidor,
sessão salva, o que um login faz com os dados daqui, um ciclo inteiro) saiu para
`tutio_core::sync::device`; o perfil inicial e os add-ons padrão, para o `Store`.

**Fase 1, pronta em 2026-12-21:** `crates/tutio-web` (os comandos, gêmeo do shell para uma
página: `COMMANDS`, testes nativos com servidor de mentira), `apps/web` (o worker com a trava do
navegador e o build: core por `wasm-bindgen`, worker e interface em modo web; 1,11 MB com brotli,
dentro do N-11) e o backend web em `packages/ui/src/lib/web.svelte.ts` (o que a página responde
sozinha, o que não existe no navegador, a outra aba, o download do backup, o sync a cada 2 min
com a página visível). Mais três regras saíram do shell para o core (`store::switch_profile`,
`import::apply_import`/`restore_backup`, `sync::SyncStatus`), e sair no navegador virou a
R-SYNC-14. **Critério de pronto** (o build de verdade, contra o Supabase local, no navegador;
compilar ou passar no e2e do mock não conta): entrar; os catálogos aparecem; a página de detalhes
abre; pôr e tirar da biblioteca; "Continuar assistindo" mostra o que veio de outro aparelho pelo
sync; recarregar mantém a sessão e os dados (OPFS); uma segunda aba mostra "aberto em outra aba"
e pode assumir; sair apaga o banco do navegador. Todos conferidos em 2026-12-21, e o app também
sob a CSP de produção (`wrangler dev` com `site/app/build.mjs --web`, uma CSP por endereço).
**Ainda não no ar:** o app web toma a raiz de `app.tutio.online`, e isso fica para quando a fase
2 tocar (o passo a passo está em `docs/releasing.md`).

A fase 0 vale por si só: tira regras dos comandos do shell, o que os apps também ganham. As fases
começam **depois** de juntar os ramos desta rodada, porque mexem em `addon.rs`, `aggregate.rs` e
`autopick`, que outros ramos também tocam.

## 6. Requisitos não funcionais novos

| ID | Requisito | Meta |
|---|---|---|
| N-11 | Download inicial do app web (wasm + JS, brotli) | ≤ 2 MB (o estudo mediu 0,71 MB do core sem `wasm-opt`) |
| N-12 | Custo do app web | Zero: só arquivos estáticos; nenhum servidor nosso trabalha por usuário |
| N-13 | Privacidade | Igual a N-7: nada do que se assiste passa pelo `tutio.online` |

## 7. Não verificado no estudo

Comportamento no Firefox e no Android; o preflight por causa do User-Agent no Firefox; AC-3 no
Edge; a versão exata do HLS nativo no Chrome; o `gather` rodando em wasm; a fração de fontes
`http://` nos add-ons de streaming; a suíte nativa de testes com o patch aplicado.
