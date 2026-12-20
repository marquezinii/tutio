# Tutio: jornadas, regras de negócio e estados

Data: 2026-12-20 · Status: feito em modo autônomo (o Felipe pediu uma rodada completa e prefere
execução sem interrupções); as decisões estão na seção 7, revisáveis · Branch: `dev`
Antecessora: [objetivo, produto e requisitos](2026-12-19-objetivo-produto-requisitos-design.md)
(personas, jobs, requisitos F-/N-/P-, anti-metas). Esta rodada não muda nada daquela.

Entregáveis:
- [`docs/product/jornadas-regras-estados.md`](../../product/jornadas-regras-estados.md): as
  jornadas (J-), as regras de negócio (R-) e as máquinas de estado (E-), cada uma apontando
  para o código que a faz valer.
- [`GLOSSARY.md`](../../../GLOSSARY.md): o vocabulário do domínio, um nome por conceito.
- [`docs/adr/`](../../adr/): três decisões difíceis de desfazer, com o porquê.
- Uma correção de ativação no app (seção 5).

## 1. Por que esta rodada

A rodada de 2026-12-19 disse **para quem** é o Tutio e **o que** ele promete. Faltava escrever,
num lugar só, **como** o produto se comporta: o caminho de cada persona, as regras que o código
aplica (limites, limiares, quem pode o quê) e os estados por onde passam as partes vivas (player,
sync, atualizador, primeira abertura). Até aqui isso só existia espalhado em comentários do código,
em testes e na cabeça do mantenedor.

Três motivos para fazer agora:
1. **A rodada de teste com pessoas de fora (P-4) vai trazer relatos.** Para separar "bug" de "regra
   que a pessoa não entendeu", a regra precisa estar escrita.
2. **Contribuidores de fora** (a meta da fase 4) precisam do vocabulário: hoje o mesmo conceito
   aparece como "link", "fonte", "stream" e "source" dependendo do arquivo.
3. **A primeira sessão decide se o app fica.** É o padrão geral de apps (não há dado do Tutio, e
   nem vai haver: nada é medido no app). Mapear a jornada de ponta a ponta é o jeito de achar onde
   ela trava.

## 2. Objetivo, não-objetivos e anti-objetivos

**Objetivo.** Um documento de referência que um contribuidor ou o próprio mantenedor consulte antes
de mudar um comportamento, e que a rodada P-4 use para classificar cada relato.

**Não-objetivos.**
- Função nova. A fase 4 é de validação; a única mudança de código aqui fecha um beco sem saída que
  já existia (seção 5).
- Reescrever as specs anteriores. Elas continuam valendo; este documento aponta para elas.
- Documentar a implementação (tabelas, comandos). O glossário é só linguagem; o documento de regras
  cita o código pelo arquivo e pela função, não por linha (linhas mudam a cada commit).

**Anti-objetivos** (seria fracasso mesmo "funcionando"):
- **Medir a ativação dentro do app.** A skill de onboarding sugere funil, métricas de ativação,
  e-mails de acompanhamento e tours com progresso salvo. Tudo isso fere "sem telemetria" (N-7) e
  "medir não pode virar rastrear". O momento "aha" fica definido, mas é **validado só nas entrevistas
  da P-4**, nunca contado no app.
- Qualquer texto que cite, sugira ou "recomende" um add-on de fontes de terceiros (risco legal da
  spec de 2026-12-19, seção 5).
- Um documento que envelhece calado: as regras citam onde estão no código, para quem mudar o código
  saber o que atualizar.

## 3. O momento "aha" e o caminho mínimo até ele

**Momento "aha" (definido, não medido):** *o primeiro vídeo começa a tocar na primeira sessão, sem a
pessoa escolher link.* É o job 1 da spec de produto e a promessa do slogan ("é só apertar Assistir").

**Caminho mínimo até o valor, como estava** (inventário da skill de onboarding, conferido no código
e no app rodando com o mock):

| # | Passo | O que a pessoa vê | Problema |
|---|---|---|---|
| 1 | Instalar | SmartScreen / "apps desconhecidos" | Fora do app; o site e o README já preparam (P-1) |
| 2 | Primeira abertura | Boas-vindas: criar conta, entrar, continuar sem conta, importar | Bom: tudo pulável, conta adiável |
| 3 | Perfil | "Quem está assistindo?" só com mais de um perfil | Bom |
| 4 | Home | Fileiras cheias de capas (Cinemeta) | **Parece pronto, mas não toca nada** |
| 5 | Abrir um título, Assistir | Player procura e falha: "Nenhum addon tem uma fonte para este título." | **Beco sem saída**: o botão era "Escolher outra fonte", que também não tem nada |

O passo 4 é a descoberta principal desta rodada. A primeira abertura instala só o **Cinemeta**
(catálogos) e o **OpenSubtitles** (legendas), de propósito: o Tutio nunca vem com add-on de fontes
(ADR 0001). Então a home enche de capas e nenhum estado vazio dispara, porque nada está vazio. A
pessoa só descobre que falta algo quando aperta Assistir, que é exatamente o momento que deveria ser
o "aha".

## 4. Abordagens consideradas

| | Abordagem | Prós | Contras | Decisão |
|---|---|---|---|---|
| **A** | **Documentar tudo e fechar só o beco sem saída da ativação**: aviso na home quando nenhum add-on dá vídeos, com Importar e Add-ons; ação útil no erro do player | Ataca o maior ponto de abandono com mudança pequena; não é função nova; respeita a fase 4 | Não resolve "a pessoa não tem add-on de fontes nenhum" (e não deve: ADR 0001) | **Escolhida** |
| B | Assistente de primeira abertura em passos (checklist com progresso: conta → perfis → add-ons → primeiro vídeo) | Padrão clássico de onboarding; progresso visível | Mais telas antes do valor (Hick); a checklist com progresso tende a pedir contagem; o configurador não precisa de tutorial | Descartada |
| C | Vir com um add-on de fontes de domínio público instalado (Public Domain Movies), para o "aha" acontecer sempre | O primeiro Assistir sempre toca | Abre a porta do "app que vem com fontes" (ADR 0001); o catálogo dele não tem quase nada do que a home mostra, então a maioria dos títulos continuaria sem fonte | Descartada; o add-on segue como sugestão de um toque em Add-ons |
| D | Só documentar, sem tocar no código | Zero risco | Deixa o maior abandono da primeira sessão como está, já identificado | Descartada |

**Por que A:** o problema não é falta de função, é um estado que não se anuncia. Dizer na hora certa
("ainda não dá para assistir; traga seus add-ons") resolve para o configurador, que é a persona
principal e quase sempre já tem add-ons em outro app.

## 5. O que mudou no app

1. **Home, aviso "Ainda não dá para assistir"** (`routes/+page.svelte`, helper `lib/sources.ts`
   `nothingPlays`): aparece quando nenhum add-on ligado declara o recurso `stream`. **Importar** é a
   ação principal (o configurador já tem add-ons no Stremio ou no Nuvio) e **Add-ons** a segunda. O
   texto não cita nenhum add-on. Some sozinho quando um add-on de fontes chega (a home recarrega com
   `addons-changed` e `sync-changed`) e pode ser dispensado (`sources_hint_dismissed`). Quando ele
   aparece, o aviso de "Encontramos o Nuvio" não aparece junto: o novo já oferece Importar.
2. **Player, erro sem fonte nenhuma**: quando a busca não encontrou link algum, o botão vira
   **Gerenciar addons** no lugar de "Escolher outra fonte" (que levava a uma lista vazia).
3. **Consistência**: o pt-BR diz "addon" em todos os textos; o player usa a constante `FINISHED` (0,92) de `lib/episodes.ts` em vez de três
   cópias do número; o francês passa a dizer "extension" em todos os textos (13 diziam "module",
   enquanto o menu e a página se chamam "Extensions").
4. **Mock de desenvolvimento**: o usuário semeado (`?seed`) ganha um add-on de fontes de mentira
   (o "Preview" que já respondia `auto_sources`); `?seed&nosource` mostra a primeira abertura.

Testes: `lib/sources.test.ts` (as duas formas de declarar `stream`, add-on desligado, a primeira
abertura) e dois fluxos novos em `e2e/smoke.spec.ts` (o aviso aparece, leva a Importar e Add-ons e
pode ser dispensado; e não aparece quando há fontes).

## 6. Inconsistências encontradas

| Achado | Onde | O que foi feito |
|---|---|---|
| Limiar de "terminado" (92%) copiado três vezes no player | `routes/player/+page.svelte` | Corrigido: usa `FINISHED` |
| Desenho do desktop diz sync "last-writer-wins **por campo**"; o código faz por **linha** (`updated_at`), com marcas de exclusão por 180 dias | `docs/.../2026-12-06-tutio-desktop-design.md` §6, `crates/tutio-core/src/sync/mod.rs` | O código vale; ADR 0003 registra |
| Desenho do desktop diz "add-on padrão: só Cinemeta"; o código instala Cinemeta **e** OpenSubtitles | `crates/tutio-shell/src/state.rs` | O código vale; regra R-ADD-1 |
| Francês: 13 textos diziam "module", e o menu, a página e outros 28 textos "extension" | `lib/i18n/fr.ts` | Corrigido: "extension" em todos |
| Português: 71 textos diziam "addon" e 5 "add-on" | `lib/i18n/pt-BR.ts` | Corrigido: "addon" em todos (a grafia que o público do Stremio usa); os documentos seguem com "add-on" |
| "Link", "fonte", "stream" e "source" para o mesmo conceito | specs, código, UI | Glossário escolhe **fonte** (UI) / **source** (código e inglês); "stream" só para o recurso do protocolo |
| "Fim antecipado" (menos de 90% e mais de 2 min restando conta como falha do link) parece outro limiar de "terminado", mas é outra regra | `routes/player/+page.svelte` `ended` | Documentado como R-PLAY-5, separado de R-LIB-3 |
| Comentários diziam que as fileiras escondidas da home sincronizam; a configuração `home` fica no aparelho | `routes/settings/+page.svelte`, `lib/homePrefs.ts` | Corrigido (só os comentários) |

Encontradas e **não** corrigidas nesta rodada (cada uma muda comportamento e merece teste próprio;
ficam como acompanhamento):

| Achado | Onde |
|---|---|
| Fim entre 90% e 92%: não é falha (R-PLAY-5) nem terminado (R-LIB-3), então nem enfileira o próximo episódio nem marca visto | `routes/player/+page.svelte` `ended`, `queueNext` |
| A UI oferece o que o núcleo recusa: Editar no perfil principal para todos (`owner_only`), Apagar perfis alheios com a trava ligada | `routes/settings/+page.svelte`; `shell/commands/profiles.rs` |
| Dois erros do núcleo chegam crus, em inglês, sem chave `err.*`: nome de perfil vazio e "último perfil" | `core/store/profiles.rs` |
| Sem perfil principal registrado, o desempate é por `id` num lugar e por `uid` em outro: depois de restaurar uma cópia com posições iguais, o principal pode mudar no primeiro sync | `core/sync/mod.rs` `owner_profile_id` |
| O limite de 8 perfis está em 4 lugares (e "8" fixo no texto do erro); um aparelho pode passar de 8 depois de um sync, até os nomes iguais se fundirem | `core/store/mod.rs`, `ProfileGate.svelte`, `settings`, `err.profile_limit` |
| Nome de perfil: 24 caracteres na UI, 48 na nuvem, sem limite no núcleo | `settings`, `core/sync/outbox.rs`, `core/store/profiles.rs` |
| A chave da trava só aparece com mais de um perfil | `routes/settings/+page.svelte` |
| Modo manual num segundo aparelho: as fontes não sincronizam (R-PLAY-6), e "Retomar" precisa da fonte salva, então um título começado em outro aparelho não mostra Retomar | `routes/detail/[type]/[id]/+page.svelte` |
| Importação do Stremio perde as marcas de visto de séries e não tem "manter separados" | `core/import.rs` |
| "Sair agora perde as mudanças" (`sync.signOutUnsent`) não conta que uma cópia de segurança foi salva antes | `lib/i18n/*.ts`; R-SYNC-5 |
| Outros estados sem ação: busca que falhou (sem Tentar de novo), filtro vazio em Explorar e na Biblioteca, página de Addons vazia para quem não é o principal | `routes/search`, `routes/discover`, `routes/library`, `routes/addons` |
| Se ler `welcome_done` falhar, as boas-vindas são puladas em silêncio | `routes/+layout.svelte` `checkWelcome` |
| `home.welcome` e `welcome.title` têm o mesmo texto | `lib/i18n/*.ts` |
| As contagens de testes de `docs/characterization-2026-12.md` estão velhas | esse documento |

## 7. Decisões tomadas por mim (revisáveis)

- **Modo autônomo.** O Felipe pediu a rodada completa e prefere execução sem interrupções; nenhuma
  decisão abaixo é de produto novo, só de forma.
- **Idiomas.** Spec e documento de regras em pt-BR, como os documentos de produto. `GLOSSARY.md` e os
  ADRs em inglês, como os arquivos da raiz e o código, com o termo do app em pt-BR ao lado de cada
  verbete do glossário.
- **IDs novos.** J- (jornadas), R-<área>- (regras) e E- (estados). Não colidem com P-, F-, N- e D-
  da spec de produto, que continuam sendo citados.
- **ADRs só para três decisões** que passam nos três testes (difícil de desfazer, surpreendente sem
  contexto, fruto de uma troca real): sem add-on de fontes de fábrica; add-ons da conta com trava do
  dono; sync local primeiro com última escrita vencendo por linha. "Modo automático ligado por
  padrão" **não** virou ADR: desfaz-se com uma configuração; está na spec de produto (F-1) e em
  R-PLAY-1.
- **O aviso da home é dispensável.** Não prender a pessoa (skill de onboarding); quem dispensar e
  apertar Assistir ainda encontra "Gerenciar addons" no erro do player.
- **Importar vem antes de Add-ons** no aviso: a persona principal já tem add-ons em outro app; colar
  uma URL de manifesto é o caminho mais técnico.
- **Nada medido no app.** O "aha" é validado pela pergunta 1 e 3 da P-4 ("ainda usa?", "o que
  quebrou?"). Acrescentei ao roteiro de teste uma observação para o Felipe: perguntar se o primeiro
  Assistir tocou.

## 8. Deixado para depois

- **Estado vazio da busca** ("Nada encontrado") não oferece ação. Baixo impacto: a busca já mostra
  sugestões antes de digitar. Revisitar se a P-4 trouxer relato.
- **Primeira abertura sem internet**: o Cinemeta não instala e a home mostra "Instalar add-on". O app
  tenta de novo na próxima abertura (`mark_default_addon` só marca quando deu certo), mas não diz que
  foi a rede. Revisitar com relato.
- **Explicar o perfil principal** na tela de perfis: hoje ele aparece em Configurações (a seção
  "Addons para a família toda", com a trava) e em Add-ons ("gerenciados por …"), mas não onde os
  perfis são criados. Esperar a P-4 dizer se confunde.
