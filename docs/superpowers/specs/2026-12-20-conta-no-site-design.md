# Conta no site (estilo Netflix)

Data: 2026-12-20 · Status: decidido pelo Felipe em 2026-12-20 ("igual à Netflix") · Branch: `dev`
Coordenação: [`plans/2026-12-20-rodada-funcionalidades.md`](../plans/2026-12-20-rodada-funcionalidades.md)

## 1. Decisão

O app fica com o que se usa no dia a dia. O que é da conta e da família passa a ser gerenciado só
numa página "Minha conta" em `tutio.online`, como na Netflix.

| Fica no app | Vai só para o site |
|---|---|
| Entrar, sair, estado do sync | Trocar senha |
| Criar, renomear e apagar perfis; avatar | Excluir a conta |
| Idioma, player, legendas, tela inicial, fontes | PIN de cada perfil (pôr, trocar, tirar) |
| **Pedir** o PIN e **aplicar** o perfil infantil | Marcar ou desmarcar perfil infantil |
| | Trava de add-ons da família (`account.addons_locked`) |
| | Espaço usado no sync |

**Consequência aceita:** quem usa o Tutio sem conta não tem PIN, perfil infantil nem trava de
add-ons. O app continua completo para assistir sem conta.

No app, a seção de conta ganha "Gerenciar conta em tutio.online". Onde antes havia a trava de
add-ons ou "Excluir conta", aparece uma linha curta com esse link. A trava continua sendo
**respeitada** pelo app, só não é mais editada nele.

## 2. Endereços (ADR 0007)

- A página fica em `https://app.tutio.online/account`, um host separado do site público
  (`tutio.online`). Lá também vai morar o Tutio no navegador, quando existir. O host é outra
  origem: a sessão não fica ao alcance de nenhum script do site, e a página não entra nos
  buscadores (`X-Robots-Tag: noindex` e um `robots.txt` próprio).
- O app abre `https://tutio.online/account`. O Worker do site responde com 302 para
  `app.tutio.online/account`, mantendo o idioma (de `Accept-Language`). `/conta` e `/en/account`
  fazem o mesmo. Assim o endereço real pode mudar sem lançar app novo.
- Custo: o mesmo plano grátis da Cloudflare, mais um registro DNS e uma rota.

## 3. Como a página funciona

- **Sem framework e sem dependência nova:** um módulo JS servido pelo próprio site, que fala com o
  Supabase por `fetch`, como o cliente Rust (`crates/tutio-core/src/sync/auth.rs`, `rest.rs`).
  O endereço e a chave pública (anon) são os mesmos que o app já embute.
- **Entrar:** com e-mail e senha, ou com o código por e-mail (o mesmo fluxo do convite, lote B).
  Não há cadastro pelo site: as contas continuam sendo criadas pelo app, com os mesmos limites.
- **Sessão:** em `sessionStorage`. Fechar a aba encerra a sessão, e ela nunca vai para
  `localStorage` nem para cookie. O token é renovado como no app. "Sair" chama o logout do Supabase.
- **CSP:** o host do app tem a sua, estrita: `connect-src` só com o Supabase (e, depois, o que a
  reprodução no navegador pedir), sem beacon de analytics, com `frame-ancestors 'none'`.
- **Escritas:** vão para as mesmas tabelas que o sync usa, pelo PostgREST e protegidas pelo RLS
  que já existe. Cada escrita segue **exatamente** as regras de versão de linha do sync
  (`wire.rs`, `apply.rs`: `updated_at`, `synced_at`, tombstones), para que o app receba a
  mudança no próximo pull e um aparelho antigo não a desfaça. Isso precisa de teste ao vivo
  contra o stack local.
- **PIN:** a página gera o hash com WebCrypto, no formato definido pelo lote B em
  `docs/domain-model.md` (`pbkdf2-sha256$<iterações>$<sal>$<hash>`), e usa o vetor de teste de lá.
  O PIN em texto nunca sai do navegador.
- **Quem pode o quê:** só a sessão da conta escreve nas linhas dela (RLS). As colunas `pin` e
  `kids` e a trava de add-ons só mudam pelo site: o app nunca as envia (regra de merge do lote B).
- **Excluir conta:** chama o `rpc/delete_my_account` que já existe, depois de uma confirmação
  digitada. Os aparelhos voltam ao modo local, como já acontece hoje.
- **Trocar senha:** `PUT /auth/v1/user` com a senha atual reconfirmada antes (entrar de novo).
  Trocar o e-mail fica fora desta rodada, porque precisa de um template de confirmação novo.

## 4. Privacidade e segurança

- Nada é contado ou registrado sobre quem abre a página (N-7). O Worker não vê o tráfego para o
  Supabase: as chamadas vão do navegador direto para lá.
- A página nunca mostra token, chave nem URL de add-on. O que for nome de perfil ou vier do
  servidor é inserido por `textContent`, nunca por `innerHTML`.
- A política de privacidade e a ajuda do site passam a falar em "Minha conta em tutio.online" no
  lugar de "Excluir em Configurações".

## 5. Testes

- Unidade: o módulo da página, com `fetch` falso (`node --test`), cobrindo entrar, renovar,
  hash do PIN com o vetor do lote B, escrita de perfil com versão correta e exclusão.
- Ao vivo: um teste contra o stack local (`pnpm supabase start`). O site escreve PIN, perfil
  infantil e trava; o `live_sync.rs` confere que o app recebe tudo e que um push antigo não desfaz
  nada.
- Build: `node site/build.mjs` gera as duas páginas, e o teste existente do site, se houver,
  continua verde.

## 6. Ordem

1. Lote B termina (schema, formato do hash, regras de merge).
2. Página "Minha conta" no host `app.tutio.online`, redirecionamentos no Worker do site,
   cabeçalhos (só no repositório).
3. App: link "Gerenciar conta em tutio.online"; saem do app a trava de add-ons, "Excluir conta" e
   o editor de PIN e de perfil infantil (que o lote B já não cria).
4. Textos do site (privacidade, ajuda, FAQ) e `docs/product/jornadas-regras-estados.md`.
5. **Deploy manual com o OK do Felipe**, nesta ordem: migrações e configuração do Supabase, depois
   o host do app (registro DNS e rota novos, com o OK do Felipe) e o site (`node site/build.mjs` e
   `pnpm wrangler deploy`), e por último o merge que publica o app.
   O app novo não pode chegar antes do site, senão o link "Gerenciar conta" cai numa página que
   não existe.
