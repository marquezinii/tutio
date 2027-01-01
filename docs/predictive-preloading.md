# Predictive Preloading

Perto do fim de um episódio, o Tutio deixa o próximo pronto: procura as fontes, escolhe uma, abre e carrega o
começo dela por trás do que está tocando. Quando a pessoa aperta **Próximo episódio**, ou a contagem do
fim termina, ele começa na hora. Este documento diz o que é feito em cada momento, o que nunca é feito antes
da vez e onde está cada parte. A regra do produto é R-PLAY-25 em
[`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

## O problema

Antes, só as respostas dos add-ons eram juntadas com antecedência. Todo o resto acontecia depois do toque, com
a pessoa olhando para o círculo de espera: escolher a fonte, olhar o começo dos arquivos, e abrir a
escolhida, que é o que mais demora. Um torrent procura quem o tenha, um link de debrid passa por
redirecionamentos, um servidor ocupado leva segundos para responder.

## Os três passos

| Passo | Quando | O que custa |
|---|---|---|
| 1. **Juntar** as fontes do próximo | 5 min antes do fim, ou 1 min antes de créditos que começam antes disso | um pedido a cada add-on |
| 2. **Escolher** a melhor | com o filme todo carregado, ou a 45 s dos créditos (ou do fim) | o começo de até 4 arquivos, como sempre |
| 3. **Abrir** e carregar o começo | com o filme todo carregado; ou a 45 s dos créditos (ou do fim), se o player já tem tudo o que quer por ora | o começo do próximo episódio |

Nada disso acontece antes da metade do episódio, por mais curto que ele seja.

**O filme na tela vem primeiro.** O passo 3 só começa quando o episódio atual não precisa da conexão: tudo o
que falta dele já chegou (o player diz até onde carregou; o motor de torrents diz quando o arquivo
está completo). Um navegador nunca chega lá cedo: o Chromium carrega só uns 10 s à frente e para. Por isso, a
45 s dos créditos, basta que o player esteja cheio, sem pedir mais nada, o que só acontece quando a conexão
sobra. Se o filme vem parando (3 esperas em 5 min), só o arquivo completo serve.

**A escolha** é a do modo automático, com a mesma preferência pelo mesmo lançamento do episódio atual. Ela
espera todos os add-ons, porque há tempo, e nenhum arquivo é olhado no servidor do filme que está na tela. Vale
3 min, o mesmo tempo que vale o que se viu de um arquivo. Se ninguém tem o episódio, procura-se de novo 30 s
depois.

**Uma fonte que não abre** é anotada como se tivesse falhado ao tocar, e a seguinte é tentada, até três. Se o
motivo é deste aparelho (sem internet, sem espaço, o motor de torrents parado), ninguém leva a culpa e
nada mais é tentado.

**Na hora da troca**, o próximo episódio começa pela fonte aberta. Se ela deixou de funcionar nesse meio-tempo, o
automático segue como sempre: anota a falha e escolhe outra. Se a pessoa escolhe outro episódio, sai do
player ou o filme muda de fonte, o que estava aberto é solto.

## O que espera a vez

- **Debrid sem a marca de que a cópia já está pronta.** Abrir o link pode começar um download na conta da
  pessoa, por um episódio que talvez ela não veja.
- **Fontes que pedem cabeçalhos próprios.** O mpv tem um só conjunto de cabeçalhos, e a chave de uma iria junto
  com os pedidos da outra. Vale nos dois sentidos: enquanto os do filme atual ainda estão ligados (até o arquivo
  abrir), nada é aberto atrás dele, e quando outro filme chega com os seus, o que esperava sai da fila.
- **HLS no navegador**, quando é o hls.js que o toca: ele alimenta o `<video>` que está tocando.
- **Um pacote de temporada com 4 GB ou mais de episódios já vistos.** O espaço só é liberado recomeçando o
  torrent, o que cortaria o episódio na tela.

Nesses casos os passos 1 e 2 continuam valendo: o próximo abre depois do toque, mas sem esperar add-on nenhum
nem olhar os mesmos arquivos de novo.

## Quando não acontece

- No **modo manual**, nada é procurado: a fonte é a pessoa que escolhe.
- Com **Tocar o próximo episódio** desligado, só o passo 1.
- No **navegador em modo de economia de dados**, só o passo 1.
- No **Android**, só o passo 1: o app está em pausa.
- Com o próximo episódio **ainda por estrear**, ou no último da série, nada.

Não há ajuste novo: quem não quer que o próximo episódio comece sozinho já tem onde dizer.

## Como cada player faz

**Windows, da web.** O mpv sabe carregar o próximo item da lista (`prefetch-playlist`), e só começa depois que
o atual chegou ao fim do arquivo: a regra é dele, e as duas fontes nunca dividem a conexão. Dois cuidados:

- Com `keep-open=always` ele não passa sozinho para o próximo: quem decide isso é a página.
- Ele joga fora o que carregou se certas opções mudam, mesmo para o mesmo valor. Por isso o início das listas
  HLS é ligado só quando muda, e não a cada arquivo (`open_from_first`).

Com outro arquivo esperando, o [Smart Buffer](smart-buffer.md) fica no nível normal de memória: seriam dois
buffers grandes ao mesmo tempo. Quem escreveu outro `keep-open` ou `prefetch-playlist` no próprio `mpv.conf`
fica com o que escreveu, e o próximo abre na hora da troca.

**Windows, torrent.** O motor abre o próximo ao lado do atual (`open_next`). Num pacote de temporada é o mesmo
torrent: o arquivo do próximo episódio entra na lista do que é baixado, sem tirar o que está tocando.

**Navegador.** Um segundo `<video>`, fora da página e mudo, abre o endereço com `preload=auto`, e carrega o
quanto o navegador achar bom. O Chromium e o Firefox dão o que já chegou de um endereço a quem mais o tocar,
enquanto o primeiro existir; por isso ele só é solto quando o do filme já tem a primeira imagem. O endereço é
pedido do mesmo jeito que será ao tocar (com ou sem CORS, conforme o modo de som), ou seria outro arquivo para o
navegador. Num que não compartilhe, o próximo abre como antes.

## Onde está cada parte

- `packages/ui/src/lib/player/preload.ts`: a regra inteira, `PredictivePreload`. Não conhece o player nem a
  tela.
- `packages/ui/src/routes/player/+page.svelte`: conta a ela como o filme vai (`makeNextReady`, `allHere`) e leva
  a fonte aberta ao próximo episódio (`playNext`, `ready`).
- `crates/tutio-core/src/autopick/traits.rs` `opens_ahead`: o que pode ser aberto antes da vez.
- `crates/tutio-shell/src/commands/playback/play.rs`: o comando `preload`, e o `play` que assume o torrent
  aberto.
- `crates/tutio-player/src/lib.rs` `load_next`; `crates/tutio-stream/src/lib.rs` `open_next`;
  `packages/ui/src/lib/webPlayer.ts` `webPreload`.

Testes: `preload.test.ts` (quando e o quê), `packages/ui/e2e/preload.spec.ts` (o fluxo inteiro, no Chromium),
`crates/tutio-player/tests/real_mpv.rs` (o libmpv que vai no app carrega o próximo só depois do atual e o
começa sem pedir de novo), `swarm_tests.rs` (o próximo episódio de um pacote, com torrents de verdade entre dois
motores).

O Playwright desliga o cache do navegador quando responde no lugar dos servidores, e sem ele o Chromium não
compartilha nada entre dois `<video>`. O fluxo do e2e confere a ordem das coisas; que o arquivo é pedido uma vez
só foi medido à parte, abaixo.

## O que foi medido

Em 2027-01-01, do toque em **Próximo episódio** até o próximo aparecer na tela. O "antes" é o mesmo Tutio com
**Tocar o próximo episódio** desligado, que só junta as fontes, como era. Os servidores são locais e demoram 1 s
para responder a cada pedido, como um link que passa por redirecionamentos.

| | Antes | Agora |
|---|---|---|
| App do Windows, da web (2 vezes) | 1,5 s e 1,4 s | **0,3 s e 0,1 s** |
| App do Windows, pacote de temporada (torrent) | 0,45 s | 0,36 s |
| Chromium, a interface de verdade (2 vezes) | 2,6 s | **0,04 s** |
| Firefox, a interface de verdade (2 vezes) | 2,6 s e 2,7 s | **0,12 s** |

- **Navegador:** o núcleo era um substituto que leva 1,5 s para escolher, e o tempo vai até o episódio andar. Com o
  próximo preparado, o arquivo foi pedido uma vez só.
- **Torrent:** quem tinha o pacote estava no mesmo computador, já conectado, e sem espera não há o que ganhar. O
  que se viu ali foi a ordem: o motor baixou o arquivo do próximo inteiro depois de completar o atual, sem parar o
  filme, e o `play` respondeu em 13 ms. Num enxame de verdade a espera é a dos primeiros pedaços, e ela
  acontece antes do toque; quanto isso poupa não foi medido.

## Limites

- Num filme muito pesado no Windows, o buffer (150 MB, no nível normal) guarda menos de um minuto: o próximo só é
  carregado quando o atual chega ao fim do arquivo, e quem aperta **Próximo episódio** antes disso espera a
  abertura, mas não a escolha.
- No navegador, o que foi carregado vale uns 5 min. Quem fica nos créditos por mais tempo que isso espera a
  abertura de novo.
- As legendas dos add-ons para o próximo episódio continuam sendo pedidas quando ele começa.
- Quem para de ver nos últimos minutos terá baixado o começo de um episódio que não viu.
