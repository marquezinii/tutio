//! The Discover page's "For you" (R-DESC-5, R-DESC-7 to R-DESC-10) and Tonight (R-DESC-16): the
//! rules are `tutio_core::for_you`'s and `tutio_core::taste`'s. Everything here is about the
//! active profile.

use tutio_core::for_you::tonight::{self, Tonight, Wish};
use tutio_core::for_you::{self, ForYou, Sources};
use tutio_core::store::TasteMark;
use tutio_core::taste::tonight::Mood;
use tutio_core::types::MetaPreview;

use super::{CmdResult, err};
use crate::state::Shared;

/// The page. Without `refresh`, from what this device keeps (at once, offline too); with it,
/// the add-ons and TMDB are asked for new titles first.
#[tauri::command]
pub async fn for_you(state: Shared<'_>, refresh: bool) -> CmdResult<ForYou> {
    let profile = state.profile();
    let addons = state.enabled_addons().await;
    let from = Sources {
        store: &state.store,
        client: &state.client,
        addons: &addons,
        tmdb: &state.tmdb,
    };
    if refresh {
        for_you::refresh(from, profile).await.map_err(err)
    } else {
        for_you::answer(from, profile).await.map_err(err)
    }
}

/// Titles for tonight, for the time there is (in minutes) and a mood, both optional; `evening`
/// is the day by the person's clock. Without `refresh`, from what this device keeps; with it,
/// what is missing is asked for first.
#[tauri::command]
pub async fn tonight(
    state: Shared<'_>,
    minutes: Option<u32>,
    mood: Option<Mood>,
    evening: i64,
    refresh: bool,
) -> CmdResult<Tonight> {
    let profile = state.profile();
    let addons = state.enabled_addons().await;
    let from = Sources {
        store: &state.store,
        client: &state.client,
        addons: &addons,
        tmdb: &state.tmdb,
    };
    let wish = Wish {
        minutes,
        mood,
        evening,
    };
    if refresh {
        tonight::refresh(from, profile, wish).await.map_err(err)
    } else {
        tonight::answer(from, profile, wish).await.map_err(err)
    }
}

/// Titles to pick from when there is little to go by ("titles you like").
#[tauri::command]
pub async fn taste_starters(state: Shared<'_>) -> CmdResult<Vec<MetaPreview>> {
    let profile = state.profile();
    let addons = state.enabled_addons().await;
    let from = Sources {
        store: &state.store,
        client: &state.client,
        addons: &addons,
        tmdb: &state.tmdb,
    };
    for_you::starters(from, profile).await.map_err(err)
}

/// What the profile said about titles, the last ones first (a kids profile's, those it may see).
#[tauri::command]
pub async fn taste_marks(state: Shared<'_>) -> CmdResult<Vec<TasteMark>> {
    let profile = state.profile();
    for_you::marks(&state.store, &state.tmdb, profile)
        .await
        .map_err(err)
}

/// "Not interested", or "I like this one".
#[tauri::command]
pub fn taste_mark(state: Shared<'_>, mark: TasteMark) -> CmdResult<()> {
    let profile = state.profile();
    for_you::say(&state.store.lock().unwrap(), profile, &mark).map_err(err)
}

/// Takes back what was said about a title.
#[tauri::command]
pub fn taste_unmark(state: Shared<'_>, meta_id: String) -> CmdResult<()> {
    let profile = state.profile();
    let store = state.store.lock().unwrap();
    store.clear_taste_mark(profile, &meta_id).map_err(err)
}
