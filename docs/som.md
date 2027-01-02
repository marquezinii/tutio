# Som

O que o Tutio faz com o som no Windows, no Android e no navegador, com que números, e como medir
de novo. A regra do produto é R-PLAY-13 em
[`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

**O padrão é o filme como foi mixado.** Com o modo Original e o volume em 100 %, um arquivo
estéreo chega à saída bit a bit. O Tutio só mexe no som em três casos: para juntar o surround em
dois alto-falantes sem distorcer, para passar de 100 % sem distorcer, e quando a pessoa escolhe um
modo.

## Os modos

| | Original | Vozes mais claras | Volume equilibrado | Noite |
|---|---|---|---|---|
| Canal central (as vozes) | como está | +2 dB | como está | +2 dB |
| Os outros canais | como estão | −2 dB, e o que passa de −30 dB é comprimido 3:1 | o que passa de −24 dB é comprimido 2,5:1 | como em Vozes mais claras |
| O conjunto, surround | como está | como está | acima de −34 dB, 1,8:1; depois +6,5 dB | acima de −40 dB, 3:1; depois +11 dB |
| O conjunto, estéreo | como está | acima de −27 dB, 3:1; depois +4 dB | acima de −36 dB, 3:1; depois +10 dB | acima de −40 dB, 4:1; depois +12 dB |
| Teto | −1 dB (só quando o som é tocado) | −1 dB | −1 dB | −12 dB |

Depois de uma cena alta, o volume volta ao normal em cerca de 2 s (`releaseMs`). Era 1 s até a
medição com um filme de verdade, abaixo.

**Volume equilibrado é o Audio Normalizer do Tutio** (2027-01-01): para quem abaixa o volume na luta e
sobe de novo na conversa. A ação desce e o sussurro sobe, para perto do volume de uma conversa normal. Ele
ocupa o meio que faltava:

- "Vozes mais claras" muda o equilíbrio entre voz e música. Em 5.1 só segura a música e os efeitos: num
  filme de verdade a ação ficou 4 dB mais perto da fala, contra 11 aqui. Em estéreo, onde a voz não se
  separa, **os dois seguram as cenas altas do mesmo jeito**; este também sobe as falas baixas.
- "Noite" aproxima tudo, corta os picos em −12 dB e baixa a conversa 2 dB: é para assistir baixinho.
- Aqui a ação continua sendo a cena mais alta, e numa cena calma a música fica como foi mixada.

A forma segue a dos [perfis de compressão da Dolby para filmes](https://docs.telosalliance.com/docs/la5300-dolby-encoding-and-monitoring):
o que está abaixo da conversa sobe um pouco, o que está acima desce. Lá o ponto parado é o volume de
conversa que cada filme declara; aqui é fixo, perto de −27 LUFS, que é onde o streaming mixa a fala.

Os números moram num lugar só, [`crates/tutio-core/src/sound.json`](../crates/tutio-core/src/sound.json).
O Windows os transforma em filtros do mpv, e o Android (`SoundDsp.kt`) e o navegador
(`soundDsp.ts`) fazem a mesma conta. Os três são cobrados pelos mesmos casos medidos no libmpv
(`crates/tutio-core/tests/sound-cases.json`), com no máximo 0,4 dB de diferença. São 36, e o Android, em
pausa, ainda não rodou os 9 do Volume equilibrado.

**Num arquivo estéreo as vozes já estão misturadas com o resto e não dá para separá-las.** Ali
"Vozes mais claras" só baixa as cenas altas, e a proporção entre voz e música não melhora (veja a
última coluna da segunda tabela). O texto da opção diz isso.

## O que foi medido

Um filme sintético em 5.1 com sussurro, conversa sob música e ação com voz por baixo, tocado pelo
libmpv que vai no instalador. Volume percebido (LUFS) e variação (LRA) seguem a EBU R128; o pico é o
pico real (dBTP). "Estouradas" são amostras acima do máximo digital: distorção audível. "Voz" é
quanto a voz fica acima (+) ou abaixo (−) do resto.

**Filme em 5.1 ouvido em dois alto-falantes** (o caso da maioria):

| | Volume | Variação | Pico | Estouradas | Sussurro | Conversa | Ação | Voz na conversa | Voz na ação |
|---|---|---|---|---|---|---|---|---|---|
| Antes, 100 % | −14,8 | 24,9 | **+1,8** | **47** | −36,9 | −26,1 | −11,4 | +4,2 | −9,3 |
| Antes, 130 % | −8,0 | 24,9 | **+8,6** | **19 350** | −30,0 | −19,2 | −4,6 | +4,2 | −9,3 |
| Antes, "normalizar" | −18,1 | 7,6 | −1,5 | 0 | −22,2 | −19,8 | −14,6 | +4,0 | −9,3 |
| **Original**, 100 % | −15,2 | 25,1 | −0,5 | 0 | −36,9 | −26,1 | −11,7 | +4,2 | −9,1 |
| **Original**, 130 % | −11,6 | 22,4 | −0,1 | 0 | −30,0 | −19,2 | −7,7 | +4,2 | −7,9 |
| **Vozes mais claras** | −22,3 | 16,4 | −4,8 | 0 | −34,9 | −24,9 | −18,9 | **+10,2** | **+11,0** |
| **Volume equilibrado** | −24,5 | 10,5 | −8,8 | 0 | −32,1 | −25,5 | −21,6 | +3,7 | +1,4 |
| **Noite** | −27,8 | 5,8 | −13,1 | 0 | −31,3 | −28,1 | −25,8 | +9,2 | +10,0 |

**Filme em estéreo:**

| | Volume | Variação | Pico | Estouradas | Sussurro | Conversa | Ação | Voz na conversa | Voz na ação |
|---|---|---|---|---|---|---|---|---|---|
| Antes, "normalizar" | −18,3 | 4,0 | −4,1 | 0 | −21,0 | −18,0 | −16,9 | +3,9 | −9,3 |
| **Original**, 100 % (bit a bit) | −16,8 | 24,9 | −0,2 | 0 | −38,9 | −28,1 | −13,4 | +4,2 | −9,3 |
| **Original**, 130 % | −12,5 | 23,5 | −0,1 | 0 | −32,0 | −21,2 | −8,6 | +4,2 | −8,1 |
| **Vozes mais claras** | −25,8 | 12,6 | −8,0 | 0 | −35,0 | −27,6 | −22,5 | +3,4 | −8,2 |
| **Volume equilibrado** | −25,4 | 9,4 | −7,0 | 0 | −31,5 | −26,9 | −22,0 | +3,3 | −8,3 |
| **Noite** | −28,1 | 7,0 | −11,6 | 0 | −32,4 | −29,0 | −25,3 | +3,2 | −8,2 |

**Um filme de verdade** (2026-12-22): 4 minutos de *Sintel* (Blender Foundation, CC BY 3.0), com
diálogo baixo, silêncio que vira luta e luta que vira silêncio, do 5.1 original para dois
alto-falantes. O canal central conta como voz. "Sobe" e "desce" são quanto o ganho da voz muda em
meio segundo (95 % do tempo, menos que isso): descer é segurar uma cena alta, subir depressa demais
é o que se ouve como "respiração".

| | Volume | Variação | Pico | Estouradas | Voz sobre o resto | Voz sobe | Voz desce |
|---|---|---|---|---|---|---|---|
| Antes, 100 % | −13,1 | 23,8 | **+4,0** | **7 300** | −3,1 | 0 | 0 |
| Antes, 130 % | −6,3 | 23,8 | **+10,8** | **364 978** | −3,1 | 0 | 0 |
| Antes, "normalizar" | −16,9 | 13,8 | +0,3 | 8 | −3,1 | 3,0 | 4,2 |
| **Original**, 100 % | −13,7 | 23,1 | −0,7 | 0 | −3,3 | 0,4 | 0,4 |
| **Original**, 130 % | −10,2 | 22,6 | −0,3 | 0 | −3,5 | 2,5 | 2,4 |
| **Vozes mais claras** | −16,6 | 24,3 | −0,9 | 0 | **+12,2** | 0 | 0 |
| **Noite** | −27,8 | 12,5 | −11,3 | 0 | +12,3 | 3,1 | 5,8 |

O mesmo trecho já em estéreo: "Vozes mais claras" sobe 2,7 e desce 3,8; "Noite", 3,3 e 5,5; o
"normalizar" antigo, 2,7 e 3,5; nada estoura.

**Ação contra fala, no filme inteiro** (2027-01-01): *Sintel* até os créditos, com o som mexido pela
conta do navegador. "Fala" é o volume da fala do meio, pelos horários da legenda do próprio filme;
"ação" é o do décimo mais alto do filme, em janelas de 3 s. É a medida do que o Volume equilibrado
promete:

| | Fala, 5.1 | Ação, 5.1 | Distância | Fala, estéreo | Ação, estéreo | Distância |
|---|---|---|---|---|---|---|
| **Original** | −33,4 | −11,6 | **21,8** | −38,9 | −16,4 | **22,5** |
| **Vozes mais claras** | −31,6 | −13,5 | 18,1 | −35,3 | −24,3 | 11,0 |
| **Volume equilibrado** | −30,9 | −19,8 | **11,2** | −33,2 | −23,9 | **9,3** |
| **Noite** | −32,9 | −24,7 | 8,3 | −34,8 | −27,0 | 7,8 |

O que os números decidiram:

- **O diálogo não some ao juntar 5.1 em estéreo.** A diferença entre voz e resto muda menos de
  0,5 dB. O defeito era outro: a soma dos canais passava do máximo e distorcia. É isso que o padrão
  corrige, com um limitador.
- **A volta de 1 s era rápida demais.** Nos sinais sintéticos o modo Noite parecia oscilar menos que
  o "normalizar" antigo; no filme, a voz subia 5,1 dB em meio segundo, contra 3,0. Com 2 s, sobe
  3,1. Com 3 s subiria 2,1, mas um sussurro logo depois de uma luta ficaria 3 dB mais baixo.
- **O estéreo do modo Noite não ganhou o +1 dB** que o 5.1 ganhou: ali ele fazia a troca de modo dar
  um salto de 1,9 dB.
- **Volume equilibrado corta pela metade a distância entre ação e fala**: de 22 para 11 dB num filme de
  verdade em 5.1, e para 9 em estéreo. No sintético, mais comportado, vai de 14 para 4 (em estéreo, de 15
  para 5), e a conversa muda menos de 1,5 dB. As falas do *Sintel* são mais baixas que as de costume: sobem 2,5 dB
  em 5.1 e 5,7 em estéreo.
- **Comprimir só o conjunto levaria a voz junto**: em 5.1, no meio da ação, ela ficaria 8 dB abaixo dos
  efeitos. Segurando antes os outros canais, fica 1 dB acima.
- **Em estéreo, a fala no meio da ação desce com ela** (7,7 dB no filme sintético, contra 2,5 em 5.1) e volta ao
  volume de antes cerca de 1,4 s depois que a ação acaba.
- **Filmes mixados em volumes diferentes também se aproximam.** Com a conversa 8 dB mais baixa que o comum, ela
  sobe 4 dB (6 em estéreo); 8 dB mais alta, como em muita coisa feita para TV, desce 4.
- **Ele oscila menos que Noite no filme de verdade.** Num trecho de luta e silêncio do *Sintel* (7:30 a 11:30,
  em 5.1), a voz sobe 1,9 dB em meio segundo e desce 2,9, contra 3,0 e 5,2 de Noite e 3,1 e 3,6 do
  "normalizar" antigo. Em estéreo, sobe 2,9 e desce 4,4, contra 3,3 e 5,2 de Noite.
- **Comprimir mais não compensa**: em 5.1, quatro ajustes mais fortes aproximaram a ação da fala no máximo
  mais 1,5 dB.
- **Noite baixa o filme todo.** Por isso o volume cai ao escolhê-lo: a ideia é a pessoa subir o
  volume uma vez e não mexer mais.
- **Ficaram de fora**, por não ajudarem nas medições: equalização e separação centro/lados em
  estéreo, o filtro `dialoguenhance` e mudar a compressão do próprio AC-3 (o mpv já toca sem ela).
- **44,1 kHz numa saída de 48 kHz** perdia 2,9 dB em 18 kHz no conversor padrão do mpv; com o filtro
  mais longo (`audio-resample-filter-size=32`) perde 0,3 dB.

## O que cada aparelho consegue

| | Windows | Android | Navegador |
|---|---|---|---|
| Modos de som | sempre | sempre | só quando o servidor do filme deixa (CORS) ou quando é HLS com essa permissão |
| Trocar durante o filme | na hora | na hora | na hora; a primeira troca recarrega o filme no mesmo ponto |
| Volume | até 130 % | até 130 % | até 100 % |
| Dolby/DTS direto para o receiver | opção, desligada por padrão | o Media3 decide sozinho, só com o som intocado | não existe |

- **Windows, direto para o receiver.** Só vale com o modo Original, volume em 100 % e velocidade
  normal, porque o que vai inteiro não pode ser alterado no caminho. Se o aparelho recusa, o Tutio
  decodifica e avisa.
- **Android.** O efeito é um processador dentro do Media3, e não um efeito do sistema: os do sistema
  pedem Android 9, variam entre aparelhos e se perdem quando a sessão de áudio muda numa ligação. Com
  fone que faz som espacial ou saída HDMI de vários canais, o surround segue inteiro.
- **Navegador.** Pegar o som de um arquivo cujo servidor não permite deixaria o filme mudo. O player
  pergunta antes (2 bytes) e só então mostra os modos no menu. Se o servidor permite a pergunta e
  recusa o filme, ele volta a tocar do jeito comum, sem os modos.

## Medir de novo

```sh
# As tabelas acima, com o libmpv de verdade (só no Windows; sem som na saída, grava em arquivo):
cargo test --release -p tutio-player --test sound -- --nocapture --test-threads 1

# Depois de mudar sound.json: regrava os casos de referência a partir do libmpv...
TUTIO_SOUND_WRITE=1 cargo test --release -p tutio-player --test sound -- --test-threads 1

# Um filme de verdade: um WAV 5.1, float de 32 bits, 48 kHz (o ffmpeg faz de qualquer arquivo com
# -vn -ar 48000 -c:a pcm_f32le). Uns 4 minutos bastam: o filme inteiro ocupa muita memória.
# O Sintel está em download.blender.org/durian/movies (Sintel.2010.1080p.mkv.zip, 1,2 GB); o trecho de
# 7:30 a 11:30 sai com: ffmpeg -drc_scale 0 -ss 450 -t 240 -i Sintel.2010.1080p.mkv -vn -ar 48000 -c:a pcm_f32le trecho.wav
TUTIO_SOUND_FILM=trecho.wav cargo test --release -p tutio-player --test sound -- --nocapture --ignored a_real_film

# ...e cobra os outros dois por eles:
pnpm test:ui                                        # navegador, a conta
pnpm --filter @tutio/ui e2e webSound                # navegador, filmes com e sem CORS
gradlew.bat :app:testUniversalDebugUnitTest         # Android, em src-tauri/gen/android (PowerShell)
```

O Android também foi medido inteiro, em 2026-12-21: o emulador (Android 16) gravou a própria saída
num arquivo enquanto o app tocava um filme em 5.1 e um em estéreo. Nos três modos que havia e a 130 % os
níveis bateram com a conta em até 0,1 dB, sem buraco nas trocas, e continuaram iguais depois de uma
ligação, tocando durante ela e na janelinha. Para repetir, sem som nas caixas: `emulator -audio wav`
com `QEMU_AUDIO_DRV=wav` e `QEMU_WAV_PATH` apontando para o arquivo.

## O que só um ouvido confirma

Medição garante nível, ausência de distorção e que os três aparelhos soam iguais. Não garante que
soa bem. Falta uma pessoa ouvir:

1. **Noite**: se a música "respira" (sobe e desce) depois de uma cena alta. Num filme de verdade a
   voz oscila como no "normalizar" antigo; a música, um pouco mais (sobe 5,2 dB em meio segundo,
   contra 3,2).
2. **Vozes mais claras** em 5.1: se a música recua com naturalidade. No filme medido a voz ganha
   15 dB sobre o resto, o que pode até ser demais para quem gosta da trilha.
3. **130 %** em caixas de notebook: o limitador não deixa estourar no digital, mas a caixa pode.
4. **Volume equilibrado**: se a ação ainda tem força, se a volta do volume depois dela passa despercebida, e
   se o chiado de um filme antigo incomoda: nas pausas ele sobe até 6,5 dB em 5.1 e 10 em estéreo (em Noite,
   11 e 12).
5. **Direto para o receiver**: que um aparelho de verdade aceita. Aqui só foi possível provar que a
   recusa é tratada.
