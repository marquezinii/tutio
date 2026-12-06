<p align="center">
  <img src="assets/brand/tutio-logo-horizontal-bold.webp" alt="Tutio" width="420" />
</p>

<p align="center">
  <b>Media center leve, rápido e estável, compatível com addons do Stremio.</b><br/>
  <a href="README.md">Read in English</a>
</p>

---

> **Status: desenvolvimento inicial (M0).** Windows primeiro, suporte oficial a Linux planejado.

## Por que o Tutio

O app desktop do Stremio carrega um Chromium embutido, um shell Qt e um servidor Node.js
separado. O Nuvio Desktop roda na JVM. O Tutio é um único processo nativo:

- **Shell:** Tauri 2 (usa o WebView2 do sistema, sem navegador embutido)
- **Núcleo:** Rust (protocolo de addons, agregação, armazenamento local)
- **Player:** libmpv renderizado nativamente sob a interface transparente (toca qualquer codec)
- **Torrent:** librqbit no mesmo processo, só em localhost e com token por sessão
- **Interface:** Svelte 5, animações na GPU e carregamento sob demanda

Metas: instalador ≤ 45 MB, ≤ 150 MB de RAM em repouso, abertura ≤ 1 s, rolagem a 60 fps.

## Funcionalidades

- Protocolo de addons do Stremio v3: catálogos, metadados, streams e legendas. Qualquer addon pode ser instalado pela URL
- Consultas paralelas com timeout por addon, então um addon quebrado nunca trava a interface
- Streams HTTP e torrent (info hash + índice de arquivo, ou magnet), com seek
- Continuar assistindo, biblioteca, marcar como visto e retomada de posição (SQLite local, funciona offline)
- Perfis ("Quem está assistindo?"), cada um com biblioteca, progresso e vistos próprios
- Importação em um clique do **Nuvio** (lê os dados locais, sem login) e do **Stremio** (addons e biblioteca da conta)
- Addons podem ser desativados e reordenados; fileiras da tela inicial podem ser ocultadas
- Preferências do player: idiomas de áudio e legenda, tamanho da legenda, decodificação por hardware
- Exportar e restaurar todos os dados (backup em JSON): seus dados são portáveis
- Até 8 perfis com avatares ilustrados inclusos
- English, Português (Brasil), Español, Français e Deutsch; segue o idioma do sistema
- Atualizações automáticas assinadas ("Atualizar automaticamente", ligado por padrão)
- Player pensado para teclado: faixas de áudio e legenda, tela cheia, volume

O Tutio vem **só com metadados** (Cinemeta). Ele não hospeda, indexa nem distribui conteúdo,
e você é responsável pelos addons que instala.

## Compilando

```bash
cd apps/desktop
pnpm install
pwsh ../../scripts/fetch-libmpv.ps1   # Windows: baixa o libmpv LGPL fixado
pnpm tauri dev
```

Builds de release (`pnpm tauri build`) também assinam os artefatos do atualizador, então
precisam da chave privada no ambiente: `TAURI_SIGNING_PRIVATE_KEY` (caminho ou conteúdo). O CI
lê do secret de mesmo nome no repositório; a chave pública fica no `tauri.conf.json`.

## Licença

[GPL-3.0-or-later](LICENSE).
