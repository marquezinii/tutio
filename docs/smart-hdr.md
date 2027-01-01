# Smart HDR

O Tutio descobre que tipo de HDR o filme tem e o que a tela consegue mostrar de verdade, e escolhe o melhor dos dois
mundos: HDR quando a tela ganha com isso, e a imagem adaptada quando não ganha. Este documento diz o que ele observa,
o que faz, onde está cada parte e o que ficou de fora. A regra do produto é R-PLAY-27 em
[`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

## O problema

O mpv já tratava bem a imagem: com o HDR do Windows ligado, manda HDR; desligado, adapta o filme à tela comum. Faltava
o resto:

- **Ninguém dizia o que estava acontecendo.** "4K HDR" no nome da fonte não diz se a tela está mostrando HDR.
- **O HDR do Windows fica desligado na maioria dos computadores**, porque deixa a área de trabalho lavada. Quem tem uma
  TV boa ligada no PC via o filme adaptado sem saber.
- **"Aceita HDR" não quer dizer "mostra HDR".** Muito monitor aceita o sinal e não passa do brilho de uma tela comum.
  Nele o HDR fica pior: escuro, sem ganho nas luzes.

## O filme

O player pergunta ao mpv, meio segundo depois da primeira imagem e de novo se ela mudar:

| Formato | Como se sabe |
|---|---|
| Dolby Vision | o perfil que o arquivo declara na faixa de vídeo, ou a matriz de cor dos quadros |
| HDR10+ | o brilho que vem cena a cena junto com os quadros |
| HDR10 | a curva PQ, sem nada dos dois acima |
| HLG | a curva HLG, a da TV aberta |

Num arquivo com mais de um, vale o primeiro da lista. O nome da fonte não conta: vale o que está no arquivo.

Os dados de cena do HDR10+ e do Dolby Vision são usados pelo mpv para montar a imagem. Para a tela vai sempre HDR10, ou
a imagem comum: o Windows não deixa um programa mandar os dados crus de nenhum dos dois.

## A tela

O Windows diz duas coisas de cada tela, e o Tutio desconfia das duas:

- **Se aceita HDR.** O Windows 11 chama de "cor avançada" também o gerenciamento de cor de telas sem HDR. O Tutio separa
  os dois; a partir do 24H2 pergunta do jeito novo, que já vem separado.
- **Quanto brilha**, em nits, o que a própria tela informa. Quando ela não informa, o Windows inventa um número, sempre
  um dos mesmos três. O Tutio conhece os três (são os que o teste da VESA usa para isso) e os trata como "não diz".

**Ganha com HDR** a tela que o aceita e chega a 390 nits. O nível mais baixo do selo DisplayHDR é 400, e as telas informam o
brilho em degraus de 2%. Uma que aceita HDR e não diz quanto brilha também conta: quem costuma deixar isso em branco
são as TVs.

## O que ele faz

Com um filme em HDR:

| A tela | O que acontece |
|---|---|
| HDR já ligado no Windows | Mostra em HDR. Foi a pessoa que ligou, e o Tutio não mexe |
| Ganha com HDR, desligado | Pergunta uma vez se pode ligar. Com o sim, liga sozinho nos próximos |
| Aceita, mas brilha pouco | Adapta a imagem, e diz quantos nits a tela tem |
| Não tem HDR | Adapta a imagem |

**A pergunta** aparece sobre o filme, uma vez desde que o Tutio abriu, e some em 20 s ou com Esc. Só os botões são resposta:
"Ligar HDR" vale para todos os filmes, "Deixar desligado" encerra o assunto. Um perfil infantil não a vê. Em
Ajustes → Vídeo e som há a mesma escolha, só quando alguma tela ganha com HDR, e uma linha para cada tela.

**Ligar e desligar.** A tela escurece por um ou dois segundos, e o filme espera por ela (3 s no máximo). Fica ligada até
a pessoa sair do player, e mais 3 s, para não piscar de um episódio para o outro, nem se um deles não for HDR. Ao fechar o Tutio, ela
volta antes de o programa terminar. Se ele cair no meio, um arquivo (`hdr-on`, na pasta de dados) diz qual era a
tela, e a próxima abertura desfaz.

**O selo**, na barra do player, ao lado da fonte, diz o formato. Aceso, a tela está em HDR; apagado, a imagem foi
adaptada, e o motivo aparece com o mouse em cima ou com um toque.

**No automático**, uma tela que mostra HDR dá 6 pontos às fontes em HDR: decide entre duas parecidas, e vale menos que a
resolução, o idioma ou um servidor que costuma funcionar. Numa tela que não ganha, nada muda.

## No navegador

O navegador não diz que formato o `<video>` está tocando, então não há selo, e uma página não liga o HDR do Windows. Ele diz
se a tela está em HDR e se decodifica Dolby Vision, e o automático usa os dois: as fontes em HDR ganham os mesmos
pontos, e as que são só Dolby Vision, sem HDR10 por baixo, não são oferecidas a quem as mostraria em roxo e verde.

No Android nada muda: o app está em pausa.

## Onde está cada parte

- `crates/tutio-core/src/hdr.rs`: o que é uma tela que ganha com HDR, e os números que o Windows inventa.
- `crates/tutio-player/src/hdr.rs`: o formato do filme e se ele sai em HDR, pelas palavras do mpv; `lib.rs` `hdr_now`.
- `apps/desktop/src-tauri/src/screen.rs`: as telas, lidas do Windows, e o liga e desliga.
- `apps/desktop/src-tauri/src/hdr.rs`: quando ligar, esperar e desfazer (`SmartHdr`).
- `packages/ui/src/lib/hdr.ts`: as frases; `routes/player/+page.svelte`: o selo e a pergunta; `webPlayer.ts` `measureCaps`: o
  navegador.
- `crates/tutio-core/src/autopick/mod.rs` `HDR`, `traits.rs` `hdr` e `browser.rs`: a escolha da fonte.

Testes: cada um desses arquivos tem os seus. `crates/tutio-player/tests/real_mpv.rs` abre um filme de cada curva no libmpv
que vai no app; `packages/ui/e2e/smoke.spec.ts` confere o que a pessoa vê.

## O que foi verificado

**No app de verdade** (Windows 11, 2027-01-01), com um add-on local e um vídeo de cada formato, num computador com duas
telas:

| O vídeo | O que o player disse |
|---|---|
| comum | nada |
| HDR10, HDR10+, HLG | o formato certo, até 0,5 s depois de abrir |
| Dolby Vision, perfis 8 e 5 | Dolby Vision |

| A tela | O que o Windows diz | O que o Tutio conclui |
|---|---|---|
| Monitor 4K que aceita HDR | 248 nits | pouco brilho: adapta e não pergunta |
| Monitor 1080p | "cor avançada", 270 nits | sem HDR; os 270 são inventados |

**Só com testes, nunca numa tela de verdade:** ligar e desligar o HDR do Windows, a espera enquanto a tela escurece e a
volta depois de uma queda. Nenhuma das duas telas ganha com HDR, então o app não chega a fazer isso ali. Os vídeos
em Dolby Vision tinham só a marca do arquivo, sem os dados de cena: a cor deles não foi conferida.

## Limites

- **Dados crus de HDR10+ e Dolby Vision** não vão para a tela (veja "O filme"), e por isso o Tutio também não diz se ela os
  aceita.
- **Mudar a janela de tela no meio do filme** não liga nem desliga nada: a tela é olhada quando o filme abre.
- **Dolby Vision sem HDR10 por baixo** continua valendo um pouco menos no automático, também no Windows.
- **Duas telas espelhadas** contam como a primeira que o Windows listar.
