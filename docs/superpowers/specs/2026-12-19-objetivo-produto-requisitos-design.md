# Tutio: objetivo, produto e requisitos

Data: 2026-12-19 · Status: aprovada pelo Felipe em 2026-12-19, com os padrões de D-1 a D-7 · Branch: `dev`
Plano: [`docs/superpowers/plans/2026-12-19-fase-4-produto-validacao.md`](../plans/2026-12-19-fase-4-produto-validacao.md)
Antecessores (no histórico do git): desenho do desktop (2026-12-06, metas técnicas), desenho do
Android (2026-12-14), diagnóstico técnico (2026-12-16; fases 1 e 2, concluídas).

## 1. Por que esta rodada

As rodadas anteriores olharam o código: arquitetura, bugs, testes, CI, cadeia de release. Em 13
dias o projeto saiu do zero para mais de 200 commits, dois apps (Windows e Android), sync,
atualização automática endurecida e verificações completas no CI. **A engenharia não é mais o
risco principal.**

Esta rodada faz a pergunta que ficou de fora: **para quem é o Tutio, por que essa pessoa trocaria
o que usa hoje por ele, e como saberemos se está funcionando?** Ela fecha com requisitos de produto
priorizados e um plano curto, que começa por validar antes de construir mais.

Como foi feita:
1. Leitura dos três documentos de desenho, do README, do site, do CHANGELOG e do mapa de recursos
   do código (o que existe e o que falta).
2. Sinais de uso agregados (downloads por release, contas de sync, issues, estrelas), sem nada que
   identifique pessoas.
3. Pesquisa de concorrência em fontes públicas (seção 4), com a data e o tipo de cada fonte.
4. Pré-mortem no formato *before-you-build* (seção 5).

Nada de código de produto entra neste commit: só este documento, o plano e o ponteiro no
`CLAUDE.md`.

## 2. Objetivo

### 2.1 O que o Tutio é

Um media center gratuito e de código aberto que usa os add-ons do ecossistema Stremio e esconde a
parte técnica deles: **a pessoa aperta Assistir e o vídeo começa**, sem escolher servidor, sem lista
de links, sem configurar nada no aparelho de cada parente.

### 2.2 A promessa, em uma frase

> **Seus add-ons, simples como a Netflix.** Configure uma vez para a família inteira; depois é só
> apertar Assistir.

(Já é o slogan do README. O site diz "Seu cinema em casa, sem bagunça", que não diz nada sobre
add-ons nem sobre família; ver requisito P-1.)

### 2.3 Para quem (personas)

| Persona | Quem é | O que quer | Onde o Tutio entra |
|---|---|---|---|
| **O configurador** (principal) | A pessoa da família que já usa Stremio ou Nuvio, instala add-ons, tem conta de debrid ou usa torrent. Mexe em PC, celular Android e, às vezes, no notebook ligado na TV | Montar tudo uma vez e parar de ser o suporte técnico da família | Add-ons da conta, trava do dono, importação de Stremio/Nuvio, sync |
| **O espectador** | Pais, avós, crianças, cônjuge. Não sabe o que é add-on nem torrent | Abrir, escolher o perfil, apertar Assistir, continuar de onde parou | Modo automático, perfis com avatar, "Continuar assistindo" |
| **O usuário avançado solo** | Já roda Stremio no PC e acha pesado, ou o Nuvio Desktop ainda instável | App leve, rápido, que toca 4K/HDR e lembra onde parou | Processo único, mpv, 35 MB, atualização silenciosa |

O configurador é quem decide instalar. O espectador é quem decide se o app fica. Os requisitos
abaixo servem aos dois; quando conflitam, **ganha o espectador** (a simplicidade é a promessa).

### 2.4 Trabalhos a serem feitos (jobs to be done)

1. "Quando eu quero ver um filme, quero apertar um botão e ele tocar, sem decidir entre 40 links."
2. "Quando minha mãe quer assistir no computador dela, quero que os add-ons que eu escolhi já
   estejam lá, sem eu ir até a casa dela."
3. "Quando eu paro no meio, quero continuar exatamente dali, em qualquer aparelho."
4. "Quando um link não funciona, não quero perceber: quero que o app tente outro."
5. "Quando eu troco de app, quero levar meus add-ons e minha biblioteca junto."

### 2.5 Por que agora

- O Stremio v5 ainda está em transição no desktop e cobra os perfis no plano Supporter (seção 4).
- O Nuvio cresceu no Android e na TV, mas o desktop ainda é alfa.
- O Tutio já tem o que promete (modo automático, perfis, sync, importação) funcionando no Windows e
  no Android. O que falta é gente usando e dizendo o que quebra.

## 3. Metas, não-metas e anti-metas

### 3.1 Metas desta fase (fase 4: produto e validação)

1. **Saber se alguém além do mantenedor quer o Tutio**, com sinais agregados que respeitam a
   promessa de zero rastreamento (seção 8).
2. **Uma mensagem só** em README, site, descrição do repositório e app, alinhada ao posicionamento
   da seção 4.6.
3. **Um caminho de retorno sem atrito** para quem não tem conta no GitHub (o espectador e boa parte
   dos configuradores).
4. **Fechar as lacunas pequenas** que impedem a troca de quem vem do Stremio ou do Nuvio, só depois
   das decisões da seção 9 e só as de esforço pequeno.

### 3.2 Não-metas (agora)

- App de TV (Android TV, Tizen, webOS). Continua parado por decisão do Felipe (2026-12-17).
- Play Store e verificação de desenvolvedor do Android: decisões já abertas em
  `docs/releasing.md`; aqui só entram como custo competitivo (seção 9).
- iOS, macOS, Linux.
- Novas funções grandes (downloads offline, IPTV, servidores Plex/Jellyfin, Chromecast).

### 3.3 Anti-metas (seria fracasso mesmo "funcionando")

Herdadas dos desenhos anteriores, todas continuam valendo:
- Qualquer custo mensal fixo.
- Qualquer função essencial atrás de pagamento (apoiadores ganham só cosméticos).
- Vir com add-ons de pirataria instalados, sugeridos ou "recomendados", inclusive em textos de
  divulgação. Isso arrisca DMCA e derrubada do repositório.
- Telemetria, analytics no app, anúncios ou rastreadores. **Medir não pode virar rastrear.**
- Ficar pesado: Chromium embutido, Node ou JVM no app.
- Quebrar a atualização automática de quem já tem o app.

Nova nesta rodada:
- **Crescer em recursos sem crescer em usuários.** Mais uma função que ninguém pediu, enquanto
  ninguém de fora usa o app, conta como fracasso desta fase.

## 4. Concorrência e posicionamento

Fontes consultadas em 2026-12-19. **Oficial** = site, loja ou código do próprio projeto.
**Terceiros** = blogs e comparativos, que podem estar desatualizados ou ser de afiliados.
O que não foi confirmado numa fonte oficial está marcado **a verificar**. Não há números de mercado
aqui de propósito: nenhum foi encontrado numa fonte confiável.

### 4.1 Quem disputa o mesmo usuário

| Concorrente | O que é | Plataformas | Modelo | Fonte |
|---|---|---|---|---|
| **Stremio** | O cliente original do protocolo de add-ons | Windows, macOS, Linux, Android, Android TV, tvOS (beta), web | Grátis (Basic) + Supporter pago (anual e vitalício); perfis estão no Supporter | Oficial (stremio.com/supporters, blog); preços via terceiros (nuviosync, 2026-12-09): **a verificar** |
| **Nuvio** | Cliente alternativo de add-ons Stremio, código aberto (GPL-3.0) | Android TV, Fire TV, Android (Play Store), iPhone (IPA), desktop **alfa** (0.1.42) | Grátis; "membership" opcional (**a verificar**) | Oficial (nuvio.tv, GitHub NuvioMedia); versões via terceiros (nuviosync, 2026-12-09) |
| **STRMR** | Front-end para TV focado em debrid + Trakt | Android TV, Google TV, Fire TV, Android | Exige login Google para sync | Terceiros (quickfever, 2026-11-08) |
| **ARVIO** | Front-end que junta add-ons Stremio, Plex/Jellyfin/Emby e IPTV | Android TV, Fire TV, Android, web | GPL-3.0, sem anúncios, sem telemetria | Terceiros (quickfever, 2026-11-08) |
| **Kodi** | Media center configurável, add-ons próprios (não Stremio) | Tudo, inclusive Raspberry Pi | Grátis, código aberto | Terceiros (nuviosync) e conhecimento público |
| **Cloudstream** | App Android de extensões próprias | Android, Android TV | Grátis, código aberto | Terceiros (nuviosync) |

Fora do jogo direto: Plex e Jellyfin (exigem servidor e biblioteca própria), JustWatch (só
descoberta).

### 4.2 Perfis dos rivais diretos

**Stremio.** *Forte em*: marca, alcance, todas as plataformas, web, add-on de qualquer coisa,
Usenet nativo no desktop. *Fraco em*: perfis pagos; uma conta pensada para uma pessoa; o shell
antigo juntava Qt, Chromium embutido e um servidor Node (pesado); escolha de link manual por
padrão. *Próximos passos prováveis*: terminar o v5 no desktop, tvOS.

**Nuvio.** *Forte em*: interface de TV, perfis grátis com PIN e add-ons por perfil, Trakt e
SIMKL, Play Store, migração do Stremio, comunidade ativa (subreddit, sites de terceiros só sobre
ele). Tem **auto-play** com três modos: manual, "primeira fonte" e "casar por expressão
regular" (código oficial: `StreamAutoPlayModels.kt` no NuvioMobile; configuração "Auto Stream
Selection" no NuvioTV). *Fraco em*: desktop ainda alfa e em JVM (Kotlin Compose), pesado na
abertura e na memória. Se o auto-play pula para o próximo link quando um falha: **a verificar**.

**STRMR e ARVIO.** Ambos são de TV primeiro e buscam o usuário avançado (debrid, Trakt, IPTV,
servidores). Não disputam o espectador leigo nem o PC.

### 4.3 Mapa de posicionamento

Os dois eixos que mais pesam para as personas: **onde a pessoa assiste** (PC e celular ↔ TV) e
**quem tem de pensar** (o app decide ↔ a pessoa escolhe e configura).

```
                       O app decide por você
                               │
                  ● Tutio      │
                  (PC + celular,│
                   automático   │
                   por padrão)  │
                               │
   PC e celular ───────────────┼─────────────────── TV primeiro
                               │
        ★ Stremio (todas as    │        ★ Nuvio (auto-play opcional,
          plataformas, manual) │          TV + celular, desktop alfa)
                               │
        ★ Kodi                 │   ★ STRMR      ★ ARVIO
                               │   (debrid)     (IPTV, servidores)
                       Você escolhe e configura
```

Espaço vazio: **PC e celular + o app decide**. Ninguém ocupa bem esse quadrante. O quadrante "TV +
o app decide" está em disputa (o Nuvio pode chegar lá com o auto-play).

### 4.4 Onde o Tutio é diferente (e onde não é)

Testado com a pergunta do framework: *um concorrente copia isso em menos de dois anos? isso importa
para o usuário? fazemos melhor que todos?*

| Diferencial | Importa? | Copiável? | Fazemos melhor? | Veredito |
|---|---|---|---|---|
| **Modo automático ligado por padrão, com ranking (qualidade, seeders, idioma, histórico de cada add-on neste aparelho) e troca silenciosa de link quando falha** | Sim: é o job 1 e o job 4 | Sim, em meses (o Nuvio já tem auto-play simples) | Hoje sim: ninguém mais aprende com o histórico de cada add-on (**a verificar** no Nuvio) | **Diferencial principal, mas temporário.** Precisa virar fama antes que seja copiado |
| **Add-ons da conta, herdados por todos os perfis e aparelhos, com trava do dono** | Sim: é o job 2, a dor do configurador | Sim | Sim: Nuvio faz por perfil, Stremio por conta sem trava | **Diferencial forte** para a persona principal |
| **Perfis grátis** | Sim | Já copiado (Nuvio) | Empate com Nuvio | Vantagem só contra o Stremio |
| **App nativo leve no Windows** (35 MB, processo único, mpv) | Sim para o usuário avançado; invisível para o espectador | Difícil: exige reescrever a pilha | Sim, contra Stremio e Nuvio Desktop | **Diferencial durável**, mas só no PC |
| **Código aberto, sem telemetria** | Para poucos | Já existe (ARVIO, Nuvio) | Empate | Requisito de confiança, não diferencial |
| **Português do Brasil desde o início** (app, site, README) | Sim para o mercado brasileiro | Sim | Provavelmente (**a verificar** a qualidade da tradução dos rivais) | **Possível cabeça de ponte** |

Conclusão: nenhuma vantagem é durável sozinha. A combinação **automático + família + leve no PC**
é o que ninguém mais oferece hoje.

### 4.5 Onde o Tutio perde hoje

O que os rivais têm e o Tutio não (conferido no código em 2026-12-19):

| Lacuna | Quem tem | Peso para as personas | Esforço |
|---|---|---|---|
| App de TV | Todos os rivais diretos | **Alto**: a família assiste na TV | G (parado por decisão) |
| Play Store | Nuvio, STRMR, ARVIO, Stremio | Alto para o espectador (sideload assusta) | M + decisão |
| Instalador Windows sem assinatura de código (aviso do SmartScreen) | Stremio assina (**a verificar**) | Médio: assusta o espectador na primeira instalação | Custo anual: conflita com custo zero |
| Trakt / SIMKL | Nuvio, STRMR | Médio para o usuário avançado; zero para o espectador | M |
| PIN no perfil / perfil infantil | Nuvio | Médio para famílias com crianças | P-M |
| Integração nativa com debrid | STRMR | Baixo (o add-on já resolve) | M |
| Canal de retorno sem conta GitHub | n/d | Alto para validar | P |

### 4.6 Declaração de posicionamento

```
Para quem configura o streaming da família com add-ons do Stremio
Que cansou de ser o suporte técnico de todo mundo
O Tutio é um media center gratuito e leve para PC e celular
Que toca o melhor link sozinho e leva os seus add-ons para os aparelhos de toda a família
Diferente do Stremio, que cobra pelos perfis e deixa a escolha do link para você,
e do Nuvio, que é feito para a TV e ainda está em alfa no PC,
O Tutio funciona no PC desde o primeiro dia, decide o link por você e troca sozinho quando um falha.
```

**Cabeça de ponte proposta:** configuradores brasileiros que já usam Stremio no PC. Motivos:
o app, o site e o README já são bilíngues com o português primeiro; o PC é onde o Tutio é mais
forte e os rivais mais fracos; e um público pequeno e alcançável dá retorno mais rápido que
"todo mundo que usa Stremio". (Decisão do Felipe, item D-1.)

### 4.7 Cinco forças (resumo)

- **Rivalidade**: alta e crescente na TV; baixa no desktop.
- **Ameaça de entrantes**: alta. O protocolo é aberto e há forks de Nuvio aparecendo.
- **Substitutos**: Netflix e afins (legais, pagos), Kodi, Plex/Jellyfin.
- **Poder do usuário**: total. Trocar de app é grátis e a importação de add-ons é trivial em todos.
- **Poder dos fornecedores**: os add-ons de terceiros. Se um add-on popular sai do ar ou muda, todos
  os clientes sofrem igual; o modo automático do Tutio sofre menos (troca de link sozinho).

Consequência: sem custo de troca, **retenção vem só da experiência** (job 1 e job 3). Por isso o
modo automático e o "continuar de onde parou" são o núcleo, e qualquer regressão neles é grave.

## 5. Pré-mortem (before-you-build)

1. **Veredito de risco: alto**, e o risco é de demanda e distribuição, não de engenharia. O
   produto está pronto para ser usado, mas não há sinal de que alguém de fora o use: dezenas de
   downloads por release, compatíveis com os próprios aparelhos do mantenedor e com as
   atualizações automáticas; nenhuma estrela, nenhum fork, nenhuma issue externa; contas de sync:
   praticamente só a do mantenedor.
2. **Hipótese principal** (a que mais pode quebrar o projeto): *quem já usa Stremio no PC troca
   pelo Tutio porque ele toca sozinho e configura a família uma vez.* Nunca foi testada com
   ninguém de fora.
3. **Evidência a buscar primeiro**: 5 a 10 configuradores de fora instalam, configuram a família e
   **ainda usam depois de duas semanas**; e pelo menos um relato de problema ou pedido vindo de
   alguém que não é o mantenedor.
4. **Fazer agora**: alinhar a mensagem (P-1), abrir um canal de retorno sem conta GitHub (P-2),
   medir instalações ativas sem rastrear ninguém (P-3), e o Felipe mostrar o app a um grupo pequeno
   e escolhido (P-4). Nada disso exige função nova.
5. **Adiar**: TV, Play Store, Trakt, debrid nativo, downloads, mais refinamentos do atualizador
   Android (o CHANGELOG mostra que boa parte do esforço recente foi aí, para uma base de usuários
   que ainda não existe), e qualquer função que ninguém de fora pediu.

**Monetização.** Não é objetivo: custo zero e nada atrás de pagamento são regras. O valor do
projeto é ser usado. O apoio voluntário (`FUNDING.yml`, ainda comentado) só faz sentido depois que
houver usuários; ligar antes não muda nada.

**Confiança.** É o segundo maior risco. O espectador vê três avisos assustadores antes de assistir
qualquer coisa: o SmartScreen do Windows (instalador sem assinatura paga), a permissão de "instalar
apps desconhecidos" do Android, e, a partir de 2027, a verificação de desenvolvedor do Android
(`docs/releasing.md`). Cada um derruba parte de quem tenta instalar. O texto do site e do README
precisa preparar a pessoa para eles (P-1).

**Risco legal.** O ecossistema de add-ons é associado à pirataria. A postura atual (o Tutio não
hospeda, não indica e não recomenda nada; capturas com filmes abertos da Blender) está certa e
**vale também para a divulgação**: nenhuma postagem pode citar add-ons de pirataria pelo nome.

## 6. Abordagens consideradas para a fase 4

| | Abordagem | Prós | Contras | Decisão |
|---|---|---|---|---|
| **A** | **Validar primeiro**: mensagem, canal de retorno e medição agregada; um grupo pequeno de testadores; depois só as lacunas pequenas que eles pedirem | Barato (quase tudo P); responde a pergunta que importa; não abre nada que não dê para manter; respeita "sem custo" e "sem rastrear" | Não fecha as lacunas grandes (TV, loja); depende do Felipe para alcançar pessoas | **Proposta** |
| B | **Paridade primeiro**: Trakt, PIN, perfil infantil, Play Store antes de divulgar | Chega mais completo | Constrói sem saber se alguém quer; Play Store tem custo e decisão em aberto; repete o padrão de "mais recurso, mesmos usuários" (anti-meta) | Descartada |
| C | **TV agora** (Android TV) | É onde a família assiste; onde estão todos os rivais | Contraria a decisão do Felipe (2026-12-17); é o quadrante mais disputado; esforço G | Fica como decisão D-3, padrão "não agora" |

**Por que A:** o risco é de demanda. Qualquer função nova antes de ter gente usando é aposta. A
abordagem A responde a hipótese principal com o menor esforço e deixa B e C mais baratas depois,
porque vão ser guiadas por pedidos reais.

## 7. Requisitos

IDs estáveis para o plano e para issues futuras. Prioridade MoSCoW: **M** (deve), **S** (deveria),
**C** (poderia), **W** (não nesta fase).

### 7.1 Requisitos de produto e validação (fase 4)

| ID | Requisito | Prio | Critério de aceite |
|---|---|---|---|
| **P-1** | Mensagem única: README (en e pt-BR), site (pt-BR e en), descrição do repositório e texto da loja futura dizem a mesma promessa da seção 2.2, para o configurador, citando Windows **e** Android | M | As cinco fontes têm o mesmo título e as mesmas três razões (automático, família, leve). Nenhuma diz "só Windows". O site já explica o SmartScreen no FAQ; passa a dizer também, junto do botão de download, uma frase sobre o aviso do Windows e outra sobre a permissão do Android |
| **P-2** | Canal de retorno sem conta GitHub: em Configurações › Sobre, "Relatar um problema" oferece e-mail (`contact@tutio.online`, `mailto:` com versão, sistema e plataforma preenchidos, **sem** dados pessoais nem URLs de add-on) além do GitHub | M | Abrir o link no Windows e no Android abre o cliente de e-mail com assunto e corpo preenchidos; o corpo não contém URL de add-on nem e-mail da conta; texto nos 5 idiomas |
| **P-3** | Medição agregada de instalações ativas: o Worker de `tutio.online` conta pedidos do feed de atualização por dia e por plataforma, **sem IP, sem identificador, sem cookie** | S | Uma consulta mostra contagens diárias por plataforma; o código não grava nada que identifique um aparelho; a página de privacidade do site diz o que é contado. **A verificar** se o Workers Analytics Engine cabe no plano grátis. O Android passa a buscar o feed em `tutio.online` primeiro, com o GitHub como reserva, como o desktop já faz |
| **P-4** | Rodada de teste com pessoas de fora: roteiro curto para o Felipe convidar 5 a 10 configuradores e coletar o que quebrou | M | Existe `docs/product/teste-com-usuarios.md` com convite, roteiro de tarefas e as 5 perguntas; o envio é feito pelo Felipe |
| **P-5** | Script de sinais (`scripts/product-signals.mjs`) que imprime, só com dados agregados e públicos ou do dono: downloads de instalador e APK por release (sem os arquivos de feed), estrelas, issues abertas por gente de fora | S | Roda com `gh` logado; não grava nada no repositório; testado com `node --test` usando respostas gravadas |
| **P-6** | Templates de issue bilíngues que pedem versão e plataforma e avisam para não colar URL de add-on | ✔ | Já atendido (`.github/ISSUE_TEMPLATE/`, conferido em 2026-12-19); nada a fazer |

### 7.2 Requisitos funcionais do produto (estado e lacunas)

Já atendidos (não regredir; cada um tem teste ou fluxo de fumaça):

| ID | Requisito | Onde está |
|---|---|---|
| F-1 | Assistir com um toque: modo automático ligado por padrão, ranking e troca silenciosa de link | `tutio-core` (autopick), player |
| F-2 | Escolha manual de link, agrupada por add-on | Detalhe |
| F-3 | Até 8 perfis com avatar, biblioteca, progresso e marcas de visto separados | Perfis |
| F-4 | Add-ons da conta herdados por todos os perfis e aparelhos, com trava do dono | Add-ons, sync |
| F-5 | Continuar assistindo no segundo exato, em qualquer aparelho com sync | Store, sync |
| F-6 | Importar do Stremio (conta) e do Nuvio (dados locais) | Importar |
| F-7 | Sync opcional e grátis, local primeiro | `sync.rs`, Supabase |
| F-8 | Atualização silenciosa assinada | Updater desktop e Android |
| F-9 | Exportar e restaurar tudo em JSON | Configurações |
| F-10 | Cinco idiomas | `i18n` |

Lacunas, priorizadas para **depois** da rodada de teste (P-4). A ordem final sai dos pedidos reais:

| ID | Requisito | Prio | Por quê | Esforço |
|---|---|---|---|---|
| F-11 | PIN opcional por perfil e perfil infantil (só catálogos e classificações marcados) | S | Família com crianças; o Nuvio tem | P-M |
| F-12 | Integração com Trakt (histórico e progresso) | C | Pedido comum de usuário avançado vindo do Nuvio; o espectador não liga | M |
| F-13 | Importar progresso do Trakt na primeira abertura | C | Facilita a troca | P (depois de F-12) |
| F-14 | App de TV | W | Decisão D-3 | G |
| F-15 | Play Store | W | Decisão D-4 | M |
| F-16 | Debrid nativo, downloads offline, IPTV, Chromecast | W | Ninguém pediu; aumenta superfície | M-G |

### 7.3 Requisitos não funcionais

As metas são as dos desenhos anteriores; nenhuma nova foi inventada.

| ID | Requisito | Meta | Fonte |
|---|---|---|---|
| N-1 | Instalador Windows | ≤ 45 MB (hoje ~35 MB) | Desenho desktop |
| N-2 | RAM na home (Windows, somando o WebView2) | ≤ 150 MB | Desenho desktop |
| N-3 | Abertura a frio até a home interativa (Windows, SSD) | ≤ 1,0 s | Desenho desktop |
| N-4 | APK Android | ≤ 25 MB | Diagnóstico |
| N-5 | Android: abertura ≤ 1,5 s e RAM na home ≤ 150 MB, medidos em celular real | `scripts/android-measure.ps1` | `CLAUDE.md` |
| N-6 | Primeiro quadro em stream HTTP | ≤ 2 s em rede boa | Desenho desktop |
| N-7 | Privacidade: nenhum dado que identifique pessoa ou aparelho sai do app, exceto o sync opcional; URLs de stream nunca saem do aparelho | Absoluto | README |
| N-8 | Custo fixo | Zero (só o domínio) | Desenho desktop |
| N-9 | Atualização nunca quebra para quem já tem o app instalado | Absoluto | Diagnóstico |
| N-10 | Acessibilidade: diálogos prendem o foco, menus por teclado, movimento reduzido respeitado | Mantido | Diagnóstico (fase 2) |

## 8. Métricas de sucesso

Só sinais agregados, que não seguem ninguém. Nada novo dentro do app além do que P-3 conta no
servidor.

| Sinal | Fonte | Meta da fase (até 2027-01-31) |
|---|---|---|
| Instalações ativas por dia (pedidos do feed por plataforma). Conta verificações, não pessoas: cada abertura do app, a nova checagem a cada 6 h e as checagens manuais somam; a página do site não conta. A versão do Windows com `docs/atualizacao-windows.md` conta também os usos de poucos segundos: o número sobe sem haver mais gente, e a linha de base recomeça nela | P-3 | Uma linha de base medida; depois, crescimento mês a mês (comparar tendência, não ler como número de pessoas) |
| Contas de sync criadas por pessoas de fora | Contagem agregada no Supabase (leitura do dono) | ≥ 5 |
| Testadores que ainda usam depois de 2 semanas | P-4 (resposta direta) | ≥ 3 de 5 a 10 |
| Issues ou e-mails de pessoas de fora | GitHub + `contact@` | ≥ 5 |
| Estrelas no GitHub | GitHub | Sinal fraco; acompanhar, não perseguir |

**Critério de decisão no fim da fase** (para a próxima rodada de produto):
- Se os testadores ficam e pedem a TV: abrir o desenho da TV (D-3).
- Se os testadores ficam e pedem algo do PC/celular: fazer as lacunas F-11..F-13 que pedirem.
- Se ninguém fica: a hipótese principal caiu. Antes de qualquer função nova, entender por quê
  (entrevistas com quem saiu) e rever o posicionamento.

## 9. Decisões que só o Felipe pode tomar

Até ele responder, o plano segue o padrão de cada uma.

- **D-1. Cabeça de ponte.** Configuradores brasileiros que usam Stremio no PC (proposta) ou o
  público global de Stremio em inglês. *Padrão*: Brasil primeiro, com o inglês mantido como está.
- **D-2. Quem convidar e onde divulgar** (P-4). Amigos e família de confiança, um grupo do
  Telegram/Discord, ou um post num fórum (r/Stremio, r/StremioAddons, fóruns brasileiros).
  Divulgação pública é sempre ação do Felipe, nunca minha. *Padrão*: 5 a 10 pessoas conhecidas
  primeiro; fórum público só depois que elas usarem por duas semanas sem bug grave.
- **D-3. TV.** Continua "não agora" (decisão de 2026-12-17). O custo competitivo, registrado aqui
  para quando for revisitar: todos os rivais diretos são de TV primeiro, e a persona "espectador"
  assiste na TV. *Padrão*: reavaliar só com o critério da seção 8.
- **D-4. Play Store e verificação de desenvolvedor do Android.** Já aberta em
  `docs/releasing.md`. *Padrão*: fora até haver usuários de fora; decidir antes do início da
  verificação global em 2027.
  *Decidido em 2026-12-31*: o app para Android fica em pausa; seguem o Windows e a versão do
  navegador. Como funciona a pausa e como sair dela: `docs/releasing.md`, "Android is on pause".
- **D-5. Assinatura de código do instalador Windows.** Tira o aviso do SmartScreen, mas tem custo
  anual (conflita com N-8) e não há opção grátis confirmada (**a verificar**: programas gratuitos
  para código aberto, como o SignPath Foundation). *Padrão*: sem assinatura; site e README
  explicam o aviso (P-1).
- **D-6. Medição no Worker (P-3).** Contar pedidos do feed por dia, sem IP, é compatível com
  "sem rastreamento"? *Padrão*: sim, com a página de privacidade dizendo exatamente o que é
  contado. O deploy do site é manual e precisa do OK dele.
- **D-7. Apoio voluntário.** Ligar o `FUNDING.yml` (GitHub Sponsors, Ko-fi). *Padrão*: não agora;
  depois de haver usuários de fora.
  *Decidido em 2026-12-20*: ligado. O Felipe tem GitHub Sponsors e Ko-fi; `FUNDING.yml` ativo e
  "Apoiar o Tutio" em Configurações › Sobre (Ko-fi, que não exige conta no GitHub).

## 10. Decisões tomadas por mim (revisáveis)

- O risco principal é demanda, não engenharia; a fase 4 é de validação, não de recursos.
- Persona principal é o configurador; em conflito, a simplicidade do espectador ganha.
- O diferencial a defender é a combinação automático + família + leve no PC; "código aberto e sem
  telemetria" é requisito de confiança, não argumento de venda.
- Métricas só agregadas, e só no servidor que já existe (Worker); nada novo no app.
- O e-mail de contato já é público no site; usá-lo no app não expõe nada novo.
- Lacunas funcionais (F-11 a F-13) só entram depois da rodada de teste, na ordem dos pedidos.
- Sem números de tamanho de mercado: nenhuma fonte confiável foi encontrada.

## 11. Deixado para quem implementar

- Textos exatos de README, site e app dentro da promessa e das três razões (P-1).
- Formato do corpo do `mailto:` (P-2), dentro das regras de privacidade.
- Como guardar as contagens no Worker (P-3), se o Analytics Engine não couber no plano grátis.
