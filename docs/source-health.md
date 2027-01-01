# Source Health Engine

O Tutio guarda, neste aparelho, como cada add-on de fontes respondeu nos últimos 30 dias e como as fontes
dele tocaram. Em **Addons**, cada um deles ganha uma linha que diz como vai ("Funcionando bem · responde em
1,8 s", "Não está respondendo"); aberta, ela mostra os números da última semana, o que deu errado e o mês dia a
dia. Este documento diz o que se mede, como sai o veredito e onde está cada parte. A regra do produto é
R-ADD-12 em [`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

## O problema

Quando um filme não abria, não dava para saber de quem era a culpa: do add-on fora do ar, da chave vencida, das
fontes dele ou da internet de casa. O modo automático já aprende quem costuma tocar
([autopick.md](autopick.md)), mas aquilo é outra coisa:

| | O que o automático aprende | A saúde das fontes |
|---|---|---|
| Para quem | o próprio Tutio, para dar a nota | a pessoa, para ler |
| O que é | uma crença: desbota com o tempo e divide a culpa entre servidor, rede e formato | o que aconteceu, com a data |
| De onde vem | só do que tocou ou não | também de como o add-on respondeu: quanto levou e por que falhou |
| Tabelas | `source_stats`, `link_stats`, `source_habits` | `source_health` |

A saúde **não muda a nota** de nenhuma fonte. O modo automático só usa dela uma coisa: não espera por um add-on
que está fora do ar ([abaixo](#o-automático-não-espera-por-quem-está-fora-do-ar)).

## O que se mede

De cada add-on que dá fontes, hora a hora:

- **Resposta**: cada pedido de fontes, quanto levou e como acabou: com fontes, sem nenhuma (um "não
  encontrado", 404 ou 410, é isso também) ou com um problema.
- **Problema**: demorou demais, sem conexão, recusou (401 e 403: em geral a chave venceu), recebeu pedidos demais
  (429), erro do próprio add-on (os outros códigos) ou uma resposta que não dá para ler.
- **Desempenho**: quantas fontes dele tocaram e quantas falharam, quanto levou até a imagem, quanto se assistiu
  e quantas vezes o filme parou por falta de dados. Um arquivo que chegou e que este aparelho é que não sabe
  tocar não conta contra o add-on.

**Uma falha só conta se algum add-on respondeu por volta da mesma hora** (30 s antes ou depois). Sem internet,
todos falham juntos, e nenhum tem culpa. A falha em dúvida espera na memória e é esquecida se ninguém
responder.

## O veredito

Vale o que aconteceu nos **últimos 7 dias**, e vale o pior que for verdade, nesta ordem:

| O que a linha diz | Quando |
|---|---|
| Não está respondendo | os 3 últimos pedidos, ou mais, falharam |
| Costuma não responder | respondeu menos de 80 % de pelo menos 5 pedidos |
| As fontes dele costumam falhar | tocou menos da metade de pelo menos 4 tentativas |
| Responde, mas nunca traz fontes | 10 respostas ou mais, todas vazias |
| Pouco usado nos últimos 7 dias | menos de 3 pedidos |
| Demora para responder | leva 6 s ou mais, em média |
| Funcionando bem | o resto |

Três falhas, e não duas, porque uma busca só já pede de novo a quem falhou: é preciso mais uma busca para
dizer que ele caiu. Uma resposta qualquer desfaz a sequência na hora. Os 6 s são o máximo que o modo automático
espera pelos outros com algo para tocar na mão (`autopick::Timing::grace_weak`): quem leva mais quase sempre
chega tarde.

## O automático não espera por quem está fora do ar

Com algo para tocar na mão, o modo automático ainda dá aos outros add-ons de 1 a 6 s, porque um deles pode ter
coisa melhor (R-PLAY-2). Um add-on fora do ar e mudo gastava esse tempo inteiro em todo filme. Agora, quem
falhou nos 3 últimos pedidos **é pedido como os outros, mas ninguém espera por ele**:

- **Se nenhum outro tem nada, espera-se por ele como antes**: a resposta dele é a única que resta.
- **Se ele voltou**, a resposta entra na lista para a próxima tentativa, e desfaz a sequência: no filme seguinte ele
  já é esperado.
- **Vale por 3 h desde a última falha**, mais ou menos uma noite. Na seguinte espera-se por ele uma vez, porque ele
  pode ter voltado.

No simulador do modo automático (`autopick_eval`, 400 noites, sem a página do título aberta antes), com um add-on
mudo a mais em cada noite:

| O add-on a mais | Noites boas | Mediana até a imagem | As 10 % mais lentas |
|---|---|---|---|
| não existe | 95,0 % | 5,9 s | 16,4 s |
| mudo, e espera-se por ele (antes) | 95,0 % | 6,9 s | 18,5 s |
| mudo, e sabe-se que caiu (agora) | 95,0 % | **5,9 s** | **16,4 s** |
| nenhum; um dos que havia voltou e ainda é dado como caído | 94,5 % | 5,9 s | 16,4 s |

A última linha é o preço de errar o palpite em todas as noites: 2 noites boas em 400. Quem falha na hora (um erro
503, por exemplo) nunca segurou ninguém; o ganho é com quem não responde nada.

## Onde fica, e por quanto tempo

- **Só neste aparelho.** Não sincroniza, não entra no backup e não é enviado a ninguém.
- **Sem o endereço do add-on**, que costuma ter a chave pessoal: no lugar dele fica um hash.
- **30 dias.** O mais velho some ao abrir o app.
- **Zerar histórico das fontes**, em Ajustes, apaga tudo; sair da conta também.
- Por hora, e não por dia: o dia é o de quem lê, e às 21 h de Brasília já é o dia seguinte em UTC.

O banco guarda somas, não cada pedido: são no máximo 13 linhas por add-on a cada hora de uso.

## Onde está cada parte

- `crates/tutio-core/src/health.rs`: a regra inteira: os tipos de problema, a dúvida sobre a internet (`Log`) e o
  veredito (`health`), e quem está fora do ar (`is_down`).
- `crates/tutio-core/src/store/health.rs`: a tabela `source_health`.
- `crates/tutio-core/src/addon.rs` `streams`: mede cada resposta. `sources.rs` `keep_heard` a grava ao fim da
  busca; `report` e `ran` gravam o que o player contou; `down` diz por quem não esperar, e
  `autopick/gather.rs` `awaited` não espera.
- Comando `sources_health`: `crates/tutio-shell/src/commands/sources.rs` no Windows,
  `crates/tutio-web/src/play.rs` no navegador.
- `packages/ui/src/lib/addonHealth.ts` (as palavras e os números) e `components/AddonHealth.svelte` (a tela).

Testes: os de `health.rs`, `store/health.rs` e `sources.rs`
(`health_comes_from_the_answers_and_from_the_player`, com add-ons de mentira), os
`nobody_waits_for_an_add_on_that_is_down` de `tests/autopick_gather.rs` e de `tests/autopick_eval` (a tabela acima),
`addonHealth.test.ts` e `packages/ui/e2e/smoke.spec.ts`. Para ver a tela sem add-on nenhum: `pnpm ui:dev` e `/addons?seed`, com
`&health=down` ou `&health=new`.

## Limites

- Só se sabe do add-on quando alguém procura o que assistir: o Tutio não pergunta nada só para medir, para não
  pesar nos servidores dos outros.
- Com um add-on só instalado (sem o Cinemeta nem outro), não dá para separar a queda dele da da internet de casa, e
  as falhas não contam.
- No navegador, não conseguir conectar e demorar demais podem vir com o mesmo nome: ele não diz qual dos dois foi.
- Um add-on removido e instalado de novo no mesmo endereço, antes de 30 dias, encontra o histórico dele.
