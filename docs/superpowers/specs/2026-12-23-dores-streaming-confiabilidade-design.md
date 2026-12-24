# Dores de streaming: reprodução, legendas, PT-BR, sync e simplicidade

Data: 2026-12-23 · Status: proposta para aprovação do Felipe · Branch: `reliability-and-ptbr`,
base `origin/dev` (`2d7c727`) · Abordagem escolhida: **A, confiabilidade primeiro**.

## 1. Intenção

Reduzir cinco dores comuns em clientes de add-ons sem transformar o Tutio em mais um painel
técnico: fonte que trava ou morre no meio, legenda fora de sincronia, dificuldade de ouvir a
dublagem brasileira, dados que demoram a atravessar aparelhos e configuração intimidadora.

A rodada melhora comportamentos e fluxos já existentes; não cria serviço, telemetria, recomendação
de add-ons, servidor próprio de vídeo ou um segundo assistente de configuração. O trabalho não
commitado que existe na pasta principal não faz parte desta branch.

## 2. Diagnóstico no código

- **Buffer indefinido:** `packages/ui/src/routes/player/+page.svelte` cancela o watchdog no
  primeiro quadro. Depois, `paused-for-cache` só muda o texto/estado; uma fonte que para de
  entregar dados pode ficar parada para sempre. A retomada e o relatório da falha já existem.
- **Legenda que derruba o buffer no Android:** `PlayerPlugin.kt` acrescenta legendas a
  `sideSubs`, mas `rebuildSource()` substitui toda a `MediaSource` pela versão com todas as
  legendas. A leitura do código-fonte do Media3 **1.9.4** confirmou que chamar `replaceMediaItem`
  no item composto não basta: `MergingMediaSource.updateMediaItem` só repassa o item à mídia
  principal e mantém as fontes de legenda antigas. O adaptador precisa atualizar as fontes de
  legenda separadamente, mantendo a principal viva.
- **Dublagem:** o ranking considera o texto da fonte, mas `pt`, `por`, `pob` e `pt-PT` viram o
  mesmo grupo. No Android a preferência chega ao Media3 antes de as faixas existirem e uma faixa
  escolhida manualmente é depois esquecida na próxima fonte. A escolha inicial precisa de uma
  segunda decisão quando os metadados reais chegarem, preservando a escolha manual posterior.
- **Sincronização:** o shell pergunta `in_foreground` a cada 2 min, mas a transição de fundo
  para frente não agenda nada. A página web escuta `online`, não `visibilitychange`.
  `Store::has_unsent` ignora tombstones e configurações `account.*`; `SyncStatus.succeeded`
  apaga o erro mesmo quando `push_error` existe. A pessoa pode ver “Sincronizado” tendo algo
  que só existe naquele aparelho.
- **Configuração:** o guia já é curto e pulável. Em português, explica antes demais o que são
  add-ons e usa “a família em todo aparelho” como ação; a informação de que não existe conteúdo
  próprio continua importante, mas pode ser mais curta e orientada ao próximo gesto.
- **PWA (base já quebrada):** dois testes de `pwa.test.ts` estouram 5 s no commit-base isolado.
  A hipótese a verificar é concorrência entre workers da suíte inteira (63 spawn simultâneos,
  máquina ocupada), não alterar o PWA para esconder o problema.

## 3. Abordagens

| | Abordagem | Ganho | Custo/risco | Decisão |
|---|---|---|---|---|
| A | Confiabilidade primeiro: recuperação de buffer, legendas sem reconstrução, PT-BR por faixa real, sync na volta ao app e estado pendente, textos mais diretos | Ataca todas as dores sem nova arquitetura | Toca player e sync, exige testes de concorrência e integração | **Escolhida pelo Felipe** |
| B | Apenas dublagem e legendas | Menor superfície, forte para o Brasil | Deixa travamento e sync para depois | Rejeitada |
| C | Também corrida de fontes e persistência da sincronia de legenda por arquivo | Menor espera e mais conveniência | Corrida abre downloads; delay pode ser aplicado a outro corte | Adiada |

## 4. Desenho por dor

### 4.1 Travamentos e erros de reprodução

- Extrair a política pura de recuperação para `packages/ui/src/lib/player/stall.ts`, testada:
  começa a contar somente quando o player diz que está esperando dados (`paused-for-cache=true`),
  depois do primeiro quadro, com reprodução pedida (não pausada) e sem troca de tentativa;
  zera ao voltar a tocar, avançar a posição ou receber um evento de fim.
- **30 s** contínuos nesse estado acionam a falha da fonte e o fluxo existente `failed()` tenta
  a próxima, retomando no último segundo bom. Não há loop dentro da mesma fonte: cada uma
  recebe no máximo uma recuperação por travamento durante a mesma tentativa de assistir.
- Não disparar por pausa explícita, chamada telefônica, PiP/segundo plano, busca, fim ou antes
  do primeiro quadro (esses têm seus próprios timeouts). O estado é invalidado pelo contador de
  tentativa para eventos/timers antigos não trocarem a fonte nova.
- O relatório usa o mesmo `sourceReport(false)` de outras falhas. Exibir “A conexão travou;
  tentando outra fonte…” apenas enquanto o fallback estiver em andamento, sem texto técnico.
- **Fora desta rodada:** hedged start/corrida e alteração dos timeouts de abertura.

### 4.2 Legendas dessincronizadas

- No Android, criar uma pequena `SideSubtitleMediaSource` composta: a fonte principal é
  construída uma única vez pela fábrica atual e não é substituída ao chegar legenda; cada
  legenda externa tem sua própria fonte. O primeiro conjunto entra na abertura; um lote posterior
  acrescenta fontes de legenda e atualiza a timeline/trilhas sem `prepare()`, sem recriar o vídeo
  nem chamar `setMediaSource` de novo. A fábrica preserva endereço, MIME types, headers e a regra
  que só aceita legendas locais no diretório permitido.
- A leitura do código-fonte 1.9.4 mostrou que `DefaultMediaSourceFactory` monta uma
  `MergingMediaSource` para cada lote e que seu `updateMediaItem` não muda as fontes de legenda.
  Por isso `replaceMediaItem` sozinho não é uma solução. A implementação seguirá o padrão de
  `MergingMediaSource`, reutilizando `ProgressiveMediaSource`/`SingleSampleMediaSource` para as
  legendas, com a fonte principal estável. Se essa composição mostrar reinício ou perda de buffer
  no teste de instrumentação, a entrega não afirmará sucesso: manterá o fallback antigo apenas
  quando indispensável e registrará o formato pendente.
- O pacote de legendas que chega em sequência continua agrupado em 400 ms. `wantSub`, `autoSub`,
  a faixa selecionada manualmente, atraso da legenda e posição devem ser preservados. Não limpar
  `sideSubs` ao substituir o item; limpar apenas ao abrir/parar uma mídia.
- O atraso manual permanece **do arquivo e volta a zero na fonte nova**. Não salvar por título ou
  aparelho nesta rodada. Adicionar teste de que os tempos originais dos cues não acumulam
  deslocamento após faixas chegarem ou vários ajustes.
- Não existe sincronização automática alegada sem prova: análise de fala/texto fica fora.

### 4.3 Dificuldade com áudio dublado PT-BR

- Criar no `tutio-core` uma regra pura de preferência de faixas a partir de `{language, label}`
  e preferências de áudio. Classifica `pt-BR`/`pob`/`pb` e rótulos explícitos “Português
  (Brasil)” à frente de `pt`/`por`/`pt-PT`, que ficam à frente de idioma desconhecido; os demais
  idiomas respeitam a lista configurada. Não se assume que todo `pt` seja brasileiro.
- Quem escolhe uma faixa manualmente tem precedência absoluta até sair do player. Na **troca
  automática de fonte**, recordar a linguagem/região preferida, nunca o número da faixa (os ids
  mudam de arquivo), e reaplicá-la depois que as faixas reais aparecem. Sem memória manual,
  aplicar a preferência PT-BR por padrão, inclusive após o `languages()` inicial do Android.
- No Media3, depois de `onTracksChanged`, selecionar por override de grupo+índice apenas se a
  preferência ainda não foi aplicada ao arquivo atual. Evitar `clearOverridesOfType(audio)` a
  cada atualização de faixas, pois isso apagaria a escolha da pessoa.
- Em mpv, a preferência `alang` continua sendo aplicada no início; acrescentar somente a seleção
  tardia estritamente necessária quando o player expuser faixas regionais distintas. A UI pode
  observar `track-list` e aplicar `aid` uma única vez por arquivo, sem sobrescrever escolha feita
  depois. O critério compartilhado fica no core; se a interface nativa não oferecer um caminho
  testável, o Android é a entrega obrigatória e a limitação do Windows deve ser registrada.
- Navegador sem `audioTracks`: informar que a troca depende do app (sem inventar faixas), não
  adicionar controles inúteis. Ranking de fontes continua igual, salvo se testes mostrarem uma
  lacuna de rótulo separada; qualquer mudança no ranking roda `autopick_eval`.
- Texto curto em Ajustes explica com exemplo `pt-BR,pob,pt,por,en` e diz “O Tutio escolhe a
  faixa brasileira quando o arquivo a identifica. Você pode trocar durante o vídeo.”

### 4.4 Sincronização entre dispositivos

- Adicionar `Store::has_unsent` consultas para `tombstones.dirty` e `settings.dirty` de
  `account.*`, retornando cedo na primeira pendência. Testes cobrem cada uma e dados locais
  (`player`, `sync.*`) não contam.
- `SyncInfo` ganha `pending: boolean` nos backends Tauri e web; mock e `commands.rust.ts` são
  atualizados pelo gerador. `SyncStatus.succeeded` não apaga o erro quando `Cycle.push_error`
  existe; manter o erro e a pendência visíveis mesmo após um pull bem-sucedido.
- Shell: extrair uma pequena política de agenda `SyncWake` testável (transição falso→verdadeiro
  dispara uma vez, repetição em primeiro plano não dispara) e integrar ao loop atual. Na volta ao
  app, a rodada ocorre imediatamente se houver conta; a cada 2 min continua igual. Não usar
  bateria em segundo plano. Web: a mesma transição de `document.hidden` chama `tick()` uma vez;
  listener removido ao fechar o worker. Não criar concorrência: os mutexes existentes serializam.
- O player continua salvando posição no máximo a cada 10 s, mas ao pausar/sair a sincronização
  já existente sobe na hora. Não alterar protocolo, servidor, last-writer-wins ou dados que
  sincronizam. **Preferências de player não passam a sincronizar nesta branch**; evita conflito
  com o trabalho não commitado da pasta principal e muda nenhum contrato remoto.
- A seção mostra “Há alterações que ainda não chegaram à conta” com o botão Sincronizar agora,
  diferenciando erro de rede/sessão de sucesso. Não exibir dados, URLs ou contagem sensível.

### 4.5 Configuração complexa

- Manter no máximo três passos, sem campos obrigatórios novos e sempre com “Pular configuração”.
- Simplificar textos do passo 1: “Traga o que você já usa” + “Importe seus addons para buscar
  filmes e séries. Se preferir, cole o endereço de um addon. Você pode fazer isso depois.” A
  nota de que o Tutio não fornece conteúdo aparece em uma frase curta, sem jargão extra.
- Passo da conta: “Continue em outros aparelhos” + explicação opcional e gratuita. Não exigir
  criar perfis adicionais nem conta para chegar à home.
- Configuração guiada já recalcula passos após ações; corrigir apenas comportamento comprovado
  por teste, sem redesenho visual ou nova stack.

## 5. Testes e aceite

- `stall.test.ts`: 29,9 s não troca; 30 s troca uma vez; recuperação/pausa/saída/nova tentativa
  cancela; evento antigo não afeta fonte nova; erro manual mantém comportamento.
- JVM Android: política de faixas PT-BR, override uma vez, preferência manual, substituição do
  item sem mudar posição nem descartar legendas. Compilar Media3; teste real/emulador se houver
  dispositivo disponível, sem afirmar cobertura se não houver.
- Core: preferência de faixa compartilhada, `has_unsent` para todas as classes, erros pós-pull.
- Shell/web: transição de agenda, `SyncInfo.pending`, ciclo com `push_error`, listeners sem
  duplicação. `node scripts/command-types.mjs` e contrato de comandos.
- E2E no mock: buffer trava e passa para a segunda fonte no mesmo ponto; legenda tardia não
  reinicia a mídia (se o mock conseguir medir); PT-BR selecionada na troca; sync pending na UI;
  onboarding pulável. Testes do `autopick_eval` se qualquer parte do ranking mudar.
- Checagens completas indicadas no `CLAUDE.md`; baseline PWA isolado com workers limitados e,
  se persistir fora da carga, investigar como falha preexistente sem misturar às mudanças.
- `git diff`, `gitleaks`, nenhum segredo nem URL de addon real, push apenas da branch sem PR.

## 6. Não metas e riscos

- Sem TV, deploy, migração do Supabase, sync de preferências, downloads offline ou sincronização
  automática de legendas por IA; sem alegar que um codec/versão antiga toca quando não testado.
- Watchdog longo pode conviver com rede ruim; 30 s evita abandonar buffers comuns. Uma troca por
  travamento e tentativas já limitadas evitam consumo infinito.
- Se a fonte composta de legendas mostrar incompatibilidade com um formato, não esconder: manter
  o caminho antigo para esse formato e documentar o que falta. Não adicionar uma segunda
  dependência de player para contornar isso.
- A preferência de faixa não pode inferir PT-BR de `und` ou de rótulo da fonte sozinho: rótulos
  mentem. Escolha manual sempre vence; código `pt-PT` não recebe rótulo brasileiro.

## 7. Deixado ao implementador

- Nomes das pequenas funções/módulos dentro dos padrões atuais, detalhes do adaptador Media3 e
  maneira mínima de expor preferência tardia no mpv (se testável).
- Os textos finais dos cinco idiomas, equivalentes em sentido e placeholders.
- Se vale limitar apenas o watchdog a web+Tauri com a mesma política compartilhada: decisão
  preferida é os três, sem duplicar regras, e mock exercita a máquina de estados.
