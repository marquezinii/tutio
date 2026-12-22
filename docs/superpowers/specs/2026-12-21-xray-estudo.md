# Estudo: algo como o X-Ray do Prime Video no Tutio

Data: 2026-12-21 · Status: fase 1 aprovada pelo Felipe (seção 8) e feita em 2026-12-21 (fim da seção 6).
Contexto: seção 4 de [seis melhorias](2026-12-21-seis-melhorias-design.md).

## 1. Recomendação

**Fazer a fase 1 e parar nela até alguém usar.** A fase 1 é **"Elenco" dentro do player**: rosto, ator
e personagem do filme ou *deste episódio*, sem sair do vídeo. Custa pouco, usa o TMDB que já temos
e é o que usuários de Emby e Infuse pedem há anos (seção 2).

**Não prometer "quem está em cena agora".** Essa é a parte do X-Ray que não dá para copiar com as
nossas regras (sem custo fixo, sem conteúdo próprio, leve). Não existe dado aberto disso, e cada
jeito de calcular esbarra em alguma coisa:

- **Legendas:** dão pista, não resposta. Medi em 8 filmes: numa pausa qualquer, só em 31% das vezes
  o nome de alguém foi dito a essa pessoa nos 15 s anteriores.
- **Reconhecer rostos:** o processador aguenta. O que impede são os termos do TMDB (proíbem usar
  as fotos em aplicativo de IA), a lei (biometria é dado sensível) e o acerto: 76% num teste de
  pesquisa com um modelo bem maior que o nosso caberia.
- **Tempos da comunidade:** exigem um servidor e gente moderando, para sempre.

**Músicas por cena:** nenhuma fonte grátis e lícita encontrada. Fica fora.

**Antes da fase 1, um acerto pequeno:** os termos do TMDB pedem o **logo** deles. Em Ajustes ›
Sobre há só o texto e um link; não achei o logo no app nem no site.

## 2. O que o X-Ray mostra, e o que as pessoas valorizam

A Amazon apresenta o X-Ray com duas perguntas, "quem é esse ator?" e "que música é essa?"
([Amazon](https://www.aboutamazon.com/news/entertainment/what-is-x-ray-on-prime-video)). Mostra o elenco da
cena (foto, biografia, filmografia), os personagens em parte dos títulos, as músicas com "pular para a
cena", curiosidades presas à linha do tempo e, em títulos selecionados, bastidores.

**De onde vem.** Atores e fichas vêm do IMDb, que é da Amazon. **Como a Amazon sabe quem está em
cada cena não é público**: nem [o texto dela sobre os bastidores do X-Ray](https://www.aboutamazon.com/news/entertainment/behind-the-scenes-with-x-ray)
conta. A patente [US 8,955,021](https://patents.google.com/patent/US8955021B1/en) descreve o
resultado (dados que dizem quem atua em cada cena) e um "editor client" para marcar imagens de
personagem, o que sugere trabalho humano; não prova. O Google Play Filmes, em 2013, reconhecia o
rosto tocado na pausa, [só em uns 192 filmes](https://techcrunch.com/2013/03/27/google-gives-tablet-video-viewers-a-taste-of-its-knowledge-graph-with-play-movies-tv-update/).
Em comum: têm os filmes e podem preparar o dado antes. O Tutio não tem.

**O que as pessoas valorizam.** Não achei pesquisa com números. Os sinais apontam para o elenco:
- A Apple, ao fazer o InSight, ficou com atores e música da cena e deixou fora curiosidades e o elenco
  completo ([MacRumors](https://www.macrumors.com/2024/07/09/apple-tv-insight-ios-18-beta-3/)). Só vale em parte dos títulos dela.
- No Infuse, o pedido de ver o elenco durante o vídeo está aberto desde 2023, com mensagem nova em
  novembro de 2026 ([fórum](https://community.firecore.com/t/view-cast-and-crew-during-playback/41919)).
- No Emby, desde 2018, e quem pediu disse que não esperava a qualidade da Amazon, só o elenco sem
  parar o filme ([fórum](https://emby.media/community/topic/64270-amazon-x-ray-like-feature)). A
  equipe respondeu que o dado de quem está na tela não existe.

Ressalva: ninguém de fora pediu isso **ao Tutio**, e função que ninguém pediu é anti-meta da fase 4. Por
isso a recomendação é pequena.

## 3. O que o Tutio já tem

| Peça | Onde | Serve para |
|---|---|---|
| Créditos do título no TMDB | `tmdb.rs` `credits` | Já é pedido para achar a pessoa pelo nome, mas `Credited` guarda só id e nome: **personagem, foto e ordem chegam e são jogados fora** |
| Id do IMDb → TMDB, cache, fila de 6, pausa após falhas | `tmdb_service.rs` | Reuso direto |
| Página da pessoa (foto, biografia, filmografia já filtrada para o infantil) | `TmdbService::person`, `routes/person` | A ficha ao tocar num rosto |
| Painel sobre o vídeo, com teclado e versão de celular (folha na borda direita) | `EpisodesPanel.svelte` | Molde do painel de elenco |
| Na pausa os controles aparecem e ficam | `routes/player`, evento `pause` | O gancho "ao pausar" já existe |
| Texto da legenda | mpv `sub-text` (existe, ainda não lemos); `onCues` no Android; WebVTT no navegador (`subtitle_files.rs`) | Fase 2, só com legenda de texto ligada |
| Tempos feitos pela comunidade | `skip.rs` (AniSkip) | Precedente: consultar banco alheio, em cache, e falhar calado |

Falta: sem TMDB, o Cinemeta manda **só três nomes**, sem personagem nem foto (conferido em 6 títulos).

## 4. Fontes de dados (conferidas em 2026-12-21)

| Fonte | O que dá | Detalhe até | Licença e limites | Serve? |
|---|---|---|---|---|
| **TMDB** | Elenco com personagem, foto e ordem; equipe; convidados | **Episódio**: [a temporada](https://developer.themoviedb.org/reference/tv-season-details) já traz `guest_stars` e `crew` de cada episódio; [créditos da temporada](https://developer.themoviedb.org/reference/tv-season-credits) e da [série toda](https://developer.themoviedb.org/reference/tv-series-aggregate-credits) | [Termos](https://www.themoviedb.org/api-terms-of-use): grátis para uso não comercial; cache de até **6 meses**; logo e aviso obrigatórios; **proibido** em aplicativo de IA; revogável. [~40 pedidos/s](https://developer.themoviedb.org/docs/rate-limiting) | **Sim, é a base** |
| **TVmaze** | Elenco e convidados de séries, com foto do ator e do personagem | Episódio | [CC BY-SA](https://www.tvmaze.com/api), com crédito; sem chave; 20 pedidos/10 s; aceita id do IMDb | Reserva, só para séries. Achei as 14 que procurei, seis brasileiras; em uma (*Senna*) o id do IMDb difere do Cinemeta |
| **Wikidata** | Elenco ([P161](https://www.wikidata.org/wiki/Property:P161)) com papel (P453) | Título | [CC0](https://www.wikidata.org/wiki/Wikidata:Licensing) | Não agora: nada que o TMDB não dê |
| **IMDb** (arquivos grátis) | Principais nomes e personagens | Episódio | Uso ["pessoal e não comercial"](https://data.imdb.com/non-commercial-datasets/); [proíbe](https://help.imdb.com/article/imdb/general-information/can-i-use-imdb-data-in-my-software/G5JTRESSHJBBHTGX) republicar ou montar base de filmes | **Não** |
| **Músicas** | [MusicBrainz](https://musicbrainz.org/doc/About/Data_License) (CC0): discos de trilha. Tunefind: músicas com descrição da cena. [AcoustID](https://acoustid.org/faq) e [ShazamKit](https://developer.apple.com/shazamkit/android/): reconhecem som | Disco; cena; trecho | o Tunefind é pago e, [segundo terceiros](https://emby.media/community/topic/146806-request-show-songs-used-in-movie), não atende projeto não comercial (a página dele recusou meu acesso); o AcoustID só lê o áudio inteiro de uma música; o Shazam exige token de desenvolvedor Apple e receberia a assinatura do som | **Não**: nenhum serve grátis e por cena |
| **MovieNet** (pesquisa) | Rostos identificados e 42 mil cenas | Cena | [1.100 filmes fixos](https://movienet.github.io), com cadastro; licença não confirmada | **Não**: lista fechada de 2020 |

**Conclusão:** o máximo aberto é o episódio. Não achei base aberta e viva de quem aparece em cada cena.

## 5. Dá para saber quem está na tela agora?

| Caminho | Viável? | Custo | Qualidade | Risco |
|---|---|---|---|---|
| **(a) Só por título ou episódio** | Sim, já | Pequeno: 1 pedido por filme ou temporada, em cache | Certa no que afirma, porque não afirma cena | Baixo: spoiler no nome do personagem; numeração de episódio diferente entre add-on e TMDB |
| **(b) Pelas legendas** | Em parte | Médio; zero de rede | Fraca: serve para **reordenar**, não para afirmar | Médio: errar com cara de certo; nada com legenda desligada ou de imagem |
| **(c) Rosto no aparelho** | Tecnicamente sim no Windows e no Android, **não** no navegador | Grande: modelo e motor em cada app | 76% em teste de pesquisa | **Alto**: termos do TMDB e lei de dados |
| **(d) Tempos da comunidade** | Só com servidor | Grande e **permanente**: servidor, moderação, abuso | Ótima onde houver gente; vazia no resto | Alto: contraria custo zero; versões do filme com cortes diferentes |

### (b) Legendas: o que medi
Peguei legendas em inglês de **8 longas em domínio público** no Wikimedia Commons (*His Girl Friday*,
*Charade*, *A Star Is Born*, *Night of the Living Dead*, *Cyrano*, *McLintock!*, *Life with Father*,
*Pot o' Gold*), 14.885 falas, e procurei os nomes dos personagens do elenco.

| Medida | Média | Pior e melhor filme |
|---|---|---|
| Falas com rótulo de quem fala ("WALTER:") | **1,1%** | 0% a 3,2% |
| Falas que dizem o nome de alguém | 13% | 5% a 25% |
| Pausas com alguém chamado pelo nome (ou rotulado) nos **15 s** anteriores | **31%** | 8% a 56% |
| O mesmo, nos **60 s** anteriores | 66% | 23% a 95% |
| Chamados que são dos **8 primeiros** nomes do elenco | **86%** | 70% a 100% |

Três conclusões:
- **O rótulo marca quem não aparece.** A regra da Netflix manda identificar quem fala só quando
  não dá para ver quem é ([inglês](https://partnerhelp.netflixstudios.com/hc/en-us/articles/217350977),
  [pt-BR](https://partnerhelp.netflixstudios.com/hc/en-us/articles/215600497-Portuguese-Brazil-Timed-Text-Style-Guide)).
  A legenda para surdos, que parecia a melhor pista, aponta para quem está fora da tela.
- **Nome dito não é rosto na tela.** Num [estudo com três séries](https://users.cs.utah.edu/~ziad/papers/wacv_2016_personid.pdf),
  quem é chamado pelo nome aparece na **cena** em 85% a 96% dos casos, mas perto do **momento** em que é
  chamado (mais ou menos um plano) só em 53% a 60%. Na minha amostra de 40, houve também gente chamada
  pelo telefone.
- **A lista simples já resolve quase tudo.** Oito rostos cobrem 86% de quem é chamado.

Nos curtas da Blender (*Sintel*, *Tears of Steel*, *Elephants Dream*, *Cosmos Laundromat*) o quadro é
parecido: nenhum rótulo com nome. Limites: filmes antigos, em inglês, ordem do elenco tirada da
Wikipédia (o TMDB pede chave), e a medida conta quem é **chamado**, não quem está visível.

### (c) Rosto no aparelho
- **Tamanho:** o SFace (Apache 2.0) tem 38,7 MB, ou 9,9 MB reduzido, mais 0,2 MB do YuNet, que acha os
  rostos ([OpenCV Zoo](https://github.com/opencv/opencv_zoo)), mais o motor que os roda. O APK tinha 20,2 MB no
  desenho do Android, com limite de 25: só o reduzido teria chance, e apertado. Os modelos do
  [InsightFace](https://github.com/deepinsight/insightface) são só para pesquisa.
- **Velocidade não é o problema:** 5 ms por rosto num i7-12700K e 69 ms num Raspberry Pi 4
  ([medições](https://github.com/opencv/opencv_zoo/tree/main/benchmark)), uma vez por pausa. Não medi em celular.
- **Pegar o quadro:** no Windows o mpv tem [`screenshot-raw`](https://github.com/mpv-player/mpv/blob/master/DOCS/man/input.rst);
  no Android, [`PixelCopy`](https://developer.android.com/reference/android/view/PixelCopy) lê a `SurfaceView` onde
  o Media3 desenha. No navegador, não: nosso `<video>` vem de outro endereço sem CORS, e
  [ler os pontos da imagem dá erro](https://developer.mozilla.org/en-US/docs/Web/HTML/How_to/CORS_enabled_image).
- **Acerto:** existe [um teste igual ao nosso caso](https://arxiv.org/abs/1807.10510) (uma foto do IMDb ou
  TMDB por ator, procurar no filme). Só com o rosto, acerta de primeira **76%** das aparições,
  escolhendo entre no máximo 10 atores, com um modelo bem maior. Errar uma em cada quatro, com cara de
  certeza, é pior que não dizer.
- **O que barra de vez:** os termos do TMDB proíbem usar o conteúdo em conexão com aplicativo
  "machine learning (ML) or artificial intelligence (AI) based". E transformar foto em assinatura
  de rosto cria dado biométrico, que é sensível na [LGPD](https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm)
  (art. 5º, II, e art. 11) e proibido em regra no [GDPR, art. 9](https://gdpr-info.eu/art-9-gdpr/). O uso doméstico
  isenta quem assiste, mas [não quem fornece a ferramenta](https://gdpr-info.eu/recitals/no-18/). É a minha
  leitura, não parecer jurídico.

### (d) Tempos da comunidade
O precedente é bom e mostra o tamanho da conta. O [IntroDB](https://introdb.app/) guarda aberturas de
séries por id do IMDb, com leitura sem chave, fila de revisão e exportação diária em ODbL; vive de
gorjetas e do apoio do Infuse. Mas uma abertura é **um** trecho por episódio. Quem está em cada cena são
dezenas de cenas por filme, vezes os atores, conferidas por alguém. Sem usuários para contribuir, nasce
vazio. **Se um banco aberto assim surgir, o Tutio consulta, como faz com o AniSkip; criar o nosso, não.**

## 6. Fases (cada uma serve sozinha; esforço relativo P, M, G)

### Fase 1: Elenco no player (M), recomendada
**A pessoa ganha:** um botão "Elenco" no canto de cima, junto com os controles. Ao pausar, ele mostra
três rostos. Aberto, lista "Convidados deste episódio" e "Elenco da temporada" (num filme, só "Elenco").
Escolher um rosto abre a ficha dentro do painel (biografia curta, "Conhecido por"). O vídeo não fecha.

| Onde | O que muda |
|---|---|
| `tutio-core` `tmdb.rs` | Ler personagem, foto e ordem dos créditos; pedir a temporada com os créditos dela numa chamada; regra pura e testada que escolhe e ordena |
| `tmdb_service.rs` | `title_cast(título, temporada, episódio)`, cache de 30 dias (2 dias se o episódio ainda não tem convidados) |
| `tutio-shell`, `tutio-web`, `commands.ts`, `mock.ts` | Um comando novo, com o gêmeo do navegador |
| `packages/ui` | `CastPanel.svelte`, no molde do `EpisodesPanel` (depois da frente Temporadas); o botão no player; textos nos 5 idiomas; regra nova em `jornadas-regras-estados.md` |

| Situação | O que acontece |
|---|---|
| Sem TMDB (build sem token, interruptor desligado, fora do ar), ou título que ele não conhece | O botão não aparece, como os links de pessoa hoje (R-DESC-3) |
| Episódio cuja data não bate com a do TMDB | Só o elenco da temporada, sem convidados: melhor menos que errado |
| Perfil infantil | O título já passou no filtro. Mostra rosto, ator e personagem; tocar não abre ficha (biografia não tem classificação) |
| Navegador, ou sem internet | No navegador, igual: não depende do vídeo. Sem internet, vale o cache; sem cache, sem botão |

**Spoiler:** o nome do personagem pode entregar a trama (em *Charade*, a lista do elenco já conta
quem é quem). Por isso a pausa mostra só rostos, e nome e convidados só com o painel aberto.

**Bônus barato:** o mesmo dado põe rosto e personagem na página do título, que hoje mostra até 4 nomes.

**Feito (2026-12-21), e o que a fase 1 acabou sendo** (regra R-DESC-6, `CastPanel.svelte`):
- **Só o botão, no alto, do lado oposto ao Voltar, em todas as telas.** A barra de baixo já tem até seis
  botões num celular: em pé ela passa da tela (416 px de conteúdo em 362), e deitada sobra pouco mais
  que o nome da fonte. Nada de rostos na pausa (seção 8).
- **Na página do título, uma linha de rosto, ator e personagem sob os botões**, no lugar dos nomes. A
  altura fica reservada desde o começo; se a resposta demora, os nomes do add-on ocupam o lugar.
- **Convidados exigem a data.** O Cinemeta dá dia e hora em UTC, até 29 h depois do dia do TMDB (Breaking
  Bad) ou 8 h antes (Attack on Titan): vale de 14 h antes a 36 h depois, se nenhum outro episódio casar
  melhor. Onde o add-on tem a data errada (The Office americano, no Cinemeta), fica só o elenco.
- **Perfil infantil:** no player lê a lista e não abre ficha. Na página do título abre a página da
  pessoa, como já podia.
- **Um painel só no player** (`PlayerPanel.svelte`): episódios e elenco usam a mesma moldura e o mesmo
  "voltar um passo", o que também fez o Voltar do Android fechar a lista de temporadas antes do painel.
- **Falta conferir com o TMDB de verdade** (não há token nesta máquina): os testes usam respostas no
  formato da documentação pública, e ela não diz com todas as letras que a temporada aceita
  `append_to_response=credits`. Se não aceitar, faltam o elenco da temporada e a série entra no lugar;
  os convidados vêm na própria temporada.

### Depois, só com motivo
- **Fase 2: a ordem segue a conversa (P a M), se a fase 1 for usada.** Com legenda de texto ligada, quem
  foi chamado pelo nome no último minuto sobe na lista. **Sem dizer "em cena"**: muda só a ordem. Tudo
  no aparelho, regra pura no core. Quem vê dublado e sem legenda não ganha nada.
- **Fase 3: tempos de um banco aberto alheio (M), se um dia existir.** Consultar com cache e
  interruptor, como o AniSkip.

### O que me faria parar
- **Fase 1:** o TMDB revogar ou mudar os termos (reserva: TVmaze, só séries).
- **Antes da fase 2:** nenhum testador da rodada P-4 dizer que usou o Elenco (sem telemetria, é perguntando).
- **Durante a fase 2:** em 100 pausas marcadas à mão, a ordem nova não pôr alguém visível entre os 4
  primeiros pelo menos 15 pontos percentuais a mais que a ordem fixa.
- **Sempre:** qualquer caminho que peça servidor nosso, conta em serviço pago ou biometria.

## 7. Esboço da fase 1

Computador, pausado, com o painel aberto. Fechado, ficam só os três rostos e a palavra "Elenco" no alto,
longe da legenda, que é o que se pausa para ler. Esc fecha e devolve o foco; o vídeo segue pausado.

```
+--------------------------------------------------------------------------+
| <-  Nome da série                                     (o)(o)(o)  Elenco  |
|     T2 E5 · Nome do episódio          +--------------------------------+ |
|                                       | Elenco                       x | |
|                                       | CONVIDADOS DESTE EPISÓDIO      | |
|             (o quadro)                | (o) Ator A      Personagem   > | |
|                                       | ELENCO DA TEMPORADA            | |
|                                       | (o) Ator B      Personagem   > | |
|                                       | (o) Ator C      Personagem   > | |
|              (legenda)                | Dados do TMDB                  | |
|                                       +--------------------------------+ |
| ------------------O----------------------------------------------------- |
| tocar  -10  +10  volume    próximo  episódios  legendas  1x  fonte  tela |
+--------------------------------------------------------------------------+
```

Celular, deitado: o botão tem 44 px de altura, no canto oposto ao Voltar. Aberto, vira a folha de
altura inteira na borda direita, como a dos episódios, e o quadro continua visível à esquerda.

```
+----------------------------------------+    +------------------+---------------------+
| <- Série · T2 E5     (o)(o)(o)  Elenco |    |                  | CONVIDADOS        x |
|           -10    tocar    +10          | => |   (o quadro)     | (o) Ator A        > |
| -------O------------------------------ |    |                  | ELENCO DA TEMPORADA |
|  próximo  episódios  legendas  1x      |    |                  | (o) Ator C        > |
+----------------------------------------+    +------------------+---------------------+
```

Com o vídeo tocando, os rostos somem e fica só a palavra "Elenco", que aparece e some com os controles. Nada
abre sozinho. No picture-in-picture não aparece. Sem foto, vale a inicial, como na página da pessoa.

## 8. Decisões que são suas

**Decidido em 2026-12-21:** X-1, fazer a fase 1 nesta rodada, depois que a frente Temporadas entrar
na `dev`, em **dois lugares**, a pedido do Felipe:

- **Durante o filme, minimalista:** um botão discreto junto dos controles, que aparece e some com eles
  e abre o painel. Por isso X-3 vira **só o botão**: nada de rostos soltos sobre o quadro na pausa.
- **Na página do filme ou da série, na área da capa horizontal:** rosto, ator e personagem no lugar
  dos até 4 nomes em texto de hoje (o "bônus barato" da seção 6 passa a fazer parte da fase 1).

X-2, X-4 e X-6 seguem o padrão da tabela, até ele dizer outra coisa. X-5 (logo do TMDB) continua em
aberto. Onde os esboços da seção 7 mostram rostos ao pausar, vale o que está aqui.

| | Decisão | Meu padrão |
|---|---|---|
| X-1 | Fazer a fase 1 agora, depois da rodada de testes (P-4) ou não fazer | Fazer depois desta rodada de seis melhorias, e perguntar dela nos testes |
| X-2 | Nome. "X-Ray" é o nome do recurso da Amazon e promete cena | **Elenco** |
| X-3 | Rostos ao pausar, ou só a palavra | Rostos |
| X-4 | Perfil infantil: sem ficha, ou com a ficha que a página da pessoa já mostra | Sem ficha |
| X-5 | Pôr o logo do TMDB em Sobre e revisar a frase do aviso (a dos termos difere da que usamos, que é a da FAQ) | Sim, já, mesmo sem X-Ray |
| X-6 | TVmaze como reserva para séries sem TMDB | Não: outra fonte para manter, e só cobre séries |

## 9. O que não consegui confirmar
- **Como a Amazon monta os tempos do X-Ray.** Nenhuma fonte oficial.
- **Patentes.** A US 8,955,021 consta como ativa até 2032 e trata de dizer quem atua em cada cena. A
  fase 1 não divide em cenas. Não avaliei o alcance: pergunta para advogado antes de algo por cena.
- **Doações e o TMDB.** A [FAQ](https://developer.themoviedb.org/docs/faq) chama de comercial o projeto feito
  para gerar receita. Não é o Tutio, mas ninguém ali cita doações (Ko-fi, Sponsors): vale perguntar.
- **Termos do TMDB, palavra por palavra.** O site barrou meu acesso direto; li por uma ferramenta que
  resume a página (versão de 20/10/2023). Abra a página antes de decidir X-5.
- **Quanto a numeração do add-on difere da do TMDB**, e se ele traduz o nome do personagem. Precisa de
  chave: medir no começo da fase 1.
- **Legendas em português, e quantas fontes trazem legenda para surdos:** não medi.

Achado lateral, fora do X-Ray: o IntroDB poderia levar o "Pular abertura" (R-PLAY-9) às séries comuns,
que hoje no Android não têm nenhum. Merece estudo próprio.
