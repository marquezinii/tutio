# Jornadas, regras de negócio e estados

Referência de **como o Tutio se comporta**, para quem vai mudar um comportamento ou classificar um
relato da rodada de teste (P-4). Desenho e decisões desta rodada:
[`2026-12-20-jornadas-regras-estados-design.md`](../superpowers/specs/2026-12-20-jornadas-regras-estados-design.md).
Personas, jobs e requisitos F-/N-/P-: [spec de produto](../superpowers/specs/2026-12-19-objetivo-produto-requisitos-design.md).
Vocabulário: [`GLOSSARY.md`](../../GLOSSARY.md). Decisões de arquitetura: [`docs/adr/`](../adr/).

**Como ler.** Cada regra tem um ID estável (R-<área>-n) e diz onde o código a faz valer, pelo
arquivo e pela função (nunca por linha). **O código é a fonte da verdade**: quando ele mudar, mude
a regra aqui no mesmo commit. Caminhos curtos: `core` = `crates/tutio-core/src`, `shell` =
`crates/tutio-shell/src`, `ui` = `packages/ui/src`.

## 1. Jornadas

### J-1. Primeira abertura do configurador (até o primeiro vídeo)

O caminho que decide se o app fica. Momento "aha": **o primeiro vídeo toca sem escolher link**.

1. **Boas-vindas** (`ui/lib/components/Welcome.svelte`, só na primeira abertura, E-1): criar
   conta, entrar, continuar sem conta, ou "Já usa o Nuvio ou o Stremio? Trazer meus dados".
   Nada é obrigatório; a conta pode vir depois em Configurações.
2. **Idioma e perfil** são automáticos: o idioma segue o sistema (R-SET-1) e o perfil padrão
   ganha um nome no idioma da pessoa e um avatar sorteado (R-PROF-5).
3. **Home cheia de capas**: o Cinemeta e o OpenSubtitles se instalam sozinhos em segundo plano
   (R-ADD-1). Nenhum dos dois dá vídeo.
4. **Aviso "Ainda não dá para assistir"** (R-ADD-6) com **Importar** e **Addons**.
5. **Importar** (J-4) ou **instalar um add-on** colando a URL do manifesto (R-ADD-2).
6. **Abrir um título e apertar Assistir**: o modo automático escolhe a fonte e toca (J-2).

Becos sem saída conhecidos e o que cada um mostra:

| Situação | O que a pessoa vê | Saída |
|---|---|---|
| Nenhum add-on (removeu todos) | "Nenhum catálogo ainda" + "O Tutio não tem filmes nem séries próprios…" | Instalar addon · Importar do Nuvio ou Stremio |
| Só add-ons sem fontes (primeira abertura) | Aviso "Ainda não dá para assistir" | Importar · Addons · dispensar |
| Assistir sem fonte nenhuma | Erro "Nenhum addon tem uma fonte para este título." | Gerenciar addons · Voltar |
| Todas as fontes falharam | "Nenhuma das {n} fontes testadas funcionou agora." | Escolher outra fonte · Voltar |
| Página de Addons vazia | "Nenhum addon ainda. O Tutio não tem filmes nem séries próprios…" (para quem não é o principal, com a trava: "{dono} ainda não instalou nenhum addon") | Colar o endereço · Importar |
| Lista de add-ons não carregou | "Não foi possível carregar os catálogos…" | Tentar de novo |
| Fileiras todas escondidas | "Todas as fileiras estão escondidas." | Escolher fileiras (Configurações) |
| Biblioteca vazia | "Sua biblioteca está vazia" | Explorar títulos |
| Biblioteca: categoria ou busca sem nada | "Nada nesta categoria ainda." / "Nada encontrado…" | Mostrar tudo / Limpar a busca |
| Explorar sem catálogos | "Nada para explorar ainda" | Instalar addon |
| Explorar: gênero sem títulos | "Nenhum título aqui…" | Mostrar todos os gêneros |
| Busca sem resultado | "Nada encontrado para “…”. Confira a grafia…" | Nenhuma: a grafia é a saída |
| Busca: nenhum add-on faz buscas | "Nenhum dos seus addons faz buscas…" | Gerenciar addons |
| Busca: add-ons fora do ar | "Não deu para falar com seus addons…" | Tentar de novo |
| Detalhe sem fontes | "Nenhum addon instalado tem fontes…" | Gerenciar addons |

### J-2. O espectador assiste (o uso de todo dia)

1. Abre o app; com mais de um perfil, "Quem está assistindo?" (R-PROF-4, E-2).
2. Home: **Continuar assistindo** primeiro (R-LIB-4), depois a biblioteca e os catálogos.
3. Toca num card de Continuar: o player abre **no segundo exato** em que parou (R-LIB-2).
4. Se o link falha, o player tenta o próximo sem perguntar (R-PLAY-2, E-3).
5. No fim do episódio, o próximo entra na fila de Continuar e é oferecido na tela (R-LIB-5).

### J-3. O configurador monta a família

1. Cria a conta (R-SYNC-2) e os perfis da casa, até 8 (R-PROF-1).
2. Instala os add-ons uma vez: valem para todos os perfis e aparelhos da conta (R-ADD-3).
3. Liga a trava em Configurações › Addons para a família toda: só o perfil principal muda os
   add-ons (R-ADD-4).
4. No aparelho de cada parente: instala o Tutio, entra na mesma conta; perfis, add-ons e
   progresso chegam pelo sync (R-SYNC-1).

### J-4. Quem vem do Stremio ou do Nuvio

1. Boas-vindas › "Trazer meus dados", ou Addons › "Usava outro app? Importe seus addons.", ou o
   aviso da home.
2. **Nuvio**: lê os arquivos locais, sem login nem rede. **Stremio**: entra na conta uma vez, só
   para ler add-ons e biblioteca; a senha não fica guardada (R-IMP-1).
3. Resumo antes de confirmar; a importação **soma** ao que já existe, nunca apaga (R-IMP-2).

### J-5. Trocar de aparelho ou de conta

- **Continuar em outro aparelho**: mesma conta; o sync traz a posição (R-SYNC-1, R-LIB-2).
- **Sair da conta**: o que é da conta sai do aparelho; a conta guarda tudo (R-SYNC-5).
- **Apagar a conta**: Configurações › Conta; apaga na nuvem (R-SYNC-6).
- **Sem conta**: exportar e restaurar tudo em JSON (F-9, R-SET-3).

## 2. Regras de negócio

### Conteúdo (R-CONT)

| ID | Regra | Onde |
|---|---|---|
| R-CONT-1 | **O Tutio não tem conteúdo próprio.** Catálogos, detalhes, fontes e legendas vêm todos de add-ons de terceiros. O projeto não hospeda, não indexa e não alimenta nada | ADR 0001; textos `addons.lead`, `home.welcomeText`, `discover.noneText`, `addons.empty` |
| R-CONT-2 | **Metadados podem vir de fábrica; os filmes, nunca.** Como no Stremio, o app já vem com um add-on de catálogo (Cinemeta: capas, sinopses, listas) e um de legendas (OpenSubtitles), para a home não abrir vazia. O que toca vem só de add-ons de fontes que a pessoa adiciona; trazer fontes junto seria distribuir conteúdo de terceiros | R-ADD-1; ADR 0001 |

### Perfis (R-PROF)

| ID | Regra | Onde |
|---|---|---|
| R-PROF-1 | No máximo **8 perfis** por aparelho, o mesmo limite da nuvem. A UI repete o número (`MAX_PROFILES`) e o texto do erro o escreve por extenso; um teste confere que os três batem. Depois de um sync o aparelho pode passar de 8 por um momento, até os perfis de mesmo nome se fundirem | `core/store/mod.rs` `MAX_PROFILES`; `ui/lib/session.svelte.ts`; `scripts/i18n.test.mjs` |
| R-PROF-2 | Cada perfil tem biblioteca, progresso e marcas de visto próprios (F-3). **Add-ons não**: são da conta (R-ADD-3); as configurações e o histórico das fontes são do aparelho | `core/store/migrations.rs` (só `library`, `progress` e `watched` têm `profile_id`) |
| R-PROF-3 | O **perfil principal** é o escolhido pela conta; sem escolha, o primeiro da lista (menor posição, depois o `uid`: o mesmo desempate em todo aparelho e no primeiro registro da conta, para o principal não trocar no primeiro sync). Ele **não pode ser apagado**. O último perfil restante também não | `core/sync/mod.rs` `owner_profile_id`; `shell/commands/profiles.rs` `profile_delete`; `core/store/profiles.rs` `delete_profile` |
| R-PROF-4 | "Quem está assistindo?" aparece uma vez por abertura, só com mais de um perfil. Um perfil sozinho já conta como escolhido (criar o segundo no meio da sessão não expulsa ninguém) | `ui/lib/session.svelte.ts` `loadProfiles`, `askWhoIsWatching` |
| R-PROF-5 | O perfil semeado ganha um nome no idioma da pessoa na primeira abertura; sem avatar escolhido, um avatar é sorteado (só os retratos do projeto) | `ui/routes/+layout.svelte` `nameDefaultProfile`; `ui/lib/session.svelte.ts` |
| R-PROF-6 | Só o perfil principal edita o perfil principal e muda as configurações da conta (a trava, quem é o principal). Com a trava ligada, só ele apaga o perfil de outra pessoa (cada um ainda pode apagar o próprio). A tela só oferece o que essas regras permitem. A chave da trava aparece para o principal mesmo com um perfil só, para a família ser montada já travada | `shell/commands/profiles.rs` `may_edit_profile`, `profile_delete`; `shell/commands/settings.rs`; `ui/routes/settings/+page.svelte` `mayEdit`, `mayDelete` |
| R-PROF-7 | A trava protege **os add-ons e o perfil principal**, não a lista de perfis: qualquer perfil cria um perfil novo (é como a família cresce) | `shell/commands/profiles.rs` `profile_create` |
| R-PROF-8 | Nome obrigatório. Ao digitar, até **24** caracteres (cabe no cartão de perfil). Nomes que chegam por importação podem ser maiores; a nuvem guarda até 48 | `ui/routes/settings/+page.svelte`; `core/sync/outbox.rs` |

### Add-ons (R-ADD)

| ID | Regra | Onde |
|---|---|---|
| R-ADD-1 | A primeira abertura instala **Cinemeta** (catálogos) e **OpenSubtitles** (legendas), em segundo plano. Fica marcado só quando deu certo: sem internet, tenta de novo na próxima abertura. **Nunca** vem add-on de fontes (ADR 0001) | `shell/state.rs` (instalação padrão); `core/store/addons.rs` `mark_default_addon` |
| R-ADD-2 | Instalar é colar a URL do `manifest.json`. Um add-on lento ou quebrado nunca trava a tela: cada um tem seu tempo-limite e os resultados chegam aos poucos | `shell/commands/addons.rs`; `core/aggregate.rs` |
| R-ADD-3 | Add-ons são **da conta**: o mesmo conjunto, na mesma ordem, para todos os perfis e aparelhos. A ordem é prioridade (o primeiro com metadados abastece a página do título) | `core/store/addons.rs`; ADR 0002 |
| R-ADD-4 | Com a **trava** ligada, só o perfil principal instala, remove, liga/desliga ou reordena. Os outros usam e veem "gerenciados por {dono}" | `shell/state.rs` `check_addons_editable`; `shell/commands/addons.rs` `addons_editable` |
| R-ADD-5 | Remover pede um segundo toque (a URL costuma ter chave pessoal, difícil de achar de novo) | `ui/routes/addons/+page.svelte` `remove` |
| R-ADD-6 | Quando **nenhum add-on ligado** declara o recurso `stream`, a home avisa "Ainda não dá para assistir" com Importar e Addons. Some sozinho quando um chega; pode ser dispensado | `ui/lib/sources.ts` `nothingPlays`; `ui/routes/+page.svelte` |
| R-ADD-7 | As sugestões de um toque em Addons são só de conteúdo livre: Cinemeta, Streaming Catalogs (listas), OpenSubtitles, Public Domain Movies (o único de fontes, só domínio público). Nenhum texto do projeto cita add-on cujas fontes não sejam de domínio público | `ui/routes/addons/+page.svelte` `RECOMMENDED` |

### Reprodução e modo automático (R-PLAY)

| ID | Regra | Onde |
|---|---|---|
| R-PLAY-1 | **Modo automático ligado por padrão** (F-1). O manual (escolher a fonte na lista, agrupada por add-on) é uma configuração | `ui/lib/playback.svelte.ts` `sourcePrefs` |
| R-PLAY-2 | O automático junta as fontes de todos os add-ons, dá nota a cada uma e tenta em ordem. Quando uma falha, tenta a próxima **sem perguntar** e avisa o add-on no histórico deste aparelho | `core/autopick/mod.rs`; `ui/routes/player/+page.svelte` `next`, `failed`; [`docs/autopick.md`](../autopick.md) |
| R-PLAY-3 | A nota pesa, nesta ordem: o link poder funcionar (episódio certo, torrent com pares, sem gravação de cinema), a qualidade e o idioma pedidos, o que este aparelho aprendeu (o passado se apaga em dias), a continuidade da série | `core/autopick/mod.rs` |
| R-PLAY-4 | Prazos de um link antes de desistir dele: conectar em 25 s (web) ou 40 s (torrent); primeiro quadro em 20 s (web) ou 35 s (torrent); torrent sem pares por 15 s é pulado | `ui/routes/player/+page.svelte` `next` (`arm`) |
| R-PLAY-5 | **Fim antecipado**: um link que "termina" antes de 90% com mais de 2 min restando é falha, não fim; a próxima fonte retoma dali. **Qualquer outro fim é o fim de verdade** e é salvo como o fim do vídeo: conta como terminado (R-LIB-3) e põe o próximo episódio na fila (R-LIB-5), mesmo que o player tenha parado em 91% | `ui/lib/episodes.ts` `endOf`; `ui/routes/player/+page.svelte` `ended` |
| R-PLAY-6 | Links (que podem ter tokens pessoais) **nunca saem do aparelho**: nem no sync, nem nos relatos | `core/sync/mod.rs`; N-7 |

### Biblioteca, progresso e visto (R-LIB)

| ID | Regra | Onde |
|---|---|---|
| R-LIB-1 | A posição é salva no máximo a cada 10 s, e sempre ao pausar e ao sair; nunca a cada quadro. Uma posição ilegível é ignorada (fica a última boa) | `ui/routes/player/+page.svelte` `saveProgress`; `core/store/progress.rs` `save_progress` |
| R-LIB-2 | Abrir de novo volta à posição salva, a não ser que o vídeo esteja **terminado** (R-LIB-3) ou a pessoa peça "do começo". No modo manual sem fonte salva (começado em outro aparelho: fontes não sincronizam), **Retomar** abre a lista, e a fonte escolhida começa na posição salva | `ui/routes/player/+page.svelte` (`resumable`); `ui/routes/detail/[type]/[id]/+page.svelte` |
| R-LIB-3 | Um vídeo está **terminado** a partir de **92%** da duração; terminar marca como visto. O mesmo limiar na UI e no núcleo | `core/store/model.rs` `FINISHED_AT` (o SQL de `progress.rs` o recebe como parâmetro); `ui/lib/episodes.ts` `FINISHED` |
| R-LIB-4 | **Continuar assistindo**: um card por título (até 20), o mais recente primeiro: o episódio (ou filme) tocado por último, se não terminado e não marcado como visto. Não há progresso mínimo: entra no primeiro salvamento. Tirar o card apaga as posições e mantém as marcas de visto | `core/store/progress.rs` `continue_watching`, `remove_progress`; `shell/commands/library.rs` |
| R-LIB-5 | Terminar um episódio põe o **próximo** na fila de Continuar, na posição 0 (se ele não tiver sido começado). Especiais (temporada 0) nunca são "o próximo" | `ui/routes/player/+page.svelte` `queueNext`; `ui/lib/episodes.ts` `nextEpisode` |
| R-LIB-6 | Assistir de novo um episódio já visto o traz de volta para Continuar, em todos os aparelhos | `core/store/progress.rs` `save_progress` |
| R-LIB-7 | Posições de vídeos terminados **e** marcados como vistos são apagadas (aqui e na nuvem) para o histórico não crescer para sempre | `core/store/progress.rs` `prune_finished_progress` |

### Conta e sync (R-SYNC)

| ID | Regra | Onde |
|---|---|---|
| R-SYNC-1 | Sync é **opcional, grátis e local primeiro**: o app funciona inteiro sem conta; com conta, sincroniza logo depois de abrir e a cada 2 min, só em primeiro plano | `shell/lib.rs` (laço de sync); ADR 0003 |
| R-SYNC-2 | Criar conta manda um **código por e-mail**; a conta só existe depois do código digitado | `shell/commands/sync.rs` `sync_sign_up`, `sync_confirm_sign_up` |
| R-SYNC-3 | Conflito: **a escrita mais recente vence, por registro inteiro** (`updated_at`), nunca por campo. Empate: a exclusão vence; senão, se este aparelho ainda tem a mudança a enviar, fica a dele, e se não, a do servidor. Uma mudança local é sempre datada depois da versão que substitui, para um relógio atrasado não perder | `core/sync/apply.rs`; `core/store/mod.rs` `stamp`; ADR 0003 |
| R-SYNC-4 | Exclusões viajam como marcas e são guardadas por **180 dias**, aqui e no servidor | `core/sync/mod.rs` `TOMBSTONE_DAYS` |
| R-SYNC-5 | **Sair** tenta mandar o que falta (15 s) e guarda uma cópia de segurança local antes; se ainda há pendências e a cópia falha, não sai. Se não deu para enviar, pergunta antes de sair mesmo assim. Depois, perfis, biblioteca e histórico da conta saem do aparelho (a conta guarda), que fica com um perfil novo e os dois add-ons padrão | `shell/commands/sync.rs` `sync_sign_out`; `core/sync/account.rs` |
| R-SYNC-6 | **Apagar a conta** apaga os dados na nuvem; os dados deste aparelho ficam | `shell/commands/sync.rs` `sync_delete_account` |
| R-SYNC-7 | Pode apontar para um Supabase próprio (endereço e chave pública juntos, ou nenhum) | Configurações › Conta; `err.sync_server_incomplete` |
| R-SYNC-8 | **O que sincroniza:** perfis, add-ons (lista, ordem, ligado/desligado), biblioteca, progresso, marcas de visto e as configurações da conta (`account.*`: o perfil principal e a trava). **Nunca:** fontes, idioma, player, aparência, fileiras da home, legendas | `core/keys.rs` `ACCOUNT_PREFIX`; `core/sync/mod.rs` |

### Importação (R-IMP)

| ID | Regra | Onde |
|---|---|---|
| R-IMP-1 | Nuvio: arquivos locais, sem rede nem login; traz perfis, progresso, vistos, biblioteca e add-ons ligados. Stremio: login na API pública dele só para ler add-ons e biblioteca (a senha não é guardada); marcas de visto vêm **só de filmes** (o Stremio guarda os episódios vistos num formato compactado próprio, que não lemos) e tudo vai para o perfil ativo (a conta do Stremio é de uma pessoa só) | `core/import.rs`; `shell/commands/backup.rs` |
| R-IMP-2 | Importar **soma**, nunca apaga. No Nuvio a pessoa escolhe: tudo no perfil ativo, ou cada pessoa no perfil de mesmo nome (criado se faltar; passando de 8, o resto vai para o ativo). Uma posição importada só vence se for mais nova. Nunca muda o perfil principal. Os add-ons importados se juntam aos da conta, a não ser que a trava esteja ligada para quem importa | `shell/commands/backup.rs` `apply_import`, `merge_people`; `core/store/backup.rs` |
| R-IMP-3 | Relatos de add-ons que falharam citam **só o domínio** (a URL pode ter token) | `shell/commands/backup.rs` |

### Configurações e atualização (R-SET, R-UPD)

| ID | Regra | Onde |
|---|---|---|
| R-SET-1 | Idioma: na primeira abertura segue o sistema (inglês quando não há tradução) e fica guardado. Cinco idiomas | `ui/routes/+layout.svelte` `initLocale` |
| R-SET-2 | Trailers do TMDB só são pedidos com a configuração ligada; nomes e sinopses traduzidos só existem em builds com o token do TMDB (sem ele, fica o texto do add-on) | `core/tmdb.rs`; `shell/commands/localize.rs` |
| R-SET-3 | Exportar/restaurar em JSON **soma** ao que existe; a sessão da conta e o perfil ativo nunca entram no arquivo | `core/keys.rs` `is_device_secret`; `shell/commands/backup.rs` |
| R-UPD-1 | A primeira verificação de atualização espera 45 s; depois, a cada **6 h** pelo relógio de parede, só em primeiro plano. Falhou: tenta de novo em 15 min, dobrando até 6 h | `shell/update.rs` `FIRST_CHECK`, `RECHECK`, `RETRY` |
| R-UPD-2 | A atualização baixa e é verificada (assinatura) em segundo plano e instala quando ninguém está usando: no desktop ao fechar, no Android ao ir para o fundo. Nunca no meio de um vídeo | `shell/update.rs` |
| R-UPD-3 | Só quando o Android não deixa instalar sozinho o app avisa: notificação ao sair e, depois de alguns dias, um aviso na home | `shell/update.rs`; `ui/lib/updater.svelte.ts` |

## 3. Máquinas de estado

### E-1. Abertura do app

```
iniciando ──falha ao abrir o banco──► erro de início (tela com o motivo)
    │
    ▼
idioma pronto ──welcome_done ausente e sem conta──► Boas-vindas
    │  (welcome_done ilegível conta como visto: nunca força as boas-vindas em quem já usa)
    │                                                │ criar conta / entrar / sem conta / importar
    │◄──────────────────────── grava welcome_done ◄──┘
    ▼
mais de um perfil e nenhum escolhido? ──sim──► Quem está assistindo? ──► escolhido
    │ não                                                                  │
    ▼◄─────────────────────────────────────────────────────────────────────┘
páginas (recarregam ao trocar de perfil)
```
Onde: `ui/routes/+layout.svelte` (`checkWelcome`, `showGate`), `ui/lib/components/Welcome.svelte`.

### E-2. Home

| Estado | Condição | Mostra |
|---|---|---|
| carregando | lista de catálogos ainda não chegou | destaque em espera |
| falhou | a lista de add-ons não pôde ser lida | "Não deu para carregar" + Tentar de novo |
| sem catálogos | nenhum catálogo oferecido | "Nenhum catálogo ainda" + Instalar add-on · Importar |
| sem fontes | há catálogos, nenhum add-on dá vídeo | fileiras + aviso R-ADD-6 |
| tudo escondido | a pessoa escondeu todas as fileiras | aviso + Escolher fileiras |
| normal | — | destaque (se houver arte larga), Continuar, biblioteca, catálogos |

Onde: `ui/routes/+page.svelte` (`load`).

### E-3. Player (uma tentativa por vez)

```
abrindo ──primeiro quadro──► tocando ◄──► carregando (buffer)
   │  ▲                         │
   │  └──falha/tempo esgotado───┤ (automático: próxima fonte, retoma da posição)
   │                            ├──fim antes de 90%, >2 min restando──► falha (R-PLAY-5)
   │                            └──qualquer outro fim──► terminado ──► próximo episódio (contagem) ou sair
   └──acabaram as fontes──► erro
                              ├─ nenhuma fonte achada ──► Gerenciar addons · Voltar
                              ├─ manual ──► Tentar automático · Outra fonte · Voltar
                              └─ todas falharam ──► Outra fonte · Voltar
```
O motor de torrent fora do ar não culpa nenhum add-on: os links web ainda são tentados.
Onde: `ui/routes/player/+page.svelte` (`status`, `next`, `failed`, `cannotStart`, `ended`).

### E-4. Conta e sync

```
sem conta ──criar──► aguardando código ──código certo──► conectado
    ▲   └──entrar──────────────────────────────────────►    │
    │                                                       │ a cada 2 min: puxa → aplica (mais
    │                                                       │ recente vence) → envia → limpa
    └── sair (envia o pendente; se falhar, pergunta; guarda cópia) ◄┘
```
Onde: `core/sync/mod.rs`, `shell/commands/sync.rs`.

### E-5. Atualização

```
ocioso ──hora da verificação──► verificando ──nada novo──► em dia ──► ocioso
                                    │  └──erro──► nova tentativa em 15 min (dobrando)
                                    ▼
                                baixando (progresso %) ──verificado──► pronta
                                                                        │ ninguém usando
                                                                        ▼
                                                                    instalando
                    (Android sem permissão/bloqueado: "pronta" + motivo, aviso na home)
```
Onde: `shell/update.rs`; `ui/lib/commands.ts` `UpdateStatus` (`busy`, `ready`, `upToDate`,
`error`, `blocked`).
