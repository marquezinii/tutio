# Seamless Failover

Quando a fonte que está tocando falha, outra continua o filme do mesmo segundo, sozinha. Este
documento diz como o Tutio percebe o problema, quem assume, o que a pessoa vê e onde está cada
parte. As regras do produto são R-PLAY-2, R-PLAY-5, R-PLAY-14 e R-PLAY-23 em
[`jornadas-regras-estados.md`](product/jornadas-regras-estados.md); como a próxima fonte é escolhida
está em [`autopick.md`](autopick.md).

## Uma troca, passo a passo

```
tocando ──sinal de problema──► prepara a reserva, com o filme ainda tocando
   ▲                                │
   │                                ▼
   │                          o filme para ──voltou sozinho──► tocando
   │                                │
   │                                ▼ 8 s parado (30 s sem reserva), erro ou conexão que caiu
   │                          a última imagem fica na tela
   │                                │
   └────primeira imagem da outra────┘  do mesmo segundo
```

**1. Perceber cedo.** Três sinais fazem o Tutio procurar quem assume antes de a fonte falhar:

| Sinal | Quando | Onde |
|---|---|---|
| O filme vai parar | menos de 15 s carregados à frente e nada novo há 5 s | `stall.ts` `Runway` |
| O filme parou | 2,5 s esperando dados | `stall.ts` `StallWatch` |
| O filme para demais | 3 esperas em 5 min | `run.ts` `struggling` |

O terceiro não procura nada por si: só encurta a espera do passo 3.

**2. Preparar a reserva.** O player pede ao núcleo as melhores fontes que sobraram, dizendo que é para
depois (`ahead`) e qual ainda está aberta (`beside`, em `auto_sources`). O núcleo escolhe como sempre e
olha o começo dos arquivos, mas nunca no servidor do filme que está na tela, nem quando já é a hora da
troca: até a próxima abrir, o player continua ligado a ele, e um segundo pedido ali poderia ser
recusado. A reserva vale 3 min, o mesmo tempo que vale o que se viu de um arquivo, e nesse intervalo não
se procura de novo. Se ninguém apareceu, procura-se outra vez depois de 30 s.

**3. Decidir** (`failover.ts` `onWait`):

| O filme está parado há | Com reserva pronta | Sem reserva |
|---|---|---|
| 2,5 s | troca, se a fonte vem parando demais | prepara |
| 8 s | troca | prepara |
| 30 s | falha | falha, e procura outra |

- **Depois de um pulo** a reserva é preparada aos 8 s, mas só se troca aos 30 s: qualquer fonte teria de
  buscar o trecho novo, e a que está aberta já começou.
- **Uma fonte lenta**, que ainda manda dados ou que para demais, só é deixada antes dos 30 s 2 vezes por
  título. Se nenhuma dá conta, a rede é que é lenta, e trocar de novo só interrompe mais.
- **Uma fonte escolhida à mão** no modo automático ganha sempre os 30 s: ela só é deixada quando acabou,
  não por ser lenta.
- **Antes de trocar**, o player confere se algum add-on responde. Sem internet nenhuma outra fonte
  tocaria: ele espera a rede voltar e recomeça dali.
- **Um erro do player e uma conexão que cai** (o arquivo "acaba" cedo) não esperam nada. Se a fonte já
  tocava bem havia 2 min, ela mesma é aberta de novo, uma vez; senão, vem a próxima.

**4. Segurar a imagem.** O filme é pausado em vez de parado, e a última imagem fica na tela até a
próxima fonte ter a dela. No Windows e no Android ela fica no próprio player; no navegador, um
`<canvas>` guarda uma cópia, porque um `<video>` esvaziado fica preto (`webPlayer.ts` `holdPicture`). No
primeiro 1,5 s só aparece o círculo de espera de sempre; depois disso, e até a imagem chegar, o player
diz que está trocando de fonte. Quando a nova imagem chega, um aviso curto diz de onde ela vem. Só um
torrent que caiu e é aberto de novo perde a imagem: ele é solto antes, porque o que o quebrou pode estar
nos próprios arquivos (um disco cheio, por exemplo).

**5. Continuar do mesmo ponto.** A nova fonte abre no segundo em que a outra parou, sem voltar nada. A
barra do filme, sempre que está na tela, mostra esse ponto, e só volta a aceitar pulos com a imagem. Se
o filme estava pausado, ou é pausado durante a troca, a próxima fonte abre pausada. Uma fonte que só
toca do começo dá lugar a outra; se nenhuma aceitar o ponto, a primeira delas toca do começo, e o player
avisa.

**6. O último recurso.** Antes de mostrar um erro, o player volta uma vez à fonte que tocou por mais
tempo nesta sessão (2 min ou mais). Se ela aguenta mais 2 min, ganha direito a outra volta.

## Como se sabe que o filme parou

O player diz que espera dados (`paused-for-cache`), e os tempos da tabela contam daí. O Firefox é a exceção:
quando a fonte para de mandar um arquivo comum sem fechar a conexão, ele congela o filme, não emite evento
nenhum e ainda se diz pronto para tocar, pelo tempo que for. Por isso o navegador também é vigiado: um filme que
não anda há 1 s, sem pausa nem pulo, está esperando dados, e só deixa de estar quando anda de novo
(`webPlayer.ts` `look`). O HLS não precisa disso.

No Firefox de verdade (1589 do Playwright, 2026-12-31), com uma fonte que emudece aos 12 s: antes, 30 s
depois o filme seguia congelado, sem aviso e sem troca; agora o círculo de espera aparece em 2 s, e outra fonte
continua do mesmo ponto em 10 s.

## O modo manual

Aqui nenhuma fonte é trocada sozinha. Depois de 8 s de filme parado (30 s depois de um pulo), o player
oferece **Encontrar uma automaticamente**; sem o toque, continua esperando pelo tempo que for.

## Com o Smart Buffer

Depois de uma parada o filme espera ter alguns segundos carregados antes de seguir
([smart-buffer.md](smart-buffer.md)). Enquanto há o bastante para seguir e ele espera por mais, os 2,5 s da
tabela não valem, e a espera acaba aos 6 s, antes dos 8 s da troca: uma fonte que voltou a mandar dados não
é trocada por causa dela. Só passa disso (até 15 s) quando a fonte não pode mais ser trocada por ser lenta.

## Quem leva a culpa

O que a troca ensina ao modo automático depende do motivo:

| Motivo | O que é anotado |
|---|---|
| Parou de mandar dados, erro, tempo esgotado | falha da fonte, do add-on e do servidor |
| Lenta, mas ainda mandando, também aos 30 s | nada como falha; o ritmo dela já é aprendido pelas esperas |
| Só toca do começo | só o arquivo |
| Conexão caiu depois de 2 min bons | nada: ela é aberta de novo antes |
| Este aparelho sem internet | nada |

## Onde está cada parte

- `packages/ui/src/lib/player/failover.ts`: a fila, a reserva, o que fazer a cada espera e o último
  recurso. Não conhece o player nem a tela.
- `packages/ui/src/lib/player/stall.ts` e `run.ts`: os sinais.
- `packages/ui/src/routes/player/+page.svelte`: abre as fontes, segura a imagem e mostra o que acontece
  (`standsStill`, `takeOver`, `failed`, `next`, `open`).
- `crates/tutio-core/src/sources.rs` `auto_batch`: a escolha com o filme tocando (`beside`).

Testes: `pnpm test:ui` (`failover.test.ts`, `stall.test.ts`, `run.test.ts`), os fluxos do player em
`packages/ui/e2e` e, no núcleo, `autopick_gather.rs`
(`whoever_may_take_over_is_looked_at_away_from_the_film_playing`, `a_search_ahead_ends_as_something_opens`).
Que o libmpv não fecha a saída de vídeo entre duas fontes é cobrado por
`crates/tutio-player/tests/real_mpv.rs` (`the_last_picture_stays_while_another_source_opens`); que a imagem
está mesmo lá foi conferido no app, abaixo.

## O que foi medido

Em 2026-12-30, com o app de verdade (Windows, e Android no emulador) e um add-on local com duas fontes
do mesmo filme, mandadas travar ou cair de propósito. A cor e o relógio gravados em cada filme dizem
de que fonte é a imagem e em que ponto ela está:

| | O filme parou em | A outra fonte entrou em | Tempo parado | Só a troca |
|---|---|---|---|---|
| Windows, a fonte trava | 12,63 s | 12,63 s | 8,4 s | 0,5 s |
| Windows, a conexão cai | 16,51 s | 16,46 s | 0,4 s | 0,4 s |
| Android, a fonte trava | 11,1 s | no mesmo ponto (12,0 s na foto, tirada quase 1 s depois) | 10,4 s | 2,3 s |

A foto tirada no meio de cada troca mostra a última imagem da fonte que falhou. Antes, uma fonte que
travava segurava o filme por 30 s, e a tela ficava preta até a próxima abrir. São números de uma rede
local: pela internet a troca leva o que a nova fonte levar para abrir.

## Limites

- A troca não é invisível: a nova fonte precisa abrir, e nesse tempo a imagem fica parada. Tocar duas
  fontes ao mesmo tempo esconderia isso, ao preço do dobro de memória e de rede, justo quando a rede
  já está ruim.
- Duas versões do filme podem não bater no segundo (outra edição, outra abertura). O ponto é o mesmo
  tempo no arquivo, não a mesma cena.
- Se o player fecha o arquivo com um erro, ou se a segunda fonte também falha, a tela pode ficar preta
  até a próxima.
- Um canal ao vivo não tem ponto para retomar: a outra fonte entra no que está passando.
