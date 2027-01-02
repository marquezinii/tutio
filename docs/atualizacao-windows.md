# Atualização no Windows: como cada uso termina

O Tutio se atualiza sozinho e sem avisar. Para isso precisa de três coisas numa mesma vida do
programa: perguntar se há versão nova, baixar uns 38 MB e instalar com a janela fechada. Este
documento lista todo jeito de um uso acabar antes disso, o que acontecia e o que acontece agora.

O caso que motivou o estudo: a pessoa abre o Tutio, vai direto a um filme, assiste um pouco e
fecha, sem nunca ficar na home. Até 2026-12-21 essa pessoa nunca se atualizava.

Só vale para o Windows. No Android nada mudou: primeira verificação em 45 s, nenhum download nem
instalação com vídeo aberto.

## Como cada uso termina

| O que acontece | Antes | Agora |
|---|---|---|
| Abre, vai direto ao filme e fecha | Com vídeo aberto o download não começava; nova tentativa em 15 min. Não atualizava | Pergunta em cerca de 2 s, baixa durante o filme, termina depois de fechar e instala |
| Fecha em segundos | A verificação só vinha aos 45 s | Faz a verificação que faltou depois de fechar, baixa e instala |
| Fecha com o download pela metade | O pedaço ficava em disco para a próxima vez | A janela some na hora; o resto baixa sem janela, por até 3 min, e instala |
| Fecha com a rede parada ou lenta demais | Igual ao anterior | Desiste em 10 a 15 s; o pedaço fica e a próxima abertura continua dele |
| Abre de novo enquanto o fechado termina | O clique podia se perder (o programa só salvava, sem ouvir) | Janela nova em cerca de 1 s, no mesmo processo; a instalação é cancelada e fica para o próximo fechamento |
| Abre de novo enquanto o instalador roda | A versão nova abria se o clique viesse depois dos primeiros segundos | O Tutio não abre por cima: deixa um recado e o instalador abre a versão nova ao terminar |
| Windows desliga ou a sessão termina | O instalador nunca começa (seria morto no meio); o pacote esperava outro fechamento | Continua sem instalar. O pacote pronto entra no próximo fechamento; se ele também não vier, entra ao abrir (abaixo) |
| Processo morto (Gerenciador de Tarefas, queda de energia) | O mesmo: esperava um fechamento normal, que podia nunca vir | O mesmo do desligamento. Um download pela metade continua de onde parou |
| Computador dorme no meio do download | Conexão caía; nova tentativa em 15 min | Religa sozinho em 1, 3 e 8 s; depois disso, nova tentativa em 1 min |
| Rede limitada (celular como roteador) | Esperava, olhando a cada 15 min | Espera, olhando a cada 1 min; se a rede virar limitada no meio, o download para. "Verificar atualizações" baixa mesmo assim |
| Sem internet ao abrir, volta depois | Tentava em 15 min, 30 min, 1 h... | Olha a cada 1 min até a internet voltar, sem contar como falha |
| Antivírus segurando o pacote ao instalar | Tentava só no fechamento seguinte | Até 3 tentativas, com 3 s entre elas |
| Outro programa segurando um arquivo do Tutio | O instalador espera 30 s e desiste sem mudar nada | Igual, e agora vale também para o `Tutio.exe` e o desinstalador; a próxima abertura percebe e o próximo fechamento tenta de novo |
| Antivírus apaga o pacote pronto | Percebia na verificação seguinte, até 6 h depois | Percebe em até 1 min e baixa de novo, uma vez por uso |
| Instalação cortada no meio, ou que não conseguiu trocar só o `Tutio.exe` | Ficava com peças de duas versões | Percebe ao abrir (o desinstalador, gravado logo depois do último arquivo, é de outra versão) e conserta antes da janela. Sem o pacote em disco, baixa a mesma versão de novo e conserta ao fechar |
| A versão nova não consegue abrir os dados | Mostrava o aviso e encerrava: nunca mais se atualizava sozinha | Procura e baixa enquanto o aviso está na tela. Ficou pronta: fechar o aviso instala e abre a versão nova. Não ficou: a abertura seguinte continua o download |
| 3 instalações da mesma versão sem efeito | Parava de tentar, e só os Ajustes diziam | Para de tentar e avisa na home, com "Reiniciar e atualizar"; "Depois" esconde por 7 dias |
| O tutio.online responde, mas não com o arquivo de versões | Falhava sem tentar o segundo endereço, o do GitHub | Tenta o GitHub |
| Duas versões em seguida | Baixava a mais nova na verificação seguinte | Igual. Fechar no meio do download da segunda instala a primeira se a segunda não couber no tempo |
| Aberto por dias com um vídeo pausado | Nunca baixava | Baixa. Vídeo pausado com reserva cheia não precisa da rede. Instala ao fechar |

O que não mudou: assinatura conferida duas vezes (ao baixar e ao instalar), só https, nunca volta
para uma versão mais antiga, confere espaço em disco, deixa de baixar um pacote que falhou duas
vezes na assinatura, desiste depois de 3 instalações sem efeito, e tudo sem janela e sem pedir
permissão de administrador.

## O desenho

**Perguntar cedo.** A primeira pergunta sai 2 s depois de abrir. São poucos KB. Falhou: 1 min,
dobrando até 6 h.

**O vídeo sempre ganha** (`pace.rs`). A cada meio segundo o Tutio pergunta ao mpv quanto vídeo já
está guardado à frente:

| Situação | Download |
|---|---|
| Sem vídeo | Velocidade total (1 MB/s nos primeiros 10 s depois de abrir, para a home carregar) |
| Vídeo parado esperando dados, ou menos de 10 s guardados | Para: a conexão é solta, não só freada |
| Voltou a ter 20 s guardados | 1 MB/s |
| 60 s guardados, ou a reserva cheia | 4 MB/s |

Vale igual para torrent, porque a medida é a do player e não a da rede. Quando o vídeo fecha, o
download vai à velocidade total em até meio segundo.

**Fechar não é acabar** (`closing.rs`). A janela some, o som para, o progresso é salvo e enviado,
os torrents param. O processo continua sem janela só para terminar a atualização: no máximo 3 min;
15 s sem receber nada, desiste; depois de 10 s, se pela velocidade o resto não couber no tempo,
desiste na hora. Como é o mesmo processo, abrir de novo é só criar outra janela. Nunca há dois
processos no banco de dados, nem instalador por baixo de uma janela nova.

**Pacote que perdeu a vez** (`installs.rs`). Espera o próximo fechamento. Na segunda abertura em
que ainda está esperando, instala antes da janela e abre a versão nova. Uma vez só por versão: se
não der certo, volta a esperar o fechamento. Não instala já na primeira abertura porque a
instalação leva de 6 a 9 s sem nada na tela (medido, abaixo). Cobrar isso de quem só desligou o
computador ontem é pior do que esperar um fechamento, que quase sempre vem.

## O que foi recusado

| Alternativa | Por que não |
|---|---|
| Programa auxiliar separado, que termina o download | Dois processos disputando o pedaço baixado, o banco e o instalador. Um executável que se copia para a pasta temporária e baixa outro parece vírus para o antivírus |
| BITS (o serviço de downloads do Windows) | Usa só a sobra da rede, e pode levar horas; costuma ser desligado por programas de "limpeza"; antivírus desconfiam porque vírus também o usam |
| Tarefa agendada | Mexe na configuração do computador, sobra depois de desinstalar e pode disparar com o Tutio abrindo |
| Instalar ao entrar no Windows | Vira mais um programa na inicialização, na hora em que o computador está mais ocupado |
| Reiniciar sozinho quando ninguém está usando | Perde a página aberta e pode roubar o foco de outro programa |
| Só esconder a janela ao fechar | Gastaria a memória da página inteira; sem janela são cerca de 20 MB |

## Medidas

Em 2026-12-21, com uma cópia de teste (outro nome, outra chave, servidor local e um "instalador"
que só anota como foi chamado). O computador estava em uso, então os tempos são para mais.

| O quê | Resultado |
|---|---|
| Janela some ao fechar (na home, no filme, com o filme travado) | 2 a 10 ms |
| O caso do estudo, linha de 1,2 MB/s, 15 s de filme | 49% baixado no filme; instalador chamado 19 s depois de fechar |
| Filme de 4 Mbit/s numa linha que mal dá para ele | A atualização não baixou nada até o filme ter 20 s guardados |
| Abrir de novo enquanto termina | Janela em 0,2 s, home pintada em 1 s; o filme tocou de novo na janela nova |
| Memória do processo sem janela | 21 MB próprios |
| Linha que parou; linha de 60 KB/s | Desistiu 10,6 s e 10,5 s depois de fechar |
| Servidor da atualização fora do ar | Processo encerra 6 s depois de fechar |
| Processo morto a 4,4 MB | A abertura seguinte continuou dos 4,4 MB |
| Pacote pronto e processo morto duas vezes | A primeira abertura foi normal; a segunda chamou o instalador em 1,5 s, com a opção de reabrir |
| Abrir durante a instalação | O segundo Tutio saiu em 0,5 s e deixou o recado |

### Com um instalador de verdade

No mesmo dia, duas versões de um produto de teste ("TutioReviewTest", com pasta, chaves e servidor
próprios) feitas com o mesmo instalador do Tutio. Cada caso foi conferido pelos arquivos trocados,
pela versão do programa e pelo registro do Windows.

| O quê | Resultado |
|---|---|
| Assistir, fechar no meio do download | Versão nova no lugar 17 s depois de fechar: 12 s baixando, 5 s instalando. A abertura seguinte já é a nova, com `lib\` trocada, e o filme toca |
| Abrir durante a instalação | O segundo Tutio sai em menos de 0,3 s; a versão nova abre sozinha ao terminar, 1,5 a 6,5 s depois do clique |
| Arquivo de `lib\` preso por outro programa | O instalador desiste em 32 s sem mudar nada; a versão antiga abre; o fechamento seguinte instala em 7 s |
| Pacote que perdeu a vez, segunda abertura | 6,5 s do clique até a janela da versão nova (9 s com o computador ocupado) |
| "Reiniciar e atualizar" nas Configurações | 6,8 s do botão até a janela da versão nova |
| Instalador morto no meio | A abertura seguinte conserta: 7,3 s do clique até a janela |
| Só o `Tutio.exe` ficou velho | A abertura seguinte conserta: 6,8 s do clique até a janela |

Esse teste achou dois defeitos, corrigidos:

- Em 1 de cerca de 35 instalações, o instalador trocou tudo menos o programa e disse que deu certo.
  A causa não foi descoberta: repetir a situação não trouxe o erro de volta. Antes, o Tutio usaria
  peças de duas versões até o fechamento seguinte; agora conserta ao abrir.
- O sinal de "instalação cortada" era a versão listada no Windows. Ela pode ficar velha mesmo com
  tudo instalado (visto num computador real), e cada atualização boa seria instalada de novo ao abrir.
  O sinal agora é a versão do desinstalador.

Não foi medido com o Windows desligando de verdade. A rede limitada e a falta de internet só têm
testes de unidade ou leitura do código.

### Revisão de 2027-01-02

Uma cópia de teste sem as correções e outra com elas, contra o mesmo servidor local e o "instalador"
que só anota como foi chamado:

| O quê | Antes | Agora |
|---|---|---|
| O primeiro endereço responde com uma página qualquer | 3 perguntas a ele, nenhuma ao segundo; não atualiza | Pergunta ao segundo, baixa e instala ao fechar |
| Os dados não abrem (migração que falha) | Encerra sem perguntar por versão nova | Baixa com o aviso na tela; ao fechá-lo, chama o instalador em 0,3 s, com a opção de reabrir. Desiste depois de 3 instalações sem efeito |
| Pacote pronto apagado com as Configurações abertas | Não voltou em 75 s: a tela percebia primeiro e a falta se perdia | De volta em 60 s |
| Instalação pela metade e sem o pacote | "Atualizado"; ficava pela metade | Baixa a mesma versão e instala ao fechar |

E o gancho do instalador, compilado com o NSIS do Tauri (tauri-cli 2.13.1) e arquivos presos de
propósito: com o `uninstall.exe` preso por 5 s, antes ele dizia que deu certo e deixava o antigo (e o
Tutio instalava tudo de novo ao abrir); agora espera e troca tudo. Preso por 40 s, desiste em 30 s sem
mudar nada.

E o caminho inteiro com dois instaladores de verdade, de uma cópia com outro nome, outro programa e
outro identificador (compilação de desenvolvimento), ao lado do Tutio instalado:

| O quê | Resultado |
|---|---|
| Fechar com a versão nova pronta | Instalada cerca de 11 s depois, com os ajustes mantidos |
| `libmpv-2.dll` preso em três fechamentos | Nada muda em nenhum; na abertura seguinte, o aviso na home em 2 s |
| "Reiniciar e atualizar" no aviso, ainda preso | Depois dos 30 s de espera, a versão antiga reabre e o aviso continua |
| O mesmo botão, com o arquivo livre | Versão nova instalada e aberta em cerca de 11 s; o aviso some |

## O que ainda pode falhar

- Um Tutio que cai sozinho (não só não abre os dados) antes dos 2 s da primeira pergunta não se
  conserta: é preciso reinstalar pelo site.
- O instalador do Tauri fecha um Tutio aberto antes de copiar. Em 1 de cerca de 200 testes ele
  desistiu nessa hora, sem mudar nada; a causa não foi descoberta. Ao fechar, a vez seguinte
  resolve. Em "Reiniciar e atualizar", o Tutio não volta a abrir sozinho.
- Windows desligar no exato momento em que o instalador grava o `Tutio.exe`: o programa pode não
  abrir mais, e quem não abre não se conserta. É preciso reinstalar pelo site.
- Os recados entre o Tutio e o instalador dependem do instalador da versão nova. Valem a partir da
  segunda atualização que tiver este código.
- Por cerca de 1 s, enquanto o `Tutio.exe` é gravado, o Windows se recusa a abrir o programa e quem
  clica pode ver um erro do próprio Windows. Clicar de novo funciona.
- O recado de reabrir é conferido no fim da instalação. Um clique nos últimos instantes pode ficar
  sem resposta; clicar de novo abre.

## O que muda na contagem do site

O site conta os pedidos do arquivo de versões como medida aproximada de uso. Antes, um uso menor que
45 s não contava. Agora quase todo uso no Windows conta, inclusive os de poucos segundos, e uma
pergunta que falha se repete mais cedo. **A partir da versão com esta mudança o número do Windows sobe
sem que haja mais gente usando.** Não compare o antes com o depois; comece uma nova linha de base.
