# Pendências — rodada `reliability-and-ptbr`

Esta branch está **incompleta**. Ela não deve ser apresentada como solução das cinco dores do
plano. O Felipe pediu para acelerar e enviar a branch mesmo com pendências. O código experimental
instável foi revertido antes do push; não existe PR nem intenção de merge nesta rodada.

## O que falta (review independente, sessão `ses_d5a187b25ffeU8AOuvqeFga88T`)

### 1. Legendas Android no período já reproduzindo — **não resolvido**

- `SideSubtitleMediaSource.kt`: `createPeriod()` captura os filhos existentes; `addSubtitles()`
  não anexa filhos novos ao período ativo nem volta a publicar seus grupos.
- `PlayerPlugin.kt` ainda agenda `rebuild` 400 ms depois de cada lote, recriando composite,
  `setMediaSource()` e chamando `prepare()`. Portanto a afirmação anterior de que legendas não
  reabriam o vídeo era falsa e foi removida do changelog e de R-PLAY-10.
- `SingleSampleMediaSource` entrega SRT/VTT/ASS como formato legado. Media3 1.9.4's `TextRenderer`
  começa com `legacyDecodingEnabled = false`, e o Tutio não habilita esse caminho. Ao selecionar
  SRT, o emulador produziu: `IllegalStateException: Legacy decoding is disabled, can't handle
  application/x-subrip samples (expected application/x-media3-cues)`.
- A liberação associa períodos aos filhos pela posição atual da lista, não pelo par original
  `(MediaSource, MediaPeriod)`; isso precisa ser corrigido junto da composição.

### 2. Memória manual de áudio no fallback — **correção mínima incluída, integração a validar**

- `PlayerPlugin.languages()` recriava `AudioAutoChoice` a cada `alang`, inclusive no fallback.
- Agora `updatePreferences()` mantém a memória se a string não mudou e reinicia a política quando
  a pessoa realmente altera a preferência.
- Coberto por `RulesTest.repeating_the_language_preference_does_not_forget_the_manual_choice` e
  pela suíte JVM. Não houve teste de fallback completo no plugin/Media3 após essa mudança.

### 3. Watchdog e visibilidade real do desktop — **não resolvido**

- `packages/ui/src/routes/player/+page.svelte` chama `stalled.visible()` apenas no listener de
  `document.visibilitychange` em `inWeb`; no desktop minimizado o timer pode continuar armado.
- É preciso alimentar a política com visibilidade real da janela Tauri, mantendo PiP visível e
  sem disparar fallback por background, pausa ou chamada.

### 4. Despertar imediato do sync ao voltar ao app — **não resolvido**

- `SyncWake.wake()` detecta a transição, mas `crates/tutio-shell/src/lib.rs` só a consulta no loop
  que dorme 120 s. Assim, a volta pode esperar quase dois minutos.
- Falta um sinal (`Notify`/channel) para o loop acordar ao evento de foreground, serializado pelo
  mutex existente e sem sincronizar em background.

## Evidência obtida antes de encerrar o experimento

- O emulador `tutio_phone`, Android 16, executou Media3 1.9.4. O teste de áudio começava, mas os
  três formatos adicionados tarde não apareciam nas trilhas; o log mostrava apenas o áudio.
- Um rascunho experimental posterior expôs SRT/VTT/ASS e reproduziu o erro de decodificação legado
  acima. Ele não chegou a produzir cues nem a provar preservação de buffer, e foi removido.
- Um teste de caminho progressivo ainda estava em investigação quando o Felipe pediu o encerramento;
  seu resultado isolado falhava por ausência de cue, sem uma conclusão de causa.
- Nenhum desses experimentos, dependências de instrumentação ou arquivos de teste foi mantido.
- O emulador foi encerrado com `adb emu kill`.

## Verificação da entrega final

Ver `.superpowers/sdd/2026-12-23-dores-streaming-confiabilidade/progress.md` e os logs nomeados
`final-*` nessa pasta. As suítes anteriores (442 unitários UI, 176 E2E mock, workspace Rust, 15
sync local) não provam reprodução real no Media3. Nenhum telefone físico foi testado.

## Próximo passo recomendado

Não retomar o rascunho inteiro automaticamente. Primeiro escrever uma regressão instrumentada
mínima que prove um arquivo SRT no renderer Media3 isolado; depois decidir a composição de período
e a atualização de tracks, com posição/play state/escolha manual preservados e pares de release
explícitos. Retomar visibilidade e `Notify` em trabalhos separados, cada um com sua regressão.
