# Descobrir: "Para você"

Como o Tutio sugere títulos pelo gosto de um perfil, e como sabemos que não é uma lista
genérica. As regras são R-DESC-5, R-DESC-7 a R-DESC-10 e R-DESC-16
([jornadas-regras-estados.md](product/jornadas-regras-estados.md)).

## Como funciona

```
o que o perfil fez ─► pesos por título ─► gosto ─► página (melhor opção + fileiras com motivo)
 (SQLite, aqui)        taste/mod.rs                     ▲ taste/suggest.rs
                                                        │
add-ons (por gênero) e TMDB (quando pode) ─► candidatos ┘  for_you.rs, guardados por perfil
```

- `crates/tutio-core/src/taste/`: puro, sem rede, sem banco e sem relógio. `mod.rs` transforma o
  histórico em pesos, `genres.rs` lê os gêneros de qualquer add-on e do TMDB, `suggest.rs` dá a
  nota, monta as fileiras e escolhe o motivo.
- `crates/tutio-core/src/for_you.rs`: junta tudo. `answer` responde só com o que está no aparelho
  (na hora, também sem internet); `refresh` pergunta por títulos novos e guarda.
- `crates/tutio-core/src/store/taste.rs`: as opiniões, os candidatos e o que se sabe dos títulos.
- `packages/ui/src/lib/forYou.svelte.ts` e `routes/for-you`: a página.

## Para hoje

"O que eu vejo agora?", respondido com o mesmo gosto e os mesmos títulos do Para você, mais o que
a pessoa já tem: Continuar assistindo, a biblioteca e as listas.

- `taste/tonight.rs`: puro. Uma vontade é uma regra sobre gêneros (o que faz um título ser dela, o
  que o tira e o que pesa um pouco para cada lado); o tempo compara a duração de um filme, de um
  episódio ou do que falta. Dá os títulos na ordem de mostrar, com alguns de sobra para "Ver outro".
  Um pequeno sorteio pela noite (`TURN`) reveza os que valem quase o mesmo.
- `for_you/tonight.rs`: `answer` responde com o que está no aparelho; `refresh` pede o que falta: as
  listas de uma vontade (guardadas para o aparelho todo, porque não dizem nada de quem pediu) e a
  página dos poucos títulos cuja duração ninguém disse. Sem ela, com limite de tempo, o título
  fica de fora.
- `packages/ui/src/lib/tonight.svelte.ts` e `routes/tonight`: a tela, que nunca troca sozinha um
  cartão que a pessoa já está lendo.

## O teste

`crates/tutio-core/tests/taste_eval` inventa oito pessoas, cada uma com um gosto que o código não
vê, sobre um catálogo congelado de 1.304 títulos reais (Cinemeta, 2026-12-21). Cada pessoa
"assiste" a parte do que gosta; o resto fica escondido. A pergunta: dos 20 primeiros títulos que a
página mostra, de quantos a pessoa gosta mesmo? Média de 12 sorteios:

| Pessoa | Ao acaso | Mais populares | Só o gênero favorito | **Para você** |
|---|---|---|---|---|
| Fã de terror | 10% | 9% | 57% | **67%** |
| Família com crianças | 16% | 17% | 42% | **73%** |
| Segue um ator | 6% | 5% | 3% | **21%** |
| Gosto misturado | 11% | 7% | 5% | **33%** |
| Histórico importado | 13% | 34% | 30% | **46%** |
| Larga tudo que é romance | 16% | 12% | 20% | **43%** |
| Uma maratona só | 13% | 4% | 4% | **57%** |
| Acabou de chegar | 11% | 10% | 57% | **62%** |
| Todas | 12% | 12% | 27% | **50%** |

Em sorteios que nunca foram usados para ajustar os números, o total também dá 50%.

Para hoje, a pergunta é: dos três cartões, em cada uma das sete vontades e sem limite de tempo, de
quantos a pessoa gosta mesmo? Ao lado, os três títulos mais conhecidos da mesma vontade (4
sorteios):

| Pessoa | Os mais conhecidos da vontade | **Para hoje** | Só a aposta certa |
|---|---|---|---|
| Fã de terror | 20% | **31%** | 32% |
| Família com crianças | 8% | **49%** | 46% |
| Segue um ator | 4% | **18%** | 29% |
| Gosto misturado | 13% | **31%** | 43% |
| Histórico importado | 25% | **21%** | 32% |
| Larga tudo que é romance | 7% | **29%** | 39% |
| Uma maratona só | 7% | **35%** | 39% |
| Acabou de chegar | 4% | **58%** | 71% |
| Todas | 11% | **34%** | 42% |

É menos que os 50% do Para você porque a vontade manda: pedir um documentário a quem só vê terror
não tem resposta certa. No Histórico importado os mais conhecidos ganham por pouco. O teste não põe
nada pela metade nem salvo, que na tela também ocupam lugar.

O teste falha se alguma pessoa cair abaixo do piso dela, se a página perder para "mais populares"
ou para "só o gênero favorito", se um motivo não for verdade ou se o que a pessoa larga voltar. E
também se o Para hoje, no total, não acertar mais que o dobro dos mais conhecidos da vontade ou
cair abaixo do piso dele.

```
cargo test -p tutio-core --test taste_eval -- --nocapture
cargo test -p tutio-core --test taste_eval pages_to_read -- --ignored --nocapture
```

O segundo comando escreve as páginas para ler com os olhos. Mudou os números de propósito?
Atualize a tabela aqui e os pisos em `tests/taste_eval/main.rs`.

## O que o teste não prova

- **As pessoas são inventadas.** O gosto delas segue gêneros, elenco, época e país; o de gente de
  verdade é mais estranho.
- **O TMDB ficou de fora.** O teste não mede o que as recomendações dele acrescentam. O formato das
  respostas reais é conferido à parte, na CI, que tem o token (`live_what_discover_asks`).
- **Quem segue um ator depende do TMDB.** Nenhum add-on lista títulos por pessoa, então sem o TMDB
  essa fileira só aparece se os catálogos trouxerem o elenco.
- Sem o TMDB, o idioma de um título é deduzido do país.
