# Seis melhorias: busca, temporadas, som, X-Ray, atualização e Descobrir

Pedido do mantenedor em 2026-12-21, para fazer direto (sem rodada de perguntas). Este documento
guarda o que foi decidido antes de construir e as fronteiras entre as frentes. Cada frente
acrescenta aqui, na sua seção, o que descobriu e o que mudou de ideia.

## 1. Busca: o que a pessoa quer vem primeiro

**Hoje:** uma fileira por catálogo, na ordem dos add-ons, e o Cinemeta lista filmes antes de
séries. "breaking bad" mostra "El Camino" e filmes soltos antes da série. As respostas do
Cinemeta não trazem popularidade nem nota, só nome, ano e a posição na lista.

**Decisão:**
- Uma regra no core (`tutio_core`, com testes) dá uma nota de relevância a cada resultado em
  relação ao que foi digitado e ordena as fileiras pela melhor nota, sem ordem fixa de tipo.
- Sinais: o nome (igual, começa com, palavras inteiras, sem acento nem pontuação nem artigo), a
  posição que o add-on deu, e a popularidade do TMDB quando dá para perguntar (token no build e
  "Títulos e capas no seu idioma" ligado: o mesmo interruptor de sempre). O TMDB também resolve o
  nome traduzido ("la casa de papel" → Money Heist). Ele nunca segura a busca: tempo curto e, sem
  resposta, valem os outros sinais.
- Tela: um destaque **"Melhor resultado"** (arte larga, tipo, ano, Assistir/abrir) quando a regra
  tem confiança, depois as fileiras na ordem de relevância, e um filtro Tudo / Filmes / Séries.
  Empate de verdade (Fargo, o filme e a série) mostra os dois no topo, não esconde um.

**O que ficou diferente ao construir** (regra R-DESC-4):
- **O texto digitado nunca vai ao TMDB.** O site diz que o TMDB recebe "o código do título e o
  idioma"; mandar a busca (`/search/multi`) tornaria isso falso. O core pergunta pelo código dos
  poucos títulos prováveis (até 4 filmes e 4 séries) e recebe popularidade, nome traduzido e nome
  original. O custo: o TMDB ajuda a ordenar o que os add-ons acharam, mas não acha um título que
  nenhum add-on mandou.
- Popularidade de série no TMDB é inflada em relação a filme (cada episódio soma): dividida por 4
  antes de comparar.
- Com "Todos", cada catálogo é uma fileira horizontal; com um filtro ou um catálogo só, a grade
  inteira.
- **Medição** (`tests/search_eval`, respostas reais do Cinemeta de 2026-12-21). Os números da
  regra foram escolhidos olhando 86 buscas, então acertar todas não prova nada. Em outras 63,
  com o título esperado escrito antes de buscar e a regra já pronta (62 contam), o esperado vem
  primeiro em **58 com o TMDB** e **46 sem ele** (aparece, sozinho ou ao lado de outro, em 56);
  antes eram 31.
- **O que ainda erra:** sem o TMDB, dois títulos de mesmo nome aparecem lado a lado com o mais novo
  primeiro, e muitas vezes o famoso é o mais velho (Titanic, Joker). Nome em português que o
  Cinemeta não reconhece ("ainda estou aqui") depende do nome traduzido do TMDB, que essa medição
  não tinha.
- **Não medido:** o TMDB de verdade. A popularidade usada é a cópia que o Cinemeta guarda, e os
  nomes traduzidos das 86 buscas foram escritos à mão.

## 2. Temporadas: um seletor, não uma parede de botões

**Hoje:** um botão por temporada, quebrando em várias linhas.

**Decisão:** um botão só ("Temporada 2 ▾") que abre uma caixa com as temporadas, quantos
episódios cada uma tem e quanto já foi visto; na tela do celular, a mesma lista sobe de baixo. Com
uma temporada só, vira título, sem caixa. Temporada longa mostra os primeiros episódios (sempre
incluindo o próximo a ver) e "Mostrar todos". O mesmo componente vale no painel de episódios do
player. Teclado e leitor de tela completos.

**Feito (2026-12-21), e o que mudou de ideia** (regra R-LIB-9, `SeasonPicker.svelte`):
- **Longa = mais de 16 episódios, mostra 10.** Medido nas páginas de verdade: um episódio ocupa
  uns 130 px, então 10 são duas telas. As temporadas comuns (Breaking Bad: 7 a 16) aparecem
  inteiras; as de 20 e poucos (Grey's Anatomy) e as de novela e anime (One Piece: até 194) não.
- **A parte mostrada começa onde a pessoa está, não sempre no episódio 1.** Quem está no 150 de
  194 veria 150 linhas antes do próximo. Ela começa no episódio anterior ao próximo a ver; os de
  antes ficam atrás de um "Mostrar todos" em cima, os de depois atrás de um embaixo. Marcar
  episódios na página não tira linhas do lugar: só estica até o próximo.
- **No player a lista cobre os episódios dentro do painel**, também no celular: uma caixa solta
  seria cortada pela borda do painel, e uma folha de baixo não cabe com o celular deitado. O botão
  tomou o lugar do título "Episódios". Esquerda e Direita nele continuam trocando de temporada.
- **Clicar fora só fecha a caixa**: ela fica em cima dos episódios, e o clique tocaria um deles.
- Fotos de episódio que o add-on anuncia e não tem (One Piece no Cinemeta) viram a caixa lisa, não
  o ícone de imagem quebrada.
- No Android, Voltar com a lista de temporadas aberta no player fechava o painel inteiro; resolvido
  com o painel do elenco (seção 4), que precisava do mesmo "voltar um passo".
- **Ficou:** "Marcar temporada como vista" marca também episódios
  que ainda não saíram, como antes.

## 3. Som

**Hoje:** Windows entrega ao mpv com tudo no padrão, e "normalizar" é um `dynaudnorm`; Android
ignora volume acima de 100% e "normalizar"; o navegador não trata nada.

**Decisão:** medir antes de mexer (loudness EBU R128, pico real, diálogo contra efeitos no downmix
de 5.1 para estéreo) e guardar a medição como teste repetível. O padrão continua fiel ao arquivo,
corrigindo só o que é defeito (diálogo baixo no downmix, distorção acima de 100%). Por cima, um
**modo de som** com o mesmo significado nos três: Original, Vozes mais claras, Noite. `normalize`
salvo por versões antigas continua valendo. No navegador, só o que o CORS permite, sem fingir.

**Como ficou** (números e como medir de novo em [`docs/som.md`](../../som.md), regra em R-PLAY-13):
- A medição desmentiu uma suposição: o diálogo **não** some no downmix (muda menos de 0,5 dB). O
  defeito era distorção, ao juntar 5.1 em estéreo e acima de 100%, e é só isso que o padrão corrige.
- Em estéreo não há como separar a voz: ali "Vozes mais claras" só suaviza as cenas altas, e o texto
  da opção diz isso.
- `normalize` ligado virou Noite. O Android passou a ir até 130%, como o Windows.
- Dolby/DTS direto para o receiver entrou no Windows como opção desligada por padrão.
- No navegador os modos dependem de cada fonte: o player pergunta ao servidor e só então os mostra.

## 4. X-Ray: estudo

Entrega é o **estudo**: o que dá para fazer com dados reais, de onde vêm, licença, custo,
privacidade, e uma proposta em fases com esboço de tela. Nada de código do produto nesta rodada.

**Entregue:** [estudo](2026-12-21-xray-estudo.md). Recomenda "Elenco" no player, por filme e por
episódio, com o TMDB, e não prometer "quem está em cena": não há dado aberto disso, as legendas dão
pista fraca, e os termos do TMDB e a lei de dados barram reconhecer rostos.

**Fase 1 aprovada e feita no mesmo dia:** o elenco no player e na página do título (regra R-DESC-6).
O que ela acabou sendo está no fim da seção 6 do estudo.

## 5. Atualização no Windows

**Hoje:** a primeira procura espera 45 s; com vídeo aberto o download não começa e só se olha de
novo em 15 min. Quem abre, vai direto ao filme e fecha nunca se atualiza.

**Decisão:** procurar logo ao abrir; baixar também durante o vídeo, devagar e cedendo a vez
quando o player precisa da rede; ao fechar com o download pela metade, a janela some na hora e o
resto termina por trás, com limite de tempo; pacote pronto que não instalou (Windows desligado,
processo morto) entra na primeira chance seguinte. Nunca instala com vídeo aberto, nunca atrapalha
abrir de novo. Só Windows: as regras do Android ficam como estão.

**Como ficou:** a "primeira chance seguinte" de um pacote pronto é o próximo fechamento. Só na
segunda abertura em que ele ainda espera a instalação vem antes da janela, porque leva de 7 a 12 s
sem nada na tela. O resto do download termina no mesmo processo, sem janela, e não num programa
auxiliar. Estudo, medidas e alternativas recusadas: `docs/atualizacao-windows.md`.

## 6. Descobrir

**Hoje:** "Explorar" navega catálogos por tipo, lista e gênero; nada olha para o gosto.

**Decisão:** o menu ganha **Descobrir**, com duas abas: **Para você** (nova, `/for-you`) e
**Explorar** (a de hoje, `/discover`, endereços iguais).
- O gosto é calculado **no aparelho**, por perfil, com o que já está guardado: terminou,
  abandonou cedo, quantos episódios, biblioteca, listas, há quanto tempo. Nada é enviado como
  perfil a ninguém.
- Cada fileira diz o motivo com um fato verdadeiro ("Porque você terminou Dark", "Com Pedro
  Pascal"), nunca um rótulo genérico. Não repete o que já foi visto nem o que já está na
  biblioteca, varia, e "Não tenho interesse" muda o resultado.
- Fontes: recomendações do TMDB quando dá para perguntar; sem ele, os catálogos dos add-ons por
  gênero, ordenados pelo gosto.
- Sem histórico: a pessoa escolhe alguns títulos de que gosta e a página já funciona.
- Um teste com perfis de mentira prova que ganha de "os mais populares".

**O que ficou diferente ao construir** (regras R-DESC-5 e R-DESC-7 a R-DESC-10, [descobrir.md](../../descobrir.md)):
- **Medição** (`tests/taste_eval`, 1.304 títulos reais): dos 20 primeiros títulos, a pessoa gosta de
  **50 %** em média, contra 27 % de "só o gênero favorito" e 12 % de "os mais populares".
- A página abre com **uma** sugestão grande e o motivo dela, não com mais uma parede de fileiras.
- **Histórico importado** chega todo com a mesma data. Contado como se fosse de hoje, ele afogava o
  que a pessoa vê de verdade; agora a data não vale e o conjunto tem um teto.
- As opiniões ("não tenho interesse" e os títulos escolhidos) ficam no aparelho e vão no backup,
  mas não sincronizam: isso pede uma migração no Supabase, fora desta rodada.
- **Perfil infantil:** o filtro vale também para os títulos em que o gosto se baseia, então um
  motivo nunca cita um título escondido, e para as opiniões em "Ajustar".
- "Explorar" em alemão virou "Stöbern": "Entdecken" agora é a seção inteira.
- **Não testado:** o TMDB de verdade (não há token nesta máquina).

## Fronteiras

| Frente | Dona de |
|---|---|
| Busca | `routes/search`, regra de relevância no core, comando `search` (shell e web) |
| Temporadas | `routes/detail`, `EpisodesPanel.svelte`, o seletor novo |
| Som | `tutio-player`, `playback/prefs.rs`, `player_prefs.rs`, plugin de vídeo do Android, `webPlayer.ts`, a parte de som de Ajustes e do player |
| X-Ray | só o documento do estudo |
| Atualização | `apps/desktop` (`updater.rs`, `download.rs`), `shell/update.rs` e o laço em `shell/lib.rs` |
| Descobrir | `/for-you`, `TitleBar`/`BottomNav`, o módulo de gosto no core |

Compartilhados, com mudanças mínimas: `i18n/*.ts`, `commands.ts`, `mock.ts`, `tmdb.rs`,
`tmdb_service.rs`, `docs/product/jornadas-regras-estados.md`, `GLOSSARY.md`.

Fora desta rodada: migração no Supabase, deploy, release.
