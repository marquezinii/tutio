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

O caminho que decide se o app fica. Momento "aha": **o primeiro vídeo toca sem escolher fonte**.

1. **Idioma e perfil** são automáticos: o idioma segue o sistema (R-SET-1) e o perfil inicial
   ganha um nome no idioma da pessoa e um avatar sorteado (R-PROF-5).
2. **Configuração guiada** (`ui/lib/components/Welcome.svelte`, só na primeira abertura, E-1;
   reaberta em Ajustes › Perfis › "Configurar de novo"). No máximo três passos, cada um pode ser
   pulado ("Próximo"), e "Pular configuração" leva à home a qualquer momento (R-SET-5):
   1. **Traga seus addons**: importar do Stremio ou do Nuvio ali mesmo (o mesmo painel da página
      Importar, J-4), "Adicionar um addon" (Addons abre quando a configuração termina, para
      colar o endereço), entrar numa conta que já existe, ou restaurar um backup. No navegador,
      entrar na conta vem primeiro (quem chega ali costuma já usar o Tutio em outro aparelho) e
      só o Stremio pode ser importado (o Nuvio é lido de uma pasta do computador).
   2. **Quem assiste?**: os perfis com retrato, criados e editados com o mesmo editor de Ajustes
      (R-PROF-1, R-PROF-5).
   3. **A família em todo aparelho**: o que o sync faz, criar conta ou entrar (R-SYNC-2), e uma
      linha dizendo que PINs, perfis infantis e a trava dos addons ficam na conta em
      tutio.online (link para `https://tutio.online/account`, abre no navegador).

   No fim, a home; ou Addons, se a pessoa escolheu "Adicionar um addon". Quem entrou numa conta
   durante a configuração e ficou com mais de um perfil vê "Quem está assistindo?" (R-PROF-4).
3. **Home cheia de capas**: o Cinemeta e o OpenSubtitles se instalam sozinhos em segundo plano
   (R-ADD-1). Nenhum dos dois dá vídeo.
4. **Aviso "Ainda não dá para assistir"** (R-ADD-6) com **Importar** e **Addons**.
5. **Importar** (J-4) ou **instalar um add-on** colando o endereço dele (R-ADD-2).
6. **Abrir um título e apertar Assistir**: o modo automático escolhe a fonte e toca (J-2).

Becos sem saída conhecidos e o que cada um mostra:

| Situação | O que a pessoa vê | Saída |
|---|---|---|
| Nenhum add-on (removeu todos) | "Nenhum catálogo ainda" + "O Tutio não tem filmes nem séries próprios…" | Instalar addon · Importar do Nuvio ou Stremio |
| Só add-ons sem fontes (primeira abertura) | Aviso "Ainda não dá para assistir" | Importar · Addons · dispensar |
| Assistir sem fonte nenhuma | Erro "Nenhum addon tem uma fonte para este título." | Gerenciar addons · Voltar |
| Todas as fontes falharam | "Nenhuma das {n} fontes testadas funcionou agora." | Escolher outra fonte · Voltar |
| Página de Addons vazia | "Nenhum addon ainda. O Tutio não tem filmes nem séries próprios…" (para quem não é o principal, com a trava: "{nome do principal} ainda não instalou nenhum addon") | Colar o endereço · Importar |
| Lista de add-ons não carregou | "Não foi possível carregar os catálogos…" | Tentar de novo |
| Fileiras todas escondidas | "Todas as fileiras estão escondidas." | Escolher fileiras (Ajustes) |
| Biblioteca vazia | "Sua biblioteca está vazia" | Explorar títulos |
| Biblioteca: categoria ou busca sem nada | "Nada nesta categoria ainda." / "Nada encontrado…" | Mostrar tudo / Limpar a busca |
| Calendário sem séries para acompanhar | "Nenhuma série para acompanhar ainda" | Explorar títulos |
| Calendário sem episódios no período | "Nada novo este mês" | Nenhuma: é a resposta |
| Página de pessoa sem resposta (TMDB fora do ar, nome não achado) | "Não deu para achar informações sobre {nome} agora." | Tentar de novo · Voltar |
| Explorar sem catálogos | "Nada para explorar ainda" | Instalar addon |
| Explorar: gênero sem títulos | "Nenhum título aqui…" | Mostrar todos os gêneros |
| Para você: sem histórico | "Escolha alguns títulos de que você gosta" | Escolher 3 · Ver minhas sugestões |
| Para você: nenhum add-on com catálogo | "Nenhum addon para buscar sugestões" | Instalar addon (não no perfil infantil) |
| Para você: ninguém respondeu e nada guardado | "Não foi possível buscar sugestões" | Tentar de novo |
| Para você: ninguém respondeu, com sugestões guardadas | A página, com "Não foi possível falar com seus addons…" | Nenhuma: as guardadas valem |
| Para você: nada mais a sugerir | "Nada novo para sugerir agora" | Explorar · Ajustar |
| Para você: perfil infantil sem classificações | "Nada para mostrar neste perfil infantil" e o porquê | Nenhuma ali: um adulto resolve |
| Busca sem resultado | "Nada encontrado para “…”. Confira a grafia…" | Nenhuma: a grafia é a saída |
| Busca: nenhum add-on faz buscas | "Nenhum dos seus addons faz buscas…" | Gerenciar addons |
| Busca: add-ons fora do ar | "Não deu para falar com seus addons…" | Tentar de novo |
| Detalhe sem fontes | "Nenhum addon instalado tem fontes…" | Gerenciar addons |

### J-2. O espectador assiste (o uso de todo dia)

1. Abre o app; com mais de um perfil, "Quem está assistindo?" (R-PROF-4, E-2).
2. Home: **Continuar assistindo** primeiro (R-LIB-4), depois a biblioteca e os catálogos.
3. Toca num card de Continuar: o player abre **no segundo exato** em que parou (R-LIB-2).
4. Se a fonte falha, o player tenta a próxima sem perguntar (R-PLAY-2, E-3).
5. No fim do episódio, o próximo entra na fila de Continuar e é oferecido na tela (R-LIB-5).

### J-3. O configurador monta a família

1. Cria a conta (R-SYNC-2) e os perfis da casa, até 8 (R-PROF-1).
2. Instala os add-ons uma vez: valem para todos os perfis e aparelhos da conta (R-ADD-3).
3. Em **Minha conta** (tutio.online/account, no navegador) liga a trava dos add-ons, para só o
   perfil principal mudá-los (R-ADD-4), põe PINs (R-PROF-9) e marca os perfis infantis
   (R-PROF-10). O app mostra e aplica; não muda nada disso.
4. No aparelho de cada parente: instala o Tutio, entra na mesma conta; perfis, add-ons e
   progresso chegam pelo sync (R-SYNC-1).

### J-4. Quem vem do Stremio ou do Nuvio

1. Configuração guiada, passo 1 › "Importar do Stremio ou do Nuvio", ou Addons › "Usava outro
   app? Importe seus addons.", ou o aviso da home.
2. **Nuvio**: lê os arquivos locais, sem login nem rede. **Stremio**: entra na conta uma vez, só
   para ler add-ons e biblioteca; a senha não fica guardada (R-IMP-1).
3. Resumo antes de confirmar; a importação **soma** ao que já existe, nunca apaga (R-IMP-2).

### J-5. Trocar de aparelho ou de conta

- **Continuar em outro aparelho**: mesma conta; o sync traz a posição (R-SYNC-1, R-LIB-2).
- **Sair da conta**: o que é da conta sai do aparelho; a conta guarda tudo (R-SYNC-5).
- **Trocar a senha** e **excluir a conta**: em Minha conta (tutio.online/account), no navegador,
  como na Netflix; excluir apaga na nuvem (R-SYNC-6, R-SYNC-13).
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
| R-PROF-1 | No máximo **8 perfis** por aparelho, o mesmo limite da nuvem. A UI repete o número (`MAX_PROFILES`) e o texto do erro o escreve por extenso; um teste confere que os três batem. Ao entrar numa conta, um aparelho que já tinha perfis fica com os seus e os da conta (os de mesmo nome se fundem), mesmo passando de 8: a nuvem guarda 8 e os outros ficam só neste aparelho | `core/store/mod.rs` `MAX_PROFILES`; `ui/lib/session.svelte.ts`; `scripts/i18n.test.mjs`, `scripts/model.test.mjs` (o limite do servidor) |
| R-PROF-2 | Cada perfil tem biblioteca, progresso e marcas de visto próprios (F-3). **Add-ons não**: são da conta (R-ADD-3); as configurações e o histórico das fontes são do aparelho | `core/store/household.rs` `PER_PROFILE_TABLES` (`library`, `progress`, `watched`) |
| R-PROF-3 | O **perfil principal** é o escolhido pela conta; sem escolha, o primeiro da lista (menor posição, depois o `uid`: o mesmo desempate em todo aparelho, na lista da tela e no primeiro registro da conta, para o principal não trocar no primeiro sync; bancos de versões antigas com posições empatadas são renumerados uma vez pela ordem que elas mostravam, a do id local, para o principal não trocar com a atualização). Ele **não pode ser apagado** neste aparelho, por nenhum comando. Uma exclusão que chega pelo sync (de um aparelho de versão antiga) passa, e o primeiro da lista vira o principal. O último perfil restante também não | `core/store/household.rs` `main_profile_id`, `PROFILE_ORDER`; `core/store/migrations.rs` v14; `core/store/profiles.rs` `delete_profile`; `core/sync/mod.rs` `settle_main_profile` |
| R-PROF-4 | "Quem está assistindo?" aparece uma vez por abertura, só com mais de um perfil. Um perfil sozinho já conta como escolhido (criar o segundo no meio da sessão não expulsa ninguém). **Volta a aparecer quando o app passa sozinho para outro perfil**: o que estava em uso foi apagado (aqui ou em outro aparelho), ou entrar numa conta o trocou pelo primeiro dela. A resposta fica guardada com o perfil escolhido, e recarregar a página só a aproveita para esse mesmo perfil | `ui/lib/session.svelte.ts` `loadProfiles`, `askWhoIsWatching`; `ui/routes/+layout.svelte` `showGate` |
| R-PROF-5 | O perfil inicial ganha um nome no idioma da pessoa na primeira abertura; sem avatar escolhido, um avatar é sorteado entre os retratos do projeto (a pessoa também pode escolher a inicial do nome sobre a cor) | `ui/routes/+layout.svelte` `nameDefaultProfile`; `ui/lib/avatars.ts` `profileAvatar` |
| R-PROF-6 | Só o perfil principal edita o perfil principal e muda as configurações da conta que o app ainda grava (quem é o principal). Sair da conta continua livre: afeta só este aparelho. Com a trava ligada, só ele apaga o perfil de outra pessoa (cada um ainda pode apagar o próprio). A tela só oferece o que essas regras permitem. A trava, a senha e **excluir a conta** ficam na página da conta (R-SYNC-13), que vale para quem tem a senha da conta, não para um perfil | `core/store/household.rs` `may_edit_profile`, `check_profile_delete`, `may_manage_account`; `shell/commands/settings.rs`; `ui/lib/household.ts` `mayEditProfile`, `mayDeleteProfile` (Ajustes e a configuração guiada) |
| R-PROF-7 | A trava protege **os add-ons e o perfil principal**, não a lista de perfis: qualquer perfil cria um perfil novo (é como a família cresce) | `shell/commands/profiles.rs` `profile_create` |
| R-PROF-8 | Nome obrigatório, sem espaços nas pontas. Ao digitar, até **24** caracteres (cabe no cartão de perfil). Nomes que chegam por importação podem ser maiores, até **48**, o limite da nuvem: o núcleo corta aí ao criar e ao editar, para o nome não ficar diferente entre os aparelhos (um nome longo salvo antes de 2026-12-20 só é cortado quando alguém o edita). "Mesmo nome" (sync, importação) não conta espaços nas pontas nem maiúsculas, acentos inclusive | `core/store/household.rs` `profile_name`, `same_profile_name`; `ui/routes/settings/+page.svelte`; `scripts/model.test.mjs` |
| R-PROF-9 | **PIN do perfil** (F-11): um perfil pode ter um PIN de 4 a 6 números. Escolher esse perfil (em "Quem está assistindo?", no menu de perfis ou em Ajustes) pede o PIN, toda vez, mesmo se ele já for o perfil em uso. "Gerenciar perfis" e "Adicionar perfil" em "Quem está assistindo?" abrem os Ajustes com o perfil usado por último, e também pedem o PIN dele. **5 PINs errados seguidos** pausam aquele perfil por 30 s, e cada erro depois da pausa a dobra (até 5 min); o PIN certo zera a contagem. A contagem e a pausa ficam guardadas no aparelho (fechar e abrir o app não encerra a pausa; nunca sincronizam nem vão para backup; a tela não consegue lê-las nem apagá-las), pelo relógio do aparelho: atrasar o relógio nunca alonga uma pausa além do tamanho dela (e nunca trava para sempre), adiantar encerra antes, porque é trava de conveniência. O PIN é criado, trocado e tirado **só na página da conta** (tutio.online/account): o app não tem editor, só confere, e nunca envia o PIN ao servidor (nem um aparelho de versão antiga consegue apagá-lo). Sem conta, não existe PIN (sair da conta tira os PINs do aparelho). **É uma trava de conveniência contra crianças e parentes, não segurança**: quem tiver o banco do aparelho ou as linhas da conta descobre um PIN de 6 números em segundos | `core/store/pin.rs` `PinTries::unlock`, `verify_pin`; `core/keys.rs` `pin_tries`; `shell/commands/profiles.rs` `profile_switch`; `core/sync/apply.rs` `adopt_profile_lock`; `core/sync/account.rs` `forget_account`; `site/app/src/account.mjs` `setPin`, `hashPin`; `ui/lib/session.svelte.ts` `switchProfile`; `ui/lib/components/PinPrompt.svelte`; `supabase/migrations/20261220000000_profile_pin.sql` |
| R-PROF-10 | **Perfil infantil** (F-11): marcado **só na página da conta** (tutio.online/account), como o PIN; sem conta não existe, e o app nunca envia a marca (nem um aparelho antigo a apaga). Ele vê só títulos com **classificação para crianças** no país do idioma do app (pt-BR → Brasil: L e 10; en → EUA: G, PG, TV-Y, TV-Y7, TV-G, TV-PG; e também Reino Unido, Alemanha, França, Espanha, Portugal), e o título precisa passar **no país do idioma e nos EUA** quando os dois o classificaram (só um classificou: vale esse; dentro de um país, vale a classificação mais rígida); **sem classificação conhecida, o título some**. Trocar de idioma nunca afrouxa o filtro, e o perfil infantil nem pode trocar o idioma nem desligar "Títulos e capas no seu idioma" (o app recusa; a tela nem oferece). As classificações vêm do TMDB (guardadas um mês; "sem classificação", dois dias) e valem para catálogos, busca, página do título, fontes, Continuar assistindo, biblioteca, o calendário (e o selo de episódio novo), a filmografia da página de elenco e o Descobrir (sugestões, motivos e opiniões, R-DESC-10); o que não chega em 4 s fica de fora daquela vez. Sem TMDB no build, com "Títulos e capas no seu idioma" desligado ou com o TMDB fora do ar, ele não vê nada e o início diz por quê. Não instala nem muda complementos, não cria, edita nem apaga perfis, não entra em conta nenhuma (nem por senha, nem por código, nem criando uma), não sai da conta, não troca o servidor, não importa nem restaura backup (a tela nem oferece). **Sair dele** para um perfil que não é infantil e não tem PIN pede o **PIN do perfil principal**, se ele tiver ("peça a um adulto"); sem PIN nenhum, a saída é livre. O perfil principal nunca é infantil (a marca nele é ignorada, para a casa nunca ficar sem quem a administre). Trava de conveniência, não segurança | `core/kids.rs` `for_children`; `core/tmdb_service.rs` `kids_allowed`, `check_kids_title`; `core/store/household.rs` `is_kids`, `may_manage_device`, `may_set_setting`, `page_setting_refusal`, `pin_guard`; `shell/commands/settings.rs` `setting_set`; `shell/commands/profiles.rs` `profile_switch`, `kids_status`; `core/tmdb_service.rs` `person_for`; `ui/lib/session.svelte.ts` `isKids`; `site/app/src/account.mjs` `setKids`; `supabase/migrations/20261220010000_kids_profiles.sql` |

### Add-ons (R-ADD)

| ID | Regra | Onde |
|---|---|---|
| R-ADD-1 | A primeira abertura instala **Cinemeta** (catálogos) e **OpenSubtitles** (legendas), em segundo plano. Fica marcado só quando deu certo: sem internet, tenta de novo na próxima abertura. **Nunca** vem add-on de fontes (ADR 0001) | `core/store/addons.rs` `pending_default_addons`, `settle_default_addon`; `shell/state.rs` `offer_default_addons` |
| R-ADD-2 | Instalar é colar a URL do `manifest.json`. Um add-on lento ou quebrado nunca trava a tela: cada um tem seu tempo-limite e os resultados chegam aos poucos | `shell/commands/addons.rs`; `core/aggregate.rs` |
| R-ADD-3 | Add-ons são **da conta**: o mesmo conjunto, na mesma ordem, para todos os perfis e aparelhos. A ordem é prioridade (o primeiro com metadados abastece a página do título) | `core/store/addons.rs`; ADR 0002 |
| R-ADD-4 | Com a **trava** ligada, só o perfil principal instala, remove, liga/desliga ou reordena. Os outros usam e veem "gerenciados por {nome do principal}". A trava é **da conta** e só muda na página da conta (tutio.online/account), como o PIN: o app a lê e aplica, mas não a grava (`account_page`), não a envia ao servidor (nem depois de marcar tudo para subir), e backup nenhum a leva ou restaura; um aparelho antigo que a envie mais velha é descartado pelo servidor, e cada aparelho toma a da conta como ela está, seja qual for a data da cópia dele. **Sem conta não há trava**: um aparelho sem sessão ignora a que uma versão antiga deixou nos ajustes. Ajustes mostram o estado e onde mudar | `core/store/household.rs` `may_change_addons`, `family_locked`; `core/keys.rs` `set_on_account_page`, `travels_in_backup`; `core/sync/outbox.rs` `outbox`; `core/sync/apply.rs` `apply_settings`; `core/store/household.rs` `page_setting_refusal` (called by `shell/commands/settings.rs` `setting_set`); `shell/state.rs` `check_family_lock`; `shell/commands/addons.rs` `addons_editable`; `site/app/src/account.mjs` `setFamilyLock` |
| R-ADD-5 | Remover pede um segundo toque (a URL costuma ter chave pessoal, difícil de achar de novo) | `ui/routes/addons/+page.svelte` `remove` |
| R-ADD-6 | Quando **nenhum add-on ligado** declara o recurso `stream`, a home avisa "Ainda não dá para assistir" com Importar e Addons. Some sozinho quando um chega; pode ser dispensado | `ui/lib/sources.ts` `nothingPlays`; `ui/routes/+page.svelte` |
| R-ADD-7 | As sugestões de um toque em Addons são só de conteúdo livre: Cinemeta, Streaming Catalogs (listas), OpenSubtitles, Public Domain Movies (o único de fontes, só domínio público). Nenhum texto do projeto cita add-on cujas fontes não sejam de domínio público (o código que lê o formato das etiquetas deles é a exceção: ADR 0001) | `ui/routes/addons/+page.svelte` `RECOMMENDED` |
| R-ADD-8 | **Add-on reconfigurado**: um add-on com o mesmo `manifest.id` num endereço novo (outra chave pessoal, outras opções) toma o lugar da cópia antiga, na mesma posição, como no Stremio. Vale ao instalar, ao importar e ao restaurar um backup: é o mesmo add-on, não um a mais | `core/store/addons.rs` `retire_older_copies`; `shell/commands/backup.rs` `apply_import` |
| R-ADD-9 | Instalar de novo um add-on que estava desligado o liga | `shell/state.rs` `install_addon` |

### Reprodução e modo automático (R-PLAY)

| ID | Regra | Onde |
|---|---|---|
| R-PLAY-1 | **Modo automático ligado por padrão** (F-1). O manual (escolher a fonte na lista, agrupada por add-on) é uma configuração | `ui/lib/playback.svelte.ts` `sourcePrefs` |
| R-PLAY-2 | O automático junta as fontes de todos os add-ons, dá nota a cada uma e tenta em ordem. Quando uma falha, tenta a próxima **sem perguntar** e anota a falha no histórico das fontes deste aparelho | `core/autopick/mod.rs`; `ui/routes/player/+page.svelte` `next`, `failed`; [`docs/autopick.md`](../autopick.md) |
| R-PLAY-3 | A nota pesa, nesta ordem: a fonte poder funcionar (episódio certo, torrent com pares, sem gravação de cinema), a qualidade e o idioma pedidos, o que este aparelho aprendeu (o registro de cada add-on cai à metade a cada 30 dias sem uso, o de cada fonte a cada 3 dias), a continuidade da série | `core/autopick/mod.rs`; `core/store/cache.rs` `ADDON_HALF_LIFE`, `SOURCE_HALF_LIFE` |
| R-PLAY-4 | Prazos de uma fonte antes de desistir dela: conectar em 25 s (web) ou 40 s (torrent); primeiro quadro em 20 s (web) ou 35 s (torrent); torrent sem pares por 15 s é pulado | `ui/routes/player/+page.svelte` `next` (`arm`) |
| R-PLAY-5 | **Fim antecipado**: uma fonte que "termina" antes de 90% com mais de 2 min restando é falha, não fim; a próxima fonte retoma dali. **Qualquer outro fim é o fim de verdade** e é salvo como o fim do vídeo: conta como terminado (R-LIB-3) e põe o próximo episódio na fila (R-LIB-5), mesmo que o player tenha parado em 91% | `ui/lib/episodes.ts` `endOf`; `ui/routes/player/+page.svelte` `ended` |
| R-PLAY-6 | Fontes (os endereços podem ter tokens pessoais) **nunca saem do aparelho**: nem no sync, nem no backup, nem nos relatos | `core/sync/outbox.rs`, `core/sync/wire.rs` (o fio não tem a coluna); `core/store/progress.rs` `all_progress`; N-7 |
| R-PLAY-7 | **Sincronia** de legenda e de áudio, em passos de 0,1 s até 30 s para cada lado (Z / X no teclado para a legenda). É do **arquivo** que toca: volta a zero a cada fonte tentada e ao sair do player, e nunca é salva. No Android só a legenda (todas as faixas, adiantar ou atrasar): o Media3 não tem atraso de áudio, então o controle nem aparece | `ui/lib/player/delay.ts`; `ui/routes/player/+page.svelte` `shiftDelay`, `next`; Android `SubtitleShift.kt` |
| R-PLAY-8 | **Picture-in-picture** (Android 8+): sair do app com um filme **tocando** (com imagem) leva o filme para a janelinha; pausado, ele fica pausado como antes. O botão da barra do player também leva. Na janelinha só o filme aparece (nenhum controle ou menu da página), o play/pause dela funciona e as ligações continuam pausando e retomando; fechá-la pausa o filme. Atualizações não instalam com o vídeo aberto, na janelinha também | `android/…/Rules.kt` `PipRules`; `PlayerPlugin.kt` (`updatePip`, `pipChanged`, `onPause`, `onStop`); `ui/routes/player/+page.svelte` `pip` |
| R-PLAY-9 | **Pular abertura, resumo e créditos**: enquanto um desses trechos passa, um botão leva ao fim dele (tecla S); nada pula sozinho. Os trechos vêm dos **capítulos do próprio arquivo** (só no Windows: o Media3 não lê capítulos), reconhecidos só pelo título inteiro ("Opening", "Abertura", "Recap", "Créditos"…), e, em **animes** cujo código do add-on é `mal:` ou `kitsu:`, do **AniSkip** (os capítulos ganham; o AniSkip completa o que faltar, só com tempos medidos num arquivo de mesma duração, ±10 s). Nenhum outro título consulta o AniSkip; o Kitsu só é consultado para traduzir o código para o do MyAnimeList. Ajustes › Reprodução desliga o AniSkip (ligado por padrão). Qualquer falha só esconde o botão. Com "Próximo episódio" na tela, o botão de créditos some; pular créditos que vão até o fim chega ao fim (conta como assistido, R-PLAY-5) | `core/skip.rs`; `ui/routes/player/+page.svelte` `askSegments`, `skippable`; `ui/routes/settings/+page.svelte` `setAniskip` |
| R-PLAY-10 | **Legendas**: cada título começa como o perfil deixou o menu de legendas no último (desligadas, ou ligadas num idioma, que passa a vir primeiro); sem escolha do perfil, vale a configuração. Um arquivo com nome de dublagem local ("dublado", "dual", "PT-BR" sem "legendado") é tratado como áudio no idioma da pessoa e começa sem legenda nesse idioma. Das legendas dos add-ons de legenda: só endereços web, cada uma uma vez, os idiomas da pessoa primeiro, no máximo 3 por idioma e 24 no total; só uma no idioma da própria pessoa liga sozinha, e só se ela quer legenda, não mexeu no menu enquanto chegavam, nenhuma está ligada e o áudio não é desse idioma | `core/subtitles.rs`; `core/subtitle_files.rs` `from_addons`; `shell/commands/playback/subtitles.rs` `addon_subtitles`, `subs_remember`; `shell/commands/playback/prefs.rs` `apply_player_prefs`; no navegador `tutio-web/src/play.rs` `web_subtitles` |
| R-PLAY-11 | **Discord "Assistindo"** (só no Windows, desligado por padrão, por aparelho): ligado em Ajustes › Reprodução, o Discord aberto no mesmo computador mostra o título, o episódio ("S1 · E3 · nome") e o tempo assistido, pela conversa local entre os programas (nada sai pela internet pelo Tutio). Some ao pausar, no fim, ao sair do player e ao desligar. **Nunca de um perfil infantil**: a opção some, o core recusa ligá-la e cada envio confere o perfil. Fora dos backups (restaurar não liga em outro aparelho). Textos em até 128 caracteres; o endereço da capa vai (e o Discord busca a imagem) só se for de um serviço público de imagens (TMDB, Metahub), senão o ícone do Tutio; o texto da opção e as páginas de privacidade dizem isso. Sem o ID do app no build (`TUTIO_DISCORD_APP_ID`) a opção não aparece; Discord fechado não atrapalha nada (tenta de novo a cada 20 s enquanto há o que mostrar) | `core/presence.rs`; `core/keys.rs` `DISCORD_PRESENCE`; `core/store/household.rs` `may_set_setting`; `shell/state.rs` `presence_allowed`; `desktop/discord.rs`; `ui/routes/player/+page.svelte` `tellDiscord`; `ui/routes/settings/+page.svelte` `setDiscord` |
| R-PLAY-12 | **Assistir no navegador** (`app.tutio.online`): só entram fontes que um `<video>` toca, na lista manual e no automático: nada de torrent (não há motor de torrent numa página), de endereço que não seja https para um nome na internet (nem `http://`, nem este computador, nem a rede de casa: o endereço vem de um add-on, e a página não deixa um add-on cutucar os aparelhos da pessoa; as legendas seguem a mesma regra), de fontes que pedem cabeçalhos próprios, de hosts que são um IP, nem de codecs que o rótulo nomeia e este navegador não decodifica (HEVC, AV1, 10 bits, DTS, TrueHD, AC3/EAC3; a página mede o que decodifica ao abrir). Um rótulo que não nomeia o codec passa; se o `<video>` falhar, o player tenta a próxima, como em R-PLAY-2, **no ponto para onde a pessoa pulou** (há arquivos cujo áudio só abre no começo). Uma fonte cujo servidor não deixa entrar no meio não pula: o player avisa e segue tocando; retomando um título no automático, passa para a próxima. Sem fonte tocável, o player diz que torrents e alguns formatos tocam no app e oferece baixá-lo. HLS toca no nativo do navegador ou pelo hls.js. As legendas chegam convertidas para WebVTT (SRT e ASS) e seguem R-PLAY-10. Sem troca de faixa de áudio, atraso de áudio, posição da legenda, brilho nem volume acima de 100%, e os Ajustes não mostram o que ali não vale (torrents, decodificação, som direto para o receiver); os modos de som, só com as fontes que deixam (R-PLAY-13). Há tela cheia (deitada no celular, onde o navegador deixa) e picture-in-picture | `core/autopick/browser.rs` `browser_playable`; `core/sources.rs` `batch`; `core/subtitle_files.rs` `to_webvtt`; `tutio-web/src/play.rs`; `ui/lib/webPlayer.ts`; testes `tutio-web/src/tests.rs` `a_browser_is_offered_only_sources_it_plays`, `subtitles_come_as_webvtt_with_one_switched_on`; [`docs/autopick.md`](../autopick.md) (noites de navegador) |
| R-PLAY-13 | **Som**: o padrão (**Original**) é o filme como foi mixado; em estéreo e a 100%, bit a bit. O Tutio só intervém para juntar o surround em dois alto-falantes e para passar de 100% (até 130% no Windows e no Android) sem distorcer. **Vozes mais claras** aproxima as vozes e segura música e efeitos (em estéreo, onde a voz não se separa, só suaviza as cenas altas); **Noite** sobe os sussurros e desce as explosões. O modo significa o mesmo nos três, vale para todos os perfis do aparelho (como as outras preferências do player, não sincroniza), fica em Ajustes › Reprodução e na coluna de áudio do player, e muda na hora. Quem tinha "normalizar volume" ligado fica em Noite. No navegador o modo só aparece com uma fonte cujo servidor deixa a página mexer no som; se ele deixa e depois recusa o filme, o filme toca sem modo. No Windows, **Dolby e DTS direto para o receiver** é opcional e desligado por padrão: só com Original, 100% e velocidade normal; um aparelho que recusa recebe o som decodificado e a pessoa é avisada. A página escolhe o modo pelo nome e nunca manda filtros ao player | `core/sound.rs`, `core/sound.json`; `core/player_prefs.rs` `sound`; `shell/commands/playback/guards.rs` `sound_mode`; `player/sound.rs`; Android `Sound.kt`, `SoundDsp.kt`; `ui/lib/webSound.ts`, `ui/lib/player/soundDsp.ts`; `ui/lib/player/sound.ts`; medições em [`docs/som.md`](../som.md) |

### Biblioteca, progresso e visto (R-LIB)

| ID | Regra | Onde |
|---|---|---|
| R-LIB-1 | A posição é salva no máximo a cada 10 s, e sempre ao pausar e ao sair; nunca a cada quadro. Uma posição ilegível é ignorada (fica a última boa) | `ui/routes/player/+page.svelte` `saveProgress`; `core/store/progress.rs` `save_progress` |
| R-LIB-2 | Abrir de novo volta à posição salva, a não ser que o vídeo esteja **terminado** (R-LIB-3) ou a pessoa peça "do começo". No modo manual sem fonte salva (começado em outro aparelho: fontes não sincronizam), **Continuar de {tempo}** abre a lista, e a fonte escolhida começa na posição salva | `ui/routes/player/+page.svelte` (`resumable`); `ui/routes/detail/[type]/[id]/+page.svelte` |
| R-LIB-3 | Um vídeo está **terminado** a partir de **92%** da duração; terminar marca como visto. O mesmo limiar na UI e no núcleo | `core/store/model.rs` `FINISHED_AT` (o SQL de `progress.rs` o recebe como parâmetro); `ui/lib/episodes.ts` `FINISHED` |
| R-LIB-4 | **Continuar assistindo**: um card por título (até 20), o mais recente primeiro: o episódio (ou filme) tocado por último, se não terminado e não marcado como visto. Não há progresso mínimo: entra no primeiro salvamento. Tirar o card apaga as posições e mantém as marcas de visto | `core/store/progress.rs` `continue_watching`, `CONTINUE_WATCHING_CARDS`, `remove_from_continue_watching`; `shell/commands/library.rs` |
| R-LIB-5 | Terminar um episódio põe o **próximo** na fila de Continuar, na posição 0 (se ele não tiver sido começado). Especiais (temporada 0) nunca são "o próximo" | `ui/routes/player/+page.svelte` `queueNext`; `ui/lib/episodes.ts` `nextEpisode` |
| R-LIB-6 | Assistir de novo um episódio já visto o traz de volta para Continuar, em todos os aparelhos | `core/store/progress.rs` `save_progress` |
| R-LIB-7 | Posições de vídeos terminados **e** marcados como vistos são apagadas (aqui e na nuvem) para o progresso não crescer para sempre, menos a mais recente de cada título (é ela que segura Continuar no episódio certo). Acontece a cada sync; sem conta, as posições ficam | `core/store/progress.rs` `prune_finished_progress`; `core/sync/mod.rs` |
| R-LIB-8 | **Listas próprias**: cada perfil faz até **25 listas** com nome (1 a 40 letras), e guarda até **2.500 títulos** nelas somadas; um título pode estar em várias. Cria, renomeia e apaga na página da Biblioteca; põe e tira títulos pelo botão "Listas" na página do título. Apagar uma lista apaga os títulos dela, em todos os aparelhos (até um título que outro aparelho pôs nela enquanto isso). Sincroniza como a biblioteca (por perfil, a mais recente vence, exclusões viajam); um servidor antigo, sem as tabelas, deixa as listas só neste aparelho até ser atualizado. O backup leva as listas por nome (restaurar junta com a lista de mesmo nome). Um perfil infantil vê nas listas só os títulos liberados para ele | `core/store/lists.rs`; `core/sync/apply.rs` `apply_lists`, `apply_list_items`; `core/sync/mod.rs` `missing_table`; `shell/commands/library.rs` `list_items`; `ui/routes/library/+page.svelte`; `ui/lib/components/ListPicker.svelte`; `supabase/migrations/20261220020000_custom_lists.sql` |
| R-LIB-9 | **Temporadas**: a página do título abre na temporada do próximo episódio a ver (a primeira, se nada foi visto) e, enquanto as marcas de visto carregam, uma temporada escolhida à mão não é trocada. Um botão só, com o nome da temporada, abre a lista de todas, na ordem de assistir e com os extras no fim: quantos episódios cada uma tem, "3 de 13 vistos" quando começada e a marca de visto quando completa. Com uma temporada só, ou um add-on que não numera temporadas ("Episódios"), é um título, sem botão. Temporada com **mais de 16** episódios mostra **10** e "Mostrar todos os N episódios": começa no episódio anterior ao próximo a ver (ou no primeiro, quando a pessoa não está nela), e o próximo a ver e o selecionado estão sempre à vista; não esconde menos de 5 numa ponta. O painel de episódios do player usa o mesmo botão, abre na temporada do que está tocando e mostra todos os episódios; Esc fecha primeiro a lista de temporadas, depois o painel | `ui/lib/episodes.ts` `seasonSummaries`, `episodeWindow`, `resumeEpisode`; `ui/lib/components/SeasonPicker.svelte`; `ui/routes/detail/[type]/[id]/+page.svelte`; `ui/lib/components/EpisodesPanel.svelte`; `ui/e2e/seasons.spec.ts` |

### Descoberta (R-DESC)

| ID | Regra | Onde |
|---|---|---|
| R-DESC-1 | **Calendário** (Biblioteca › Calendário): os episódios das séries que o perfil **acompanha** (as da biblioteca e as com posição salva, como as de Continuar assistindo; só séries, as 60 mexidas por último) saídos nos últimos **7 dias** e anunciados para os próximos **30**, por dia: primeiro os que vêm (hoje no topo), depois os que acabaram de sair. Extras (temporada 0) nunca entram. As datas são as do add-on de metadados; uma data sem hora (a de estreia) cai no mesmo dia em qualquer fuso, como na página do título. A página de cada série é relida quando a cópia guardada passa de **12 h** (3 pedidos por vez, a mesma cópia que a página do título usa) e nunca mais de uma vez por hora, respondida ou não (um add-on dormindo ou o aparelho sem internet não é chamado a cada visita); sem resposta, fica a cópia guardada. Tocar num episódio abre a série nele | `core/episodes.rs` `calendar`, `MAX_FOLLOWED`; `core/store/followed.rs` `followed_series`; `core/episodes.rs` `should_ask_title_page` (called by `shell/commands/calendar.rs`); `ui/lib/calendar.ts` `groupByDay`; `ui/routes/library/calendar/+page.svelte` |
| R-DESC-2 | **Episódio novo**: o card de uma série acompanhada (R-DESC-1) ganha o selo "Episódio novo" quando ela tem um episódio da própria série (extras nunca) já lançado, **não marcado como visto**, **depois do último que o perfil assistiu** (na ordem da série; assistiu = marcou como visto ou tocou um pouco: o próximo episódio que o player põe na fila, na posição 0, ainda não conta) e lançado **depois da última vez** que o perfil assistiu ou marcou algo dela. Série só na biblioteca, sem nada assistido, não ganha selo (o catálogo antigo inteiro contaria), nem episódios que já tinham saído quando o perfil assistiu da última vez (são atraso, não novidade). Só no app: sem notificação nem tarefa em segundo plano. A conta vem com o calendário, pedida uma vez ao abrir o Início (depois das fileiras) e a Biblioteca; assistir ou marcar o episódio tira o selo na próxima vez | `core/episodes.rs` `has_new_episode`; `core/store/followed.rs` (`watched`, `last_activity`); `ui/lib/newEpisodes.svelte.ts`; `ui/lib/components/PosterCard.svelte`, `ResumeCard.svelte` |
| R-DESC-3 | **Página de pessoa**: na página do título, as pessoas do elenco (R-DESC-6) e os nomes da direção são links para a página da pessoa (foto, nome, biografia curta e filmes e séries em que ela atuou, dirigiu ou que criou, os mais conhecidos primeiro, até 24). Só existe em builds com o token do TMDB e com "Títulos e capas no seu idioma" ligado (o mesmo interruptor dos trailers, R-SET-2): sem isso os nomes ficam texto. Quem vem do elenco do TMDB já traz o id da pessoa; um nome sem id é achado nos créditos do título no TMDB (elenco, depois equipe; maiúsculas, acentos e pontos não contam), senão pela pessoa mais conhecida com exatamente esse nome. Um título da filmografia só entra se o TMDB souber o id do IMDb dele (o id que os add-ons usam): sem ele, fica de fora, nunca com um id inventado; talk shows, reality, noticiário e participações "como ele mesmo" também ficam de fora. A biografia vem no idioma do app quando o TMDB tem (pt-BR nunca pega a de Portugal), senão em inglês (não há texto de add-on para ficar no lugar); os nomes e capas dos títulos seguem a mesma tradução dos outros cards. Cache: a página da pessoa 7 dias, quem é cada nome num título 30, o id do IMDb de um título para sempre ("não tem" por 2 dias); os pedidos passam pela mesma fila e pausa dos títulos traduzidos | `core/tmdb.rs` `find_person`, `pick_person`, `same_name_key`, `MAX_CREDITS`; `core/tmdb_service.rs` `person`; `ui/routes/person/+page.svelte`; `ui/routes/detail/[type]/[id]/+page.svelte`; `ui/lib/cast.ts` `peopleOn`, `personLink` |
| R-DESC-4 | **Busca: o que a pessoa quer vem primeiro.** Cada resultado ganha uma nota pelo nome (igual ao que foi digitado, começa com, contém; acento, pontuação e artigo inicial nunca contam contra; erro de digitação só é perdoado quando nada combina como foi digitado), pela posição que o add-on deu e por quão conhecido o título é no TMDB. **Melhor resultado**: o título que se destaca; **dois** quando um filme e uma série empatam de verdade (Fargo); **nenhum** quando nada convence. O mesmo título de vários add-ons é um só resultado no topo, na versão do primeiro add-on da pessoa. As fileiras continuam uma por catálogo, na ordem do seu melhor título, e nenhum tipo tem preferência; as vazias e as que falharam vão para o fim. O TMDB só é perguntado em builds com o token e com "Títulos e capas no seu idioma" ligado (R-SET-2), recebe **o código dos títulos e o idioma, nunca o que foi digitado**, e tem 700 ms: sem resposta a tempo (ou para menos da metade), valem o nome e a posição; quatro buscas seguidas sem resposta e ele descansa 5 min. O perfil infantil é filtrado antes (R-PROF-10): o que ele não pode ver também não vira melhor resultado. Na tela: o filtro Todos / Filmes / Séries só aparece com mais de um tipo, continua valendo enquanto a pessoa refina e volta a Todos quando a caixa é esvaziada; os resultados ficam na tela até os próximos chegarem; voltar de um título encontra a busca como estava (texto, filtro, rolagem e foco no card aberto) | `core/relevance.rs`; `core/search.rs`; `core/tmdb_service.rs` `renown`; `core/tests/search_eval`; `ui/lib/searchView.ts`; `ui/routes/search/+page.svelte`; `ui/components/TopResult.svelte` |
| R-DESC-5 | **Gosto**: calculado **no aparelho**, por perfil, com o que ele fez. Terminar um filme ou ver muitos episódios conta a favor (até um teto: 200 episódios de uma série ainda são um título), rever conta mais; estar na biblioteca ou numa lista sem ter começado conta pouco; largar antes de **15 %** (ou no primeiro episódio) e não voltar por **3 semanas** conta contra; começado há poucos dias não diz nada ainda. O recente pesa mais (metade a cada 180 dias), o antigo nunca some. **6 títulos ou mais com data dentro de 5 minutos** foram importados ou marcados em bloco: a data não vale, contam menos, e todos juntos nunca pesam mais do que o que foi visto depois. O gosto tem gêneros, pessoas (só com 2 títulos ou mais), época, tipo e idioma de origem | `core/taste/mod.rs` `weigh`, `Taste::read`; `core/store/taste.rs` `taste_history` |
| R-DESC-6 | **Elenco**: rosto, ator e personagem, em dois lugares. Na **página do título**, uma linha sob os botões (4 pessoas; até 8 no celular, onde ela rola para o lado); cada uma abre a página da pessoa (R-DESC-3), e a direção segue em texto. **Durante o filme**, um botão no alto, do lado oposto ao Voltar, que aparece e some com os controles e abre o painel Elenco: "Convidados deste episódio" primeiro, depois o elenco da temporada (o da série, quando o TMDB não tem o da temporada; num filme, uma lista só). Escolher alguém abre a ficha **dentro do painel** (biografia curta, trabalhos mais conhecidos, sem links): o filme não fecha. Esc e o Voltar do Android desfazem um passo por vez: ficha, painel, player. O painel diz "Dados do TMDB". **Nada abre sozinho** e nenhum rosto fica solto sobre o quadro, porque o nome do personagem pode entregar a trama; a janelinha (R-PLAY-8) não mostra nada disso. **Convidados só com a data batendo**: a do TMDB (só o dia) e a do add-on (com hora e fuso) precisam ser a mesma exibição (de 14 h antes a 36 h depois) e nenhum outro episódio da temporada pode casar melhor; sem data, ou com outra numeração, fica só o elenco. Extras (temporada 0) mostram o elenco da série. Ordem: quem está em mais episódios, depois a ordem dos créditos; cada pessoa uma vez, com até 30 no elenco e 20 convidados; "(voz)" e "não creditado" saem do nome do personagem, e "ele mesmo" não vira personagem. Sem foto, a inicial. **Sem resposta** (build sem token, "Títulos e capas no seu idioma" desligado, TMDB fora do ar, título desconhecido) o player não tem o botão e a página do título fica com os nomes do add-on; a linha tem altura fixa desde o começo, então nada se move quando os rostos chegam. **Perfil infantil**: o título já passou no filtro (R-PROF-10); no player ele lê a lista e não abre ficha nenhuma (biografia não tem classificação), e na página do título abre a mesma página de pessoa de antes, com a filmografia filtrada. Cache: 30 dias, 2 enquanto o episódio não tem convidados ou o elenco está vazio; vencido, ainda serve se o TMDB não responder, nunca além dos 30 dias | `core/tmdb.rs` `TitleCast`, `SeasonCast::guests`, `same_airing`, `faces`, `character_name`; `core/tmdb_service.rs` `title_cast`; `ui/lib/cast.ts`; `ui/lib/components/CastPanel.svelte`, `PlayerPanel.svelte`; `ui/routes/player/+page.svelte` (`cast`, `stepBack`); `ui/routes/detail/[type]/[id]/+page.svelte` (`castRow`) |
| R-DESC-7 | **Para você** abre com **uma** melhor opção e o motivo, e segue com até 6 fileiras, cada uma com o seu: "Porque você terminou Dark", "Com Pedro Pascal", "Séries de crime dos anos 2010, como as que você termina", "Em coreano, como 3 títulos que você viu". **O motivo é sempre um fato do histórico deste perfil**: "terminou" só com o fim visto, senão "assistiu a" ou "viu N episódios de"; sem fato, a fileira não existe, e fileira magra também não. Nunca aparece o que já foi visto, está em andamento, na biblioteca ou numa lista, foi recusado, ou ainda não saiu; nenhum título se repete na página, no máximo 3 fileiras do mesmo tipo de motivo, e a primeira fileira não repete o motivo da abertura. Com pouco histórico (menos de 6 títulos) a página diz em quantos se baseia e traz também uma fileira "Em alta nos seus addons", dita sem relação com o gosto | `core/taste/suggest.rs` `page`; `ui/lib/forYou.svelte.ts` `reasonText`; [descobrir.md](../descobrir.md) (a prova de que não é genérico) |
| R-DESC-8 | **Não tenho interesse**: tira o título da página na hora (a próxima melhor opção assume a abertura), pode ser desfeito no aviso ou depois em **Ajustar**, e empurra para baixo os parecidos. Se não der para salvar, o título volta e o app diz. As opiniões (essa e "gosto deste") são do perfil e ficam **neste aparelho**: não sincronizam, vão no backup (são escolhas feitas à mão, como uma lista; ao restaurar, a mais nova vence), somem ao excluir o perfil ou sair da conta, e limpar o cache não as apaga. Até 1.000 por perfil; passando disso, saem as mais antigas | `core/for_you.rs` `say`, `marks`; `core/store/taste.rs` `set_taste_mark`, `merge_taste_mark`; `core/store/migrations.rs` (v19); `ui/lib/forYou.svelte.ts` `refuse`, `undo` |
| R-DESC-9 | **Sem histórico** (menos de 2 títulos de que gostou), a página oferece até 30 títulos conhecidos e variados: escolher **3** basta. As escolhas valem como um título terminado e continuam valendo depois; **Ajustar** mostra as escolhas e as recusas para mudar | `core/taste/suggest.rs` `COLD_BELOW`, `starters`; `core/for_you.rs` `starters`; `ui/lib/components/TastePicker.svelte` |
| R-DESC-10 | **De onde vêm as sugestões**: dos catálogos dos add-ons, pelos gêneros do gosto, e do TMDB quando pode ser perguntado (token no build e "Títulos e capas no seu idioma" ligado, R-SET-2): recomendações a partir de até 5 títulos de que o perfil gostou, os créditos de uma pessoa e uma ou duas listas por gênero, época ou idioma. **O gosto, os pesos e o histórico nunca saem do aparelho**; o TMDB recebe o código desses títulos e os critérios das listas. Os títulos achados ficam guardados por perfil: a página abre com eles na hora, também sem internet, e pergunta de novo depois de **24 h** (para a próxima visita) ou quando o gosto ganha um título forte (espera até 2,5 s). Num **perfil infantil** tudo passa pelo filtro (R-PROF-10): as sugestões, os títulos para escolher, as opiniões em Ajustar e **os títulos em que o gosto se baseia**, então nenhum motivo cita um título escondido dele; o que o filtro esconde não conta para o gosto enquanto ele for infantil, mas não se perde. Bloqueado (sem classificações agora), ele não vê a página nem Ajustar, só o porquê | `core/for_you.rs` `answer`, `refresh`, `marks`, `Sources::read`; `core/tmdb_service.rs` `may_suggest`; `ui/lib/forYou.svelte.ts` `ForYouVisit` |

### Conta e sync (R-SYNC)

| ID | Regra | Onde |
|---|---|---|
| R-SYNC-1 | Sync é **opcional, grátis e local primeiro**: o app funciona inteiro sem conta; com conta, sincroniza logo depois de abrir e a cada 2 min, só em primeiro plano | `shell/lib.rs` `spawn_sync_loop`; ADR 0003 |
| R-SYNC-2 | Criar conta manda um **código por e-mail**; a conta só existe depois do código digitado | `shell/commands/sync.rs` `sync_sign_up`, `sync_confirm_sign_up` |
| R-SYNC-3 | Conflito: **a escrita mais recente vence, por registro inteiro** (`updated_at`), nunca por campo. Empate: a exclusão vence; senão, se este aparelho ainda tem a mudança a enviar, fica a dele, e se não, a do servidor. Uma mudança local é sempre datada depois da versão que substitui, para um relógio atrasado não perder | `core/sync/apply.rs`; `core/store/mod.rs` `stamp`; ADR 0003 |
| R-SYNC-4 | Exclusões viajam como marcas de exclusão e são guardadas por **pelo menos 180 dias**, aqui e no servidor | `core/sync/mod.rs` `TOMBSTONE_DAYS` |
| R-SYNC-5 | **Sair** tenta mandar o que falta (15 s) e guarda uma cópia de segurança local antes; se ainda há pendências e a cópia falha, não sai. Se não deu para enviar, pergunta antes de sair mesmo assim. Depois, perfis, biblioteca e histórico da conta saem do aparelho (a conta guarda), que fica com um perfil novo e os dois add-ons padrão | `shell/commands/sync.rs` `sync_sign_out`; `core/sync/account.rs` |
| R-SYNC-6 | **Excluir a conta**, só na página da conta (R-SYNC-13), depois de digitar o e-mail da conta, apaga os dados na nuvem na hora; os dados dos aparelhos ficam, e eles passam a pedir para entrar de novo (sessão recusada, E-4) até alguém sair da conta neles | `site/app/src/account.mjs` `deleteAccount`; `supabase/migrations/20261206000000_tutio_sync.sql` `delete_my_account` |
| R-SYNC-7 | Pode apontar para um Supabase próprio (endereço e chave pública juntos, ou nenhum), só fora de uma conta. O endereço é https, ou http só neste computador ou na rede de casa: a senha passa por ele | Ajustes › Conta e sincronização; `core/sync/device.rs` `custom_server`; `shell/commands/sync.rs` `sync_configure` (`sync_sign_out_first`) |
| R-SYNC-8 | **O que sincroniza:** perfis, add-ons (lista, ordem, ligado/desligado), biblioteca, listas próprias (R-LIB-8), progresso, marcas de visto e as configurações da conta (`account.*`: o perfil principal e a trava). **Nunca:** fontes, idioma, player, aparência, fileiras da home, legendas | `core/keys.rs` `ACCOUNT_PREFIX`; `core/sync/mod.rs` |
| R-SYNC-9 | Um aparelho guarda os dados de uma conta só: entrar em outra pede sair antes | `shell/commands/sync.rs` `start_session` (`sync_other_account`) |
| R-SYNC-10 | **Limites da nuvem por conta:** 8 perfis, 200 add-ons, 100 configurações e 20.000 itens em cada uma de biblioteca, progresso e marcas de visto, 200 listas e 20.000 títulos em listas (com um teto em bytes). Passou: as mudanças novas ficam só neste aparelho e a tela avisa (`err.sync_full`) | `supabase/migrations/20261219000000_byte_budget_signup_resends.sql`; `scripts/model.test.mjs` (perfis) |
| R-SYNC-11 | Um add-on que a conta guarda com o endereço escrito de outro jeito (`…/manifest.json/`, por outro app) é o mesmo add-on: instala uma vez só. A linha da outra grafia só é aposentada **depois** que o add-on está instalado aqui, e ele sobe com a grafia do Tutio datado depois dela. Antes disso, não: a remoção chegaria aos outros aparelhos sem nada no lugar e eles perderiam o add-on | `core/sync/apply.rs` `retire_spelling`, `adopt_synced_addon`; `core/sync/mod.rs` `track_pending_addons` |
| R-SYNC-12 | **Entrar com código por e-mail** ("Receber um código por e-mail", na tela de entrar): o código de uso único (8 números, vale 15 min) vai para o e-mail da conta e entra o aparelho sem ninguém digitar a senha nele, para o aparelho de alguém da família. Nunca cria conta (`create_user: false`); um e-mail sem conta recebe a mesma resposta ("se tiver conta, o código está a caminho"), mas o tempo de resposta do servidor ainda pode denunciar, como no "esqueci a senha". Com a conta aberta, Ajustes › Conta mostra "Adicionar o aparelho de alguém da família": só os passos, sem código, link nem QR | `core/sync/auth.rs` `request_sign_in_code`, `sign_in_with_code`; `shell/commands/sync.rs` `sync_request_code`, `sync_sign_in_code`; `ui/lib/components/CodeSignIn.svelte`, `SyncSection.svelte`; `supabase/templates/magic_link.html` (`scripts/email-templates.mjs`) |
| R-SYNC-13 | **Minha conta** fica em `app.tutio.online/account` (ADR 0007); os apps abrem `tutio.online/account`, que redireciona mantendo o idioma (`/conta` português, `/en/account` inglês, `/account` pelo `Accept-Language`). Lá se entra com a senha ou com um código por e-mail (nunca se cria conta) e se muda o que o app não muda: o PIN de cada perfil (o hash é feito no navegador, R-PROF-9), a marca infantil (nunca no perfil principal, R-PROF-10), a trava dos add-ons (R-ADD-4), a senha (a atual digitada de novo antes) e excluir a conta (R-SYNC-6). A sessão fica só na aba (`sessionStorage`); quem entrou há mais de 5 minutos digita a senha (ou um código) de novo antes de PIN, infantil, trava ou exclusão. "Sair" ali tira só aquela aba, nunca os aparelhos. Cada escrita segue as versões de linha do sync: PIN e infantil mudam só a coluna (o `updated_at` fica, o servidor move o `synced_at`), a trava vai datada depois da cópia do servidor; os aparelhos recebem na próxima sincronização e um push antigo não desfaz. Também mostra o espaço usado (linhas vivas contra os limites de R-SYNC-10). Nada do servidor entra como HTML; sem cookies, sem estatística | `site/app/src/account.mjs`, `ui.mjs`; `site/app/build.mjs` (CSP); `site/worker.js` `accountRedirect`; `scripts/account-page.test.mjs`; `core/tests/live_sync.rs` `the_account_page_writes_reach_devices_and_survive_old_pushes` |
| R-SYNC-14 | **Sair no navegador** (Tutio no navegador, `app.tutio.online`): como no app, tenta mandar o que falta (15 s) e pergunta antes de sair mesmo assim (`sync_unsent`), mas não há pasta para uma cópia de segurança: o banco do navegador (OPFS) é **apagado por inteiro** e aberto de novo, porque perfis, biblioteca, histórico e endereços de add-on (alguns com chaves pessoais) ficam na conta, e um navegador pode ser de outra pessoa. Só o idioma do app fica; o perfil novo recebe o nome que a tela pede, os dois add-ons padrão voltam e o guia de boas-vindas reaparece na próxima abertura. Uma aba por vez abre o banco (trava do navegador); outra aba mostra "aberto em outra aba" e pode assumir | `tutio-web/src/account.rs` `sync_sign_out`, `empty_store`; `apps/web/worker.js` (a trava); `packages/ui/src/lib/web.svelte.ts` (`useHere`); teste `tutio-web/src/tests.rs` `signing_out_empties_the_browser` |

### Importação (R-IMP)

| ID | Regra | Onde |
|---|---|---|
| R-IMP-1 | Nuvio: arquivos locais, sem rede nem login; traz perfis, progresso, vistos, biblioteca e add-ons ligados. Stremio: login na API pública dele só para ler add-ons e biblioteca (a senha não é guardada); marcas de visto vêm **só de filmes** (o Stremio guarda os episódios vistos num formato compactado próprio, que não lemos) e tudo vai para o perfil ativo (a conta do Stremio é de uma pessoa só) | `core/import.rs`; `shell/commands/backup.rs` |
| R-IMP-2 | Importar **soma**, nunca apaga. No Nuvio a pessoa escolhe: tudo no perfil ativo, ou cada pessoa no perfil de mesmo nome (criado se faltar; passando de 8, o resto vai para o ativo). "Mesmo nome" segue R-PROF-8. Uma posição importada só vence se for mais nova. Nunca muda o perfil principal (a escolha dele nem vai no arquivo de backup). Os add-ons importados se juntam aos da conta (um reconfigurado substitui a cópia antiga, R-ADD-8), a não ser que a trava esteja ligada para quem importa | `core/import.rs` `merge_people`; `shell/commands/backup.rs` `apply_import`; `core/store/backup.rs`; `core/keys.rs` `travels_in_backup` |
| R-IMP-3 | Relatos de add-ons que falharam citam **só o domínio** (a URL pode ter token) | `core/import.rs` `addon_label` |

### Serviços conectados: Trakt e SIMKL (R-TRK)

Desenho: `docs/superpowers/specs/2026-12-20-lote-c-integracoes-design.md` (decisões C-1 a C-8).

| ID | Regra | Onde |
|---|---|---|
| R-TRK-1 | **Conectar** (Ajustes › Serviços conectados) é **por perfil e só neste aparelho**: o app mostra um código curto e o endereço do serviço; a pessoa digita o código lá e o app fica "Conectado como …". Os dois pelo fluxo de dispositivo, direto do aparelho ao serviço e só com o client id público (nenhum dos dois apps tem segredo; nada passa por tutio.online): Trakt em `auth.trakt.tv`, SIMKL pelo AUTH V2. O token fica no banco local, nunca no sync nem no backup, e some ao excluir o perfil ou sair da conta. Sem o client id no build (`TUTIO_TRAKT_CLIENT_ID`, `TUTIO_SIMKL_CLIENT_ID`) o serviço não aparece; sem nenhum, a seção some. Desconectar esquece a conexão aqui e não apaga nada lá; o serviço ainda é avisado para encerrar a sessão (sem esperar por ele) | `core/store/trackers.rs`; `core/store/migrations.rs` (v18); `core/trackers/trakt.rs`, `simkl.rs`; `shell/commands/trackers.rs`; `shell/state.rs` `tracker_services`; `ui/lib/components/ConnectedServices.svelte` |
| R-TRK-2 | **O player avisa** os serviços conectados ao começar (ou voltar a tocar), pausar e sair de um vídeo, com a porcentagem, **uma vez por mudança**: os salvamentos de 10 s não repetem o aviso, o próximo episódio posto na fila na posição 0 não avisa nada e sair de novo de um vídeo já terminado não conta outra vez. Cada serviço aplica a regra dele: parar a partir de **80%** conta como visto lá (por isso terminar no player não manda "visto" à parte, o que contaria duas vezes) | `core/trackers/mod.rs` `Scrobbler`, `SCROBBLE_AT`, `Trackers::scrobble`; `shell/commands/library.rs` `progress_save`; `ui/routes/player/+page.svelte` `saveProgress` |
| R-TRK-3 | **Marcar como visto à mão** manda "visto" para os serviços conectados, com a data. **Desmarcar não apaga nada lá.** Só vão e voltam títulos com id do IMDb (`tt…`) ou do TMDB (`tmdb:…`): filmes e episódios de séries (`tt…:T:E`); o resto (ids próprios de add-ons, uma série inteira) fica só no app, em silêncio | `core/trackers/mod.rs` `Target::parse`, `Trackers::mark_seen`; `shell/commands/library.rs` `watched_set` |
| R-TRK-4 | **Importar**: ao conectar, a cada 6 h com o app na tela (só se o serviço disser que algo mudou desde a última vez) e em "Importar agora". O histórico é a **união**: o que está visto lá entra como visto aqui, com a data de lá, e o que já está visto aqui fica como está (sem nova data nem novo envio ao sync); um visto **desmarcado aqui depois** da data de lá não volta. A posição fica com o lado **mais recente** (a mesma regra do sync); uma posição de lá só entra se o vídeo tiver duração conhecida (a daqui, ou a que o Trakt informa) e não vence uma marca de visto ou uma retirada de Continuar assistindo feitas aqui depois. **Limite da conta**: a importação vem do mais recente para o mais antigo e para antes de a conta (todos os perfis juntos) chegar a 2.000 linhas do limite da nuvem para vistos ou para posições (20.000 cada, R-SYNC-10), para o que a família assiste dali em diante continuar sincronizando; o que ficou de fora continua no serviço e Ajustes diz quantos itens mais antigos ficaram lá | `core/store/trackers.rs` `import_seen_mark`, `import_progress`, `import_budget`, `IMPORT_HEADROOM`; `core/store/mod.rs` `MAX_CLOUD_SEEN_MARKS`, `MAX_CLOUD_PROGRESS` (iguais ao servidor por `scripts/model.test.mjs`); `core/trackers/mod.rs` `apply_remote`, `Trackers::import`; `shell/lib.rs` `spawn_trackers_loop` |
| R-TRK-5 | **Falha nunca atrapalha a reprodução**: tudo vai em segundo plano. Um "visto" (à mão, ou uma parada a partir de 80% que não chegou) espera numa fila local (até 1.000 por serviço e perfil; tenta de novo de 1 min a 6 h; desiste depois de 30 tentativas recusadas); um aviso de começar ou pausar que falha é descartado (dizer "assistindo agora" horas depois seria falso). Os tokens (Trakt e SIMKL) são renovados um dia antes de vencer e quando são recusados; um token recusado de vez marca "Conecte de novo" em Ajustes e a fila espera sem gastar tentativas | `core/trackers/mod.rs` `Trackers::flush`, `with_token`, `renew`, `backoff`; `core/store/trackers.rs` `MAX_QUEUED_MARKS`, `MAX_MARK_TRIES` |
| R-TRK-6 | **Perfil infantil não conecta nada**: a seção some, o core recusa conectar e cada envio e importação confere o perfil (ele pode ter virado infantil depois de conectar) | `core/store/household.rs` `may_connect_services`; `core/trackers/mod.rs` (`token`, `connected`) |

### Configurações e atualização (R-SET, R-UPD)

| ID | Regra | Onde |
|---|---|---|
| R-SET-1 | Idioma: na primeira abertura segue o sistema (inglês quando não há tradução) e fica guardado. Cinco idiomas | `ui/routes/+layout.svelte` `initLocale` |
| R-SET-2 | Trailers do TMDB só são pedidos com a configuração ligada; nomes e sinopses traduzidos só existem em builds com o token do TMDB (sem ele, fica o texto do add-on). A mesma configuração decide se o TMDB ajuda a ordenar a busca (R-DESC-4) e se é perguntado por sugestões (R-DESC-10) | `ui/routes/detail/[type]/[id]/+page.svelte` (só pede com `ui.localizedArt`); `core/tmdb.rs`; `core/tmdb_service.rs` `localize`, `trailers` |
| R-SET-3 | Exportar/restaurar em JSON **soma** ao que existe. Vão também as opiniões de cada perfil no Descobrir (R-DESC-8). Nunca entram no arquivo: a sessão da conta, o PIN e a marca de perfil infantil (são da conta; o hash entregaria o PIN a quem tivesse o arquivo), o perfil ativo, as escolhas de legenda de cada perfil (usam ids deste aparelho) e o perfil principal (aponta para um `uid`, que o arquivo não leva). Num aparelho novo, o principal restaurado é o primeiro da lista do arquivo, como já era no aparelho de origem (a tela não escolhe outro) | `core/keys.rs` `travels_in_backup`, `restored_from_backup`; `core/import.rs` `read_backup`, `backup_people` |
| R-SET-4 | Fileiras da Home: cada tipo de fileira tem o seu interruptor (Continuar, biblioteca, Top 10, lançamentos, gêneros) e cada lista dos add-ons o seu. Uma lista escondida não dá fileira nenhuma: sem a "Popular" de filmes não há Top 10 de filmes nem fileiras de gênero de filmes, que são essa mesma lista por gênero. Os lançamentos vêm de outra lista e só seguem o interruptor deles | `ui/lib/homeRows.ts` `buildRows`; `ui/routes/settings/+page.svelte` |
| R-SET-5 | **Configuração guiada**: só na primeira abertura do aparelho (a mesma regra de antes, E-1; o espectador nunca a vê sem pedir) e de novo por Ajustes › Perfis. Três passos no máximo, todos puláveis, sem beco sem saída. O que já está feito vira confirmação rápida e o passo sem nada a fazer some: algo já toca → o passo 1 confirma; mais de um perfil → o passo 2 confirma; já conectado → o passo 3 confirma; sem servidor de conta e sem conta → não há passo 3. Os passos são recalculados depois de cada ação (entrar, importar, restaurar) e quando addons ou o sync chegam; avançar é sempre um toque da pessoa. Terminar ou pular grava `welcome_done` | `ui/lib/onboardingSteps.ts` `setupSteps`, `settle`, `neighbour`; `ui/lib/components/Welcome.svelte` `replan`, `finish`; `ui/lib/onboarding.svelte.ts` |
| R-UPD-1 | A primeira verificação de atualização vem 2 s depois de abrir no Windows e 45 s no Android; depois, a cada **6 h** pelo relógio de parede, só em primeiro plano. Falhou: tenta de novo em 1 min (Windows) ou 15 min (Android), dobrando até 6 h. Sem internet ou em rede limitada, o Windows olha de novo a cada 1 min | `shell/update.rs` `Schedule`, `RECHECK`; `desktop/updater.rs` `FIRST_CHECK`, `RETRY`, `HELD` |
| R-UPD-2 | A atualização baixa e é verificada (assinatura) em segundo plano e instala quando ninguém está usando: no desktop ao fechar, no Android ao ir para o fundo. Nunca instala no meio de um vídeo. No Windows ela baixa também durante o vídeo, que tem sempre a vez: para com menos de 10 s guardados e volta com 20 s. Fechou no meio do download: a janela some e o resto termina sem ela, em até 3 min. Pacote pronto que ficou sem instalar por duas aberturas entra antes da janela, uma vez (`docs/atualizacao-windows.md`) | `shell/update.rs`; `shell/closing.rs`; `desktop/pace.rs`, `desktop/installs.rs` |
| R-UPD-3 | Só quando o Android não deixa instalar sozinho o app avisa: notificação ao sair e, depois de alguns dias, um aviso na home | `shell/update.rs`; `ui/lib/updater.svelte.ts` |

## 3. Máquinas de estado

### E-1. Abertura do app

```
iniciando ──falha ao abrir o banco──► erro de início (tela com o motivo)
    │
    ▼
idioma pronto ──welcome_done ausente e sem conta──► Configuração guiada (R-SET-5)
    │  (welcome_done ilegível conta como visto:          │ addons → perfis → conta,
    │   nunca força a configuração em quem já usa)      │ cada passo pulável
    │◄──────────── grava welcome_done (pronto ou pular) ◄┘
    ▼
mais de um perfil e nenhum escolhido? ──sim──► Quem está assistindo? ──► escolhido
    │ não                                                                  │
    ▼◄─────────────────────────────────────────────────────────────────────┘
páginas (recarregam ao trocar de perfil)
```
Onde: `ui/routes/+layout.svelte` (`checkWelcome`, `showGate`), `ui/lib/onboarding.svelte.ts`,
`ui/lib/components/Welcome.svelte`. Ajustes › Perfis reabre a configuração (`openOnboarding`) sem
mudar nada guardado; reaberta, Esc a fecha.

### E-2. Home

| Estado | Condição | Mostra |
|---|---|---|
| carregando | lista de catálogos ainda não chegou | destaque em espera |
| falhou | a lista de add-ons não pôde ser lida | "Não foi possível carregar os catálogos…" + Tentar de novo |
| sem catálogos | nenhum catálogo oferecido | "Nenhum catálogo ainda" + Instalar addon · Importar |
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
                              ├─ manual ──► Encontrar uma automaticamente · Escolher outra fonte · Voltar
                              └─ todas falharam ──► Escolher outra fonte · Voltar
```
O motor de torrent fora do ar não culpa nenhum add-on: as fontes web ainda são tentadas.
Onde: `ui/routes/player/+page.svelte` (`status`, `next`, `failed`, `cannotStart`, `ended`).

### E-4. Conta e sync

```
sem conta ──criar──► aguardando código ──código certo──► conectado
    ▲   └──entrar──────────────────────────────────────►    │
    │                                                       │ a cada 2 min: puxa → aplica (mais
    │                                                       │ recente vence) → envia → limpa
    └── sair (envia o pendente; se falhar, pergunta; guarda cópia) ◄┘
```
O servidor pode recusar a sessão (senha trocada em outro aparelho ou em Minha conta, conta
excluída em Minha conta, sessão vencida): o aparelho
fica conectado à conta mas **precisa entrar de novo** (`SyncInfo.needsSignIn`), e as mudanças
ainda não enviadas ficam guardadas até lá. Sem servidor configurado no build, a seção mostra
que o sync não está disponível (`available: false`).
Onde: `core/sync/mod.rs`, `shell/commands/sync.rs`, `ui/lib/components/SyncSection.svelte`.

### E-5. Atualização

```
ocioso ──hora da verificação──► verificando ──nada novo──► em dia ──► ocioso
                                    │  └──erro──► nova tentativa em 1 min no Windows, 15 min no Android (dobrando)
                                    ▼
                                baixando (progresso %) ──verificado──► pronta
                                                                        │ ninguém usando
                                                                        ▼
                                                                    instalando
                    (Android sem permissão/bloqueado: "pronta" + motivo, aviso na home)
```
No Windows, fechar a janela verificando ou baixando não interrompe: o processo segue sem janela
até "pronta" e instala, ou desiste (3 min, 15 s sem receber nada, ou linha lenta demais) e a
próxima abertura continua de onde parou. Abrir de novo nesse meio tempo volta ao estado em que
estava, com uma janela nova.

Motivos de "pronta, mas não instala sozinha" (`blocked`): falta a permissão de instalar
(`permission`, ou `autoblocker` no Samsung), política do aparelho (`restricted`), o Android pede
um toque (`confirm`), a instalação falhou e pode ser tentada de novo (`retry`), falta espaço
(`space`), cópia assinada com outra chave (`incompatible`), aparelho incompatível (`device`),
verificação de desenvolvedor do Android (`unverified`).
Onde: `shell/update.rs`; `ui/lib/commands.ts` `UpdateStatus` (`busy`, `ready`, `upToDate`,
`error`, `blocked`).
