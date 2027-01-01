# Smart Buffer

O quanto do filme fica carregado à frente acompanha a conexão. Numa rede que dá conta, nada muda. Quando
ela falha, ou está para falhar, o Tutio carrega mais longe e, depois de uma parada, espera ter o bastante
para não parar de novo em seguida. Este documento diz o que ele observa, o que muda em cada player e
onde está cada parte. A regra do produto é R-PLAY-24 em
[`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

## O problema

O buffer era fixo, e errava de dois jeitos:

- **Voltava cedo demais.** Depois de uma parada, o filme seguia com 1 s carregado. Numa rede que mal
  acompanha, isso é tocar um pouco, parar, tocar um pouco, parar.
- **O mesmo tamanho para todos.** 150 MB são 4 min de um filme em 1080p, mas só uns 15 s de um 4K pesado:
  qualquer falha da rede maior que isso parava o filme. Deixar o buffer grande sempre gastaria memória à
  toa em quem tem uma rede boa.

## Os três níveis

| Nível | Windows (mpv) | Navegador, HLS (hls.js) | Depois de uma parada, segue com |
|---|---|---|---|
| Normal | até 150 MB | 30 s | 1 s (o de sempre) |
| Mais | até 300 MB | 90 s | 4 s |
| Máximo | até 500 MB | 180 s | 10 s |

No Windows, nenhum nível carrega mais de 10 min à frente: um filme leve encheria a memória com uma hora que
talvez ninguém veja. Com 4 GB de memória ou menos, o nível máximo carrega como o do meio e só a espera
muda. Quem escreveu `demuxer-max-bytes` ou `cache-pause-wait` no próprio `mpv.conf` fica com o que
escreveu.

**Sobe um nível** quando:

- o filme para por falta de dados. A espera de um pulo, a da abertura e a de trocar de áudio, de legenda ou,
  no navegador, de modo de som não contam: foi a pessoa que fez o player buscar o filme de novo;
- ou o que está carregado está acabando: menos de 20 s e menos da metade do que já houve. É o aviso que vem
  antes da parada, e quase sempre a evita. O aviso só conta uma vez por queda, por mais fundo que ela
  vá; se mesmo assim o filme parar, a parada também conta, porque o aviso não bastou. Não vale no
  fim do filme nem num canal ao vivo, onde sobra pouco por natureza, nem com o player cheio (o mpv, ou o navegador
  que não pede mais nada por ora): se ele já tem tudo o que pode ter, há menos segundos porque a cena é mais pesada, e não por causa da rede.

**Desce um nível** depois de 10 min tocando sem nenhum dos dois. O tempo em pausa não conta.

O nível passa de uma fonte para a outra e de um episódio para o seguinte, porque o que ele diz é
sobretudo da conexão. Não é guardado: ao abrir o app, começa do normal.

## A espera depois de uma parada

O filme só segue com os segundos do nível, mas a espera tem limite, para não brigar com o
[Seamless Failover](seamless-failover.md):

- **6 s**, em geral: acaba antes dos 8 s em que outra fonte assumiria.
- **15 s**, quando nenhuma outra vem: a fonte foi escolhida à mão no modo automático, ou o título já trocou
  duas vezes por lentidão. Aí a rede é que é lenta, e uma parada mais longa é melhor que muitas curtas.

Um pulo, uma abertura ou uma troca de faixa não esperam nada disso, em nível nenhum: seguem com 1 s, como
sempre. Encher o buffer ali só faria a pessoa esperar pelo que ela mesma pediu.

Essa espera a mais é escolha do Tutio, não culpa da fonte: ela não apressa a troca por outra, e o modo
automático não a conta como lentidão ao aprender o que cada rede aguenta.

Passado o limite, o filme segue com o que houver. Se a parada passa de 2 s e os dados estão chegando, o
player diz que está carregando um pouco mais para não parar de novo.

## No navegador

O navegador decide sozinho quanto carrega de um arquivo comum; ali só a espera é do Tutio. Como um
`<video>` não sabe esperar, o player o põe na velocidade 0 até haver o bastante: ele continua carregando,
não parece pausado para o sistema, e pausar ou pular continua valendo na hora (`webPlayer.ts` `fill`). No
HLS tocado pelo hls.js o quanto se carrega também muda; se o navegador fica sem espaço, o hls.js
recua sozinho. Um buraco entre dois pedaços da lista não é falta de dados: ali não se espera, porque o
hls.js só o pula com o filme andando.

Dois navegadores pedem cuidado:

- **O Chromium adivinha** até onde um arquivo comum está carregado, pelos bytes, como se todo segundo do
  filme pesasse o mesmo. Num filme de início pesado ele já disse 27 s quando o filme parou aos 13 s. Por isso só
  conta o que chegou **depois** da parada, tanto para seguir quanto para saber se a espera é do Tutio.
- **O Firefox não avisa de novo** que espera quando a pessoa pula no meio de uma parada. O player não diz que
  o filme seguiu até ele poder seguir; do contrário ninguém veria uma fonte morta. De um arquivo comum que parou
  ele às vezes não diz nada, nem que parou nem que voltou
  ([seamless-failover.md](seamless-failover.md#como-se-sabe-que-o-filme-parou)).

No Android nada muda: o app está em pausa e o Media3 tem as regras dele.

## Onde está cada parte

- `packages/ui/src/lib/player/buffer.ts`: a regra inteira, `SmartBuffer`. Não conhece o player nem a tela.
- `packages/ui/src/routes/player/+page.svelte`: conta a ela como o filme vai e leva o pedido ao player
  (`playerSet("buffer")`, com palavras: `normal`, `more`, `most`).
- `crates/tutio-player/src/buffer.rs`: o pedido em números do mpv; `pace.rs`, ao lado, diz à página quando ele
  está cheio.
- `packages/ui/src/lib/webPlayer.ts`: o pedido no `<video>` e no hls.js.

Testes: `buffer.test.ts` (a regra e as noites abaixo), `packages/ui/e2e/webBuffer.spec.ts` (o `<video>` e o
hls.js no Chromium de verdade), `packages/ui/e2e/smoke.spec.ts` (o que a pessoa vê) e
`crates/tutio-player/tests/real_mpv.rs` (o libmpv que vai no app muda os dois limites com o filme tocando).

## O que foi medido

**Simulado** (`buffer.test.ts`): uma hora do mesmo filme na mesma rede, com o buffer fixo de antes e com o
Smart Buffer, sem trocar de fonte. Quando os números mudarem de propósito, atualize esta tabela.

| A rede | Antes | Smart Buffer |
|---|---|---|
| Dá conta | 0 paradas | 0 paradas |
| 4K; 25 s sem nada a cada 3 min | 21 paradas, 164 s parado | **1 parada, 19 s** |
| 4K; 40 s sem nada a cada 5 min | 13 paradas, 304 s | **2 paradas, 40 s** |
| Falhas curtas, mal acompanha o filme | 120 paradas, 92 s | **20 paradas, 117 s** |
| Um pouco mais lenta que o filme | 316 paradas, 316 s | **64 paradas, 382 s** |

**No app de verdade** (Windows, 2026-12-31): 3 min do mesmo filme de um add-on local, cujo servidor manda 8 s
um pouco acima do ritmo do filme e 4 s sem nada. O "antes" é o mesmo app, com o pedido do Smart Buffer desfeito
a cada parada. Havia uma segunda fonte à disposição do Smart Buffer, e o filme não precisou trocar para ela.

| | Paradas | Tempo parado | Filme visto |
|---|---|---|---|
| Antes | 15, uma a cada 11 s | 18,7 s | 161 s |
| Smart Buffer | **4**, uma a cada 40 s | 21,6 s | 158 s |

## Limites

- Uma rede mais lenta que o filme para do mesmo jeito: nenhum buffer cria os dados que não chegam. O que
  muda é parar poucas vezes em vez de muitas; o tempo parado no total fica parecido, ou um pouco maior.
- A primeira falha da noite ainda pode parar o filme, se vier antes de qualquer aviso.
- Num canal ao vivo só existe o que já foi ao ar: carregar mais longe não é possível, e só a espera vale.
- Num arquivo comum no navegador, quem decide o quanto carrega é ele. No Chromium os segundos de espera são a
  estimativa dele: numa cena pesada, 4 s dele são menos que 4 s de filme.
