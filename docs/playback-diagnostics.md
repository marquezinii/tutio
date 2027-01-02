# Playback Diagnostics

O painel técnico do player, parecido com o "Stats for nerds" do YouTube: o que está tocando, quem decodifica e como
os dados chegam. Serve para descobrir por que um filme trava e para mandar os números num relato de problema. A regra
do produto é R-PLAY-29 em [`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

## Como abrir

Tecla **I** (a mesma do mpv) ou **Velocidade › Diagnóstico da reprodução**, que também serve no celular. Ele fica no
canto até ser fechado, passa de um episódio para o outro e não atrapalha o filme: clique, roda do mouse e gestos
atravessam, menos nos dois botões dele, **Copiar como texto** e **Fechar**.

## O que cada linha diz

| Linha | De onde vem no Windows (propriedade do mpv) | No navegador |
|---|---|---|
| Fonte | O add-on, a qualidade, os pares e a velocidade do torrent, que a página já tem; o formato do arquivo (`file-format`) | Sem torrent; só diz `hls` |
| Vídeo | Codec e perfil (`current-tracks/video`), tamanho (`video-params`), quadros por segundo (`container-fps`) e taxa de bits (`video-bitrate`) | O tamanho; o resto só em HLS pelo hls.js, se a lista disser |
| Cor | O que está no arquivo (`video-params`) → o que vai para a tela (`video-target-params`) | Não diz |
| Decodificado por | `hwdec-current`: a placa de vídeo, e por qual caminho, ou o processador | Não diz |
| Quadros perdidos | `frame-drop-count`, desde que o arquivo abriu | `droppedVideoFrames` |
| Tela | O tamanho do player em pixels da tela e a taxa dela (`display-fps`) | Só o tamanho |
| Áudio | O que está no arquivo (`current-tracks/audio`, `audio-params`, `audio-bitrate`) → o que saiu (`audio-out-params`) | O codec, só no hls.js |
| Volume | O volume e o modo de som | Igual |
| Sincronia A/V | `avsync` | Não diz |
| Conexão | `cache-speed`: o que entra agora | A estimativa do hls.js; de um arquivo comum, nada |
| Carregado à frente | `demuxer-cache-duration` | O que o `<video>` já tem depois do ponto atual |
| Versão | Tutio e mpv | Não há |

O que não se sabe não aparece: um palpite levaria quem lê para o lado errado.

## Como ler quando o filme trava

- **Carregado à frente cai até zero**: a conexão ou a fonte não acompanham. Com **Conexão** abaixo da taxa do **Vídeo**, a
  fonte é pesada demais para ela.
- **Quadros perdidos sobe, e há bastante carregado**: é o aparelho que não dá conta (ver
  [Decoder AutoTune](decoder-autotune.md)).
- **Conexão em zero com muito carregado** é normal: o player já tem tudo o que quer por ora. Num torrent essa linha mede o
  que o player lê do próprio Tutio; a velocidade da rede está em **Fonte**.
- **Taxa de bits vazia no começo** também: o mpv só a calcula entre um quadro-chave e outro.

## Onde está cada parte

- `apps/desktop/src-tauri/src/stats.rs` `player_stats`: lê do mpv uma lista fechada de propriedades. Nenhuma é endereço nem
  cabeçalho, que podem trazer a chave pessoal de um add-on: o painel é feito para ser fotografado e colado. Um teste
  confere cada nome na libmpv que vai no app.
- `packages/ui/src/lib/webPlayer.ts` `webStats`: o que o navegador sabe, com os mesmos nomes.
- `packages/ui/src/lib/player/diagnostics.ts`: as linhas, as unidades e os gráficos (o último minuto).
- `packages/ui/src/lib/components/PlaybackDiagnostics.svelte`: o painel. Pergunta uma vez por segundo, e só aberto.

## O que ficou de fora

- **Android**, em pausa: o player dele não responde a esses nomes, e o painel não é oferecido lá.
- **Tempo de desenho por quadro** (`vo-passes`): o Decoder AutoTune já o usa, e são milhares de números por segundo para
  uma linha.
- **Quadros perdidos na decodificação**: o mpv só os conta num modo de descarte que o Tutio não usa.
