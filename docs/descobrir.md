# Descobrir: "Para você"

Como o Tutio sugere títulos pelo gosto de um perfil, e como sabemos que não é uma lista
genérica. As regras são R-DESC-5 e R-DESC-7 a R-DESC-10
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

O teste falha se alguma pessoa cair abaixo do piso dela, se a página perder para "mais populares"
ou para "só o gênero favorito", se um motivo não for verdade ou se o que a pessoa larga voltar.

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
