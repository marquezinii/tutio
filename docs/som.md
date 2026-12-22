# Som

O que o Tutio faz com o som no Windows, no Android e no navegador, com que números, e como medir
de novo. A regra do produto é R-PLAY-13 em
[`jornadas-regras-estados.md`](product/jornadas-regras-estados.md).

**O padrão é o filme como foi mixado.** Com o modo Original e o volume em 100 %, um arquivo
estéreo chega à saída bit a bit. O Tutio só mexe no som em três casos: para juntar o surround em
dois alto-falantes sem distorcer, para passar de 100 % sem distorcer, e quando a pessoa escolhe um
modo.

## Os modos

| | Original | Vozes mais claras | Noite |
|---|---|---|---|
| Canal central (as vozes) | como está | +2 dB | +2 dB |
| Os outros canais | como estão | −2 dB, e o que passa de −30 dB é comprimido 3:1 | igual |
| O conjunto, surround | como está | como está | acima de −40 dB, 3:1; depois +10 dB |
| O conjunto, estéreo | como está | acima de −27 dB, 3:1; depois +4 dB | acima de −40 dB, 4:1; depois +12 dB |
| Teto | −1 dB (só quando o som é tocado) | −1 dB | −12 dB |

Os números moram num lugar só, [`crates/tutio-core/src/sound.json`](../crates/tutio-core/src/sound.json).
O Windows os transforma em filtros do mpv, e o Android (`SoundDsp.kt`) e o navegador
(`soundDsp.ts`) fazem a mesma conta. Os três são cobrados pelos mesmos 27 casos medidos no libmpv
(`crates/tutio-core/tests/sound-cases.json`), com no máximo 0,4 dB de diferença.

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
| **Vozes mais claras** | −22,2 | 16,5 | −4,8 | 0 | −34,9 | −25,1 | −18,9 | **+9,9** | **+9,8** |
| **Noite** | −28,0 | 5,7 | −14,0 | 0 | −31,6 | −28,2 | −26,1 | +7,8 | +7,9 |

**Filme em estéreo:**

| | Volume | Variação | Pico | Estouradas | Sussurro | Conversa | Ação | Voz na conversa | Voz na ação |
|---|---|---|---|---|---|---|---|---|---|
| Antes, "normalizar" | −18,3 | 4,0 | −4,1 | 0 | −21,0 | −18,0 | −16,9 | +3,9 | −9,3 |
| **Original**, 100 % (bit a bit) | −16,8 | 24,9 | −0,2 | 0 | −38,9 | −28,1 | −13,4 | +4,2 | −9,3 |
| **Original**, 130 % | −12,5 | 23,5 | −0,1 | 0 | −32,0 | −21,2 | −8,6 | +4,2 | −8,1 |
| **Vozes mais claras** | −24,9 | 13,6 | −7,7 | 0 | −35,0 | −27,0 | −21,5 | +3,0 | −8,2 |
| **Noite** | −27,1 | 7,2 | −11,5 | 0 | −31,8 | −28,0 | −24,2 | +2,3 | −8,0 |

O que os números decidiram:

- **O diálogo não some ao juntar 5.1 em estéreo.** A diferença entre voz e resto muda menos de
  0,5 dB. O defeito era outro: a soma dos canais passava do máximo e distorcia. É isso que o padrão
  corrige, com um limitador.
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

# ...e cobra os outros dois por eles:
pnpm test:ui                                        # navegador, a conta
pnpm --filter @tutio/ui e2e webSound                # navegador, filmes com e sem CORS
gradlew.bat :app:testUniversalDebugUnitTest         # Android, em src-tauri/gen/android (PowerShell)
```

O Android também foi medido inteiro, em 2026-12-21: o emulador (Android 16) gravou a própria saída
num arquivo enquanto o app tocava um filme em 5.1 e um em estéreo. Nos três modos e a 130 % os
níveis bateram com a conta em até 0,1 dB, sem buraco nas trocas, e continuaram iguais depois de uma
ligação, tocando durante ela e na janelinha. Para repetir, sem som nas caixas: `emulator -audio wav`
com `QEMU_AUDIO_DRV=wav` e `QEMU_WAV_PATH` apontando para o arquivo.

## O que só um ouvido confirma

Medição garante nível, ausência de distorção e que os três aparelhos soam iguais. Não garante que
soa bem. Falta uma pessoa ouvir:

1. **Noite**: se a música "respira" (sobe e desce) depois de uma cena alta. A medida é 5,6 dB em 5.1
   e 4,0 dB em estéreo, menos que os 6,5 e 8,2 dB do "normalizar" antigo.
2. **Vozes mais claras** em 5.1: se a música recua com naturalidade e se 5 dB a mais de voz bastam.
3. **130 %** em caixas de notebook: o limitador não deixa estourar no digital, mas a caixa pode.
4. **Direto para o receiver**: que um aparelho de verdade aceita. Aqui só foi possível provar que a
   recusa é tratada.
