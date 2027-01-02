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
| Tabelas | `source_stats`, `link_stats`, `source_habits` | `source_health`, `source_failing` |

A saúde **não muda a nota** de nenhuma fonte. O modo automático só usa dela uma coisa: não espera por um add-on
que está fora do ar ([abaixo](#o-automático-não-espera-por-quem-está-fora-do-ar)).

## O que se mede

De cada add-on que dá fontes, hora a hora:

- **Resposta**: cada pedido de fontes, quanto levou e como acabou: com fontes, sem nenhuma (um "não
  encontrado", 404 ou 410, é isso também) ou com um problema. Uma busca pede duas vezes a quem falha, e a
  lista aberta à mão pede de novo: o mesmo título na mesma hora é uma falha só, e nenhuma se a segunda
  tentativa da busca deu certo.
- **Problema**: demorou demais, sem conexão, recusou (401 e 403: em geral a chave venceu), recebeu pedidos demais
  (429), erro do próprio add-on (os outros códigos) ou uma resposta que não dá para ler.
- **Desempenho**: quantas fontes dele tocaram, quantas falharam antes da imagem e quantas caíram no meio, quanto
  levou até a imagem, quanto se assistiu e quantas vezes o filme parou por falta de dados. Um arquivo que chegou
  e que este aparelho é que não sabe tocar não conta contra o add-on.

**Sem internet, todos falham juntos, e nenhum tem culpa.** Por isso não conseguir conectar, demorar demais ou
receber uma resposta ilegível (a página de login de um hotel) só conta contra o add-on se havia internet
**enquanto** ele falhava:

- **Outro add-on respondeu a um pedido que corria ao mesmo tempo.** Um que respondeu logo antes ou logo depois
  não serve: uma queda da internet tem respostas boas dos dois lados. Um add-on deste computador ou da rede de
  casa também não: ele responde sem internet.
- **Ninguém respondeu**: ao fim da busca, o Tutio pede o manifesto de um add-on de cada vez, até um responder, a
  mesma pergunta que o player faz antes de culpar uma fonte (R-PLAY-14). Se nenhum responde, a falha é
  esquecida.

Recusa, pedidos demais e erro do próprio add-on contam sempre: quem diz não estava lá para dizer. A exceção é o
erro de um add-on de casa, que pode ser a falta de internet dele: passa pela mesma dúvida. No navegador, o
pedido de fontes não passa pelo cache dele, que responderia pelo add-on.

## O veredito

Vale o que aconteceu nos **últimos 7 dias**, e vale o pior que for verdade, nesta ordem:

| O que a linha diz | Quando |
|---|---|
| Recusa os pedidos: confira a chave | falhou em 3 títulos ou mais desde a última resposta, sempre com uma recusa |
| Não está respondendo | falhou em 3 títulos ou mais desde a última resposta |
| Costuma não responder | respondeu menos de 80 % de pelo menos 5 pedidos, ou nenhum de 3 ou 4 |
| As fontes dele costumam falhar | de pelo menos 4 tentativas, menos da metade tocou sem cair no meio |
| Pouco usado nos últimos 7 dias | menos de 3 pedidos |
| Responde, mas não trouxe fontes ultimamente | nenhuma resposta com fontes |
| Demora para responder | leva 6 s ou mais, em média |
| Funcionando bem | o resto |

São 3 títulos, e não 3 pedidos: um título só pode ser o que o add-on não sabe responder, por mais vezes que se
peça. Uma resposta qualquer, para qualquer título, desfaz a sequência na hora. "Funcionando bem" pede ao menos
uma resposta com fontes: uma hospedagem que acabou costuma dizer "não encontrado" a tudo. Os 6 s são o máximo que o modo automático
espera pelos outros com algo para tocar na mão (`autopick::Timing::grace_weak`): quem leva mais quase sempre
chega tarde.

## O automático não espera por quem está fora do ar

Com algo para tocar na mão, o modo automático ainda dá aos outros add-ons de 1 a 6 s, porque um deles pode ter
coisa melhor (R-PLAY-2). Um add-on fora do ar e mudo gastava esse tempo inteiro em todo filme. Agora, quem
falhou em 3 títulos desde a última resposta **é pedido como os outros, mas ninguém espera por ele**:

- **Se nenhum outro tem nada, espera-se por ele como antes**: a resposta dele é a única que resta.
- **Se ele voltou**, a resposta entra na lista para a próxima tentativa, e desfaz a sequência: no filme seguinte ele
  já é esperado.
- **Se todos parecem fora do ar**, ninguém é dado como caído: é mais provável que seja este aparelho.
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
- **Zerar o que o Tutio aprendeu**, em Ajustes, apaga tudo; sair da conta também.
- Por hora, e não por dia: o dia é o de quem lê, e às 21 h de Brasília já é o dia seguinte em UTC.

O banco guarda somas, não cada pedido: são no máximo 14 linhas por add-on a cada hora de uso. Os títulos em que
um add-on falhou desde a última resposta ficam à parte, também como hash, e somem quando ele responde.

## Onde está cada parte

- `crates/tutio-core/src/health.rs`: a regra inteira: os tipos de problema, a dúvida sobre a internet (`Log`) e o
  veredito (`health`), e quem está fora do ar (`is_down`).
- `crates/tutio-core/src/store/health.rs`: as tabelas `source_health` e `source_failing`.
- `crates/tutio-core/src/addon.rs` `streams`: mede cada resposta. `sources.rs` `keep_heard` a grava ao fim da
  busca, depois de perguntar se havia internet quando é preciso; `report` e `ran` gravam o que o player contou; `down` diz por quem não esperar, e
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

- Só se sabe do add-on quando alguém procura o que assistir: o Tutio não pede fontes só para medir, para não
  pesar nos servidores dos outros. A única pergunta a mais é a da internet, acima, e só quando ninguém
  respondeu à busca.
- A internet que volta entre a falha e essa pergunta faz parecer que estava lá: cada add-on perde um título, e a
  próxima resposta dele desfaz isso. Três piscadas assim sem resposta nenhuma no meio diriam "Não está
  respondendo" de todos; o automático não acredita quando são todos.
- Com um add-on só instalado (sem o Cinemeta nem outro), não dá para separar a queda dele da da internet de casa:
  só contam as falhas que ele mesmo diz.
- No navegador, não conseguir conectar e demorar demais podem vir com o mesmo nome: ele não diz qual dos dois foi.
- Um add-on removido e instalado de novo no mesmo endereço, antes de 30 dias, encontra o histórico dele.
