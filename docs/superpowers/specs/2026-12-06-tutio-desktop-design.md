# Tutio Desktop: documento de design

Data: 2026-12-06 · Status: aprovado para começar ("pode começar") · Alvo inicial: Windows 10/11 x64

## 1. Intenção

O Tutio é um media center open source compatível com o ecossistema de addons do Stremio. A proposta é ser
**mais leve, mais fluido e mais estável** que o Stremio e o Nuvio. Ele nasce no Windows, com suporte oficial
a Linux depois.

Restrição de negócio: **custo fixo zero** (não pode dar prejuízo). A receita vem de apoiadores voluntários,
sem bloquear nenhuma funcionalidade essencial atrás de pagamento.

### Por que existe (o problema dos concorrentes)

| App | Stack | Problema observado |
|---|---|---|
| Stremio (shell) | Qt5 + QtWebEngine (Chromium embutido) + servidor Node separado | Três runtimes ao mesmo tempo: instalador grande, RAM alta, bugs de integração entre processos |
| Nuvio Desktop | Kotlin (Compose/JVM) | JVM pesada na abertura e na RAM, ainda em alpha |

### Metas mensuráveis (critério de "melhor")

| Métrica | Meta |
|---|---|
| Instalador (Windows) | ≤ 45 MB (o libmpv sozinho ocupa ~30 MB) |
| RAM em repouso na home | ≤ 150 MB (somando os processos do WebView2) |
| Abertura a frio até a home interativa | ≤ 1,0 s em SSD |
| Rolagem de catálogos | 60 fps estáveis, com imagens lazy e virtualização |
| Tempo até o primeiro frame (stream HTTP) | ≤ 2 s em rede boa |
| Crash rate | < 0,5% das sessões (medido via opt-in) |

### Não-objetivos (agora)
- App mobile ou TV. A arquitetura não pode impedir esse caminho, mas ele não entra no escopo atual.
- Hospedar conteúdo ou manter um catálogo próprio de streams.
- Contas e sync na v1. A v1 é 100% local.

### Anti-objetivos (seria fracasso mesmo "funcionando")
- Ficar tão pesado quanto o Stremio: Chromium embutido, Node e JVM ficam proibidos no app.
- Ter um custo mensal recorrente para manter o app no ar.
- Vir com addons de pirataria instalados de fábrica. Isso arrisca DMCA e derrubada do repositório.
- Bloquear funcionalidade essencial atrás de pagamento.

## 2. Abordagens consideradas

| | Stack | Prós | Contras | Decisão |
|---|---|---|---|---|
| **A** | **Rust + Tauri 2 + Svelte 5 (TS) + libmpv** | Usa o WebView2 que já vem no Windows (sem Chromium embutido). Núcleo em Rust estável e rápido. UI web permite visual polido com iteração rápida. libmpv toca qualquer codec. Ecossistema Rust tem librqbit para torrent. Updater e GitHub Releases nativos. Linux oficial | Embutir o mpv exige janela transparente com o WebView por cima (abordagem já comprovada pelo `tauri-plugin-libmpv`). Os processos do WebView2 somam RAM | **Escolhida** |
| B | Flutter + media_kit | Vídeo como textura nativa, ótimo caminho para Android TV | Dart isolado do ecossistema Rust (torrent, addons). Binário maior. UI de desktop menos nativa | Reserva |
| C | Qt/QML + C++ | Integração com mpv madura (é o que o Stremio usa) | Produtividade e estabilidade do C++ para um dev solo. Deploy do Qt pesado (60–100 MB) | Descartada |
| D | Kotlin Compose (como o Nuvio) | Multiplataforma | JVM: exatamente o peso que queremos evitar | Descartada |

**Por que A:** é a única opção que junta instalador pequeno, núcleo em linguagem segura (menos bugs), UI fácil de deixar
bonita e fluida, e reaproveitamento direto do ecossistema Rust: o `stremio-core` é MIT e serve de referência
para o protocolo, e o `librqbit` cobre o torrent.

## 3. Arquitetura

```
┌──────────────────────── Janela Tauri (transparente) ────────────────────────┐
│  WebView2 · UI Svelte 5 (home, busca, detalhes, player overlay, settings)   │
│        ▲ invoke()/events (IPC tipado)                                       │
├────────┴────────────────────────────────────────────────────────────────────┤
│  tutio-desktop (Rust, processo único)                                       │
│   ├─ tutio-core    → protocolo de addons, agregação, biblioteca/progresso   │
│   │                  (SQLite local, rusqlite bundled)                        │
│   ├─ tutio-stream  → motor de torrent (librqbit) + servidor HTTP local      │
│   │                  127.0.0.1:<porta aleatória>/<token>/…                  │
│   └─ tutio-player  → libmpv carregado em runtime (libloading),              │
│                      renderiza no HWND da janela, abaixo do WebView         │
└─────────────────────────────────────────────────────────────────────────────┘
```

- **Processo único.** O servidor de streaming roda dentro do processo, não como um Node separado igual ao Stremio.
  Menos IPC, menos coisa para quebrar.
- **libmpv dinâmico.** Usamos o `libmpv-2.dll` (build LGPL) carregado via `libloading`, sem link em tempo de compilação.
  O app compila em qualquer máquina, e se a DLL faltar ele mostra um erro amigável em vez de crashar.
- **Player.** O mpv desenha no HWND da janela principal (`wid`). O WebView fica por cima com fundo transparente
  durante a reprodução e mostra os controles como HTML. Na navegação, o fundo é opaco.

### 3.1 Protocolo de addons (compatível com Stremio v3)
- `GET {base}/manifest.json`
- `GET {base}/catalog/{type}/{id}[/{extra}].json`
- `GET {base}/meta/{type}/{id}.json`
- `GET {base}/stream/{type}/{id}.json`
- `GET {base}/subtitles/{type}/{id}[/{extra}].json`

Os `extra` seguem o formato `chave=valor&…`, URL-encoded (por exemplo `search=…`, `skip=…`, `genre=…`).
O núcleo consulta os addons em paralelo, com timeout por addon (8 s), e um addon lento ou quebrado nunca
bloqueia a UI. Os resultados chegam de forma incremental.

**Addons padrão:** só metadados (Cinemeta, `https://v3-cinemeta.strem.io/manifest.json`). Addons de stream
o usuário instala colando a URL do manifest. A documentação não lista nem recomenda fontes de pirataria.

### 3.2 Torrent (tutio-stream)
- Motor: `librqbit` (Apache-2.0).
- Aceita streams com `infoHash` + `fileIdx` (formato Stremio) e links magnet.
- Download sequencial com prioridade nas peças perto da posição de leitura, e suporte a HTTP Range para o seek do mpv.
- Servidor só em `127.0.0.1`, numa porta aleatória, com token aleatório no path. Isso impede que páginas web
  ou outros processos usem o servidor (proteção contra DNS rebinding e CSRF).
- Cache em disco com limite configurável (padrão 4 GB, LRU) e limpeza ao fechar o app.
- Upload configurável (padrão ligado, limitado), e o torrent para quando o player fecha.

### 3.3 Dados locais
SQLite em `%APPDATA%/app.tutio.desktop/tutio.db`, com as tabelas `addons` (manifests instalados, ordem),
`library` (itens salvos), `progress` (posição/duração por vídeo, para o "continuar assistindo") e `settings`.
O progresso é gravado com debounce (a cada 10 s e ao pausar ou fechar), nunca a cada frame.

### 3.4 UI
- Svelte 5 (runes) + Vite + TypeScript, sem framework de componentes pesado.
- Grades virtualizadas, imagens com `loading="lazy"` e `decoding="async"`, e animações só com
  `transform`/`opacity` (compositor da GPU). Transições de página via View Transitions API.
- Identidade visual vem do branding oficial em `assets/brand/`:
  - `--ink` `#0D1019` (fundo)
  - `--slate` `#848B9D` (secundário)
  - `--snow` `#F5F5F5` (texto e destaque)
  - Tema escuro por padrão.
- Controle total por teclado. Suporte a gamepad e controle remoto fica para depois.

## 4. Custos (meta: R$ 0/mês)

| Item | Solução | Custo |
|---|---|---|
| Código, issues, CI | GitHub (repo público, Actions grátis para públicos) | 0 |
| Distribuição e auto-update | GitHub Releases + `latest.json` do updater do Tauri (assinado com minisign) | 0 |
| Assinatura de código Windows | SignPath Foundation (grátis para OSS; pedir após as primeiras releases). Até lá o instalador sai sem assinatura e o SmartScreen avisa | 0 |
| Site | GitHub Pages ou Cloudflare Pages | 0 |
| Domínio | opcional | ~R$ 60/ano |
| Sync (fase 2) | Local-first. Backend opcional em Cloudflare Workers + D1 (free tier) **ou** self-host via Docker Compose na VPS existente | 0 |
| Doações | GitHub Sponsors (0% de taxa para contas pessoais) + Ko-fi | — |

### Monetização (programa de apoiadores)
Grátis para sempre: reprodução, addons, torrent, perfis, sync e self-host. O apoiador ganha só extras
cosméticos ou de comunidade: temas exclusivos, badge, estatísticas avançadas, votação no roadmap e
personalização avançada. A validação do apoiador fica para a fase do sync, porque precisa de conta.

## 5. Licença e jurídico
- **GPL-3.0-or-later.** Compatível com o mpv LGPL, com o librqbit (Apache-2.0) e com o uso do `stremio-core`
  (MIT) como referência. Também garante que forks continuem abertos.
- O Tutio não hospeda, indexa nem distribui conteúdo. Um aviso no README e no app deixa claro que o usuário
  responde pelos addons que instala.

## 6. Roadmap

| Marco | Entrega |
|---|---|
| **M0** (hoje) | Repo público, workspace Rust, núcleo de addons com testes, app Tauri com home de catálogos, CI e release |
| M1 Navegação | Home com fileiras por catálogo, detalhes (episódios), busca, gerenciador de addons |
| M2 Player | tutio-player com mpv embutido, controles HTML, legendas (addons + embutidas), áudio, velocidade |
| M3 Torrent | tutio-stream integrado: seleção automática de arquivo, buffer, estatísticas |
| M4 Biblioteca | Continuar assistindo, salvos, marcar visto, próximo episódio automático |
| M5 Release | Instalador NSIS, auto-update, assinatura SignPath, crash reports opt-in |
| M6 Sync | Contas opcionais, delta sync, resolução de conflitos (last-writer-wins por campo), self-host |
| M7 Linux | AppImage/.deb/Flatpak. O mpv embute via `wid` no X11; o Wayland exige a render API do mpv (risco conhecido) |

## 7. Decisões tomadas por mim (revisáveis)
- Owner do repositório: conta pessoal `marquezinii` → `github.com/marquezinii/tutio`.
- Svelte 5 em vez de SolidJS/React: performance parecida com o Solid e código mais legível para quem quiser contribuir.
- Tipos do protocolo implementados no próprio Tutio (enxutos), sem depender do `stremio-core`, que é acoplado
  ao runtime dele. O `stremio-core` fica como referência.
- Identificador do app: `app.tutio.desktop`.
- O README principal fica em inglês para ter alcance open source, com versão em pt-BR.

## 8. Deixado para quem implementar
- O layout fino de cada tela, seguindo o branding.
- A estratégia exata de prioridade de peças do torrent, ajustada a partir de medições.
- A escolha da lib de virtualização (ou uma implementação própria).
