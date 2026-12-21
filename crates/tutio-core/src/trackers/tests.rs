//! The trackers against fake Trakt, SIMKL and tutio.online servers: no live calls.

use std::sync::Mutex;

use serde_json::{Value, json};
use wiremock::matchers::{
    body_json, body_string, body_string_contains, header, method, path, query_param,
};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::AddonClient;
use crate::store::SEEDED_PROFILE as P;

const CLIENT: &str = "fake-client-id";
/// `CLIENT` in a form body.
const CLIENT_FORM: &str = "fake%2Dclient%2Did";

fn imdb(id: &str) -> Id {
    Id::Imdb(id.into())
}

// ---- rules without a network ---------------------------------------------------------------

/// C-5: only IMDb and TMDB ids, as movies or as a series' episodes.
#[test]
fn only_imdb_and_tmdb_titles_are_known_to_the_services() {
    let cases = [
        ("tt0111161", "movie", Some(Target::Movie(imdb("tt0111161")))),
        ("tmdb:278", "movie", Some(Target::Movie(Id::Tmdb(278)))),
        (
            "tt0903747:1:2",
            "series",
            Some(Target::Episode {
                show: imdb("tt0903747"),
                season: 1,
                number: 2,
            }),
        ),
        (
            "tmdb:1396:0:3",
            "series",
            Some(Target::Episode {
                show: Id::Tmdb(1396),
                season: 0,
                number: 3,
            }),
        ),
        ("kitsu:1376", "series", None),
        ("kitsu:1376:1:1", "series", None),
        ("mal:5114", "movie", None),
        ("tt", "movie", None),
        ("ttabc", "movie", None),
        ("tmdb:0", "movie", None),
        ("tmdb:x", "movie", None),
        // A whole series, or a movie written like an episode: neither is a video they know.
        ("tt0903747", "series", None),
        ("tt0111161:1:1", "movie", None),
        ("tt0903747:1", "series", None),
        ("tt0903747:a:2", "series", None),
        ("tt0111161", "tv", None),
        ("", "movie", None),
    ];
    for (id, kind, want) in cases {
        let got = Target::parse(id, kind);
        assert_eq!(got, want, "{id} {kind}");
        if let Some(t) = got {
            assert_eq!(t.video_id(), id, "round trip");
            assert_eq!(t.meta_type(), kind);
        }
    }
    let ep = Target::parse("tmdb:1396:2:5", "series").unwrap();
    assert_eq!(ep.meta_id(), "tmdb:1396");
}

/// The services' ids: IMDb's first, as Cinemeta keys by it; TMDB's as a number or as text.
#[test]
fn ids_from_the_services_prefer_imdb() {
    assert_eq!(
        Id::from_remote(&json!({"imdb": "tt1", "tmdb": 5})),
        Some(imdb("tt1"))
    );
    assert_eq!(
        Id::from_remote(&json!({"imdb": null, "tmdb": 5})),
        Some(Id::Tmdb(5))
    );
    assert_eq!(
        Id::from_remote(&json!({"tmdb": "27205"})),
        Some(Id::Tmdb(27205))
    );
    assert_eq!(Id::from_remote(&json!({"trakt": 3, "slug": "x"})), None);
    assert_eq!(Id::from_remote(&json!({"imdb": "nm1"})), None);
}

#[test]
fn bodies_name_movies_and_episodes_the_way_both_services_read_them() {
    let ep = Target::parse("tt0903747:1:2", "series").unwrap();
    assert_eq!(
        ep.scrobble_body(Service::Trakt, 0.4567),
        json!({"show": {"ids": {"imdb": "tt0903747"}}, "episode": {"season": 1, "number": 2}, "progress": 45.67})
    );
    let movie = Target::Movie(Id::Tmdb(27205));
    assert_eq!(
        movie.scrobble_body(Service::Trakt, 2.0),
        json!({"movie": {"ids": {"tmdb": 27205}}, "progress": 100.0})
    );
    assert_eq!(
        movie.scrobble_body(Service::Simkl, 0.5)["movie"]["ids"]["tmdb"],
        json!("27205")
    );
    let items = [
        (Target::parse("tt1:1:1", "series").unwrap(), 0),
        (movie.clone(), 86_400),
        (Target::parse("tt1:2:1", "series").unwrap(), 0),
        (Target::parse("tt1:1:2", "series").unwrap(), 0),
    ];
    let at = "1970-01-01T00:00:00+00:00";
    assert_eq!(
        history_body(Service::Trakt, &items),
        json!({
            "movies": [{"ids": {"tmdb": 27205}, "watched_at": "1970-01-02T00:00:00+00:00"}],
            "shows": [{"ids": {"imdb": "tt1"}, "seasons": [
                {"number": 1, "episodes": [{"number": 1, "watched_at": at}, {"number": 2, "watched_at": at}]},
                {"number": 2, "episodes": [{"number": 1, "watched_at": at}]}
            ]}]
        })
    );
}

/// Each change of the player is told once; the periodic saves, the next episode queued at 0
/// and a second stop of a finished video say nothing.
#[test]
fn the_player_is_told_to_the_services_once_per_change() {
    use Playback::*;
    let mut s = Scrobbler::default();
    let v = "tt1:1:1";
    assert_eq!(s.step(P, v, 0.0, Playing), None, "queued at the start");
    assert_eq!(s.step(P, v, 0.1, Playing), Some(Scrobble::Start));
    assert_eq!(s.step(P, v, 0.2, Playing), None);
    assert_eq!(s.step(P, v, 0.2, Paused), Some(Scrobble::Pause));
    assert_eq!(s.step(P, v, 0.2, Paused), None);
    assert_eq!(s.step(P, v, 0.2, Playing), Some(Scrobble::Start));
    assert_eq!(s.step(P, v, 0.95, Stopped), Some(Scrobble::Stop));
    assert_eq!(s.step(P, v, 1.0, Stopped), None, "the exit after the end");
    // Never played here and left early: nothing to say.
    assert_eq!(s.step(P, "tt2", 0.3, Stopped), None);
    assert_eq!(s.step(P, "tt2", 0.3, Paused), None);
    // Skipped to the end and left: watched all the same.
    assert_eq!(s.step(P, "tt3", 0.97, Stopped), Some(Scrobble::Stop));
    // Watching a finished one again counts again.
    assert_eq!(s.step(P, v, 0.05, Playing), Some(Scrobble::Start));
    assert_eq!(s.step(P, v, 0.99, Stopped), Some(Scrobble::Stop));
    // Another profile playing the same video is another viewing.
    assert_eq!(s.step(P, "tt4", 0.5, Playing), Some(Scrobble::Start));
    assert_eq!(s.step(P + 1, "tt4", 0.5, Playing), Some(Scrobble::Start));
    // A new video replaces the last one: its stop no longer belongs to the old one.
    assert_eq!(s.step(P + 1, "tt5", 0.5, Playing), Some(Scrobble::Start));
    assert_eq!(s.step(P + 1, "tt4", 0.5, Stopped), None);
    assert_eq!(s.step(P, v, f64::NAN, Playing), None);
}

#[test]
fn failed_marks_wait_longer_each_time() {
    assert_eq!(backoff(0), 60);
    assert_eq!(backoff(1), 120);
    assert_eq!(backoff(20), 6 * 3600);
}

// ---- against fake servers ------------------------------------------------------------------

struct Fake {
    server: MockServer,
    store: Mutex<Store>,
    trackers: Trackers,
}

async fn fake() -> Fake {
    let server = MockServer::start().await;
    let client = AddonClient::default();
    let trakt = Trakt::new(client.clone(), CLIENT)
        .with_bases(&server.uri(), &format!("{}/auth", server.uri()));
    let simkl = Simkl::new(client, CLIENT).with_base(&server.uri());
    Fake {
        server,
        store: Mutex::new(Store::open_in_memory().unwrap()),
        trackers: Trackers::new(Some(trakt), Some(simkl)),
    }
}

impl Fake {
    fn connect(&self, service: Service, expires_at: Option<i64>) {
        self.store
            .lock()
            .unwrap()
            .connect_tracker(
                P,
                service.as_str(),
                "fake-access",
                Some("fake-refresh"),
                expires_at,
                Some("ana"),
            )
            .unwrap();
    }

    fn account(&self, service: Service) -> crate::store::TrackerAccount {
        self.store
            .lock()
            .unwrap()
            .tracker_account(P, service.as_str())
            .unwrap()
            .unwrap()
    }

    async fn bodies(&self, at: &str) -> Vec<Value> {
        self.server
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.url.path() == at)
            .map(|r| serde_json::from_slice(&r.body).unwrap_or(Value::Null))
            .collect()
    }

    fn queued(&self, service: Service) -> i64 {
        self.store
            .lock()
            .unwrap()
            .queued_tracker_marks(P, service.as_str())
            .unwrap()
    }
}

fn tokens_json(access: &str) -> Value {
    json!({
        "access_token": access, "token_type": "bearer", "expires_in": 604_800,
        "refresh_token": format!("{access}-refresh"), "scope": "public", "created_at": 1_000
    })
}

/// C-2: Trakt's device flow on its auth host, with the public client id and no secret.
#[tokio::test]
async fn trakt_connects_through_the_device_flow() {
    let f = fake().await;
    Mock::given(method("POST"))
        .and(path("/auth/oauth/device/code"))
        .and(header("trakt-api-key", CLIENT))
        .and(body_json(json!({"client_id": CLIENT})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": "fake-device", "user_code": "5055CC52",
            "verification_url": "https://auth.trakt.tv/activate", "expires_in": 600, "interval": 5
        })))
        .mount(&f.server)
        .await;
    let code = f.trackers.device_code(Service::Trakt).await.unwrap();
    assert_eq!(
        (code.user_code.as_str(), code.verification_url.as_str()),
        ("5055CC52", "https://auth.trakt.tv/activate")
    );
    assert_eq!((code.interval, code.expires_in), (5, 600));

    // Not yet approved: Trakt answers 400 with no body.
    let pending = Mock::given(method("POST"))
        .and(path("/auth/oauth/device/token"))
        .respond_with(ResponseTemplate::new(400))
        .up_to_n_times(1)
        .mount_as_scoped(&f.server)
        .await;
    let poll = f
        .trackers
        .poll(&f.store, P, Service::Trakt, &code.device_code);
    assert_eq!(poll.await.unwrap(), Connecting::Pending);
    drop(pending);

    Mock::given(method("POST"))
        .and(path("/auth/oauth/device/token"))
        .and(body_json(
            json!({"code": "fake-device", "client_id": CLIENT}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens_json("fake-a1")))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/users/settings"))
        .and(header("authorization", "Bearer fake-a1"))
        .and(header("trakt-api-version", "2"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"user": {"username": "ana"}})),
        )
        .mount(&f.server)
        .await;
    let poll = f
        .trackers
        .poll(&f.store, P, Service::Trakt, &code.device_code);
    assert_eq!(poll.await.unwrap(), Connecting::Connected);
    let a = f.account(Service::Trakt);
    assert_eq!(a.access_token, "fake-a1");
    assert_eq!(a.refresh_token.as_deref(), Some("fake-a1-refresh"));
    assert_eq!(a.expires_at, Some(605_800));
    assert_eq!(a.username.as_deref(), Some("ana"));
    // The exchange carries the code and the public id, never a secret.
    for body in f.bodies("/auth/oauth/device/token").await {
        assert_eq!(body, json!({"code": "fake-device", "client_id": CLIENT}));
    }
}

#[tokio::test]
async fn trakt_poll_answers_map_to_what_settings_shows() {
    let f = fake().await;
    for (status, want) in [
        (429, Connecting::SlowDown),
        (410, Connecting::Expired),
        (409, Connecting::Expired),
        (404, Connecting::Expired),
        (418, Connecting::Denied),
    ] {
        let _m = Mock::given(method("POST"))
            .and(path("/auth/oauth/device/token"))
            .respond_with(ResponseTemplate::new(status))
            .mount_as_scoped(&f.server)
            .await;
        let got = f
            .trackers
            .poll(&f.store, P, Service::Trakt, "fake-device")
            .await;
        assert_eq!(got.unwrap(), want, "{status}");
    }
    // Trakt down: an error Settings can say, not a stuck "pending".
    let _m = Mock::given(method("POST"))
        .and(path("/auth/oauth/device/token"))
        .respond_with(ResponseTemplate::new(503))
        .mount_as_scoped(&f.server)
        .await;
    let err = f.trackers.poll(&f.store, P, Service::Trakt, "x").await;
    assert!(matches!(err, Err(Error::Status(_, 503))));
}

/// R-TRK-6: a kids profile connects nothing, and a profile marked kids after connecting sends
/// nothing.
#[tokio::test]
async fn a_kids_profile_connects_and_sends_nothing() {
    let f = fake().await;
    let kid = {
        let s = f.store.lock().unwrap();
        let kid = s.create_profile("Kid", "#000", None).unwrap().id;
        s.set_account_kids(kid, true).unwrap();
        s.connect_tracker(kid, "trakt", "fake-access", None, None, None)
            .unwrap();
        kid
    };
    let refused = f.trackers.poll(&f.store, kid, Service::Trakt, "x").await;
    assert!(matches!(refused, Err(Error::Invalid(c)) if c == "kids_profile"));
    f.trackers
        .scrobble(&f.store, kid, "tt1", "movie", 0.5, Scrobble::Start)
        .await;
    f.trackers
        .mark_seen(&f.store, kid, &[mark("tt1", "movie")])
        .await;
    assert!(f.server.received_requests().await.unwrap().is_empty());
}

fn mark(id: &str, kind: &str) -> SeenMark {
    SeenMark {
        item_id: id.into(),
        meta_id: id.split(':').next().unwrap().into(),
        meta_type: kind.into(),
        name: "One".into(),
        marked_at: 1_700_000_000,
    }
}

#[tokio::test]
async fn the_player_reaches_trakt_with_the_episode_and_its_percentage() {
    let f = fake().await;
    f.connect(Service::Trakt, None);
    Mock::given(method("POST"))
        .and(path("/scrobble/start"))
        .and(header("authorization", "Bearer fake-access"))
        .and(header("trakt-api-key", CLIENT))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"action": "start"})))
        .mount(&f.server)
        .await;
    f.trackers
        .scrobble(
            &f.store,
            P,
            "tt0903747:1:2",
            "series",
            0.25,
            Scrobble::Start,
        )
        .await;
    assert_eq!(
        f.bodies("/scrobble/start").await,
        [
            json!({"show": {"ids": {"imdb": "tt0903747"}}, "episode": {"season": 1, "number": 2}, "progress": 25.0})
        ]
    );
    // Not a title the services know: nothing goes out.
    f.trackers
        .scrobble(&f.store, P, "kitsu:1:1:1", "series", 0.25, Scrobble::Start)
        .await;
    assert_eq!(f.server.received_requests().await.unwrap().len(), 1);
}

/// C-7: a stop that counts as watched and doesn't get through waits as a seen mark, sent with
/// the next flush; a start that doesn't get through is just dropped.
#[tokio::test]
async fn a_watched_stop_that_fails_waits_and_is_sent_later() {
    let f = fake().await;
    f.connect(Service::Trakt, None);
    let down = Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(503))
        .mount_as_scoped(&f.server)
        .await;
    f.trackers
        .scrobble(&f.store, P, "tt1", "movie", 0.3, Scrobble::Start)
        .await;
    f.trackers
        .scrobble(&f.store, P, "tt2", "movie", 0.5, Scrobble::Stop)
        .await;
    assert_eq!(
        f.queued(Service::Trakt),
        0,
        "starts and early stops aren't kept"
    );
    f.trackers
        .scrobble(&f.store, P, "tt1", "movie", 0.95, Scrobble::Stop)
        .await;
    assert_eq!(f.queued(Service::Trakt), 1);
    drop(down);
    Mock::given(method("POST"))
        .and(path("/sync/history"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"added": {"movies": 1}})))
        .mount(&f.server)
        .await;
    // Queued, never tried: due at once.
    f.trackers.flush(&f.store, P, Service::Trakt).await.unwrap();
    assert_eq!(f.queued(Service::Trakt), 0);
    let sent = f.bodies("/sync/history").await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["movies"][0]["ids"], json!({"imdb": "tt1"}));
}

/// Marking seen by hand reaches every service connected; titles they can't know stay here.
#[tokio::test]
async fn seen_marks_go_to_every_connected_service() {
    let f = fake().await;
    f.connect(Service::Trakt, None);
    f.connect(Service::Simkl, None);
    Mock::given(method("POST"))
        .and(path("/sync/history"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
        .mount(&f.server)
        .await;
    f.trackers
        .mark_seen(
            &f.store,
            P,
            &[
                mark("tt1:1:1", "series"),
                mark("kitsu:9:1:1", "series"),
                mark("tt1", "series"),
            ],
        )
        .await;
    let sent = f.bodies("/sync/history").await;
    assert_eq!(sent.len(), 2, "one each");
    for body in &sent {
        assert_eq!(
            body["shows"][0]["seasons"][0]["episodes"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(body["movies"], json!([]));
    }
    let simkl = f
        .server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.headers.contains_key("simkl-api-key"))
        .unwrap();
    let query = simkl.url.query().unwrap_or_default();
    assert!(
        query.contains("client_id=fake-client-id") && query.contains("app-name=tutio"),
        "{query}"
    );
    assert_eq!(f.queued(Service::Trakt) + f.queued(Service::Simkl), 0);
}

/// A token Trakt refuses is renewed (no secret) and the request tried again; one it
/// won't renew asks for a new connection, and what waits to be sent keeps waiting.
#[tokio::test]
async fn trakt_tokens_are_renewed_and_a_dead_one_asks_to_reconnect() {
    let f = fake().await;
    f.connect(Service::Trakt, None);
    Mock::given(method("POST"))
        .and(path("/sync/history"))
        .and(header("authorization", "Bearer fake-access"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&f.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/sync/history"))
        .and(header("authorization", "Bearer fake-b2"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({})))
        .mount(&f.server)
        .await;
    let renew = Mock::given(method("POST"))
        .and(path("/auth/oauth/token"))
        .and(body_json(json!({
            "refresh_token": "fake-refresh", "grant_type": "refresh_token", "client_id": CLIENT
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens_json("fake-b2")))
        .expect(1)
        .mount_as_scoped(&f.server)
        .await;
    f.trackers
        .mark_seen(&f.store, P, &[mark("tt1", "movie")])
        .await;
    drop(renew);
    assert_eq!(f.queued(Service::Trakt), 0);
    let a = f.account(Service::Trakt);
    assert_eq!(a.access_token, "fake-b2");
    assert_eq!(a.refresh_token.as_deref(), Some("fake-b2-refresh"));

    // Now the renewal is refused: reconnect, and the mark stays queued, its tries untouched.
    f.store
        .lock()
        .unwrap()
        .renew_tracker_tokens(P, "trakt", "fake-access", Some("fake-old"), None)
        .unwrap();
    Mock::given(method("POST"))
        .and(path("/auth/oauth/token"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"error": "invalid_grant"})))
        .mount(&f.server)
        .await;
    f.trackers
        .mark_seen(&f.store, P, &[mark("tt2", "movie")])
        .await;
    assert!(f.account(Service::Trakt).needs_reconnect);
    assert_eq!(f.queued(Service::Trakt), 1);
    let due = f
        .store
        .lock()
        .unwrap()
        .due_tracker_marks(P, "trakt", 10)
        .unwrap();
    assert_eq!(due[0].tries, 0);
    // While waiting to reconnect, nothing is sent at all.
    let before = f.server.received_requests().await.unwrap().len();
    f.trackers
        .scrobble(&f.store, P, "tt3", "movie", 0.5, Scrobble::Start)
        .await;
    assert_eq!(f.server.received_requests().await.unwrap().len(), before);
}

/// A token about to run out is renewed before it is used.
#[tokio::test]
async fn a_trakt_token_near_its_end_is_renewed_first() {
    let f = fake().await;
    f.connect(Service::Trakt, Some(now() + 3600));
    Mock::given(method("POST"))
        .and(path("/auth/oauth/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(tokens_json("fake-c3")))
        .expect(1)
        .mount(&f.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/scrobble/start"))
        .and(header("authorization", "Bearer fake-c3"))
        .respond_with(ResponseTemplate::new(201))
        .expect(1)
        .mount(&f.server)
        .await;
    f.trackers
        .scrobble(&f.store, P, "tt1", "movie", 0.5, Scrobble::Start)
        .await;
}

/// F-13 and C-6 with Trakt: watched movies and episodes and paused videos come in; a second
/// import with nothing new on Trakt asks only for its "last change" marker.
#[tokio::test]
async fn trakt_history_and_positions_come_in() {
    let f = fake().await;
    f.connect(Service::Trakt, None);
    Mock::given(method("GET"))
        .and(path("/sync/last_activities"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"all": "2026-12-01T10:00:00.000Z"})),
        )
        .mount(&f.server)
        .await;
    let watched = Mock::given(method("GET"))
        .and(path("/sync/watched/movies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"plays": 1, "last_watched_at": "2026-11-01T20:00:00.000Z",
             "movie": {"title": "Heat", "year": 1995, "ids": {"trakt": 1, "imdb": "tt0113277", "tmdb": 949}}},
            {"plays": 1, "last_watched_at": "2026-11-01T20:00:00.000Z",
             "movie": {"title": "No ids", "ids": {"trakt": 2}}}
        ])))
        .expect(1)
        .mount_as_scoped(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sync/watched/shows"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"show": {"title": "Breaking Bad", "ids": {"imdb": "tt0903747", "tmdb": 1396}},
             "seasons": [{"number": 1, "episodes": [
                {"number": 1, "plays": 1, "last_watched_at": "2026-11-02T20:00:00.000Z"},
                {"number": 2, "plays": 1, "last_watched_at": "2026-11-03T20:00:00.000Z"}]}]},
            {"show": {"title": "Only TMDB", "ids": {"imdb": null, "tmdb": 42}},
             "seasons": [{"number": 2, "episodes": [{"number": 7, "last_watched_at": "2026-11-04T20:00:00.000Z"}]}]}
        ])))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sync/playback"))
        .and(query_param("extended", "full"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"progress": 50.0, "paused_at": "2026-11-05T20:00:00.000Z", "id": 1, "type": "episode",
             "episode": {"season": 1, "number": 3, "runtime": 48, "ids": {"trakt": 9}},
             "show": {"title": "Breaking Bad", "ids": {"imdb": "tt0903747"}}},
            {"progress": 10.0, "paused_at": "2026-11-05T20:00:00.000Z", "id": 2, "type": "movie",
             "movie": {"title": "No runtime", "ids": {"imdb": "tt9"}}}
        ])))
        .mount(&f.server)
        .await;
    let counts = f
        .trackers
        .import(&f.store, P, Service::Trakt, false)
        .await
        .unwrap();
    assert_eq!(
        counts,
        ImportCounts {
            watched: 4,
            progress: 1,
            left_out: 0
        }
    );
    {
        let s = f.store.lock().unwrap();
        assert_eq!(s.seen_marks_for(P, "tt0113277").unwrap(), ["tt0113277"]);
        assert_eq!(s.seen_marks_for(P, "tmdb:42").unwrap(), ["tmdb:42:2:7"]);
        let p = s.progress(P, "tt0903747:1:3").unwrap().unwrap();
        assert_eq!((p.position_secs, p.duration_secs), (1440.0, 2880.0));
        assert_eq!(p.name, "Breaking Bad");
        let row = &s.continue_watching(P, 10).unwrap()[0];
        assert_eq!(row.video_id, "tt0903747:1:3");
        assert_eq!(
            s.tracker_account(P, "trakt")
                .unwrap()
                .unwrap()
                .activity
                .as_deref(),
            Some("2026-12-01T10:00:00.000Z")
        );
    }
    drop(watched);
    // Nothing changed on Trakt: only its marker is read.
    let again = f
        .trackers
        .import(&f.store, P, Service::Trakt, false)
        .await
        .unwrap();
    assert_eq!(again, ImportCounts::default());
    // "Import now" reads everything again; what is already here isn't counted twice.
    Mock::given(method("GET"))
        .and(path("/sync/watched/movies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.server)
        .await;
    let forced = f
        .trackers
        .import(&f.store, P, Service::Trakt, true)
        .await
        .unwrap();
    assert_eq!(forced, ImportCounts::default());
}

#[tokio::test]
async fn importing_without_a_connection_says_so() {
    let f = fake().await;
    let err = f.trackers.import(&f.store, P, Service::Simkl, true).await;
    assert!(matches!(err, Err(Error::Invalid(c)) if c == "tracker_not_connected"));
}

/// C-3: SIMKL's AUTH V2 device flow, form-encoded and asking to write; SIMKL's own error codes
/// say what to do next.
#[tokio::test]
async fn simkl_connects_with_the_device_flow() {
    let f = fake().await;
    Mock::given(method("POST"))
        .and(path("/oauth2/device"))
        .and(header("content-type", "application/x-www-form-urlencoded"))
        .and(body_string(format!(
            "client_id={CLIENT_FORM}&scope=media%3Aread%20media%3Awrite"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": "fake-device", "user_code": "BDWP-HQPK",
            "verification_uri": "https://simkl.com/pin",
            "verification_uri_complete": "https://simkl.com/pin?user_code=BDWP-HQPK",
            "expires_in": 900, "interval": 5
        })))
        .mount(&f.server)
        .await;
    let code = f.trackers.device_code(Service::Simkl).await.unwrap();
    assert_eq!(code.user_code, "BDWP-HQPK");
    assert_eq!(code.device_code, "fake-device");
    assert_eq!(code.verification_url, "https://simkl.com/pin");
    assert_eq!((code.interval, code.expires_in), (5, 900));

    for (status, error, expected) in [
        (400, "authorization_pending", Connecting::Pending),
        (400, "slow_down", Connecting::SlowDown),
        (400, "expired_token", Connecting::Expired),
    ] {
        let answer = Mock::given(method("POST"))
            .and(path("/oauth2/token"))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({"error": error})))
            .mount_as_scoped(&f.server)
            .await;
        let poll = f.trackers.poll(&f.store, P, Service::Simkl, "fake-device");
        assert_eq!(poll.await.unwrap(), expected, "{error}");
        drop(answer);
    }
    // A client id SIMKL doesn't know (or an AUTH V1 one) is an error, not a wait.
    let refused = Mock::given(method("POST"))
        .and(path("/oauth2/token"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"error": "invalid_client"})))
        .mount_as_scoped(&f.server)
        .await;
    let poll = f.trackers.poll(&f.store, P, Service::Simkl, "fake-device");
    assert!(poll.await.is_err());
    drop(refused);

    Mock::given(method("POST"))
        .and(path("/oauth2/token"))
        .and(body_string_contains(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant%2Dtype%3Adevice%5Fcode",
        ))
        .and(body_string_contains("device_code=fake%2Ddevice"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "fake-simkl", "token_type": "Bearer", "expires_in": 604_800,
            "refresh_token": "fake-simkl-refresh", "scope": "media:read media:write"
        })))
        .mount(&f.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/users/settings"))
        .and(header("authorization", "Bearer fake-simkl"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"user": {"name": "bia"}})))
        .mount(&f.server)
        .await;
    let before = now();
    let poll = f.trackers.poll(&f.store, P, Service::Simkl, "fake-device");
    assert_eq!(poll.await.unwrap(), Connecting::Connected);
    let a = f.account(Service::Simkl);
    assert_eq!(
        (
            a.access_token.as_str(),
            a.refresh_token.as_deref(),
            a.username.as_deref()
        ),
        ("fake-simkl", Some("fake-simkl-refresh"), Some("bia"))
    );
    // SIMKL doesn't date its tokens: 7 days from now.
    let at = a.expires_at.unwrap();
    assert!((before + 604_800..=now() + 604_800).contains(&at));
}

#[tokio::test]
async fn simkl_history_and_positions_come_in() {
    let f = fake().await;
    f.connect(Service::Simkl, None);
    Mock::given(method("GET"))
        .and(path("/sync/activities"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"all": "2026-12-01T10:00:00Z"})),
        )
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sync/all-items"))
        .and(query_param("extended", "full"))
        .and(query_param("episode_watched_at", "yes"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "movies": [
                {"status": "completed", "last_watched_at": "2026-11-01T20:00:00Z",
                 "movie": {"title": "Parasite", "ids": {"simkl": 1, "imdb": "tt6751668", "tmdb": "496243"}}},
                {"status": "plantowatch", "last_watched_at": null,
                 "movie": {"title": "Later", "ids": {"imdb": "tt2"}}}
            ],
            "shows": [
                {"status": "watching", "last_watched_at": "2026-11-03T20:00:00Z",
                 "show": {"title": "Stranger Things", "ids": {"imdb": "tt4574334"}},
                 "seasons": [{"number": 1, "episodes": [
                    {"number": 1, "watched_at": "2026-11-02T20:00:00Z"}, {"number": 2}]}]}
            ],
            "anime": [
                {"status": "completed", "show": {"title": "Frieren", "ids": {"mal": "52991"}},
                 "seasons": [{"number": 1, "episodes": [{"number": 1, "watched_at": "2026-11-02T20:00:00Z"}]}]}
            ]
        })))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sync/playback"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": 1, "progress": 42.0, "paused_at": "2026-11-05T20:00:00Z", "type": "episode",
             "episode": {"season": 1, "number": 3},
             "show": {"title": "Stranger Things", "ids": {"imdb": "tt4574334"}}}
        ])))
        .mount(&f.server)
        .await;
    // A position for that episode is already here: SIMKL's percentage takes its length.
    {
        let s = f.store.lock().unwrap();
        s.save_progress(
            P,
            &Progress {
                video_id: "tt4574334:1:3".into(),
                meta_id: "tt4574334".into(),
                meta_type: "series".into(),
                name: "Stranger Things".into(),
                poster: Some("p.jpg".into()),
                background: None,
                position_secs: 60.0,
                duration_secs: 3000.0,
                updated_at: 1_000,
                stream: None,
            },
        )
        .unwrap();
    }
    let counts = f
        .trackers
        .import(&f.store, P, Service::Simkl, false)
        .await
        .unwrap();
    // Parasite, S1E1 and S1E2 (dated by the series' last watch); the anime has no id they share.
    assert_eq!(
        counts,
        ImportCounts {
            watched: 3,
            progress: 1,
            left_out: 0
        }
    );
    let s = f.store.lock().unwrap();
    let p = s.progress(P, "tt4574334:1:3").unwrap().unwrap();
    assert_eq!((p.position_secs, p.duration_secs), (1260.0, 3000.0));
    assert_eq!(
        p.poster.as_deref(),
        Some("p.jpg"),
        "what is known here stays"
    );
    assert!(s.seen_marks_for(P, "tt2").unwrap().is_empty());
}

/// SIMKL's access token is renewed straight with SIMKL (no secret); its refresh token doesn't
/// change and is kept when the answer leaves it out. One it won't renew asks to reconnect.
#[tokio::test]
async fn simkl_tokens_are_renewed_and_a_dead_one_asks_to_reconnect() {
    let f = fake().await;
    f.connect(Service::Simkl, Some(now() + 3600));
    let renew = Mock::given(method("POST"))
        .and(path("/oauth2/token"))
        .and(body_string(format!(
            "grant_type=refresh%5Ftoken&client_id={CLIENT_FORM}&refresh_token=fake%2Drefresh"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "fake-s2", "token_type": "Bearer", "expires_in": 604_800
        })))
        .expect(1)
        .mount_as_scoped(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sync/activities"))
        .and(header("authorization", "Bearer fake-s2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"all": "same"})))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sync/all-items"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&f.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sync/playback"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&f.server)
        .await;
    f.trackers
        .import(&f.store, P, Service::Simkl, true)
        .await
        .unwrap();
    drop(renew);
    let a = f.account(Service::Simkl);
    assert_eq!(a.access_token, "fake-s2");
    assert_eq!(a.refresh_token.as_deref(), Some("fake-refresh"));

    // The person revoked the app on SIMKL: the token is refused, and so is its renewal.
    f.store
        .lock()
        .unwrap()
        .renew_tracker_tokens(P, "simkl", "fake-s3", None, Some(now() + 604_800))
        .unwrap();
    Mock::given(method("GET"))
        .and(path("/sync/activities"))
        .and(header("authorization", "Bearer fake-s3"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&f.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/oauth2/token"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({"error": "invalid_grant"})))
        .mount(&f.server)
        .await;
    let err = f.trackers.import(&f.store, P, Service::Simkl, true).await;
    assert!(matches!(err, Err(Error::Invalid(c)) if c == "tracker_reconnect"));
    assert!(f.account(Service::Simkl).needs_reconnect);
}

/// Disconnecting forgets the connection here at once and asks the service to end the session.
#[tokio::test]
async fn disconnecting_revokes_the_session() {
    let f = fake().await;
    f.connect(Service::Simkl, None);
    Mock::given(method("POST"))
        .and(path("/oauth2/revoke"))
        .and(body_string(format!(
            "client_id={CLIENT_FORM}&token=fake%2Drefresh"
        )))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&f.server)
        .await;
    f.trackers
        .disconnect(&f.store, P, Service::Simkl)
        .await
        .unwrap();
    let gone = f.store.lock().unwrap().tracker_account(P, "simkl").unwrap();
    assert!(gone.is_none());

    // Trakt's session is revoked by its access token; Trakt being down doesn't stop the forget.
    f.connect(Service::Trakt, None);
    let revoke = Mock::given(method("POST"))
        .and(path("/auth/oauth/revoke"))
        .and(body_json(
            json!({"token": "fake-access", "client_id": CLIENT}),
        ))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount_as_scoped(&f.server)
        .await;
    f.trackers
        .disconnect(&f.store, P, Service::Trakt)
        .await
        .unwrap();
    drop(revoke);
    assert!(
        f.store
            .lock()
            .unwrap()
            .tracker_account(P, "trakt")
            .unwrap()
            .is_none()
    );
}

/// Trakt splits long lists in pages: every page is read.
#[tokio::test]
async fn every_page_of_a_long_trakt_list_comes_in() {
    let f = fake().await;
    f.connect(Service::Trakt, None);
    Mock::given(method("GET"))
        .and(path("/sync/last_activities"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"all": "x"})))
        .mount(&f.server)
        .await;
    let movie = |id: &str| json!({"last_watched_at": "2026-11-01T20:00:00.000Z", "movie": {"title": id, "ids": {"imdb": id}}});
    for (page, id) in [("1", "tt1"), ("2", "tt2")] {
        Mock::given(method("GET"))
            .and(path("/sync/watched/movies"))
            .and(query_param("page", page))
            .and(query_param("limit", "250"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("X-Pagination-Page-Count", "2")
                    .set_body_json(json!([movie(id)])),
            )
            .expect(1)
            .mount(&f.server)
            .await;
    }
    for at in ["/sync/watched/shows", "/sync/playback"] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&f.server)
            .await;
    }
    let counts = f
        .trackers
        .import(&f.store, P, Service::Trakt, true)
        .await
        .unwrap();
    assert_eq!(counts.watched, 2);
}

/// R-TRK-4: an import never brings the account within `IMPORT_HEADROOM` of the sync server's
/// caps (every profile together). The newest come in; the older ones stay on the service and
/// are counted, for Settings to say so.
#[test]
fn an_import_keeps_the_account_under_the_sync_caps_newest_first() {
    use crate::store::{IMPORT_HEADROOM, MAX_CLOUD_PROGRESS, MAX_CLOUD_SEEN_MARKS};
    let s = Store::open_in_memory().unwrap();
    let other = s.create_profile("Bia", "#000", None).unwrap().id;
    // Another profile already holds all but 5 seen marks and 1 position of the budget.
    let fill = |table: &str, rows: usize| {
        let sql = match table {
            "watched" => {
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?2)
                 INSERT INTO watched (profile_id, item_id, meta_id, meta_type, name, marked_at)
                 SELECT ?1, 'tt9' || i, 'tt9' || i, 'movie', 'x', 1 FROM n"
            }
            _ => {
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?2)
                 INSERT INTO progress (profile_id, video_id, meta_id, meta_type, name,
                                       position_secs, duration_secs, updated_at)
                 SELECT ?1, 'tt9' || i, 'tt9' || i, 'movie', 'x', 1, 100, 1 FROM n"
            }
        };
        s.conn
            .execute(sql, rusqlite::params![other, rows as i64])
            .unwrap();
    };
    fill("watched", MAX_CLOUD_SEEN_MARKS - IMPORT_HEADROOM - 5);
    fill("progress", MAX_CLOUD_PROGRESS - IMPORT_HEADROOM - 1);
    let movie = |i: i64| Target::Movie(imdb(&format!("tt{i}")));
    // Twelve watches, out of order; one is already seen here and costs nothing.
    let watched: Vec<RemoteWatch> = [3, 11, 7, 1, 12, 5, 9, 2, 10, 4, 8, 6]
        .into_iter()
        .map(|i| RemoteWatch {
            target: movie(i),
            name: "x".into(),
            at: 1_000 + i,
        })
        .collect();
    s.mark_seen(
        P,
        &SeenMark {
            item_id: "tt11".into(),
            meta_id: "tt11".into(),
            meta_type: "movie".into(),
            name: "x".into(),
            marked_at: 5,
        },
    )
    .unwrap();
    let playback: Vec<RemotePlayback> = [21, 23, 22]
        .into_iter()
        .map(|i| RemotePlayback {
            target: movie(i),
            name: "x".into(),
            fraction: 0.5,
            runtime_secs: Some(100.0),
            at: 2_000 + i,
        })
        .collect();
    // The mark already here took one of the 5 places: 4 left.
    let remote = Remote { watched, playback };
    let counts = apply_remote(&s, P, &remote).unwrap();
    assert_eq!(counts.watched, 4);
    assert_eq!(counts.progress, 1);
    // 12 watches: tt11 kept as it was, 4 added, the 7 older left; 2 older positions left.
    assert_eq!(counts.left_out, 7 + 2);
    let mut seen: Vec<String> = s
        .conn
        .prepare("SELECT item_id FROM watched WHERE profile_id = ?1 ORDER BY item_id")
        .unwrap()
        .query_map([P], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    seen.sort();
    assert_eq!(seen, ["tt10", "tt11", "tt12", "tt8", "tt9"], "the newest");
    assert!(
        s.progress(P, "tt23").unwrap().is_some(),
        "the newest position"
    );
    assert!(s.progress(P, "tt22").unwrap().is_none());
    assert_eq!(
        s.import_budget().unwrap(),
        (0, 0),
        "nothing past the budget"
    );
    // The same history again: only what is still missing counts as left there.
    let again = apply_remote(&s, P, &remote).unwrap();
    assert_eq!(
        (again.watched, again.progress, again.left_out),
        (0, 0, 7 + 2)
    );
    // Full, a newer position for a title already here still comes in (it adds no row), and a
    // new title stays on the service.
    let newer = |i: i64, at: i64| RemotePlayback {
        target: movie(i),
        name: "x".into(),
        fraction: 0.75,
        runtime_secs: Some(100.0),
        at,
    };
    let later = apply_remote(
        &s,
        P,
        &Remote {
            watched: vec![RemoteWatch {
                target: movie(99),
                name: "x".into(),
                at: 9_999,
            }],
            playback: vec![newer(23, 9_000), newer(98, 9_000)],
        },
    )
    .unwrap();
    assert_eq!((later.watched, later.progress, later.left_out), (0, 1, 2));
    assert_eq!(s.progress(P, "tt23").unwrap().unwrap().position_secs, 75.0);
    assert_eq!(s.import_budget().unwrap(), (0, 0));
}
