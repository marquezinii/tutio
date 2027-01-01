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

A saúde **não muda a nota nem as esperas** do modo automático: só mostra.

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

## Onde fica, e por quanto tempo

- **Só neste aparelho.** Não sincroniza, não entra no backup e não é enviado a ninguém.
- **Sem o endereço do add-on**, que costuma ter a chave pessoal: no lugar dele fica um hash.
- **30 dias.** O mais velho some ao abrir o app.
- **Zerar histórico das fontes**, em Ajustes, apaga tudo; sair da conta também.
- Por hora, e não por dia: o dia é o de quem lê, e às 21 h de Brasília já é o dia seguinte em UTC.

O banco guarda somas, não cada pedido: são no máximo 13 linhas por add-on a cada hora de uso.

## Onde está cada parte

- `crates/tutio-core/src/health.rs`: a regra inteira: os tipos de problema, a dúvida sobre a internet (`Log`) e o
  veredito (`health`).
- `crates/tutio-core/src/store/health.rs`: a tabela `source_health`.
- `crates/tutio-core/src/addon.rs` `streams`: mede cada resposta. `sources.rs` `keep_heard` a grava ao fim da
  busca; `report` e `ran` gravam o que o player contou.
- Comando `sources_health`: `crates/tutio-shell/src/commands/sources.rs` no Windows,
  `crates/tutio-web/src/play.rs` no navegador.
- `packages/ui/src/lib/addonHealth.ts` (as palavras e os números) e `components/AddonHealth.svelte` (a tela).

Testes: os de `health.rs`, `store/health.rs` e `sources.rs`
(`health_comes_from_the_answers_and_from_the_player`, com add-ons de mentira), `addonHealth.test.ts` e
`packages/ui/e2e/smoke.spec.ts`. Para ver a tela sem add-on nenhum: `pnpm ui:dev` e `/addons?seed`, com
`&health=down` ou `&health=new`.

## Limites

- Só se sabe do add-on quando alguém procura o que assistir: o Tutio não pergunta nada só para medir, para não
  pesar nos servidores dos outros.
- Com um add-on só instalado (sem o Cinemeta nem outro), não dá para separar a queda dele da da internet de casa, e
  as falhas não contam.
- No navegador, não conseguir conectar e demorar demais podem vir com o mesmo nome: ele não diz qual dos dois foi.
- Um add-on removido e instalado de novo no mesmo endereço, antes de 30 dias, encontra o histórico dele.
