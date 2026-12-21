# Lote C: Trakt, SIMKL e Discord

Data: 2026-12-20. Rodada: `plans/2026-12-20-rodada-funcionalidades.md`, itens 13 a 15.
Requisitos: F-12 (Trakt: histórico e progresso) e F-13 (importar o progresso do Trakt ao ligar).
SIMKL e o Discord entraram a pedido do Felipe na mesma rodada.

## 1. O que a pessoa vê

- **Configurações › Conectar serviços** (seção nova, por perfil): "Trakt" e "SIMKL", cada um com
  "Conectar". Ao tocar, o app mostra um código curto e o endereço do serviço (fluxo de
  dispositivo, o mesmo da TV): a pessoa entra no site do serviço, digita o código e o app fica
  conectado. Dali em diante: "Conectado como <usuário>", "Importar agora", "Desconectar".
- Conectado, o que o perfil assiste vai para o serviço: o player avisa início, pausa e parada
  com a porcentagem (o serviço aplica a regra dele: o Trakt marca visto a partir de 80%), e o app
  manda "visto" quando ele mesmo marca (ao terminar, 92%, R-LIB-3, ou à mão). O histórico e o
  progresso do serviço entram no app ao conectar (F-13) e depois de tempos em tempos.
- **Discord** (só no desktop, desligado por padrão, por aparelho): "Mostrar no Discord o que
  estou assistindo". Ligado, o perfil do Discord mostra "Assistindo <título>" (e S1E3), com o
  tempo decorrido. Pausado ou fora do player, some.
- Perfil infantil: não conecta nada (os três ficam escondidos), como a conta.
- Sem as chaves do serviço no build (build local, fork), a opção some: o mesmo padrão do sync sem
  Supabase.

## 2. Decisões

| # | Decisão | Por quê |
|---|---|---|
| C-1 | A conexão é **por perfil e só neste aparelho** (o token fica no banco local, nunca no Supabase nem no backup). Em outro aparelho, conecta de novo. | Token de terceiro na nuvem é risco sem ganho grande; o histórico já chega aos outros aparelhos pelo sync do próprio Tutio. |
| C-2 | Trakt pelo fluxo de dispositivo (`/oauth/device/code` → `/oauth/device/token`). A troca e a renovação do token passam por `https://tutio.online/api/trakt/token`, um endpoint do Worker que só acrescenta o `client_secret` e repassa. O `client_id` é público e vai no build. | O Trakt exige o segredo nessa troca; segredo não pode ir num app público. |
| C-3 | SIMKL pelo **AUTH V2**: fluxo de dispositivo (RFC 8628, `POST /oauth2/device`, código de 8 letras) pedindo `media:read media:write`, só com o `client_id` (app "Mobile, desktop & browser apps", sem segredo). O token de acesso vale 7 dias e é renovado direto com o SIMKL (`refresh_token`, 180 dias renovados a cada uso); desconectar revoga o vínculo (`/oauth2/revoke`). Nada no Worker. *Revisto em 2026-12-21: era o PIN do AUTH V1 (`/oauth/pin`), mas o SIMKL só cadastra apps V2 agora, um client id V2 é recusado no PIN, e o V1 deixa de funcionar por volta de abril de 2027.* | É o fluxo que o SIMKL oferece para apps sem segredo. |
| C-4 | Discord pelo IPC local (o próprio cliente do Discord na máquina); só o ID público do app. Nada sai para a internet pelo Tutio. | Rich Presence é local por natureza. |
| C-5 | Só títulos com ID do IMDb (`tt…`) ou do TMDB vão e voltam. O resto (add-ons com IDs próprios) é ignorado em silêncio. | É o que os dois serviços entendem; adivinhar casamento é pior que não mandar. |
| C-6 | Conflito: o histórico é união (visto lá ou aqui fica visto). O progresso fica com o mais recente pela data de cada lado (a mesma regra de último-escritor do sync). Desmarcar "visto" no app não apaga no serviço. | Nunca perder um "visto"; apagar remoto é surpresa. |
| C-7 | Falha do serviço (fora do ar, token vencido sem renovação) nunca atrapalha a reprodução: o envio fica numa fila local e tenta de novo; um token recusado marca "Conecte de novo" na tela de Configurações. | O app tem de funcionar sem eles. |
| C-8 | Privacidade: o texto da opção diz o que vai (título, episódio, quando) e para quem. Nada é ligado sozinho. As páginas de privacidade do site citam Trakt, SIMKL e Discord. | Regra do projeto: nada rastreado sem a pessoa pedir. |

## 3. Onde fica cada coisa (ADR 0004)

- `tutio-core/src/trackers/`: o modelo comum (`Tracker`: iniciar/pausar/parar, marcar visto,
  importar histórico e progresso), as regras de C-5 e C-6 com testes, a fila de envio (C-7) e os
  dois clientes HTTP (`trakt.rs`, `simkl.rs`). Tabelas locais novas por migração do store
  (token por perfil e serviço; fila de envio).
- `tutio-shell`: comandos finos (conectar, estado, importar, desconectar) e o gancho no
  progresso do player, que já existe para o "Continuar assistindo".
- `apps/desktop`: o Discord (crate de IPC), atrás de uma configuração por aparelho em
  `tutio_core::keys`.
- `site/worker.js`: `POST /api/trakt/token` (só os campos do Trakt, corpo pequeno, CORS só de
  `https://app.tutio.online` para a futura versão web). Segredo `TRAKT_CLIENT_SECRET` no Worker.
- Build: `TUTIO_TRAKT_CLIENT_ID`, `TUTIO_SIMKL_CLIENT_ID`, `TUTIO_DISCORD_APP_ID` por
  `option_env!`, como `TUTIO_TMDB_TOKEN`; secrets do CI com os mesmos nomes.

## 4. O que depende do Felipe

1. Criar o app no Trakt (redirect `urn:ietf:wg:oauth:2.0:oob`), no SIMKL e no Discord (Developer
   Portal, só o nome "Tutio" e o ícone).
2. Cadastrar os três IDs como secrets do repositório e o `client_secret` do Trakt no Worker
   (`pnpm wrangler secret put TRAKT_CLIENT_SECRET` em `site/`); depois o deploy do site.

Até lá o código fica pronto e testado contra servidores falsos; nos builds sem os IDs a seção
não aparece.
