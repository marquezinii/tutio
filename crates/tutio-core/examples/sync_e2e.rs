//! End-to-end check of cloud sync against a real Supabase (local stack or a project):
//! two "devices" (separate databases) share one account and must converge.
//!
//!   TUTIO_SYNC_URL=http://127.0.0.1:54321 TUTIO_SYNC_KEY=<anon key> cargo run --example sync_e2e
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use tutio_core::Store;
use tutio_core::store::{Progress, SEEDED_PROFILE, SeenMark};
use tutio_core::sync::{Cloud, SignUp, sync_once};

fn progress(pos: f64, at: i64) -> Progress {
    Progress {
        video_id: "tt0386676:2:3".into(),
        meta_id: "tt0386676".into(),
        meta_type: "series".into(),
        name: "The Office".into(),
        poster: None,
        background: Some("https://img/bg.jpg".into()),
        position_secs: pos,
        duration_secs: 1300.0,
        updated_at: at,
        stream: Some(r#"{"url":"https://cdn/secret-token"}"#.into()),
    }
}

#[tokio::main]
async fn main() {
    let cloud = Cloud {
        url: std::env::var("TUTIO_SYNC_URL").expect("TUTIO_SYNC_URL"),
        anon_key: std::env::var("TUTIO_SYNC_KEY").expect("TUTIO_SYNC_KEY"),
    };
    let http = reqwest::Client::new();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let email = format!("e2e-{ts}@tutio.local");
    let password = "correct-horse-battery";

    // Device A signs up and has some history.
    let a = Mutex::new(Store::open_in_memory().unwrap());
    let sa = match cloud
        .sign_up(&http, &email, password, "en")
        .await
        .expect("sign up")
    {
        SignUp::SignedIn(s) => s,
        SignUp::CodeSent => {
            // The local stack's mail catcher shows the code: type it here.
            println!("code emailed to {email} (http://127.0.0.1:54324); type it:");
            let mut code = String::new();
            std::io::stdin().read_line(&mut code).expect("code");
            cloud
                .confirm_sign_up(&http, &email, code.trim(), password)
                .await
                .expect("confirm")
        }
    };
    println!("signed up {} ({})", sa.email, sa.user_id);
    {
        let st = a.lock().unwrap();
        st.create_profile("Ana", "#C88CB4", Some("p-aisha"))
            .unwrap();
        st.add_to_library(SEEDED_PROFILE, "tt0903747", "series", "Breaking Bad", None)
            .unwrap();
        st.save_progress(SEEDED_PROFILE, &progress(300.0, ts - 100))
            .unwrap();
        st.mark_seen(
            SEEDED_PROFILE,
            &SeenMark {
                item_id: "tt1254207".into(),
                meta_id: "tt1254207".into(),
                meta_type: "movie".into(),
                name: "Big Buck Bunny".into(),
                marked_at: ts - 50,
            },
        )
        .unwrap();
    }
    let r = sync_once(&http, &cloud, &sa, &a)
        .await
        .expect("sync A")
        .report;
    println!("A pushed {} rows", r.pushed);
    assert!(r.pushed >= 5);

    // Device B is a fresh install that signs in.
    let b = Mutex::new(Store::open_in_memory().unwrap());
    let sb = cloud
        .sign_in(&http, &email, password)
        .await
        .expect("sign in");
    let r = sync_once(&http, &cloud, &sb, &b)
        .await
        .expect("sync B")
        .report;
    println!("B pulled {} rows", r.pulled);
    let (b_main, names) = {
        let st = b.lock().unwrap();
        let ps = st.profiles().unwrap();
        let names: Vec<String> = ps.iter().map(|p| p.name.clone()).collect();
        let main = ps
            .iter()
            .find(|p| p.name == "Principal")
            .map(|p| p.id)
            .expect("A's main profile");
        (main, names)
    };
    println!("B profiles: {names:?}");
    assert_eq!(
        names.len(),
        2,
        "B adopts A's two profiles, no duplicate default"
    );
    {
        let st = b.lock().unwrap();
        let p = st
            .progress(b_main, "tt0386676:2:3")
            .unwrap()
            .expect("progress synced");
        assert_eq!(p.position_secs, 300.0);
        assert!(p.stream.is_none(), "stream links never sync");
        assert_eq!(st.library(b_main).unwrap().len(), 1);
        assert_eq!(
            st.seen_marks_for(b_main, "tt1254207").unwrap(),
            ["tt1254207"]
        );
        // B keeps watching on the TV.
        st.save_progress(b_main, &progress(900.0, ts)).unwrap();
        st.remove_from_library(b_main, "tt0903747").unwrap();
    }
    sync_once(&http, &cloud, &sb, &b)
        .await
        .expect("sync B again");

    // A picks up B's newer position and the removal.
    sync_once(&http, &cloud, &sa, &a)
        .await
        .expect("sync A again");
    {
        let st = a.lock().unwrap();
        let p = st
            .progress(SEEDED_PROFILE, "tt0386676:2:3")
            .unwrap()
            .unwrap();
        println!("A now resumes at {}s", p.position_secs);
        assert_eq!(p.position_secs, 900.0);
        assert!(p.stream.is_some(), "A keeps its own local stream link");
        assert!(st.library(SEEDED_PROFILE).unwrap().is_empty());
    }

    // A stale write (an offline device with an older clock) must not win on the server.
    {
        let st = a.lock().unwrap();
        st.save_progress(SEEDED_PROFILE, &progress(10.0, ts - 1000))
            .unwrap();
    }
    sync_once(&http, &cloud, &sa, &a).await.expect("stale push");
    sync_once(&http, &cloud, &sb, &b)
        .await
        .expect("sync B check");
    {
        let st = b.lock().unwrap();
        assert_eq!(
            st.progress(b_main, "tt0386676:2:3")
                .unwrap()
                .unwrap()
                .position_secs,
            900.0
        );
    }

    cloud
        .delete_account(&http, &sb)
        .await
        .expect("delete account");
    assert!(
        cloud.sign_in(&http, &email, password).await.is_err(),
        "account is gone"
    );
    println!("OK: two devices converged, LWW held, account deleted");
}
