# Decoder AutoTune

Cada computador toca melhor de um jeito, e o jeito muda com o filme. O Tutio descobre qual é enquanto a
pessoa assiste: se o filme perde quadros, acha o motivo, troca o que precisa ser trocado e lembra disso. O
próximo filme do mesmo tipo já começa certo. Este documento diz o que ele observa, o que muda, onde está
cada parte e o que foi medido. A regra do produto é R-PLAY-26 em
[`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

## O problema

Havia uma configuração só para todos: a placa de vídeo decodifica o que souber, e o processador, o resto. Um
botão em Ajustes desligava a placa. Num computador bom isso é o certo. Nos outros, o filme engasgava e
ninguém sabia por quê, porque há dois motivos que se parecem na tela e pedem o contrário um do outro:

- **Decodificar devagar.** O processador não vence um 4K de 10 bits que a placa não conhece, ou a placa é que é
  mais lenta que ele.
- **Desenhar devagar.** O quadro já está pronto, mas a placa demora a ampliar, converter o HDR e pôr na tela.
  Trocar quem decodifica não muda nada; o que resolve é desenhar mais simples.

## O que ele escolhe

Duas coisas, cada uma com duas opções:

| | O de sempre | A outra |
|---|---|---|
| Quem decodifica | a placa de vídeo (`hwdec=auto-safe`) | o processador (`hwdec=no`) |
| Como desenha | o padrão do mpv | mais leve: o perfil `fast` do mpv, um pouco menos nítido |

Ele aprende por **tipo de filme**: o codec, o tamanho pela área da imagem (720p, 1080p, 1440p ou 4K) e se passa de 30
quadros por segundo. Isso se sabe antes de decodificar o primeiro quadro, então o filme já abre do jeito certo,
sem piscar. Um tipo que ainda não tocou ali começa pelo de sempre; se um filme mais leve de desenhar já
precisou do desenho leve, começa com ele.

## Como ele percebe

O player olha o filme uma vez por segundo e conta os quadros perdidos. Até 3% ninguém vê. O que passar disso
vai somando, e **um segundo de filme perdido** já é problema: 1,5 s para quem perde três quadros em quatro,
14 s para quem perde um em dez. Um engasgo de um instante, com o computador ocupado, não chega lá.

Não contam:

- os 2 primeiros segundos de uma abertura ou de um pulo, em que qualquer computador perde alguns quadros;
- a pausa, a espera por dados e o filme acelerado ou mais lento;
- os quadros que a tela não tem como mostrar: um filme de 60 numa tela de 30.

Um computador lento demais tem um sinal próprio: abaixo de 10 quadros por segundo o mpv desiste de descartar, e
o filme inteiro anda devagar. Isso conta como perda também.

**De quem é a culpa.** O mpv diz quanto tempo cada quadro levou para ser desenhado. Se foi 70% do tempo que o
quadro tem, ou mais, o desenho é o primeiro a mudar. Se foi menos de 30%, ele não tem nada com isso e nem é
tentado. No meio, troca-se primeiro quem decodifica.

**A troca** acontece com o filme tocando: o desenho muda sem ninguém notar; o decodificador leva menos de meio segundo para
voltar. Se em 4 s ele não voltou, não dá conta, e vem o próximo jeito. Um jeito que passa 10 s sem perder
nada é o certo, e fica guardado.

## Quando nenhum jeito dá conta

Fica o que perdeu menos. Se ainda assim ele perde mais de 10% do filme:

- no **automático**, o Tutio passa para uma fonte mais leve, do mesmo segundo, como no
  [Seamless Failover](seamless-failover.md): de resolução menor ou, em 1080p ou menos, outra do mesmo tamanho quando o
  codec pode ser o problema. O ranking aprende que este aparelho não aguenta aquele formato, e os próximos
  títulos já começam com um que ele aguenta. O add-on não leva a culpa. Isso conta nas duas trocas que um título pode fazer
  por lentidão;
- com uma fonte **escolhida à mão**, no modo manual, num canal ao vivo ou sem nada mais leve, o filme
  segue, e o player avisa que este aparelho não o acompanha.

## O que fica guardado

O que se aprendeu fica só no aparelho (`decoder`, fora do backup e da sincronização) e vale por **30 dias**: depois
disso o jeito de sempre é tentado de novo, porque naquela noite podia haver outra coisa ocupando o computador.
Outra placa, outro driver ou outra versão do mpv começam do zero.

**Um driver que derruba o app.** Antes de a placa abrir um tipo de filme que nunca tocou ali, isso é anotado, e a
anotação some depois de uns 3 s de filme. Se o Tutio fechar de repente duas vezes seguidas antes disso, a culpa é do
driver, e esse tipo passa para o processador. Uma vez só não basta: pode ter faltado luz. Fechar o app do jeito normal
nunca conta.

## Em Ajustes

Em **Vídeo e som**, o botão que ligava a decodificação por hardware agora liga o AutoTune; desligado, só o processador
decodifica, como antes. Abaixo dele aparece o que já se sabe deste computador, uma linha por tipo de filme, e
**Testar de novo** esquece tudo, também o que o ranking aprendeu sobre formatos.

Quem escreveu `hwdec` no próprio `mpv.conf` fica com o que escreveu, e o mesmo vale para cada opção do desenho:
o AutoTune só mexe no que é dele.

## No navegador

O navegador decide sozinho quem decodifica, e não há o que trocar. O que o Tutio faz ali é contar os quadros que o `<video>`
perdeu e, se ele não acompanha, seguir como em "Quando nenhum jeito dá conta". Como não há outro jeito a
tentar antes, espera mais: três segundos de filme perdidos. Com a aba escondida nada conta, porque o navegador para de
desenhar.

Quando não dá conta, o Chromium também para o filme e diz que espera dados, mesmo com 10 s carregados. Uma parada dessas
(5 s ou mais carregados, num filme que já perde quadros) conta como filme perdido: é pelo decodificador dele que ele
espera, não pela rede.

No Android nada muda: o app está em pausa.

## Onde está cada parte

- `crates/tutio-player/src/tune.rs`: a regra inteira, `Tuner`. Não conhece o mpv, o relógio nem o disco.
- `crates/tutio-player/src/lib.rs`: pergunta ao mpv como o filme vai (`film_now`, `drawing`) e faz o que a regra
  pede (`tune`).
- `apps/desktop/src-tauri/src/player.rs`: diz que computador é este (`graphics`, do registro do Windows) e guarda o que
  se aprendeu; `crates/tutio-core/src/store/cache.rs` `keep_decoding`.
- `packages/ui/src/lib/player/frames.ts`: a conta do navegador e o que é "mais leve";
  `packages/ui/src/routes/player/+page.svelte` `tooHeavy`: a troca ou o aviso.
- `crates/tutio-core/src/autopick/learn.rs` `heavy_lessons`: o que o ranking aprende.
- `packages/ui/src/lib/decoder.ts`: a lista de Ajustes.

Testes: `tune.rs` (a regra, com computadores simulados), `crates/tutio-player/tests/real_mpv.rs` (o libmpv que vai no app
muda de decodificador e de desenho com o filme tocando), `frames.test.ts`, `decoder.test.ts` e
`packages/ui/e2e/smoke.spec.ts` (o que a pessoa vê).

## O que foi medido

Num computador bom (RTX 5070, Ryzen 5 5600X), com o libmpv do app. Os computadores fracos são o mesmo, com menos núcleos
ou com a placa trocada pelo desenho por software do Windows (WARP).

| O filme e o computador | Como era | O que resolve |
|---|---|---|
| 4K HEVC 10 bits e AV1, 24 e 60 fps; computador bom | 0 quadros perdidos, 10% a 15% de um núcleo | nada a mudar |
| 4K HEVC 10 bits, 24 fps, pelo processador com 2 núcleos lógicos | 107 perdidos em 7 s | a placa: 0 |
| O mesmo com 4 núcleos lógicos | 0 perdidos | nada a mudar |
| 1080p H.264, placa lenta | 105 perdidos em 6 s; 170 ms para desenhar cada quadro | desenho leve: 0; 7 ms |
| 4K HEVC 10 bits, placa lenta | o filme atrasa 4,6 s; 237 ms por quadro | desenho leve: 0; 4 ms |
| 4K HDR, placa lenta | 107 perdidos em 6 s; 392 ms | desenho leve: 30; 56 ms |

Trocar para a placa no meio do filme leva de 0,3 a 0,45 s. Para o processador, 2 s com 4 núcleos e 5 s com 2, que já não
daria conta mesmo: daí o limite de 4 s.

**No app de verdade** (Windows, 2027-01-01), com um add-on local, por segundo de filme. O "antes" é o mesmo app sem o
AutoTune.

| | Antes | Decoder AutoTune |
|---|---|---|
| 1080p, placa lenta (WARP), primeiro filme | 397 quadros perdidos em 23 s, e não para; som até 1,5 s fora da imagem | 72 a 78 perdidos nos primeiros 5 s, depois **0** |
| O filme seguinte, com o app aberto de novo | nada era lembrado | **0** desde o início |
| 4K HEVC 10 bits, 2 núcleos lógicos, placa que não conhece o formato | 61 perdidos em 4 s de filme, som 1,9 s fora | em 8 s segue no 1080p, do mesmo segundo |
| O título seguinte, com as mesmas duas fontes | nada era lembrado | já abre no 1080p |
| Computador bom | 0 | 0, nada muda |
| O app cai duas vezes quando a placa abre um tipo novo | nada era lembrado | a terceira usa o processador |

**No Chromium de verdade**: um 4K AV1 de 60 quadros por segundo com som, decodificado pelo processador, perde dois quadros em
cada três; o Tutio percebe em 7 a 8 s. Um 1080p nos mesmos 2 núcleos não perde nenhum, e nada acontece.

## Limites

- A primeira vez de cada tipo de filme ainda pode engasgar por alguns segundos, até ele descobrir.
- Um computador ocupado a noite inteira com outra coisa pode ensinar errado; dura 30 dias, ou até **Testar de
  novo**.
- O desenho leve não é igual: em troca de não engasgar, uma imagem ampliada fica um pouco menos nítida e o HDR
  numa tela comum, menos preciso.
- O tipo não separa 8 de 10 bits, porque o arquivo nem sempre diz antes de abrir. Quando a placa não
  decodifica um deles, o mpv passa para o processador sozinho, e o que se mede é o que tocou.
- Com uma saída que não diz quanto demora a desenhar, ele tenta um jeito de cada vez, na ordem de sempre.

## O que ficou de fora

- **Um teste de velocidade ao abrir o app pela primeira vez.** Exigiria levar filmes de teste no instalador e fazer
  a pessoa esperar, para medir pior do que o filme que ela já está vendo.
- **Mexer em quem decodifica por software** (pular o filtro de blocos, fila própria): medido com 2 núcleos, não mudou
  nada (de 107 para 101 a 113 quadros perdidos).
- **Lembrar o método exato da placa** para abrir mais rápido: ganharia 0,15 s só em alguns arquivos H.264 de 10 bits.
- **Perguntar ao navegador** se ele acha que aguenta (`mediaCapabilities`): os quadros perdidos dizem com
  certeza, e não só por palpite.
