# Revisão da `dev` antes da próxima versão (2026-12-22)

O que foi revisto: tudo o que a `dev` (`299d5e7`) tem a mais que a `main` (`e32ea5a`), 198 commits
e 398 arquivos. Doze revisores, um por área, leram o código; as correções são acompanhadas aqui.

**Conferência** diz até onde cada achado foi verificado:

- **reproduzido**: o problema foi visto acontecendo (na interface com dados de teste, na `libmpv` do
  app ou num servidor local).
- **conferido**: o revisor traçou no código e o trecho foi lido de novo na conferência final.
- **revisor**: traçado só pelo revisor da área; confirmar antes de corrigir.
- **a confirmar**: plausível; falta um aparelho, um serviço ou uma resposta real.

**Origem**: *regressão* (funcionava na `main`), *novo* (código desta rodada), *antigo* (já está na `main`).

**Estado** (atualizado a cada commit): ⬜ aberto · ✔ `commit` corrigido na `dev` · ⏸ espera algo de
fora (dito no item) · ✖ não era problema (dito no item).

## Situação (2026-12-22, fim do dia)

103 itens (97 da revisão e 6 achados ao corrigir e testar, 4.41 a 4.46): 100 corrigidos na `dev`,
2 que não eram problema e 1 limitação pequena que fica (4.46). Nenhum em aberto. Nada foi publicado.

## Checagens

Depois das correções, tudo passou neste computador: `cargo fmt`; `clippy` (Windows e wasm32);
`cargo test --workspace` (783); os 15 de `live_sync` contra o Supabase local, com a migração nova;
156 testes de scripts; `pnpm check`; 399 testes da interface; os 150 fluxos no navegador; 30 testes
JVM do Android e o `clippy` do Rust do Android.

**No emulador (Android 16, versão de teste deste código):** atualizar por cima de uma versão de
21/12 manteve perfil, biblioteca, listas, vistos, posições e add-ons; o roteiro do Maestro passou; e
foram vistos funcionando a passagem de um episódio para o outro (também na janelinha), legendas com
saltos, os três modos de som num arquivo 5.1, retomar depois de fechar o app, a janelinha com
bloqueio de tela, voltar para o mesmo lugar em Início e todas as telas, com o calendário e o
Descobrir em dados reais.

**Não foi testado**, porque precisa de aparelho ou conta de verdade: um celular Android de verdade
(desempenho, som, Android 8 na janelinha), iPhone/Safari (3.2, 3.6, 3.17 e as legendas com um filme
tocando), instalador real do Windows, placa de som real, Trakt/SIMKL/Discord ao vivo.

## 1. Resolver antes de publicar

| # | Estado | Problema | Onde | Origem | Conferência | Correção |
|---|---|---|---|---|---|---|
| 1.1 | ✔ `9cd32f8` | **PIN pulado em "Quem está assistindo?"**: "Gerenciar perfis" e "Adicionar perfil" entram no último perfil usado sem pedir o PIN | `packages/ui/src/lib/components/ProfileGate.svelte:27` | novo | reproduzido | `manage()` e `add()` passam por `switchProfile(session.active)` e param se ele devolver `false` |
| 1.2 | ✔ `9cd32f8` | **Entrar na conta pelos Ajustes abre o perfil principal sem PIN**. O mesmo acontece quando o perfil em uso é apagado (aqui ou em outro aparelho): cai no primeiro perfil, até saindo de um infantil | `SyncSection.svelte:46-84`, `store/profiles.rs:29`, `commands/profiles.rs:70` | novo | conferido | quando o perfil ativo é substituído e há mais de um, chamar `askWhoIsWatching()` (depende do 1.1) |
| 1.3 | ✔ `d4acc9a` | **PIN ou marca infantil definidos no site antes de o aparelho atualizar nunca chegam a ele**: a versão instalada ignora as colunas novas, mas avança o cursor | `store/migrations.rs:232-241`, `sync/mod.rs` | novo | conferido (dois revisores) | migração v20 que **volta** o cursor `sync.cursor.%.profiles` (não apagar: apagar refaz a junção do primeiro login) |
| 1.4 | ✔ `d4acc9a` | **Excluir a conta e sair, como o site manda, apaga perfis, biblioteca, progresso e listas do aparelho**; o servidor já não tem cópia. Windows e Android guardam um backup `before-sign-out` que o app não menciona; o navegador não guarda nada. O site já está no ar com esse texto | `site/app/src/strings.mjs:82,87`, `commands/sync.rs:373`, `sync/account.rs:59` | regressão | conferido | ao sair, se a conta não existe mais, usar `forget_deleted_account` (existe e só os testes chamam). Corrigir o texto do site já |
| 1.5 | ✔ `42b2fab` | **Trakt**: o app é "Development" (só o dono e até 16 convidados conectam) e o segredo do GitHub é do dia em que ele foi criado. O código vai dentro do instalador | `docs/releasing.md`, `release.yml:261,353` | novo | a confirmar por ti | código de Production no segredo antes do merge, ou apagar o segredo nesta versão e tirar o Trakt dos textos **Feito:** o Trakt ainda não aprovou a Production (Felipe, 2026-12-22): as versões públicas saem só com o SIMKL; os APKs de teste da `dev` continuam com o Trakt. O que repor quando aprovarem está em `docs/releasing.md`. |
| 1.6 | ✔ `ffb0174` | **Importar do Trakt não traz episódio nenhum, só filmes**: a API deixou de mandar as temporadas por padrão | `trackers/trakt.rs:224` | novo | conferido (anúncio oficial do Trakt) | pedir `/sync/watched/shows?extended=progress`; o servidor falso dos testes deve exigir o parâmetro |
| 1.7 | ✔ `ffb0174` | **Conectar Trakt/SIMKL cancela no primeiro erro de rede**; no celular, sair do app para digitar o código pode bastar | `ConnectedServices.svelte:65-77` | novo | conferido (gatilho no Android 15+ a confirmar) | erro de consulta não encerra: tentar até o código expirar e ao voltar para a tela |
| 1.8 | ✔ `ffb0174` | **Filme ou episódio parado entre 80% e 92% some de "Continuar assistindo"** na importação seguinte, em todos os aparelhos | `trackers/mod.rs:58,291`, `store/trackers.rs:325` | novo | conferido | não importar a marca quando há posição inacabada da mesma época, ou mandar pausa em vez de parada nessa faixa |
| 1.9 | ✔ `9dc6f7b` | **Modo de som ou volume acima de 100% escolhido durante o filme se desfaz no próximo avanço** ou troca de áudio; o menu continua mostrando o modo (Windows) | `tutio-player/src/lib.rs:170`, `sound.rs:404` | novo | reproduzido | regravar `af` com `desk.filters()` no evento de seek e na troca de faixa; teste que avança depois de trocar o modo |
| 1.10 | ✔ `412e6f2` | **O Calendário quebra com "500 Internal Error"** quando a mesma série é seguida com dois códigos (Cinemeta e TMDB) | `routes/library/calendar/+page.svelte:52` | novo | reproduzido pelo revisor | chave `metaId + videoId + índice` |
| 1.11 | ✔ `9dc6f7b` | **O app pode congelar** se uma sincronização termina no instante em que a tela lista ou apaga perfis: ordem dos bloqueios invertida | `tutio-shell/src/state.rs:227` | regressão | conferido (dois revisores) | bloquear `store` antes de `profile`, como na `main` |
| 1.12 | ✔ `4fe4bbd` | **Atualização pela metade que não se conserta reinstala sem parar e o Tutio nunca abre**. Raro, mas sem saída: o limite de 3 tentativas não conta ciclos de menos de 30 s | `installs.rs:41,154`, `updater.rs:556` | novo | conferido | reabertura do instalador com `--after-update` e contar toda instalação iniciada em `launch()` |
| 1.13 | ✔ `f842c62` | **Android: com legenda ligada, o vídeo não termina quando acaba** se a última linha passa do fim; acima de 60 s vira erro e a fonte leva a culpa | `SubtitleShift.kt:65` | regressão | conferido (inclusive no Media3 1.9.4) | em `Shifted`, `isEnded()` também quando a trilha final já foi lida inteira **No emulador:** terminou com a última linha passando 2 min 30 s do fim, e ela aparece até lá. |

## 2. Médios

### Contas, perfis e dados

| # | Estado | Problema | Onde | Origem | Conferência | Correção |
|---|---|---|---|---|---|---|
| 2.1 | ✔ `c1b76c2` | O primeiro login apaga em silêncio os gostos do Descobrir e a conexão com Trakt/SIMKL. E quem entra com um perfil de mesmo nome ("Leo") cai no primeiro perfil da conta, não no seu | `sync/account.rs:37-51,155-179` | novo | conferido (três revisores) | mover `tracker_accounts` e `tracker_queue` na junção (`UPDATE OR IGNORE`); num aparelho novo, levar `taste_marks` e a conexão para o perfil principal antes de apagar o padrão; o perfil ativo segue o alvo da junção |
| 2.2 | ✔ `a60a6ef` | O site diz que trocar a senha mantém os aparelhos conectados; o Supabase encerra as outras sessões | `site/app/src/strings.mjs:39,145` | novo | revisor (código do Supabase) | texto: "os outros aparelhos vão pedir para entrar de novo; nada neles se perde" |
| 2.3 | ✔ `a60a6ef` | Backup restaurado não muda a tela; mexer em qualquer opção depois sobrescreve o que voltou | `lib/restore.ts:9`, `lib/ui.svelte.ts`, `lib/playerPrefs.svelte.ts` | antigo | conferido | recarregar aparência, player, fontes, início e idioma depois de importar |
| 2.4 | ✔ `a60a6ef` | Ajustes continua dizendo "qualquer um pode mudar os addons" depois de ligar a trava no site; a nota da conta em Perfis também não acompanha entrar e sair | `routes/settings/+page.svelte:188`, `AccountManageNote.svelte:12` | novo | conferido | `loadAccess()` em `sync-changed` e quando a sessão muda; passar o estado da conta para a nota |
| 2.5 | ✔ `a60a6ef` | Perfil marcado como infantil com o app aberto continua mostrando pôsteres adultos até trocar de página | `routes/+layout.svelte:258`, memória da busca | novo | reproduzido pelo revisor | chave da página = perfil + marca infantil; idem na memória da busca |

### Trakt e SIMKL

| # | Estado | Problema | Onde | Origem | Conferência | Correção |
|---|---|---|---|---|---|---|
| 2.6 | ✔ `ffb0174` | Fechar a janela nos créditos pode perder o "visto": nada espera o envio nem o põe na fila antes; se for na hora de renovar o token do Trakt, perde a conexão | `closing.rs:177`, `commands/trackers.rs:204`, `trackers/mod.rs:883` | novo | dois revisores | pôr a marca na fila **antes** de enviar uma parada a partir de 80% e tirar ao dar certo; o fechamento espera poucos segundos pelos envios em curso |
| 2.7 | ✔ `ffb0174` | Marcar uma temporada reenvia episódios já vistos ao Trakt; cliques rápidos podem mandar o mesmo duas vezes | `trackers/mod.rs:899-985` | novo | revisor | só enfileirar marcas novas aqui; um envio da fila por vez, por perfil e serviço |
| 2.8 | ✔ `ffb0174` | SIMKL baixa a biblioteca inteira a cada mudança, contra as regras deles (risco para o código único do app) | `trackers/simkl.rs:233`, `mod.rs:989` | novo | revisor | mandar a `activity` salva como `date_from` depois da primeira importação |
| 2.9 | ✔ `ffb0174` | Importar anime do SIMKL pode marcar a temporada errada; marcar anime à mão pode cair em outro episódio | `trackers/simkl.rs:235-289`, `mod.rs:189` | novo | a confirmar | importar com `extended=full_anime_seasons` e usar os números do bloco `tvdb`; mandar `use_tvdb_anime_seasons` ao escrever |

### Player e som

| # | Estado | Problema | Onde | Origem | Conferência | Correção |
|---|---|---|---|---|---|---|
| 2.10 | ✔ `9dc6f7b` | Do segundo episódio 5.1 em diante, "Vozes mais claras" e "Noite" tratam o som como estéreo (o MKV diz `unknown6` e o mpv não repete o evento) | `tutio-player/src/sound.rs:283-326` | novo | reproduzido | em `PLAYBACK_RESTART`, ler `audio-params` e `audio-out-params` e entregar ao `Desk` |
| 2.11 | ✔ `9dc6f7b` | 5.1 tocado depois de um estéreo distorce em duas caixas: o app não fica sabendo da saída | `tutio-player/src/sound.rs:327` | novo (a `main` também distorce) | reproduzido | a mesma do 2.10 |
| 2.12 | ✔ `f5f536c` | O player oferece e inicia sozinho um episódio que ainda não estreou | `lib/episodes.ts:54` | antigo | conferido | episódio futuro (`upcoming`) não é próximo para o botão, a preparação e a contagem |
| 2.13 | ✔ `f5f536c` | "Próximo episódio" nos créditos (ou escolher outro no painel) pode tirar a série de "Continuar assistindo" se o seguinte não abrir | `routes/player/+page.svelte:758` | antigo | conferido | `queueNext` antes de `playNext` em `skipToNext` e `pickEpisode` |
| 2.14 | ✔ `f5f536c` | Toque: os controles ficam presos na tela depois de pausar e tocar, ou somem durante o uso | `routes/player/+page.svelte:424` | antigo | reproduzido pelo revisor | `poke()` ao fechar menu, ao voltar a tocar e em todo toque nos controles; não esconder durante o arrasto da barra |
| 2.15 | ✔ `f5f536c` | Fonte que só toca do início grava 0:00 por cima do ponto salvo | `routes/player/+page.svelte:616,448` | novo no navegador, antigo nos apps | reproduzido no navegador | quando havia ponto salvo e o vídeo começa muito antes, segurar os salvamentos periódicos até a pessoa assistir um tempo ou avançar |
| 2.16 | ✔ `f842c62` | Android: filme que acaba na janelinha deixa o próximo título sem botões nem aviso de erro | `PlayerPlugin.kt:744,992` | novo | conferido | `fullscreen(on)` também manda `property("pip", inPip)` **No emulador:** o título seguinte abriu com todos os botões. |
| 2.17 | ✔ `f842c62` | Android: se o sistema recria a tela, a janelinha para de funcionar direito | `PlayerPlugin.kt:179,1190` | novo | conferido (gatilho a confirmar) | `current = this` em `attach()` **No emulador:** recriar a tela ainda perdia o filme: ver 4.45. |

### Navegação e metadados

| # | Estado | Problema | Onde | Origem | Conferência | Correção |
|---|---|---|---|---|---|---|
| 2.18 | ✔ `132ea70` | Botões finais da página do título cortados e inalcançáveis em janela estreita, agora também em português e espanhol | `routes/detail/[type]/[id]/+page.svelte:847` | regressão | reproduzido pelo revisor | `flex-wrap: wrap` em `.actions` fora do celular |
| 2.19 | ✔ `132ea70` | Voltar de um título perde o lugar em Início, Explorar (e as páginas já carregadas) e Biblioteca (e a lista escolhida) | `routes/+page.svelte:25`, `discover:87`, `library:25,48` | antigo | reproduzido pelo revisor | guardar o último estado por perfil no módulo, como a Busca, e devolver a rolagem com as fileiras prontas; lista escolhida no endereço |
| 2.20 | ✔ `132ea70` | Biblioteca: buscar e ordenar de A a Z ignoram o título mostrado (usam o nome original) | `routes/library/+page.svelte:110` | antigo | conferido | procurar nos dois nomes, ordenar pelo mostrado, pedir os nomes da lista toda |
| 2.21 | ✔ `4d32548` | "Dirigido por X" em filmes nos quais X só atuou (e o inverso) | `taste/suggest.rs:360`, `for_you.rs:839` | novo | conferido | decidir por candidato (`facts.director`); em `from_tmdb`, usar `Listed.job`/`character` |
| 2.22 | ✔ `412e6f2` | Calendário diz "nenhuma série para seguir" por até uma hora depois de uma falha de rede | `commands/calendar.rs:42-76`, `tutio-web/src/browse.rs:214`, `episodes.rs:146` | novo | conferido | devolver o total seguido e quantas não carregaram, com "tentar de novo"; série sem cópia pode ser pedida antes de uma hora |
| 2.23 | ✔ `412e6f2` | Abrir o Calendário enquanto o Início o monta dá uma lista incompleta | `commands/calendar.rs:54-76`, `library/calendar/+page.svelte` | novo | revisor | a página usa a mesma promessa do Início; marcar "perguntado" só depois da resposta |
| 2.24 | ✔ `2f62a6e` | A fila do TMDB deixou de ser justa: título, busca e perfil infantil esperam atrás de lotes de cartões | `tmdb_service.rs:133,217` | regressão | revisor | fila por ordem de chegada, com teste de lote de 40 e um pedido avulso |

## 3. Tutio no navegador

Não sai no merge: só vai ao ar com o deploy manual da versão web. Os modos de som ainda não estão
publicados; o resto já pode estar acontecendo em app.tutio.online. Tudo aqui é código novo.

| # | Estado | Problema | Onde | Gravidade | Conferência | Correção |
|---|---|---|---|---|---|---|
| 3.1 | ✔ `62bd16f` | Com um modo de som ligado, o filme pode tocar mudo, e os seguintes também | `lib/webSound.ts:63-90` | alta | reproduzido pelo revisor | uma só promessa em curso para tomar o elemento; quem chega depois só manda o novo modo |
| 3.2 | ✔ `f5f536c` | iPhone: começa mudo e o player não tem botão para ligar o som | `lib/webPlayer.ts:436`, `player/+page.svelte:1347` | alta | conferido (bloqueio do iOS a confirmar) | botão "ligar o som" no toque enquanto estiver mudo |
| 3.3 | ✔ `f5f536c` | Com um modo de som ligado, o primeiro filme fica sem duração e não salva progresso | `lib/webPlayer.ts:425`, `player/+page.svelte:529` | média | reproduzido (dois revisores) | reenviar duração e faixas quando `webPlay` responder |
| 3.4 | ✔ `d73dc36` | Depois de "Usar aqui", a aba mostra um perfil e trabalha como outro (até um com PIN) | `lib/web.svelte.ts:135` | média | reproduzido pelo revisor | recarregar a página depois de tomar a aba |
| 3.5 | ✔ `d73dc36` | "Usar aqui" com filme aberto devolve o progresso para a posição antiga | `lib/web.svelte.ts:147-170` | média | reproduzido pelo revisor | recusar comandos enquanto a aba está "em outro lugar", em vez de guardá-los |
| 3.6 | ✔ `62bd16f` | Fechar a aba perde os últimos segundos e não sincroniza onde parou | `lib/webPlayer.ts:559`, `routes/+layout.svelte:173` | média | revisor | sincronizar em `webStop`; salvar e sincronizar em `pagehide` |
| 3.7 | ✔ `62bd16f` | Clique ou espaço durante "A seguir" recomeça o episódio terminado do zero | `player/+page.svelte:132`, `webPlayer.ts:491` | média | reproduzido pelo revisor | pausar/tocar não faz nada com `v.ended` |
| 3.8 | ✔ `f5f536c` | Um clique durante "Carregando" faz esperar 20 s e culpar a fonte | `player/+page.svelte:139,310` | média | reproduzido pelo revisor | ignorar pausar/tocar antes da primeira imagem |
| 3.9 | ✔ `ff83050` | Arquivo de versão antiga que falta é respondido como HTML e guardado por um ano | `site/app/build.mjs:111`, `site/app/wrangler.jsonc` | média | reproduzido (dois revisores); estrago duradouro a confirmar | 404 sem cache para o que falta em `/_app/` |
| 3.10 | ✔ `62bd16f` | Atraso de legenda não vale para a legenda escolhida depois | `webPlayer.ts:473,531` | baixa | revisor | lembrar o atraso e aplicar quando a faixa carrega ou liga |
| 3.11 | ✔ `62bd16f` | Voltar depois do fim deixa o filme parado com o botão dizendo que toca | `webPlayer.ts:240,261` | baixa | reproduzido pelo revisor | nesse salto, voltar a tocar ou avisar `pause: true` |
| 3.12 | ✔ `62bd16f` | HLS sem `.m3u8` no endereço falha fora do Safari | `webPlayer.ts:344`, `autopick/browser.rs:72` | baixa | revisor | o core diz que é HLS, ou nova tentativa com hls.js depois de erro de formato |
| 3.13 | ✔ `f5f536c` | O próximo episódio esquece a tela cheia | `player/+page.svelte:1145` | baixa | reproduzido pelo revisor | `await isFull()` também no navegador |
| 3.14 | ✔ `f5f536c` | Picture-in-picture deixa a aba sem controles, nem Voltar | `player/+page.svelte:2156` | baixa | reproduzido pelo revisor | esconder os controles só no Android |
| 3.15 | ✔ `cdb9bd0` | Tamanho dos pôsteres não acompanha a janela ao cruzar 720 px | `ui.svelte.ts:53` | baixa | revisor | `apply()` quando `layout.mobile` muda |
| 3.16 | ✔ `d73dc36` | A aba que soltou o Tutio pode tomá-lo de volta na corrida | `web.svelte.ts:130` | baixa | a confirmar | comando de uma aba "em outro lugar" não inicia worker (junto do 3.5) |
| 3.17 | ✔ `62bd16f` | Retomar no Safari pode pular todas as fontes (`seekable` vazio em `loadedmetadata`) | `webPlayer.ts:221` | baixa | a confirmar (Safari) | esperar `seekable` por um instante antes de concluir |
| 3.18 | ✔ `d73dc36` | O navegador pode apagar o banco sem aviso | `web.svelte.ts` | baixa | a confirmar | `navigator.storage.persist()` |
| 3.19 | ✔ `d73dc36` | Banco que não abre não tem saída além de recarregar | `WebNotice.svelte` | baixa | revisor | oferecer começar de novo, com confirmação |
| 3.20 | ✔ `3baf6d4` | Atualização de catálogo em curso ao sair grava endereço de addon no banco novo | `tutio-web/src/browse.rs:76`, `account.rs:337` | baixa | revisor | não gravar se a conta mudou no meio |

## 4. Menores nos apps e no site

| # | Estado | Problema | Onde | Origem | Conferência | Correção |
|---|---|---|---|---|---|---|
| 4.1 | ✔ `3baf6d4` | Perfil infantil ou com PIN apagado e depois revivido por outro aparelho volta sem restrição | `20261220010000_kids_profiles.sql`, `sync/apply.rs:88` | novo | revisor | manter `kids` e `pin` na linha apagada (migração nova; deploy manual) |
| 4.2 | ✔ `3baf6d4` | Uma linha recusada pelo servidor segura as outras do mesmo lote; texto com NUL nunca sobe | `sync/rest.rs:106`, `sync/mod.rs:413` | antigo | conferido em parte | dividir o lote recusado e segurar só a linha culpada; tirar `\0` em `fit_for_cloud` |
| 4.3 | ✔ `a60a6ef` | Restaurar backup deixa listas de fora sem avisar quando não cabem | `store/backup.rs:82,94` | novo | revisor | contar em `MergeCounts` e dizer na mensagem |
| 4.4 | ✔ `a60a6ef` | Restaurar backup não cita os addons que falharam | `lib/restore.ts:12` | antigo | conferido | citar `addonsFailed` e manter a mensagem |
| 4.5 | ✔ `9cd32f8` | A pausa do PIN mostra primeiro um tempo absurdo ("7230 s") | `PinPrompt.svelte:12` | novo | conferido | `now = Date.now()` quando chega resposta |
| 4.6 | ✔ `9cd32f8` | Escolher o perfil depois do guia leva ao Início e não a Addons | `Welcome.svelte:141`, `ProfileGate.svelte:24` | novo | conferido | a tela de perfis fica no endereço em que está quando o guia mandou |
| 4.7 | ✔ `132ea70` | Voltar do Android não fecha o guia reaberto nem o PIN | `Welcome.svelte:188`, `PinPrompt.svelte:42` | novo | revisor | `onBackButtonPress` enquanto abertos |
| 4.8 | ✔ `9cd32f8` | Clique duplo pode criar dois perfis | `ProfileEditor.svelte:40` | antigo | revisor | `busy` em `save()` e `remove()` |
| 4.9 | ✔ `132ea70` | Perfil infantil vê botões de addons em título sem fonte, Explorar e Busca | `detail:682`, `discover:198`, `search:208` | novo | reproduzido pelo revisor | esconder com `isKids()` |
| 4.10 | ✔ `ffb0174` | Recusa da conta ou do app (412, 420, 423) esvazia a fila do Trakt/SIMKL | `trackers/mod.rs:472,971` | novo | revisor | tratar como "tentar depois"; largar só em 400, 404 e 422 |
| 4.11 | ✔ `ffb0174` | Importação que termina depois de desconectar ou sair ainda grava | `trackers/mod.rs:1014` | novo | revisor | reler a conexão sob o mesmo bloqueio e parar se mudou |
| 4.12 | ✔ `ffb0174` | O que foi desmarcado volta como visto depois de 180 dias | `store/trackers.rs:328`, `sync/mod.rs:466` | novo | revisor | guardar as marcas de exclusão de "visto" enquanto houver serviço conectado |
| 4.13 | ✔ `ffb0174` | "Visto" que falhou espera até 6 h em vez de 1 min | `shell/lib.rs:436`, `trackers/mod.rs:1062` | novo | revisor | conferir a fila vencida no laço de um minuto |
| 4.14 | ✔ `66d6461` | "Assistindo" não volta se o Discord reinicia no meio do filme | `discord.rs:174` | novo | revisor | reenviar o mesmo aviso de tempos em tempos |
| 4.15 | ✔ `f5f536c` | O botão de pular abertura cobre parte do menu de velocidade | `player/+page.svelte:1484` | novo | reproduzido pelo revisor | esconder também com o menu de velocidade aberto |
| 4.16 | ✔ `f5f536c` | "S0 E5" no player em séries sem temporada | `player/+page.svelte:227,1330` | antigo | revisor | "Episódio N" quando a série não tem temporadas |
| 4.17 | ✔ `0c422a0` | "Pular abertura" engole a cena inicial quando há capítulos "Intro" e "OP" | `core/src/skip.rs` `from_chapters` | novo | revisor | juntar vizinhos só nos créditos; ignorar "Intro" ao lado de um nome de abertura |
| 4.18 | ✔ `5bbaf34` | Anime do Kitsu pode abrir o arquivo errado de um pacote | `playback/play.rs` `season_episode` | antigo | revisor | para códigos que não são `tt…`/`tmdb`, casar só pelo número do episódio |
| 4.19 | ✖ | Atalhos do teclado podem não responder depois de restaurar a janela minimizada | `minimized.rs:16` | possível regressão | a confirmar | se confirmar, `MoveFocus` depois de mostrar o WebView **Conferido** no Windows, com uma cópia de teste e teclas de verdade: em 34 restaurações com a janela na frente, a tecla chegou à página em todas, também quando ela voltou já com o foco (como no Alt+Tab). |
| 4.20 | ✔ `f842c62` | Android: janelinha escura com play morto no fim do filme | `PlayerPlugin.kt:756,691` | novo | conferido em parte | em `stop()` com `inPip`, mandar a tarefa para trás; ignorar play sem `url` **Feito de outro jeito:** a janelinha fecha quando a tela do player fecha; no `stop()` ela fecharia entre duas fontes. **No emulador:** a janelinha fechou sozinha no fim do último episódio. |
| 4.21 | ✔ `f842c62` | Android 8: bloquear a tela com a janelinha aberta a deixa sem tocar | `PlayerPlugin.kt:1040` | novo | a confirmar | `onRestart` chama `pipChanged(true)` quando ainda está na janelinha **No emulador:** no Android 16, depois do bloqueio, o play da janelinha voltou a tocar; no Android 8 não foi testado. |
| 4.22 | ✔ `f842c62` | Android: 4.0 e 6.1 podem sair nas caixas erradas | `SoundDsp.kt:107,212` | antigo | a confirmar | 4 canais = L R C S; 7 = central traseiro antes dos laterais **Feito:** 6.1. **Fica como está:** 4.0, porque o Media3 só diz quantos canais há, não quais. |
| 4.23 | ✖ | Instalação ao abrir que é morta por antivírus não reabre o Tutio | `installer/hooks.nsh`, `updater.rs:556` | novo | a confirmar | `.onInstFailed` reabre com `--after-update` **Conferido:** instalador morto pelo antivírus não roda aviso nenhum (o `.onInstFailed` só vale para uma parada própria, que já reabre o Tutio). Na abertura seguinte o Tutio abre normal. |
| 4.24 | ✔ `4d32548` | O que se sabe de um título nunca é relido: "porque você terminou X" com temporada nova em curso | `for_you.rs:472`, `taste/mod.rs:475` | novo | revisor | reler quando houver página mais nova; não aprender de página sem `country` |
| 4.25 | ✔ `4d32548` | Um título sem gênero, elenco e direção refaz a busca do "Para você" a cada visita | `for_you.rs:200,472,491` | novo | revisor | pôr em `unknown` o que voltou vazio |
| 4.26 | ✔ `4d32548` | Sugestões de addon removido ficam, às vezes para sempre | `for_you.rs:311` | novo | revisor | guardar a lista de addons com o conjunto; mudou, refazer sem juntar; "não achou" conta como resposta |
| 4.27 | ✔ `4d32548` | A primeira lista ruim de "títulos de que você gosta" vale uma semana | `for_you.rs:372` | novo | revisor | guardar por uma semana só se a maioria respondeu |
| 4.28 | ✔ `4a97f99` | O melhor resultado pode mostrar um homônimo | `relevance.rs:503` | novo | revisor | procurar a outra cópia só nas outras fileiras |
| 4.29 | ✔ `c05c58d` | "Novo episódio" pode faltar por fuso quando o addon manda só o dia | `episodes.rs:171` | novo | revisor | comparar dias quando a data não tem hora |
| 4.30 | ✔ `4d32548` | "Para você" pode sugerir filme que não estreou | `suggest.rs:634` | novo | a confirmar | olhar `released` quando vier |
| 4.31 | ✔ `132ea70` | Sair da Busca antes da resposta a deixa carregando para sempre | `search/+page.svelte:33,121` | regressão | reproduzido pelo revisor | ao montar, buscar de novo se a memória não tem resposta |
| 4.32 | ✔ `132ea70` | Esc não fecha "Listas" logo ao abrir | `ListPicker.svelte:117` | novo | reproduzido pelo revisor | `onkeydown` no `.picker` |
| 4.33 | ✔ `412e6f2` | Marcas de "novo episódio" podem faltar ou trocar ao mudar de perfil | `newEpisodes.svelte.ts:26`, `calendar/+page.svelte:18` | novo | a confirmar | promessa por perfil; a página guarda o perfil de quem pediu |
| 4.34 | ✔ `2f62a6e` | Página de pessoa pode quebrar com créditos repetidos | `person/+page.svelte:109`, `tmdb_service.rs:427` | novo | a confirmar | tirar repetidos por tipo e código depois do IMDb |
| 4.35 | ✔ `ff83050` | Quem usa em espanhol, francês ou alemão cai na conta em português | `site/worker.js`, `AccountManageNote.svelte:8`, `Welcome.svelte:27` | novo | conferido | os apps abrem `/conta` ou `/en/account`; inglês quando o navegador só fala outra língua |
| 4.36 | ✔ `ff83050` | "A lista foi atualizada" sem atualizar, na página da conta | `site/app/src/ui.mjs` `busy()` | novo | revisor | em `profile_gone`, recarregar o painel com a mensagem |
| 4.37 | ✔ `9a64105` | A política promete avisar antes de mudança importante e nada avisa | `site/build.mjs` | novo | revisor | decisão do Felipe: aviso único no app, ou mudar a promessa **Feito:** a política diz onde ver cada mudança e promete só o que dá para cumprir: e-mail antes de usar os dados da conta para outra coisa ou compartilhá-los. |
| 4.38 | ✔ `ff83050` | A política omite o código de login por e-mail e o que os addons recebem do histórico; o prazo de dois dias dos IPs depende de um novo cadastro | `site/build.mjs:418,498`, R-DESC-10 | novo / antigo | revisor | completar os textos e a regra; suavizar o prazo ou agendar a limpeza |
| 4.39 | ✔ `9a64105` | Botão Sponsor aponta para conta sem página de patrocínio; `ko-fi.com/tutio` a confirmar | `.github/FUNDING.yml` | novo | conferido (Sponsors) | tirar a linha `github:` até a página existir; Felipe confirma o Ko-fi **Feito:** o Ko-fi é `ko-fi.com/vemryx`; a linha do GitHub volta quando a página existir. |
| 4.40 | ✔ `201c74d` | Os dados de teste da interface escondem falhas: entrar na conta não traz perfis nem avisa, importar backup só falha, trocar e apagar perfil não seguem as regras | `lib/mock.ts` | novo | revisor | aproximar do Rust o que cada correção tocar |
| 4.41 | ✔ `0393993` | O próximo episódio (ou outro título) pode abrir parado no primeiro quadro: no fim do arquivo o mpv se pausa, e se pausava de novo entre o "tocar" e o "abrir" do Tutio | `tutio-player/src/lib.rs` `load`, `play.rs:196` | antigo | reproduzido | tocar depois de abrir **Achado** porque um teste de som travava com o computador ocupado |
| 4.42 | ✔ `3baf6d4` | Primeira entrada na conta num aparelho novo: o perfil em uso virava o primeiro da lista em vez do principal, conforme a ordem dos códigos dos perfis | `sync/mod.rs` `apply_pull` | novo | reproduzido | guardar quem usa o aparelho antes de os perfis da conta chegarem |
| 4.43 | ✔ `a69e799` | Tocar num título e logo em seguida em Início (ou voltar) deixava a tela presa na página do título, com o endereço da outra | `routes/+layout.svelte` `onNavigate` | novo (visto no CI) | reproduzido, sempre | a página só é desenhada se a navegação ainda for a atual |
| 4.44 | ✔ `a69e799` | Num celular lento, voltar para Início parava uma tela mais abaixo, em cerca de 1 a cada 3 vezes: complemento do 2.20 | `routes/+layout.svelte` | novo (visto no CI) | reproduzido (processador 4x mais lento) | desligar a "âncora de rolagem" do navegador na página para a qual se volta |
| 4.45 | ✔ `1a28045` | Android: quando o sistema muda o próprio visual (modo de navegação, cores do papel de parede), a tela do Tutio era recriada: o filme se perdia e a janelinha mostrava Início | `AndroidManifest.xml` | antigo, completa o 2.17 | reproduzido no emulador | `assetsPaths` em `configChanges`: o app não é mais recriado |
| 4.46 | ✖ | Android: pular para o meio da **última** linha da legenda não a mostra; todas as outras aparecem | `SubtitleShift.kt` | não comparado com a versão pública | reproduzido no emulador | **Fica como está:** só afeta a última linha do arquivo, e só para quem pula para dentro dela; parece vir da leitura de legendas do Media3 |

## 5. O que está são

- **Release:** o merge publica Windows e Android juntos, com número maior que o instalado; não há como
  sair um sem o outro. Os segredos usados existem, os feeds continuam compatíveis.
- **Atualização normal** da versão instalada para esta e desta para a próxima; assinatura, download e
  fechamento.
- **Migrações do banco** v15 a v19, inclusive interrompidas no meio e na volta à versão antiga.
- **Comandos:** nomes, argumentos e permissões da interface batem com o Rust nos dois apps.
- **Regras de acesso no Supabase:** uma conta não lê nem escreve a de outra.

## 6. Ordem dos passos manuais

1. Trakt (1.5): nada a fazer agora, esta versão sai sem ele.
2. Site (`node site/build.mjs`, `pnpm wrangler deploy` em `site/`) antes do merge: a política no ar diz
   menos do que o app novo manda ao TMDB.
3. Merge de `dev` em `main`.
4. Versão web e página da conta, do artefato do CI, já com 1.4, 2.2 e a seção 3 corrigidos. O texto de
   1.4 vai junto ou depois da versão, não antes: ele manda escolher "manter tudo neste aparelho", que só
   a versão nova oferece.
5. Supabase: a migração `20261222000000` (perfil excluído mantém PIN e marca infantil, 4.1), com `pnpm
   supabase db push`. Pode ir antes ou depois da versão: todas funcionam com e sem ela.
