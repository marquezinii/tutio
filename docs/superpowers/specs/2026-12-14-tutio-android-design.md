# Tutio Android: documento de design

Data: 2026-12-14 · Status: implementado e publicado (histórico; o estado atual está em `2026-12-16-diagnostico-proxima-fase-design.md`) · Alvo: celulares Android (Samsung, Motorola etc.), Android 7+ (SDK 24), arm64 · Pacote: `app.tutio.android`

> **Nota (2026-12-16):** o código não seguiu o nome `apps/tutio` deste documento: o desktop ficou em
> `apps/desktop` e o Android em `apps/android`, com os comandos comuns em `crates/tutio-shell`.
> A medição de RAM e abertura num celular real continua pendente (fim deste documento).

## 1. Intenção

Levar o Tutio para celulares Android **agora**, ao lado do Windows, mantendo as promessas do projeto:
leve, bonito, custo fixo zero. O app usa a mesma conta, os mesmos perfis, a mesma biblioteca e o mesmo
progresso do desktop, em qualquer aparelho.

Prioridade dada pelo Felipe em 2026-12-14: **Windows e celulares Android agora; TVs depois**. Isso substitui
a ordem antiga do roadmap (TVs antes de celulares).

O projeto ainda não gera receita. Por isso a distribuição começa pelo caminho **grátis e com pouco trabalho**:
APK nos releases do GitHub e no tutio.online, com atualização automática dentro do app. Lojas oficiais (Play Store)
e TVs (Google TV/Android TV, Samsung Tizen, LG webOS e outras) entram depois, quando fizer sentido.

### Metas mensuráveis

| Métrica | Meta |
|---|---|
| APK arm64 | ≤ 25 MB (inclui o decodificador de áudio ffmpeg, ver 3.2) |
| RAM navegando na home | ≤ 150 MB (app + WebView) |
| Abertura a frio até a home interativa | ≤ 1,5 s num intermediário (ex.: Moto G / Galaxy A recente) |
| Rolagem de catálogos | 60 fps sem engasgo perceptível |
| Primeiro frame de um stream HTTP | ≤ 2 s em rede boa |
| Atualização | aviso no app em até 24 h depois do release; instalar = 2 toques |

### Não-objetivos (agora)
- TVs de qualquer marca. A arquitetura não pode fechar esse caminho (ver seção 7).
- Play Store, iOS, layout dedicado para tablet. Em tablet o app roda com o layout de celular esticado.
- Chromecast, download offline de vídeo, picture-in-picture.

### Anti-objetivos (seria fracasso mesmo "funcionando")
- Ficar mais pesado que os apps mobile do Stremio/Nuvio.
- Quebrar ou piorar o app Windows para acomodar o Android.
- Sincronização que perde progresso ou mistura perfis entre aparelhos.
- Atualizador que um dia deixa de conseguir atualizar (chave de assinatura perdida).
- Custo mensal recorrente.
- Vir com addons de pirataria. Vale a mesma regra do desktop.

## 2. Abordagens consideradas

| | Stack | Prós | Contras | Decisão |
|---|---|---|---|---|
| **A** | **Tauri 2 Android no mesmo app: UI Svelte e núcleo Rust compartilhados, vídeo nativo Media3/ExoPlayer** | Reaproveita o núcleo (addons, autopick, sync, import do Stremio) e quase toda a UI, inclusive a página do player e os 5 idiomas. As regras do player (troca automática de fonte, próximo episódio, salvar progresso) continuam num lugar só. Usa o WebView do sistema, sem Chromium embutido. A UI web é o que Tizen e webOS rodam, o que ajuda nas TVs depois | WebView no Android custa RAM. Partes do desktop precisam de versão Android (player, updater, janela) | **Escolhida** |
| B | Kotlin + Jetpack Compose, núcleo Rust via UniFFI | O mais leve e mais "nativo" possível | Segunda UI inteira em outra linguagem, com as traduções e telas duplicadas. Não ajuda Tizen/webOS | Descartada por ora (dobra o trabalho de um dev solo) |
| C | Capacitor/PWA com núcleo reescrito em TypeScript | Simples de empacotar | Joga fora o núcleo Rust (sync, autopick, torrent) e duplica a lógica | Descartada |

**Por que A:** é a única que entrega Android agora sem duplicar código, e mantém a porta aberta para as TVs.
O peso extra do WebView é aceitável dentro das metas acima. Se uma meta estourar, o plano B é trocar só
telas específicas por nativas, sem mudar o núcleo.

Felipe deixou a escolha técnica comigo ("não sei mano"). A escolha é minha e pode ser revista.

## 3. Arquitetura

### 3.1 Monorepo

O repositório já é um monorepo. O Android entra **no mesmo projeto Tauri** do desktop, como mais um alvo:

```
apps/tutio/              (hoje apps/desktop, renomeado: agora não é só desktop)
  src/                   UI Svelte compartilhada, com variações por plataforma
  src-tauri/
    src/                 comandos Rust; o que é só desktop ou só Android fica atrás de cfg
    gen/android/         projeto Gradle gerado por `tauri android init` (versionado)
    tauri.android.conf.json
plugins/tutio-player-android/   plugin Tauri (Kotlin) com o player Media3
crates/tutio-core        sem mudanças de contrato
crates/tutio-stream      torrent; compila para Android
crates/tutio-player      libmpv, só desktop
```

Renomear `apps/desktop` → `apps/tutio` mexe em `release.yml`, `ci.yml` (inclusive `-p tutio-desktop`),
`set-version.mjs`, `fetch-libmpv.ps1`, `installer-art.py`, `site/src/style.css`, os dois READMEs e
`Cargo.toml`. O nome do crate e o identificador do Windows (`app.tutio.desktop`, que define a pasta de
dados em `%APPDATA%`) **não mudam**, para não quebrar instalações existentes. É feito num commit só,
antes de qualquer código Android.

O Android usa o identificador próprio `app.tutio.android` (em `tauri.android.conf.json`). Ele é
permanente: não muda depois do primeiro APK público e é o que a verificação do Google registra junto
com a chave de assinatura.

### 3.2 O que muda por plataforma

| Peça | Windows | Android |
|---|---|---|
| Vídeo | libmpv desenhando no HWND, controles Svelte por cima | Media3/ExoPlayer desenhando numa superfície nativa atrás do WebView transparente, controles Svelte por cima |
| Atualização | `tauri-plugin-updater` (minisign) | Atualizador próprio (3.4) |
| Moldura | TitleBar customizada | Edge-to-edge, áreas seguras, botão voltar do sistema |
| Navegação | Barra no topo | Barra inferior (Início, Buscar, Biblioteca, Perfil) |
| Torrent | tutio-stream | tutio-stream, cache no diretório de cache do app, com limite de disco |
| Importar | Nuvio (pasta local) e Stremio (login) | Só Stremio (login); a pasta do Nuvio não existe no Android |
| Backup | Salva na pasta Downloads | Seletor de arquivo do Android (Storage Access Framework) |

O vídeo segue **o mesmo desenho do desktop**: um backend nativo desenha o vídeo e a página Svelte do
player fica por cima, transparente. No Android o backend é um plugin Tauri em Kotlin com Media3 numa
`SurfaceView` atrás do WebView, na mesma Activity. A página do player chama o mesmo conjunto de comandos
(carregar, tocar, pausar, buscar, trocar faixa de áudio/legenda, velocidade) e recebe os mesmos eventos
(posição, duração, buffer, fim, erro) que recebe do libmpv. Assim a troca automática de fonte (a função
principal do Tutio), o próximo episódio, as legendas dos addons e o salvamento do progresso, que hoje
vivem em `apps/desktop/src/routes/player/+page.svelte`, funcionam no Android sem reescrever. Esses
comandos e eventos viram uma interface comum na UI, com uma implementação por plataforma.

**Primeiro passo de risco:** um protótipo descartável prova o WebView transparente sobre a `SurfaceView`
num aparelho real (vídeo fluido, controles por cima, sem tela preta). Se falhar, o plano B é uma Activity
de player separada, e aí as regras do player precisam sair do Svelte para o Rust. Isso aumenta a etapa 4
e encosta no player do Windows, com testes antes.

**Formatos:** o Media3 usa os decodificadores do aparelho. MKV, H.264, HEVC (na maioria dos celulares
recentes), AAC, Opus, legendas SRT/VTT, PGS e ASS básico tocam. Para o áudio comum em arquivos de torrent
(AC3/EAC3, DTS, TrueHD), o APK inclui o decodificador ffmpeg de áudio do Media3, compilado só para arm64
(LGPL, compatível com a GPL do Tutio). Legendas ASS muito estilizadas aparecem simplificadas. É uma
limitação aceita.

Gestos (na camada Svelte): toque mostra/esconde controles, toque duplo nas laterais pula ±10 s, deslizar
vertical na esquerda/direita ajusta brilho/volume. A tela gira para paisagem ao tocar e volta ao sair.

### 3.3 Sincronização

Nada novo no servidor. O Android usa o mesmo `tutio-core`, as mesmas tabelas e políticas RLS do Supabase
(`supabase/migrations/20261206000000_tutio_sync.sql`): perfis, biblioteca, progresso, assistidos, addons
e configurações. Local-first com última-escrita-vence. Links de stream continuam sem sair do aparelho.

Gatilhos de sync no Android: ao abrir, ao voltar para o app, ao sair do player, a cada poucos minutos
com o app aberto. Nada em segundo plano com o app fechado (economia de bateria, sem serviço extra).

Só as configurações `account.*` sobem (já é assim no `sync.rs`). As que só fazem sentido num aparelho
(qualidade preferida no celular, limite do cache) ficam locais.

### 3.4 Distribuição e atualização automática (grátis)

- **Onde baixar:** APK assinado `Tutio_<versão>_arm64.apk` no release do GitHub, botão no tutio.online
  (worker do site aponta para o último release), compatível com o Obtainium sem configuração extra.
- **Arquivo de atualização:** cada release publica `latest-android.json` com versão, `versionCode`,
  URL do APK, SHA-256 e notas.
- **No app:** ao abrir e no máximo a cada 24 h, lê `latest-android.json` (primeiro em tutio.online quando o
  domínio existir, depois no GitHub). Se houver versão maior, mostra o aviso no mesmo estilo do
  `UpdateDialog` do desktop. "Atualizar" baixa o APK para o cache, confere o SHA-256 e abre o instalador
  do Android. Na primeira vez o Android pede para permitir "instalar apps desconhecidos" para o Tutio;
  o app explica isso numa tela própria antes de mandar para o ajuste do sistema. No Android 8+ a
  permissão é só para o Tutio. No Android 7 é a opção geral "Fontes desconhecidas", e o texto da tela
  muda conforme a versão.
- O Android não permite atualização silenciosa fora de loja: o usuário sempre confirma no instalador.
- **Site:** o Worker do tutio.online hoje só serve o feed do Windows (`/latest.json`, `/download`). Ganha
  `/latest-android.json` e `/download/android`.
- **Assinatura:** um keystore próprio do Tutio, gerado uma vez, guardado fora do repo, com backup,
  e lido pelo CI de secrets. Perder o keystore obriga todo mundo a desinstalar e reinstalar, então ele
  recebe o mesmo cuidado da chave minisign do desktop. Criar os secrets no GitHub precisa da aprovação
  do Felipe.
- **Versão:** continua `1.<build>.<year>` via `scripts/set-version.mjs`. O `versionCode` do Android é
  definido explicitamente como o `<build>` (minutos desde 2025-01-01). O cálculo automático do Tauri
  (`major*1000000 + minor*1000 + patch`) estouraria o limite do Android (2.100.000.000) por volta de 2028.

### 3.5 Visual

Mesmo estilo Netflix/Apple TV do desktop, pensado para o polegar:
- Home: hero vertical com a arte do título e gradiente, logo do título, botões Assistir e Minha lista;
  depois "Continuar assistindo" em cards paisagem e fileiras de pôsteres com rolagem horizontal.
- Detalhes: arte no topo, temporadas em abas, episódios em lista com miniatura e progresso.
- Perfis: mesma tela de escolha com os 42 avatares do Felipe.
- Tema escuro, cor vinda da arte, Outfit como fonte, animações curtas (150–250 ms) e com respeito a
  "reduzir movimento".
- Ícone adaptativo do Android a partir da marca, splash com o símbolo.

## 4. Custos

Tudo grátis: GitHub Releases e Actions para builds públicos, Supabase Free já em uso, Worker do site já em uso.

**Risco conhecido:** desde 30/09/2026 o Google exige verificação de desenvolvedor no Brasil para apps em
aparelhos certificados. As fontes divergem sobre se isso já bloqueia o APK baixado direto. Decisão:
começar sem conta. Se a instalação for bloqueada, a conta gratuita de distribuição limitada (até 20
aparelhos) resolve os testes, e a conta completa (US$ 25, uma vez, com documento, sem publicar na Play
Store) resolve o público. Essa decisão de gasto é do Felipe.

> Correção (17/12/2026, FAQ oficial): a exigência de 30/09/2026 vale só para lojas parceiras; APK
> baixado direto ainda não é afetado. No rollout global de 2027, instalar ou *atualizar* um app não
> registrado falha sem o "fluxo avançado" ou ADB. A conta limitada cobre 50 aparelhos. Pendência em
> `docs/releasing.md`.

## 5. Ambiente de build

Na máquina falta Android SDK (cmdline-tools, platform, build-tools), NDK e um JDK compatível com o Gradle
(o JDK 27 do sistema é novo demais). Entram como ferramentas portáteis em `C:\Tools` (`toolbox.json` +
`scripts\install-tools.ps1`, depois `rebuild-bin.ps1`), com `env.ps1` definindo `ANDROID_HOME`,
`NDK_HOME` e `JAVA_HOME` para o build. Alvo Rust: `aarch64-linux-android`.

CI: novo job `android` no `release.yml` (runner Linux, Java 21, SDK/NDK), que gera o APK assinado e
publica APK + `latest-android.json` no mesmo release do Windows. O `ci.yml` ganha um build Android sem
assinatura para pegar quebra cedo.

## 6. Ordem de entrega

1. Renomear `apps/desktop` → `apps/tutio`, sem mudar comportamento do Windows.
2. Ferramentas Android em `C:\Tools`, `tauri android init`, app abrindo no emulador e num aparelho real.
3. Separar o que é desktop/Android no Rust e na UI. Navegação inferior, áreas seguras, botão voltar.
4. Protótipo do vídeo sob WebView transparente; depois o plugin Media3 (com ffmpeg de áudio) atrás da
   interface comum do player. Troca automática de fonte, próximo episódio e progresso funcionando.
5. Torrent no Android (tutio-stream), com cache limitado.
6. Atualizador próprio + keystore + job de release.
7. Medir as metas da seção 1 num aparelho real e ajustar.
8. Rotas Android no Worker do tutio.online, botão de download e README.

## 7. Depois (TVs e lojas), sem compromisso agora

- **Google TV / Android TV:** o mesmo APK com layout de TV, navegação por controle (foco visível) e
  entrada no launcher Leanback. É o próximo passo natural.
- **Samsung Tizen e LG webOS:** são apps web. A UI Svelte serve de base, mas o núcleo Rust não roda lá
  como está. Opções a avaliar na época: compilar o núcleo para WebAssembly, ou uma versão TypeScript
  enxuta só com addons + sync.
- **Play Store:** quando fizer sentido, o mesmo app com AAB; exige a conta de US$ 25 e as políticas da loja.

## 8. Decisões tomadas por mim (revisáveis)

- Stack A (Tauri 2 Android no mesmo app).
- Renomear `apps/desktop` para `apps/tutio`.
- Vídeo Media3 sob o WebView transparente, reaproveitando a página do player em Svelte (plano B: Activity separada).
- Decodificador ffmpeg de áudio no APK (+ ~3–5 MB) para AC3/EAC3/DTS/TrueHD; meta do APK sobe para 25 MB.
- Identificador `app.tutio.android`; o do Windows fica `app.tutio.desktop`.
- Import do Nuvio fora do Android; backup pelo seletor de arquivos.
- Só arm64. Aparelhos 32-bit antigos ficam de fora (minoria; dá para somar depois).
- Navegação inferior no celular.
- Sync só com o app aberto, sem serviço em segundo plano.
- `versionCode` = `<build>` da versão.
- Começar sem conta de desenvolvedor do Google.

## 9. Deixado para quem implementar

Estrutura exata do plugin Kotlin, nomes dos comandos, formato interno das mensagens player↔núcleo,
limite padrão do cache de torrent, intervalo exato do sync periódico, detalhes das animações.

## Atualização (14/12/2026): monorepo separado por plataforma

A pedido do Felipe, para trabalhar em bugs de cada plataforma separadamente e facilitar
contribuições externas, `apps/tutio` virou:

- `packages/ui`: a interface Svelte (`@tutio/ui`), a mesma em todo app.
- `crates/tutio-shell`: comandos Tauri, estado, sync e o trait `Player`; cada app chama
  `tutio_shell::run(..., Platform { new_player, commands, handler, on_start })`.
- `apps/desktop` (`tutio-desktop`, `app.tutio.desktop`): libmpv e atualizador assinado.
- `apps/android` (`tutio-android`, `app.tutio.android`): plugin Kotlin com Media3,
  `translate.rs` (testado em qualquer máquina), barras do sistema (`device_insets`).
- `apps/tv`: só o README com o plano.
- Ícones em `assets/app-icons`; workspace pnpm na raiz; CI com um job por área (só roda o que mudou);
  `CONTRIBUTING.md`/`.pt-BR.md`, README por app, plataforma nos formulários de issue, template de PR.

O spike do player passou no emulador: vídeo sob o WebView transparente, eventos via
`evaluateJavascript` (não `addPluginListener`), plugin dentro do próprio app (não um crate em `plugins/`).

## Medições (14/12/2026, build de release no emulador)

Emulador Pixel 7 / Android 16 x86_64 no PC de desenvolvimento. Não é um celular intermediário real:
abertura e RAM precisam ser medidas de novo num aparelho (ver "Pendente").

| Meta | Medido | Situação |
|---|---|---|
| APK arm64 ≤ 25 MB | **20,2 MB** (`Tutio_<versão>_arm64.apk`, assinado, R8 ligado; x86_64: 22,7 MB) | ✅ |
| RAM na home ≤ 150 MB (app + WebView) | app 130–135 MB PSS + renderizador do WebView ~107 MB PSS ≈ **240 MB** | ❌ no emulador (GPU emulada por software infla o processo do app, onde roda a composição do WebView) |
| Abertura a frio ≤ 1,5 s até a home interativa | Activity na tela em **0,3 s** (`am start -W`, splash escuro com o símbolo); home com pôsteres em ~2 s | ⚠️ medir num aparelho |
| Primeiro frame de stream HTTP ≤ 2 s | stream http do add-on de teste começou na hora no release | ✅ (rede local) |

Verificado no release: instalação limpa, splash escuro, home, busca, instalar add-on por URL, tocar
stream http (Media3 com R8), torrent (no debug), atualização por cima com o instalador do Android.

**Pendente (depende de um celular real):** repetir RAM e abertura num intermediário. Se a RAM passar
de 150 MB lá também, os primeiros alvos são o tamanho das imagens do destaque e das fileiras (o
WebView guarda as imagens decodificadas) e descarregar fileiras fora da tela.

Para medir: celular com depuração USB ligado ao PC e `scripts/android-measure.ps1` (abertura a frio
média de 3 execuções e RAM da home = app + renderizador do WebView, comparadas com as metas).

Pista já levantada (15/12): os fundos do Cinemeta (`images.metahub.space/background/medium/…`)
são 1920×1080, ~8 MB cada depois de decodificados, e são usados também nos cartões de "Continuar
assistindo", que têm ~250 px de largura no celular. O tamanho `small` é 480×270. Trocar para
`small` nesses cartões (só no celular) é o primeiro corte se a medição no aparelho passar da meta.
