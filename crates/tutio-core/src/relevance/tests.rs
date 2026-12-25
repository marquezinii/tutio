use super::*;
use crate::aggregate::{AddonResult, CatalogRef};

// The searches themselves (which title comes first, on real answers) are in tests/search_eval.

fn fit(typed: &str, name: &str) -> Fit {
    Name::new(name).fit(&Name::new(typed))
}

fn typo(typed: &str, name: &str) -> Fit {
    Name::new(name).fit_with_typos(&Name::new(typed))
}

fn title(kind: &str, id: &str, name: &str, year: &str) -> MetaPreview {
    serde_json::from_value(serde_json::json!({
        "id": id, "type": kind, "name": name, "releaseInfo": year
    }))
    .unwrap()
}

fn row(addon: &str, kind: &str, data: Option<Vec<MetaPreview>>) -> SearchRow {
    SearchRow {
        catalog: CatalogRef {
            transport_url: format!("https://{addon}/manifest.json"),
            addon_name: addon.into(),
            kind: kind.into(),
            id: "top".into(),
            name: "Search".into(),
        },
        result: AddonResult {
            addon_name: addon.into(),
            addon_url: format!("https://{addon}/manifest.json"),
            outcome: match data {
                Some(data) => Outcome::Ok { data },
                None => Outcome::Err {
                    message: "down".into(),
                },
            },
        },
    }
}

fn known(list: &[(&str, &str, f64, &[&str])]) -> Known {
    list.iter()
        .map(|(kind, id, popularity, names)| {
            (
                ((*kind).to_owned(), (*id).to_owned()),
                Renown {
                    popularity: *popularity,
                    names: names.iter().map(|n| (*n).to_owned()).collect(),
                },
            )
        })
        .collect()
}

fn ids(top: &[MetaPreview]) -> Vec<&str> {
    top.iter().map(|m| m.id.as_str()).collect()
}

fn order(rows: &[SearchRow]) -> Vec<(&str, &str)> {
    rows.iter()
        .map(|r| (r.catalog.addon_name.as_str(), r.catalog.kind.as_str()))
        .collect()
}

/// Accents, capitals, punctuation, spaces and a leading article never count against a name.
#[test]
fn a_name_is_the_same_however_it_is_typed() {
    assert_eq!(fit("amelie", "Amélie"), Fit::Same);
    assert_eq!(fit("POKÉMON", "Pokemon"), Fit::Same);
    assert_eq!(fit("spiderman", "Spider-Man"), Fit::Same);
    assert_eq!(fit("mash", "M*A*S*H"), Fit::Same);
    assert_eq!(fit("its a sin", "It's a Sin"), Fit::Same);
    assert_eq!(fit("batman and robin", "Batman & Robin"), Fit::Same);
    assert_eq!(fit("office", "The Office"), Fit::SameButArticle);
    assert_eq!(
        fit("o poderoso chefao", "Poderoso Chefão"),
        Fit::SameButArticle
    );
    // An article alone is a name.
    assert_eq!(fit("la", "La"), Fit::Same);
    assert_eq!(fit("進撃の巨人", "進撃の巨人"), Fit::Same);
}

#[test]
fn a_name_answers_better_the_more_of_it_was_typed() {
    assert_eq!(
        fit("harry potter", "Harry Potter and the Goblet of Fire"),
        Fit::Opens
    );
    assert_eq!(fit("matrix", "The Matrix Reloaded"), Fit::Opens);
    assert_eq!(fit("breaking b", "Breaking Bad"), Fit::Typing);
    assert_eq!(fit("friends", "Friendship"), Fit::Typing);
    // A subtitle is a name too, also half typed.
    assert_eq!(fit("clone wars", "Star Wars: The Clone Wars"), Fit::Opens);
    assert_eq!(
        fit("dead reck", "Mission: Impossible - Dead Reckoning"),
        Fit::Typing
    );
    assert_eq!(
        fit("potter", "Harry Potter and the Goblet of Fire"),
        Fit::Inside
    );
    assert_eq!(fit("bad breaking", "Breaking Bad"), Fit::Scattered);
    assert_eq!(fit("breaking bad", "El Camino"), Fit::Unlike);
    // "it" is not inside "Italian": only whole words, or the start of one, count.
    assert_eq!(fit("office", "Backoffice Stories"), Fit::Unlike);
    assert_eq!(fit("", "Anything"), Fit::Unlike);
    assert_eq!(fit("dark", "!!!"), Fit::Unlike);
}

#[test]
fn a_slip_is_forgiven_except_in_a_short_word() {
    assert_eq!(typo("breking bad", "Breaking Bad"), Fit::SameNearly);
    assert_eq!(
        typo("braeking bad", "Breaking Bad"),
        Fit::SameNearly,
        "swapped"
    );
    assert_eq!(typo("strnger things", "Stranger Things"), Fit::SameNearly);
    assert_eq!(typo("strnger th", "Stranger Things"), Fit::OpensNearly);
    assert_eq!(typo("dark", "Bark"), Fit::Unlike);
    assert_eq!(typo("wandinha", "Wandjina!"), Fit::Unlike);
}

/// "ghost" is typed right (a film has that name), so "Ghosts" isn't taken for it.
#[test]
fn nothing_is_a_typo_when_something_matches_as_typed() {
    let rows = vec![
        row(
            "a",
            "movie",
            Some(vec![title("movie", "1", "Ghost", "1990")]),
        ),
        row(
            "a",
            "series",
            Some(vec![title("series", "2", "Ghosts", "2021")]),
        ),
    ];
    let entries = measure("ghost", &rows, &Known::new());
    let fits: Vec<Fit> = entries.iter().map(|e| e.fit).collect();
    assert_eq!(fits, [Fit::Same, Fit::Typing]);
}

/// Films of one add-on's row (id, name, year, popularity), as they stand out for `typed` with and
/// without TMDB's word.
fn stands_out(typed: &str, films: &[(&str, &str, &str, f64)]) -> (Vec<String>, Vec<String>) {
    let rows = || {
        let titles = films.iter().map(|(id, n, y, _)| title("movie", id, n, y));
        vec![row("a", "movie", Some(titles.collect()))]
    };
    let list: Vec<(&str, &str, f64, &[&str])> = films
        .iter()
        .map(|(id, _, _, fame)| ("movie", *id, *fame, &[][..]))
        .collect();
    let top = |known: &Known| {
        let (top, _) = arrange(typed, rows(), known);
        top.into_iter().map(|m| m.id).collect()
    };
    (top(&known(&list)), top(&Known::new()))
}

/// A sequel typed by its number is that film, however its name writes the number, and never the
/// first one ("dune2" is a slip away from "dune").
#[test]
fn a_sequel_typed_by_its_number_is_the_sequel() {
    const GODFATHER: &[(&str, &str, &str, f64)] = &[
        ("one", "The Godfather", "1972", 51.8),
        ("two", "The Godfather Part II", "1974", 26.8),
        ("three", "The Godfather Part III", "1990", 16.2),
    ];
    const DUNE: &[(&str, &str, &str, f64)] = &[
        ("one", "Dune", "2021", 116.4),
        ("two", "Dune: Part Two", "2024", 128.9),
        ("three", "Dune: Part Three", "2026", 358.4),
    ];
    const FROZEN: &[(&str, &str, &str, f64)] = &[
        ("one", "Frozen", "2013", 22.7),
        ("other", "Frozen", "2010", 4.9),
        ("two", "Frozen II", "2019", 14.8),
    ];
    const ROCKY: &[(&str, &str, &str, f64)] = &[
        ("one", "Rocky", "1976", 18.5),
        ("three", "Rocky III", "1982", 8.9),
        ("four", "Rocky IV", "1985", 9.6),
        ("two", "Rocky II", "1979", 8.4),
    ];
    const KILL_BILL: &[(&str, &str, &str, f64)] = &[
        ("one", "Kill Bill: Vol. 1", "2003", 30.0),
        ("two", "Kill Bill: Vol. 2", "2004", 22.0),
    ];
    const JOHN_WICK: &[(&str, &str, &str, f64)] = &[
        ("one", "John Wick", "2014", 40.0),
        ("four", "John Wick: Chapter 4", "2023", 35.0),
    ];
    const IMPOSSIBLE: &[(&str, &str, &str, f64)] = &[
        ("one", "Mission: Impossible", "1996", 12.5),
        ("two", "Mission: Impossible II", "2000", 10.4),
    ];
    // Little known by TMDB's count: its name has to do.
    const JURASSIC: &[(&str, &str, &str, f64)] = &[
        ("one", "Jurassic Park", "1993", 12.2),
        ("three", "Jurassic Park III", "2001", 0.6),
    ];
    for (typed, films, expected) in [
        ("the godfather 2", GODFATHER, "two"),
        ("godfather 3", GODFATHER, "three"),
        ("dune 2", DUNE, "two"),
        ("dune parte 2", DUNE, "two"),
        ("dune part ii", DUNE, "two"),
        ("frozen 2", FROZEN, "two"),
        ("rocky 2", ROCKY, "two"),
        ("rocky 4", ROCKY, "four"),
        ("kill bill 2", KILL_BILL, "two"),
        ("john wick 4", JOHN_WICK, "four"),
        ("mission impossible 2", IMPOSSIBLE, "two"),
        ("jurassic park 3", JURASSIC, "three"),
        ("jurassic park iii", JURASSIC, "three"),
        // By its own name, as before.
        ("rocky", ROCKY, "one"),
        ("rocky iv", ROCKY, "four"),
        ("dune", DUNE, "one"),
        // Half typed: a roman numeral or the start of a word.
        ("dune part t", DUNE, "two"),
    ] {
        let (with, without) = stands_out(typed, films);
        assert_eq!(with, [expected], "{typed}, with TMDB");
        // Without it a title far down its row never stands out, but the wrong film doesn't either.
        assert!(
            without.is_empty() || without == [expected],
            "{typed}, without TMDB: {without:?}"
        );
    }
    // Nobody has a second one: the first is still the best guess.
    let (with, _) = stands_out("squid game 2", &[("one", "Squid Game", "2021", 90.0)]);
    assert_eq!(with, ["one"]);
}

/// Films of one add-on's row as TMDB also names them (id, name, popularity, other names): what
/// stands out for `typed`.
fn stands_out_by_any_name(typed: &str, films: &[(&str, &str, f64, &[&str])]) -> Vec<String> {
    let titles = films.iter().map(|f| title("movie", f.0, f.1, "2000"));
    let rows = vec![row("a", "movie", Some(titles.collect()))];
    let names: Vec<_> = films.iter().map(|f| ("movie", f.0, f.2, f.3)).collect();
    let (top, _) = arrange(typed, rows, &known(&names));
    top.into_iter().map(|m| m.id).collect()
}

/// Neither when the sequel has a subtitle of its own ("Terminator 2: Judgment Day"), nor when it
/// is typed in the person's language, whose names only TMDB knows.
#[test]
fn a_sequel_with_a_subtitle_is_found_by_its_number_too() {
    const TERMINATOR: &[(&str, &str, f64, &[&str])] = &[
        ("one", "The Terminator", 60.0, &["O Exterminador do Futuro"]),
        (
            "genisys",
            "Terminator Genisys",
            30.0,
            &["O Exterminador do Futuro: Gênesis"],
        ),
        (
            "two",
            "Terminator 2: Judgment Day",
            50.0,
            &["O Exterminador do Futuro 2: O Julgamento Final"],
        ),
    ];
    const FURIOUS: &[(&str, &str, f64, &[&str])] = &[
        (
            "one",
            "The Fast and the Furious",
            45.0,
            &["Velozes e Furiosos"],
        ),
        (
            "three",
            "The Fast and the Furious: Tokyo Drift",
            30.0,
            &["Velozes e Furiosos: Desafio em Tóquio"],
        ),
        (
            "five",
            "Fast Five",
            35.0,
            &["Velozes & Furiosos 5: Operação Rio"],
        ),
    ];
    const STAR_WARS: &[(&str, &str, f64, &[&str])] = &[
        (
            "four",
            "Star Wars: Episode IV - A New Hope",
            60.0,
            &["Guerra nas Estrelas"],
        ),
        (
            "three",
            "Star Wars: Episode III - Revenge of the Sith",
            40.0,
            &[],
        ),
        ("first", "Star Wars", 50.0, &[]),
    ];
    for (typed, films, expected) in [
        ("terminator 2", TERMINATOR, "two"),
        ("terminator ii", TERMINATOR, "two"),
        ("exterminador do futuro 2", TERMINATOR, "two"),
        ("velozes e furiosos 5", FURIOUS, "five"),
        ("star wars 3", STAR_WARS, "three"),
        ("star wars iii", STAR_WARS, "three"),
        ("star wars episode 3", STAR_WARS, "three"),
        ("star wars episode iii", STAR_WARS, "three"),
        ("star wars episodio 3", STAR_WARS, "three"),
        ("star wars 4", STAR_WARS, "four"),
    ] {
        assert_eq!(stands_out_by_any_name(typed, films), [expected], "{typed}");
    }
    // The year of the film that was meant is no sequel.
    let dune = &[
        ("new", "Dune", 90.0, &[][..]),
        ("two", "Dune: Part Two", 95.0, &[][..]),
    ];
    assert_eq!(stands_out_by_any_name("dune 2021", dune), ["new"]);
}

/// Ten written "X" is not a one still being typed.
#[test]
fn a_number_is_typed_whole() {
    let films = &[
        ("one", "Saw", 40.0, &["Jogos Mortais"][..]),
        ("ten", "Saw X", 45.0, &["Jogos Mortais X"][..]),
    ];
    assert_eq!(stands_out_by_any_name("saw 10", films), ["ten"]);
    assert!(stands_out_by_any_name("saw 1", films).is_empty());
    assert_eq!(stands_out_by_any_name("jogos mortais 1", films), ["one"]);
}

/// What the second spelling makes of a name, and what it leaves alone.
#[test]
fn a_number_is_spelled_one_way() {
    let respelled = |name: &str| Name::new(name).respelled().words.join(" ");
    for (name, spelled) in [
        ("Gladiator II", "gladiator 2"),
        ("Kill Bill: Vol. 2", "kill bill 2"),
        ("John Wick: Chapter 4", "john wick 4"),
        ("O Poderoso Chefão: Parte II", "o poderoso chefao 2"),
        ("Duna: Parte Dois", "duna 2"),
        ("Dune, deuxième partie", "dune deuxieme partie"),
        ("Dead Reckoning Part One", "dead reckoning 1"),
        ("Star Wars: Episódio III", "star wars 3"),
        // A number word alone is a word, and the first word is the name's own.
        ("Ocean's Eight", "oceans eight"),
        ("V for Vendetta", "v for vendetta"),
        ("X-Men", "x men"),
        ("I, Robot", "i robot"),
        ("Part of Me", "part of me"),
    ] {
        assert_eq!(respelled(name), spelled);
    }
    let second =
        |typed: &str, name: &str| (Name::new(name).respelled()).fit(&Name::new(typed).respelled());
    // The name itself still counts: half of a word can look like a number.
    assert_eq!(second("american v", "American Vandal"), Fit::Unlike);
    assert_eq!(fit("american v", "American Vandal"), Fit::Typing);
    // A subtitle that is only a number opens nothing.
    assert!(second("2", "Dune: Part Two") < Fit::Opens);
}

/// "&" is the "and" of whatever language is typed.
#[test]
fn an_ampersand_is_an_and_in_every_language() {
    const FILMS: &[(&str, &str, &str, f64)] = &[
        ("robin", "Batman & Robin", "1997", 9.6),
        ("forever", "Batman Forever", "1995", 12.0),
        ("rick", "Rick and Morty", "2013", 60.0),
        ("lilo", "Lilo & Stitch", "2025", 30.0),
    ];
    for (typed, expected) in [
        ("batman e robin", "robin"),
        ("batman y robin", "robin"),
        ("batman et robin", "robin"),
        ("batman und robin", "robin"),
        ("batman & robin", "robin"),
        ("rick e morty", "rick"),
        ("rick & morty", "rick"),
        ("lilo e stitch", "lilo"),
    ] {
        let of = |id: &str| *FILMS.iter().find(|f| f.0 == id).unwrap();
        let films = [of(expected), of("forever")];
        let expected = vec![expected.to_owned()];
        assert_eq!(
            stands_out(typed, &films),
            (expected.clone(), expected),
            "{typed}"
        );
    }
    // Only between two words: this one is a letter of a name.
    assert_eq!(fit("et", "E.T. the Extra-Terrestrial"), Fit::Opens);
    assert_eq!(fit("and just like that", "E Just Like That"), Fit::Unlike);
}

/// Letters written joined are typed apart.
#[test]
fn joined_letters_are_typed_apart() {
    assert_eq!(fit("aeon flux", "Æon Flux"), Fit::Same);
    assert_eq!(fit("coeur", "Cœur"), Fit::Same);
    assert_eq!(fit("grosse", "Große"), Fit::Same);
}

/// The same title from two add-ons is one top result, as the first add-on (in the person's
/// order) sends it; each keeps its row, and both rows come before the rest.
#[test]
fn a_title_from_several_addons_is_one_top_result() {
    let rows = vec![
        row(
            "one",
            "movie",
            Some(vec![title("movie", "tt9", "El Camino", "2019")]),
        ),
        row(
            "one",
            "series",
            Some(vec![title("series", "tt1", "Breaking Bad", "2008–2013")]),
        ),
        row(
            "two",
            "movie",
            Some(vec![title("movie", "tmdb:9", "El Camino", "2019")]),
        ),
        row(
            "two",
            "series",
            Some(vec![title("series", "tmdb:1396", "Breaking Bad", "2008")]),
        ),
        // Another kind only this add-on uses.
        row(
            "three",
            "anime",
            Some(vec![title("anime", "x:1", "Breaking Bad", "2008")]),
        ),
    ];
    let (top, rows) = arrange("breaking bad", rows, &Known::new());
    assert_eq!(ids(&top), ["tt1"]);
    assert_eq!(
        order(&rows),
        [
            ("one", "series"),
            ("two", "series"),
            ("three", "anime"),
            ("one", "movie"),
            ("two", "movie")
        ]
    );
}

/// Two films can share a name and a year: the one that stands out is the one shown, not the
/// other one that happens to come first, in its own row or in another add-on's.
#[test]
fn the_top_result_is_never_its_namesake() {
    let film = |id: &str| title("movie", id, "Pinocchio", "2022");
    let k = known(&[("movie", "tt1", 2.0, &[]), ("movie", "tt2", 90.0, &[])]);
    let one = vec![row("one", "movie", Some(vec![film("tt1"), film("tt2")]))];
    assert_eq!(ids(&arrange("pinocchio", one, &k).0), ["tt2"]);

    let poster = |mut m: MetaPreview, from: &str| {
        m.poster = Some(from.into());
        m
    };
    let two = vec![
        row(
            "one",
            "movie",
            Some(vec![poster(film("tt1"), "one"), poster(film("tt2"), "one")]),
        ),
        row("two", "movie", Some(vec![poster(film("tt2"), "two")])),
    ];
    let (top, _) = arrange("pinocchio", two, &k);
    assert_eq!(ids(&top), ["tt2"]);
    assert_eq!(
        top[0].poster.as_deref(),
        Some("one"),
        "still as the first add-on sends it"
    );
}

/// Namesakes of the same kind are different titles, but only one can stand out: two on top
/// always are a film and something else.
#[test]
fn two_on_top_are_a_film_and_a_series() {
    let office = |id: &str, year: &str| title("series", id, "The Office", year);
    let rows = vec![row(
        "a",
        "series",
        Some(vec![office("us", "2005"), office("uk", "2001")]),
    )];
    assert_eq!(ids(&arrange("the office", rows, &Known::new()).0), ["us"]);

    let fargo = || {
        vec![
            row(
                "a",
                "movie",
                Some(vec![title("movie", "film", "Fargo", "1996")]),
            ),
            row(
                "a",
                "series",
                Some(vec![title("series", "show", "Fargo", "2014")]),
            ),
        ]
    };
    // Nobody can say which: both, the newer first.
    assert_eq!(
        ids(&arrange("fargo", fargo(), &Known::new()).0),
        ["show", "film"]
    );
    // One is far better known: it alone.
    let k = known(&[("movie", "film", 60.0, &[]), ("series", "show", 1.0, &[])]);
    assert_eq!(ids(&arrange("fargo", fargo(), &k).0), ["film"]);
    // TMDB counts a series' popularity several times over: 4 to 1 is a draw.
    let k = known(&[("movie", "film", 12.0, &[]), ("series", "show", 48.0, &[])]);
    assert_eq!(arrange("fargo", fargo(), &k).0.len(), 2);
}

/// The translated or original name TMDB knows counts like the add-on's own.
#[test]
fn a_translated_name_counts_as_the_name() {
    let rows = vec![
        row(
            "a",
            "movie",
            Some(vec![title("movie", "junk", "Pride & Prejudice", "2005")]),
        ),
        row(
            "a",
            "series",
            Some(vec![title("series", "w", "Wednesday", "2022")]),
        ),
    ];
    let k = known(&[
        ("movie", "junk", 25.0, &[]),
        ("series", "w", 40.0, &["Wandinha"]),
    ]);
    let (top, rows) = arrange("wandinha", rows, &k);
    assert_eq!(ids(&top), ["w"]);
    assert_eq!(order(&rows)[0], ("a", "series"));
}

/// Guesses that share nothing with what was typed never stand out, and don't move the rows.
#[test]
fn nothing_stands_out_when_nothing_convinces() {
    let rows = || {
        vec![
            row(
                "a",
                "movie",
                Some(vec![title("movie", "1", "Uncorked", "2020")]),
            ),
            row(
                "a",
                "series",
                Some(vec![title("series", "2", "Tadinha", "2018")]),
            ),
        ]
    };
    let (top, arranged) = arrange("wandinha", rows(), &Known::new());
    assert!(top.is_empty());
    assert_eq!(order(&arranged), [("a", "movie"), ("a", "series")]);
    let (top, _) = arrange("!!!", rows(), &Known::new());
    assert!(top.is_empty());
    assert!(arrange("x", Vec::new(), &Known::new()).0.is_empty());
}

/// Rows that failed or are empty go last, in the person's order, and none is dropped: the
/// screen tells "nothing found" from "add-ons out of reach" by them.
#[test]
fn failed_and_empty_rows_go_last() {
    let rows = vec![
        row("down", "movie", None),
        row("empty", "movie", Some(Vec::new())),
        row(
            "ok",
            "series",
            Some(vec![title("series", "1", "Dark", "2017")]),
        ),
    ];
    let (_, rows) = arrange("dark", rows, &Known::new());
    let names: Vec<&str> = order(&rows).into_iter().map(|(a, _)| a).collect();
    assert_eq!(names, ["ok", "down", "empty"]);
}

/// TMDB is asked about a handful of titles, each once, and never about kinds it doesn't have.
#[test]
fn only_the_likely_titles_are_worth_asking_about() {
    let many = |kind: &str| -> Vec<MetaPreview> {
        (0..20)
            .map(|i| title(kind, &format!("tt{i}"), &format!("Dark {i}"), "2017"))
            .collect()
    };
    let rows = vec![
        row("a", "movie", Some(many("movie"))),
        row("a", "series", Some(many("series"))),
        row("b", "movie", Some(many("movie"))),
        row("b", "channel", Some(many("channel"))),
    ];
    let asked = worth_asking("dark", &rows);
    assert_eq!(asked.len(), 2 * ASK_PER_KIND);
    let kinds: HashSet<&str> = asked.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(kinds, HashSet::from(["movie", "series"]));
    let once: HashSet<TitleKey> = asked.iter().map(key).collect();
    assert_eq!(once.len(), asked.len());
}
