<p align="center">
  <img src="assets/brand/tutio-logo-horizontal-bold.webp" alt="Tutio" width="380" />
</p>

<h3 align="center">Seus addons, simples como a Netflix.</h3>

<p align="center">
  Um media center leve e rápido para Windows e para o navegador, compatível com addons do Stremio.<br/>
  Aperte <b>Assistir</b> e o Tutio encontra uma fonte que funciona. Sem lista de servidores, sem adivinhação.
</p>

<p align="center">
  <a href="https://github.com/marquezinii/tutio/releases/latest"><img alt="Última versão" src="https://img.shields.io/github/v/release/marquezinii/tutio?label=baixar&color=7c5cff&style=for-the-badge"></a>
  <a href="https://github.com/marquezinii/tutio/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/marquezinii/tutio/total?color=2b2f3e&style=for-the-badge"></a>
  <a href="LICENSE"><img alt="Licença GPL-3.0" src="https://img.shields.io/badge/licen%C3%A7a-GPL--3.0-2b2f3e?style=for-the-badge"></a>
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-2b2f3e?style=for-the-badge&logo=windows">
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Português (Brasil)</b>
</p>

<p align="center">
  <img src="docs/screenshots/home.webp" alt="Tela inicial do Tutio" width="900" />
</p>

> **Beta.** O Tutio já serve para o dia a dia e continua evoluindo rápido: alguma coisa ainda pode
> falhar de vez em quando. Relatos de bugs são muito bem-vindos em [Issues](https://github.com/marquezinii/tutio/issues).

## Baixar

1. Baixe o **`Tutio_<versão>_x64-setup.exe`** na [última versão](https://github.com/marquezinii/tutio/releases/latest).
2. Execute. Não precisa de administrador; instala para o seu usuário em poucos segundos.
3. O Windows pode mostrar "O Windows protegeu o computador" porque o instalador é novo e ainda
   não tem certificado pago de assinatura de código. Clique em **Mais informações → Executar assim mesmo**.

Depois disso o Tutio se atualiza sozinho (Ajustes → Atualizações). Windows 10 e 11, 64 bits.

**No navegador**, no computador e no celular, sem instalar nada:
[app.tutio.online](https://app.tutio.online/). Toca links diretos nos formatos que o navegador entende;
torrents e alguns formatos (HEVC, DTS) precisam do app. Dali também dá para instalar, e ele abre sem
internet.

**Celulares Android** (Android 7 ou mais novo, ARM 64 bits): **o app está em pausa.** Ele continua
funcionando e dá para [baixar](https://tutio.online/download/android), mas por enquanto não recebe
novidades, só a correção de algo grave. O Tutio não está na Play Store, então na primeira vez o Android
pede para você permitir instalações pelo navegador.

## Por que o Tutio

**Ele simplesmente toca.** As pessoas instalam vários addons; uns têm o filme, outros não, uns
estão lentos, outros quebrados hoje. O modo automático do Tutio consulta todos ao mesmo tempo,
dá nota a cada fonte, começa pela melhor e, se ele falhar ou demorar demais, pula para o próximo
sem você perceber. Ele aprende quais addons funcionam de verdade na *sua* internet. E você ainda
pode escolher na mão quando quiser.

**Configure uma vez para a família toda.** Uma pessoa instala os addons; todos os perfis e todos
os aparelhos conectados àquela conta recebem automaticamente. Os avós só escolhem o perfil e
apertam Assistir. A trava dos addons, ligada na página da sua conta em tutio.online, evita que alguém
bagunce sem querer.

<p align="center">
  <img src="docs/screenshots/profiles.webp" alt="Quem está assistindo? com perfis da família" width="640" />
</p>

**Volta exatamente de onde parou.** Pausou, fechou o app, acabou a luz: a posição é salva a cada
10 segundos, ao pausar e ao sair. Com a sincronização gratuita (opcional) ela vai junto para os seus
outros aparelhos: começa no PC e termina em outro lugar.

**Leve.** Um único processo nativo: sem navegador embutido, sem servidor Node, sem Java.
No Windows, instalador de uns 40 MB, cerca de 150 MB de RAM navegando, e a tela inicial aparece em
menos de um segundo. No celular, um app de 25 MB; a meta é 150 MB de memória na tela inicial.

<p align="center">
  <img src="docs/screenshots/detail.webp" alt="Página do título" width="440" />
  <img src="docs/screenshots/player.webp" alt="Player" width="440" />
</p>

## Recursos

| | |
|---|---|
| **Fontes automáticas** | Ordena as fontes pela qualidade que você prefere (até 1080p por padrão, 4K ou economia de dados), seeders, seu idioma e o histórico de cada addon; pula falhas sozinho |
| **Para você** | Sugestões a partir do que cada perfil assiste, com o motivo de cada uma ("Porque você terminou Dark"). Calculadas no seu aparelho; "Não tenho interesse" muda o resultado na hora |
| **Para hoje** | Quanto tempo você tem e do que está com vontade, em dois toques: três títulos que cabem, cada um com o motivo e a hora em que terminaria. Ou deixe o Tutio surpreender você |
| **Explorar** | Todo o catálogo dos seus addons (o Cinemeta traz o catálogo de filmes e séries do IMDb) por popularidade, ano de lançamento ou nota, com filtro de gênero, rolagem infinita e capas nítidas |
| **Modo manual** | Prefere escolher? Todas as fontes, agrupadas por addon, a um clique |
| **Perfis** | Até 8, cada um com biblioteca, progresso e marcações próprios; 42 avatares ilustrados prontos, pessoas de todos os jeitos |
| **Continuar assistindo** | Um clique retoma no segundo exato, mesmo se o app foi fechado no meio do filme |
| **Sincronização (opcional, grátis)** | Perfis, biblioteca, progresso, marcas de visto e addons entre aparelhos. Privada, por diferenças, funciona offline primeiro. A primeira tela oferece *Entrar*, *Criar conta* ou *Continuar sem conta* |
| **Addons da família** | Os addons são da conta; uma trava na página da conta (tutio.online/conta) os deixa com o perfil principal |
| **Importar** | Um clique a partir do **Nuvio** (lê os dados locais, sem login) e do **Stremio** (addons e biblioteca da conta) |
| **Player** | mpv por dentro: todos os codecs, 4K/HDR com decodificação por hardware, faixas de áudio e legenda, modos de som (vozes mais claras, volume equilibrado, noite), o elenco durante o filme, próximo episódio sozinho, atalhos de teclado, um painel técnico (I) |
| **Ajustes** | Idioma, tamanho, cor, estilo e posição da legenda com prévia ao vivo; volume inicial, tempo do pulo, tela cheia; filtros de fonte (tamanho máximo, torrents, palavras a evitar, sem gravações de cinema); tamanho das capas e animações |
| **Torrents** | Motor embutido no próprio app, com avanço e retrocesso; o vídeo só é servido ao seu PC. Como em qualquer app de torrent, assistir também compartilha partes dele com outras pessoas (no máximo 2 Mbit/s) |
| **Idiomas** | English, Português (Brasil), Español, Français, Deutsch; segue o idioma do sistema |
| **Atualizações** | Atualização automática assinada, ligada por padrão; ou atualize quando quiser |
| **Seus dados** | Exportação e restauração completas em JSON. Sem anúncios, sem rastreamento, sem telemetria |

## Como o modo automático decide

Para cada título, o Tutio consulta todos os seus addons ativos em paralelo e espera um pouco
pelos lentos (no máximo 12 segundos quando já há o que tocar; respostas atrasadas entram na tentativa seguinte). Cada
fonte recebe uma nota:

- **Imagem**: a resolução que você pediu ganha; gravações de cinema (CAM/TS) vão para o fim da fila.
- **Saúde**: fontes diretas começam rápido; torrents ganham pontos por seeders e perdem quando estão mortos ou gigantes.
- **Idioma**: versões dubladas no idioma em que você ouve (a preferência de áudio, senão o
  idioma do app) ganham bônus; as de áudio duplo, um bônus menor.
- **Histórico**: taxa de sucesso e tempo até a imagem de cada addon *neste aparelho*, com
  resultados antigos perdendo peso, para um addon consertado ter uma nova chance.

O player tenta a melhor fonte. Sem imagem a tempo ou erro de reprodução? Ele registra a falha,
guarda sua posição e passa para o próximo, alternando entre addons para que um addon quebrado
não gaste todas as tentativas.

O **Seamless Failover** faz o mesmo no meio do filme. Quando a fonte que toca começa a falhar, o Tutio
acha outra com o filme ainda rodando, mantém a última imagem na tela e continua do mesmo segundo.

O **Smart Buffer** evita que o filme pare. Quando a conexão falha, o Tutio carrega mais longe à frente e,
depois de uma parada, espera ter o bastante para não parar de novo em seguida.

O **Predictive Preloading** deixa o próximo episódio pronto antes de o atual acabar: acha a fonte, abre e começa
a carregar por trás do filme, quando ele já tem tudo de que precisa. Aí o próximo começa na hora.

O **Decoder AutoTune** acha o melhor jeito de tocar cada tipo de filme no seu computador. Se um perde quadros, ele
separa o que é lento, decodificar ou desenhar, troca o certo com o filme tocando e lembra disso. Quando nada no
aparelho dá conta, o modo automático segue com uma fonte mais leve.

O **Smart HDR** reconhece HDR10, HDR10+ e Dolby Vision pelo próprio arquivo, e se a sua tela mostra HDR de
verdade ou só aceita o sinal. Quando mostra, o Tutio pode ligar o HDR do Windows para o filme e desligar
depois; quando não, a imagem é adaptada, e o player diz por quê.

O **Frame Rate Matching** põe a tela na taxa de quadros do filme em tela cheia, quando ela aceita, e os
movimentos lentos de câmera ficam sem trancos. Fica desligado até você ligar em Ajustes (Windows).

O **Audio Normalizer** acaba com o sobe e desce do volume. No modo de som *Volume equilibrado*, as cenas de
ação descem e os sussurros sobem, para perto de uma conversa normal. Nada distorce, e a ação continua sendo a
parte mais alta. No navegador, funciona com as fontes que deixam a página mexer no som delas.

O **Playback Diagnostics** é para quando o filme trava e você quer saber por quê. Aperte I no player: codec,
tamanho, quem decodifica, quadros perdidos, conexão e quanto está carregado à frente, segundo a segundo. Um
botão copia tudo para um relato de problema, sem o endereço da sua fonte.

O **Source Health Engine** mostra de quem é a culpa. A página Addons diz como cada addon de fontes foi nos
últimos 30 dias: quantas vezes e em quanto tempo respondeu, o que deu errado e como as fontes dele
tocaram. O modo automático não espera por um que está fora do ar. Nada disso sai do seu aparelho.

## Roadmap

| Status | Etapa |
|:-:|---|
| ✅ | **Windows beta**: navegação, player, torrents, perfis, importação, sincronização, atualização automática, fontes automáticas |
| ⏸️ | **Celulares Android beta**: o mesmo app, vídeo com Media3, se atualiza sozinho sem loja. Em pausa desde 31 de dezembro de 2026; enquanto isso, o celular usa a versão do navegador |
| ✅ | **No navegador**: [app.tutio.online](https://app.tutio.online/), dá para instalar e abre sem internet |
| 🔜 | **Linux** (AppImage/.deb/Flatpak), o mesmo app com os mesmos recursos |
| 📺 | **TVs**: Android TV e Google TV (incluindo o Chromecast com Google TV), depois Samsung (Tizen) e LG (webOS). Interface pensada para controle remoto |
| 👪 | **Compartilhamento familiar entre contas**: parentes com conta própria herdam os seus addons |
| 🎨 | Temas e selos para apoiadores (só cosméticos; nada é pago) |

O núcleo (`crates/tutio-core`) é Rust puro, sem código de interface, feito para que os apps de
TV e celular compartilhem o protocolo de addons, a escolha de fontes, o armazenamento e a sincronização.

## Sobre o conteúdo

O Tutio é um player. Ele vem **só com metadados** (o catálogo público Cinemeta: títulos,
capas, sinopses; e o addon OpenSubtitles, de legendas) e **não hospeda, indexa, aponta para nem distribui nenhum vídeo**. O que você
assiste vem de addons que **você** escolhe instalar; a responsabilidade por eles, e por
respeitar as leis do seu país, é sua. O Tutio não fornece, recomenda nem apoia nenhum addon
que dê acesso a conteúdo que você não tem direito de assistir. As capturas de tela deste README
usam filmes abertos da Blender Foundation (CC-BY).

## Privacidade

- Tudo fica salvo primeiro no seu computador (SQLite na sua pasta de usuário) e funciona offline.
- A sincronização é opcional. Só viajam perfis, biblioteca, listas, progresso, marcas de visto, tempo
  assistido, os endereços dos addons, o que cada perfil escolheu para si (idioma, áudio, legendas,
  próximo episódio, pular aberturas) e as configurações da conta (o perfil principal, a trava); as
  fontes, as buscas, a qualidade do vídeo, o som e a aparência nunca vão para a conta. Cada linha é protegida por segurança por usuário (RLS).
- Os endereços dos addons viajam como são. Alguns addons põem uma chave pessoal no endereço (uma
  chave de debrid, por exemplo): com a sincronização ligada, essa chave fica guardada na sua conta
  na nuvem, que só a sua conta acessa. No aparelho, a lista de addons e a sessão ficam no banco local do Tutio
  sem criptografia extra; levar isso para o cofre do sistema está nos planos.
- Apague sua conta na nuvem na página dela (tutio.online/conta) quando quiser; isso apaga tudo que estava guardado nela.
- O app não tem analytics, anúncios nem rastreadores de terceiros. A verificação de atualização é
  contada por dia e por plataforma, e só isso (sem IP, sem aparelho). Nomes, capas e trailers no
  seu idioma, o elenco e a saga de um filme vêm do TMDB, que recebe o código do título e o idioma (e, como qualquer site, o
  pedido do seu aparelho); dá para desligar. O gosto de cada perfil, para as sugestões do Descobrir,
  é calculado no aparelho e nunca é enviado: o TMDB recebe os códigos de alguns títulos de que ele
  gostou, gêneros e pessoas para procurar e, em Para hoje, uma duração máxima, com a mesma opção.
  (O site, tutio.online, conta visitas com o Cloudflare Web Analytics, que não usa cookies.)

## Compilar o código

Requisitos: Rust, Node e pnpm nas versões de `rust-toolchain.toml`, `.node-version` e
`package.json` e, no Windows, o 7-Zip e o
[WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (já vem no Windows 11).

```bash
pnpm install
pwsh scripts/fetch-libmpv.ps1   # Windows: baixa a libmpv (LGPL) fixada
pnpm dev                        # app de computador
pnpm android:dev                # Android (precisa do SDK, NDK e JDK 21, veja apps/android)
pnpm ui:dev                     # só a interface, no navegador (com ?mobile vira o layout de celular)
```

Quer ajudar? O [CONTRIBUTING.pt-BR.md](CONTRIBUTING.pt-BR.md) mostra onde mora cada tipo de mudança.

Os crates do núcleo compilam e testam em qualquer sistema:

```bash
cargo test -p tutio-core -p tutio-stream -p tutio-player
```

<details>
<summary>Organização do repositório</summary>

```
apps/desktop          app para Windows: vídeo com libmpv, atualização assinada, instalador
apps/android          celulares Android: vídeo com Media3 (Kotlin), tela de ponta a ponta
apps/tv               TVs (planejado)
packages/ui           a interface (Svelte 5), a mesma em todos os apps
crates/tutio-shell    comandos Tauri, estado e sincronização que todo app compartilha
crates/tutio-core     protocolo de addons, agregação, ranking de fontes, banco SQLite, sync
crates/tutio-stream   motor de torrent + servidor HTTP local (librqbit)
crates/tutio-player   ligação com a libmpv (carregada em tempo de execução)
supabase/             sincronização opcional: esquema com RLS, função de cadastro
site/                 tutio.online (Cloudflare Worker); site/app: a página da conta em app.tutio.online
assets/               marca e ícones do app
scripts/              ajudantes de lançamento (versão, libmpv, arte do instalador)
```
</details>

<details>
<summary>Versões e lançamentos</summary>

As versões têm o formato `1.1014854.2026`: `1` é a geração, o número do meio é o build (minutos
desde 2025, então sempre cresce e o atualizador sabe qual é a mais nova) e o final é o ano.

O trabalho acontece na branch `dev`; o merge na `main` publica uma versão sozinho, só dos apps
que mudaram (o Android, em pausa, só quando alguém pede). Etiquetas no pull request
(`release:desktop`, `release:android`, `sem-release`) mudam isso. Ninguém cria tag nem grava versão à mão: veja
[docs/releasing.md](docs/releasing.md).
</details>

<details>
<summary>Sincronização no seu próprio servidor</summary>

A sincronização roda em qualquer projeto Supabase, inclusive o gratuito. A partir de uma cópia
deste repositório:

```sh
pnpm supabase link --project-ref <ref>
pnpm supabase db push --remote   # sem --remote, mudaria um banco local
pnpm supabase functions deploy tutio-signup --no-verify-jwt
pnpm supabase config push   # desliga o cadastro direto: contas passam pela função com limite
```

Depois, nos ajustes de Auth do projeto, configure um servidor SMTP seu e aumente o limite de
e-mails por hora (o `config push` deixa em 2). Criar uma conta manda um código por e-mail, e o envio
que já vem no Supabase só alcança a equipe do próprio projeto.

No Tutio, abra Ajustes → Conta e sincronização → "Usar meu próprio servidor" e cole a URL e a chave
pública. Para conferir tudo, crie uma conta no app e entre nela em um segundo aparelho.
</details>

## Contribuir

Issues e pull requests são bem-vindos, principalmente bugs com passo a passo, traduções e testes
no Linux. Por favor, não abra issues pedindo ou compartilhando addons de conteúdo pirata.

## Licença

[GPL-3.0-or-later](LICENSE). A libmpv é usada sob LGPL; a librqbit sob Apache-2.0.
O Tutio não tem relação com Stremio, Nuvio, Netflix ou Apple.
