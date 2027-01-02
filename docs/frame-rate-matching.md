# Frame Rate Matching

Em tela cheia, o Tutio põe a tela na taxa de quadros do vídeo, quando ela aceita, e devolve a da pessoa quando o filme
sai. Este documento diz por que, o que ele faz, onde está cada parte e o que ficou de fora. A regra do produto é
R-PLAY-28 em [`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

## O problema

Um filme tem 24 quadros por segundo (na prática, quase sempre 23,976), e a tela do computador costuma redesenhar 60 vezes.
60 não é múltiplo de 24: um quadro fica na tela por 2 redesenhos, o seguinte por 3, e assim por diante. Num movimento
lento da câmera isso aparece como um tranco regular. Com a tela em 24 Hz, ou num múltiplo, cada quadro dura o mesmo tempo.

## A taxa escolhida

A regra é `tutio_core::rate` `best`:

1. **O vídeo** precisa ter uma taxa de filme ou TV: 23,976, 24, 25, 29,97, 30, 47,952, 48, 50, 59,94 ou 60. Vale a que o
   arquivo declara. Qualquer outra (gravação de tela, vídeo de celular) não muda nada.
2. **Se a taxa da pessoa já serve**, a tela fica como está. Serve a que for múltiplo da do vídeo com até 0,15% de diferença:
   um filme de 23,976 numa tela em 24 Hz repete um quadro a cada 40 s, e isso não vale uma tela escura.
3. **Se não serve**, entre as que a tela aceita no tamanho em que está, primeiro as de múltiplo exato, e delas a mais próxima
   da taxa da pessoa. Uma taxa maior pode custar cor na tela (em 4K, o cabo não dá conta das duas coisas), e uma menor
   deixa o ponteiro do mouse aos trancos.

| O vídeo | Tela 4K em 60 Hz (aceita 23 a 60) | Monitor em 180 Hz (50, 60, 119, 120, 144, 165, 180) |
|---|---|---|
| 23,976 | 23,976 Hz | 119,88 Hz |
| 24 | 24 Hz | 144 Hz |
| 25 | 50 Hz | 50 Hz |
| 29,97 e 30 | fica em 60 Hz | fica em 180 Hz |

O Windows dá as taxas em números inteiros: 23 é 23,976, 59 é 59,94 e 119 é 119,88 (`hertz`).

## O que ele faz

**Só com a permissão da pessoa**, em Ajustes → Reprodução e som → Avançado, desligada de fábrica: a tela escurece na ida e na volta. A
opção só aparece se alguma tela do computador tem uma taxa melhor para algum filme. Vale para este aparelho.

**Só em tela cheia.** Numa janela, o resto do computador está em uso e ficaria a 24 Hz junto. Minimizar conta como sair.

| Quando | O que acontece |
|---|---|
| O filme abre em tela cheia, ou a pessoa entra nela | O filme espera, a tela muda, e ele segue 1 s depois. O player diz "Tela em 24 Hz para este vídeo" |
| Sai da tela cheia | A taxa volta 3 s depois, mesmo com o próximo vídeo ainda abrindo; voltar antes disso não muda nada |
| Um filme segue o outro | Só muda se a taxa do novo pedir outra, ou se a tela saiu da que o Tutio pôs (foi desligada no botão, por exemplo) |
| Sai do player | A taxa volta 3 s depois |
| Fecha o Tutio | A taxa volta antes de o programa terminar |
| O Tutio cai | O Windows devolve a taxa sozinho |
| O Windows recusa (computador bloqueado, por exemplo) | O filme segue como estava. Recusada a volta ao sair do player, ela é pedida de novo a cada 30 s, no filme seguinte e ao fechar |

Se o filme também liga o HDR ([Smart HDR](smart-hdr.md)), as duas trocas são feitas numa espera só: primeiro o HDR, que
remonta a imagem da tela, e depois a taxa.

**Por que `ChangeDisplaySettingsEx` com `CDS_FULLSCREEN`.** É a troca temporária do Windows: nunca é gravada como escolha da
pessoa e é desfeita quando o processo termina, como for. `SetDisplayConfig` aceita a taxa em fração, mas a tela continua
nela depois que o programa acaba. Para voltar, o Tutio pede a taxa gravada: se a pessoa a mudou durante o filme, vale a nova.

**O mpv precisa ser avisado.** Ele calcula a hora de cada quadro pela taxa da tela, e só a lê de novo quando a janela dele
abre, muda de tela ou recebe o aviso do Windows (`WM_DISPLAYCHANGE`). Essa janela fica dentro da do Tutio, e o aviso não
chega a ela, embora a documentação da Microsoft diga que chega: o Tutio o repassa (`tell_mpv`). Fixar a taxa no mpv
(`display-fps-override`) não serve: desfeito, ele voltaria à que leu ao abrir a janela, que pode ser a do filme anterior.

No navegador uma página não muda a taxa da tela. No Android nada muda: o app está em pausa.

## Onde está cada parte

- `crates/tutio-core/src/rate.rs`: qual taxa serve a qual filme.
- `crates/tutio-player/src/lib.rs` `picture_now`: a taxa que o arquivo declara.
- `apps/desktop/src-tauri/src/screen.rs` `rates`, `set_rate`, `tell_mpv`: as taxas de cada tela, a troca e o aviso ao mpv.
- `apps/desktop/src-tauri/src/hdr.rs` `Screens`: quando trocar, esperar e devolver, junto com o Smart HDR, porque os dois
  mexem na mesma tela.
- `packages/ui/src/routes/settings/+page.svelte`: a opção (`matchRate`); `routes/player/+page.svelte`: o aviso
  (`screen-rate`).

Testes: `rate.rs`, `screen.rs` e `hdr.rs` têm os seus, `crates/tutio-player/tests/real_mpv.rs` confere a taxa no libmpv que
vai no app, e `packages/ui/e2e/smoke.spec.ts` confere a opção e o aviso. O de `screen.rs` abre esse libmpv numa janela que
ninguém vê e confere que ele lê a tela de novo ao ser avisado.

## O que foi verificado

**No app de verdade** (Windows 11, placa NVIDIA, 2027-01-01), com um add-on local, num monitor 4K de 60 Hz em tela cheia:

| O que se fez | O que aconteceu |
|---|---|
| Abrir um vídeo de 23,976 | A tela foi a 23,976 Hz; o filme esperou 1,9 s |
| Sair da tela cheia e voltar | A taxa voltou a 60 Hz uns 4 s depois, e a 23,976 de novo na volta |
| Sair do player | 60 Hz uns 4 s depois |
| Abrir um vídeo de 30 | Nada mudou |
| Sair da tela cheia com o próximo vídeo ainda abrindo | 60 Hz uns 4 s depois, antes de ele abrir |
| Parar um filme de 23,976 e abrir logo um de 30 | A tela voltou a 60 Hz, e o mpv, que abriu lendo 23,976, passou a contar 60 |
| Encerrar o Tutio à força no meio do filme | 60 Hz em 0,9 s, pelo Windows |
| Pedir a troca com outro desktop à frente | O Windows recusou, sem gravar nada, e o filme seguiu |

**O movimento:** em 20 s seguidos nenhum quadro se perdeu, fora um na troca. O mpv, posto para medir os redesenhos da tela,
achou 23,97597 por segundo, com 7 milionésimos de segundo de variação: a taxa do filme, com folga.

**O que foi medido com o aviso ao mpv:** a abertura em 23,976, a saída e a volta da tela cheia e as duas linhas com o próximo
vídeo. A cada troca o mpv leu a tela uma vez só, a do aviso do Tutio. O resto é de quando a taxa era fixada no mpv.

Para repetir só a troca: `TUTIO_RATE_SCREEN="<nome da tela>" cargo test -p tutio-desktop
a_screen_goes_to_a_films_rate_and_back -- --ignored --nocapture` (a tela escurece duas vezes).

**Só com testes:** a taxa e o HDR trocados juntos, porque nenhuma tela à mão ganha com HDR, e a passagem de um filme para outro
de taxa diferente. **Não testado:** placas AMD e Intel, TVs e notebooks com taxa dinâmica.

## Limites

- **Os relógios do som e da tela nunca são idênticos:** de tempos em tempos um quadro ainda se repete, mais numa tela que só
  tem uma taxa aproximada. O mpv evitaria isso acertando o som pela tela (`video-sync=display-resample`). Ficou de fora por
  mexer no som, e porque na medição acima não fez falta.
- **Vídeo que não declara a taxa** não muda nada. Um de taxa variável conta pela que declara.
- **Filme de 24 quadros guardado a 29,97** (DVDs americanos) é tratado como 29,97.
- **A velocidade do player** não conta: a 1,5× a tela fica na taxa do filme.
- **Um segundo de filme** aparece antes da troca: a taxa é lida com a imagem pronta, junto com o HDR.
- **Uma TV pode levar mais de 1 s** para voltar a mostrar imagem, e o filme já estará andando.
- **Levar a janela para outra tela** no meio do filme só conta na próxima vez que ele entra em tela cheia ou no próximo filme.
