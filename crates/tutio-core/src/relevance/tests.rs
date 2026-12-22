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
            addon_id: addon.into(),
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
