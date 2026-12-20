# Tutio: modelagem do domínio e consistência

Data: 2026-12-20 · Status: feito em modo autônomo (o Felipe pediu uma rodada completa e prefere
execução sem interrupções); as decisões estão na seção 8, revisáveis · Branch: `dev`
Antecessoras: [jornadas, regras e estados](2026-12-20-jornadas-regras-estados-design.md) (que
criou o glossário e as três primeiras ADRs) e [arquitetura e limites](2026-12-20-arquitetura-limites-design.md)
(fase 5, ADR 0004).

Entregáveis:
- [`docs/domain-model.md`](../../domain-model.md): as entidades, como cada uma é identificada, as
  invariantes e onde cada uma é garantida, e o nome de cada conceito em cada camada.
- [`GLOSSARY.md`](../../../GLOSSARY.md) revisto: termos que faltavam, definições sem regras
  dentro, palavras a evitar que o próprio projeto usava.
- [ADR 0005](../../adr/0005-stored-names-stay-the-code-speaks-the-glossary.md) e
  [ADR 0006](../../adr/0006-titles-are-known-by-the-add-on-id.md).
- Correções no núcleo (seção 5), nos textos dos cinco idiomas (seção 6) e nas docs e no site
  (seção 7).

## 1. Por que esta rodada

A rodada de jornadas escreveu o vocabulário; a de arquitetura, as fronteiras. Faltava conferir se
**o código, os textos, o banco e as docs falam a mesma língua e garantem as mesmas regras**. Um
glossário que o código contradiz ensina errado a quem chega, e uma regra garantida num caminho só
(a tela, mas não o núcleo; o aparelho, mas não a nuvem) quebra quando alguém entra pelo outro.

Três motivos para agora:
1. **Contribuidores de fora** (meta da fase 4) leem o código antes das docs: `WatchedItem`,
   `owner_profile_id` e `link_key` dizem outra coisa que o glossário.
2. **A rodada de teste P-4** vai classificar relatos pelas regras R-; uma regra escrita errado vira
   "bug" que não é, ou esconde um que é.
3. **O site é público** e a página de privacidade dizia coisas que o app não faz.

## 2. Objetivo, não-objetivos e anti-objetivos

**Objetivo.** Um modelo do domínio único e verificável: cada conceito com um nome, cada entidade
com uma identidade clara, cada invariante garantida no núcleo (ADR 0004) e escrita uma vez, e as
docs dizendo o que o código faz.

**Não-objetivos.**
- Função nova. Só fechar furos entre o que as regras prometem e o que o código garante.
- Renomear o que já está gravado: tabelas, colunas, chaves de configuração, JSON do backup, o
  esquema do Supabase (ADR 0005).
- Mexer no Supabase ou em `core/sync` além de renomes mecânicos e da regra de "mesmo nome".

**Anti-objetivos** (seria fracasso mesmo "funcionando"):
- Um renome que perca dados de quem já usa (chave lida com outro texto, backup antigo que não
  carrega mais, sync entre versões que não se entende).
- Mudar a escolha automática de fonte: `autopick_eval` tem de dar os mesmos números.
- Um glossário que vira especificação: regras e nomes de tabela vão para `docs/domain-model.md`
  e para o documento de regras, nunca para o glossário.

## 3. Como foi feito

Quatro auditorias em paralelo, só de leitura, cada uma verificando no código o que relatou:
(a) identificadores do núcleo e do shell contra o glossário; (b) a interface e os textos dos cinco
idiomas; (c) o modelo de dados atravessando as camadas (SQLite, fio do sync, Supabase, backup,
importação, tipos da UI); (d) as docs vivas e o site contra o código. Deram ~150 achados; os que
importam estão nas seções 4 a 7, o resto ficou de fora com o motivo na seção 9.

## 4. O que as auditorias mostraram

**Furos de regra (o código não garante o que a regra promete):**

| Achado | Onde | Regra |
|---|---|---|
| Restaurar um backup podia trocar o perfil principal. `account.owner` guarda o `uid` de um perfil, e o backup não carrega `uid`: a chave restaurada aponta para um perfil que não existe, o principal cai no primeiro da lista e o sync espalha | `shell/commands/backup.rs` `backup_import`, `restorable_setting` | R-IMP-2 |
| O principal só era protegido no shell; `core` `delete_profile` apagava qualquer um | `core/store/profiles.rs` | R-PROF-3, ADR 0002 |
| A leitura da trava (`== "1"`) estava escrita três vezes no shell | `state.rs`, `commands/addons.rs`, `commands/profiles.rs` | R-ADD-4, ADR 0004 |
| Nome de perfil: a tela limita a 24, o núcleo a nada, a nuvem corta em 48. Um nome longo fica longo aqui e curto nos outros aparelhos, para sempre (o `dirty` é limpo pela data, não pelo conteúdo) | `core/sync/outbox.rs` `fit_for_cloud` | R-PROF-8 |
| "Mesmo nome" tinha duas regras: o sync apara espaços, a importação não (`" Ana"` vira outra Ana); nenhuma compara acentos sem caixa ("Élia" ≠ "élia") | `core/sync/account.rs`, `shell/commands/backup.rs` `merge_people` | R-IMP-2 |
| "O primeiro da lista" tinha dois desempates: o principal usa `position, uid`, a lista usa `position, id` | `core/store/profiles.rs` `profiles` | R-PROF-3 |
| Qualquer perfil, o de uma criança inclusive, podia apagar a conta da casa | `shell/commands/sync.rs` `sync_delete_account` | R-PROF-6 |
| `subs.choice.*` (escolha de legenda por id local de perfil) ia para o arquivo de backup, embora `keys.rs` diga que nunca vai | `core/store/backup.rs` `export` | R-SET-3 |
| Chaves de configuração fora de `keys.rs` (`defaults.*`, `welcome_done`) | `shell/state.rs`, migração v12 | arquitetura |
| A lista das tabelas por perfil copiada cinco vezes | `core/store/profiles.rs`, `core/sync/*` | — |
| `FINISHED` (UI) e `FINISHED_AT` (núcleo) sem teste que os mantenha iguais; os limites do Supabase (8 perfis, nome de 48) copiados à mão no núcleo | `ui/lib/episodes.ts`, `supabase/migrations` | R-LIB-3, R-PROF-1/8 |

**Língua dividida:** o perfil principal se chama `owner` no código e em textos; a marca de visto,
`watched`; o histórico das fontes guarda "links"; e "source" quer dizer quatro coisas (a fonte, o
transporte de uma fonte, o histórico por add-on e de onde se importa). Nos textos: "stream" e
"link" em mensagens de erro, "sua lista" na boas-vindas, Mediathek e Bibliothek no alemão,
"Configurações" apontando para um menu que se chama "Ajustes".

**Docs que o código contradiz:** a página de privacidade do site (omite o TMDB e o YouTube, diz que
"preferências do app" sincronizam e que importar do Stremio não pede senha); `docs/autopick.md`
nomeava add-ons de fontes de terceiros (a linha da ADR 0001); várias regras R- e estados E- com
rótulos ou apontadores errados.

## 5. Abordagens consideradas

| | Abordagem | Prós | Contras | Decisão |
|---|---|---|---|---|
| A | Só docs e textos | Zero risco no código | Deixa os furos de regra, e o código continua ensinando outra língua | Descartada |
| **B** | **Alinhar a língua onde é seguro, fechar os furos no núcleo com teste, registrar o resto** | Corrige o que engana e o que quebra; nada gravado muda | Ficam nomes gravados antigos (`watched`, `account.owner`, `meta_id`), que o mapa por camada explica | **Escolhida** |
| C | Renomear também o que está gravado (migração SQLite, migração no Supabase, backup versão 2) | Uma língua só em todo lugar | Deploy manual no Supabase, sync quebrado entre versões durante a troca, backups antigos para sempre num formato e novos em outro, muito risco por um ganho só de leitura | Descartada (ADR 0005) |

## 6. O que muda no código

**Núcleo (regras que passam a morar em `tutio-core`, com teste):**
1. `store/household.rs` (novo): quem pode o quê na casa. `main_profile_id` (sai de `sync/mod.rs`,
   onde se chamava `owner_profile_id`), `family_locked`, `may_change_addons`, `may_edit_profile`,
   `may_delete_profile`, `may_manage_account`. O shell só pergunta.
2. `delete_profile` recusa o principal, também quando chamado direto.
3. Nome de perfil: aparado, obrigatório e com no máximo `MAX_PROFILE_NAME` (48) caracteres ao
   criar e ao editar, o mesmo limite da nuvem; "mesmo nome" é uma função só (`same_profile_name`:
   apara e compara sem caixa, acentos incluídos), usada pelo sync e pela importação.
4. A lista de perfis segue `position, uid`, o mesmo desempate do principal.
5. `keys::travels_in_backup`: o que vai para o arquivo. Nem o login, nem o perfil ativo, nem as
   escolhas de legenda por perfil, nem `account.owner` (aponta para um `uid` que o arquivo não
   leva). Exportar e restaurar usam a mesma regra.
6. `keys.rs` ganha `DEFAULTS_CINEMETA`, `DEFAULTS_OPENSUBTITLES` e `WELCOME_DONE`, presos pelo
   teste dos textos gravados.
7. `PER_PROFILE_TABLES`: uma lista só das tabelas com dados de perfil.

**Shell:** apagar a conta só pelo perfil principal (R-PROF-6, decisão 8.2). O erro `owner_only`
passa a se chamar `main_only`; `AddonsAccess` diz `isMain`, `mainName`, `mainId`.

**Nomes no código (só identificadores; o texto gravado fica, ADR 0005):** `owner` → main profile;
"source" deixa de nomear o histórico por add-on (`record_addon_attempt`) e a origem de uma
importação (`import_origins`); `remove_progress` → `remove_from_continue_watching`; "link" →
source nos identificadores do histórico das fontes (`source_key`, `SourceStat`,
`record_source_attempt`); `WatchedItem` → `SeenMark`. `StreamSource` (o transporte de uma fonte)
**fica**: o baseline congelado do `autopick_eval` (`v1.rs`, que não se edita) usa esse nome.

**Testes entre camadas:** `scripts/model.test.mjs` confere `FINISHED` = `FINISHED_AT`, os limites
do Supabase (8 perfis vivos, nome de 1 a 48) contra `MAX_PROFILES` e `MAX_PROFILE_NAME`, e o
marcador de "arquivo do torrent" (`u32::MAX`) igual dos dois lados.

**Interface:** sem principal conhecido, a tela não oferece editar nem apagar o principal; a seção
da conta só mostra "Apagar conta" ao principal.

## 7. O que muda nos textos e nas docs

**Textos (cinco idiomas):** "stream"/"link" fora das mensagens para a pessoa; "sua lista" →
biblioteca; alemão só Mediathek e Reihe; francês "extensions" em todos os textos e uma fileira
"Continuer à regarder" diferente da ação "Reprendre"; "Origem" (não "Fonte") para de onde se
importa; "Ajustes"/"Réglages" onde o texto aponta para o menu; "histórico" → progresso e marcas de
visto; três chaves mortas removidas.

**Docs:** glossário revisto; `docs/domain-model.md` novo; regras R- e estados E- corrigidos, mais
as regras que só existiam em comandos (servidor próprio só https ou rede de casa, conta de outra
pessoa, reinstalar religa, limite de 20 em Continuar, limites de linhas da nuvem, add-on
reconfigurado substitui a cópia antiga também na importação); site (privacidade, Stremio pede
senha, o que sincroniza); `docs/autopick.md` sem nome de add-on de fontes de terceiros; READMEs
com caminhos e números certos.

## 8. Decisões tomadas por mim (revisáveis)

1. **Nomes gravados ficam** (ADR 0005). O mapa por camada em `docs/domain-model.md` é o preço.
2. **Apagar a conta da casa é só do perfil principal**, como as configurações da conta (R-PROF-6).
   Sair da conta continua livre: afeta só este aparelho. Mudar o servidor de sync já exige sair
   antes, então não precisa de trava. Reverter é tirar uma linha do shell e o `if` da tela.
3. **Importar continua trocando a cópia antiga de um add-on reconfigurado** (mesmo `manifest.id`,
   outro endereço), como no Stremio: é o mesmo add-on com outra chave, não um add-on a mais. Fica
   escrito como regra (R-ADD-8) e o glossário deixa de dizer "nunca apaga" sem ressalva.
4. **`account.owner` não viaja mais no backup**: o arquivo não leva os `uid` a que ela aponta.
   Num aparelho novo, o principal restaurado é o primeiro da lista, que o backup grava em ordem.
5. **Títulos e vídeos são conhecidos pelo id do add-on** (ADR 0006): o mesmo filme vindo de dois
   add-ons de catálogo com ids diferentes é dois títulos.
6. **A ADR 0001 ganhou o limite que o código já seguia**: o código que lê as marcas que outros
   add-ons de fontes escrevem nas etiquetas (cache de debrid, bandeiras de idioma), e os testes
   que as copiam, citam esses add-ons como formato de dado. Nada mostrado a pessoas os cita:
   `docs/autopick.md` passou a descrevê-los de forma genérica, e os rótulos da avaliação também.
7. **O site só muda na fonte**: publicar é manual e do Felipe; está na lista de pendências de
   `docs/releasing.md`.

## 9. Depois (registrado, com o motivo)

- **Tipo na chave da biblioteca** (`tmdb:1` filme e série colidem): cruza o esquema gravado e a
  nuvem; só com um caso real relatado.
- **Unificar os leitores de episódio** (`import.rs` `meta_id_of` e `autopick` `episode_of` leem
  `anilist:12:3` de jeitos diferentes): a tentativa de 2026-12-20 com o leitor do player foi
  revertida de propósito, e decidir pede ids reais de add-ons de anime.
- **Datas ausentes na importação** viram "agora" e jogam itens velhos para a frente de Continuar:
  muda a ordem do que a pessoa vê depois de importar; pede um teste com um export real do Nuvio.
- **Normalizar posters e nomes longos ao gravar** (hoje só cortados ao enviar): mesmo problema do
  nome de perfil, mas raro e sem efeito visível além da imagem que falta noutro aparelho.
- **Renomes cosméticos** (`position` para ordem, `LibraryItem`, `Shelf.svelte`, `upNext`,
  `heroAutoplay`, `meta_type`/`kind`/`type`): pouco ganho por muita mudança; entram quando alguém
  mexer na área.
- **Estados que E-3/E-4/E-5 não desenham** (`needsSignIn`, os motivos de `blocked`): documentados no
  domínio, sem mudar código.

## 10. Plano

Um commit por bloco, com as checagens verdes em cada um: (1) esta spec; (2) núcleo e shell com
testes; (3) docs, glossário, ADRs e site; (4) textos da UI; (5) renomes; (6) checagens completas
(`cargo fmt/clippy/test`, `autopick_eval`, `pnpm check`, `test:ui`, e2e, `scripts/*.test.mjs`,
`gitleaks`) e push em `dev`.
