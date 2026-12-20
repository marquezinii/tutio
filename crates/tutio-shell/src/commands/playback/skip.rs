//! "Skip intro / recap / credits": the parts of the file playing to offer skipping. The rules
//! (chapter names, AniSkip for anime, merging, the setting, caching) are `tutio_core::skip`.

use tutio_core::skip::{Chapter, Segment, SkipTimes};

use crate::commands::CmdResult;
use crate::state::Shared;

/// The parts to offer for the video `video_id` (an add-on id) of this `kind`, from the file's
/// `chapters` (mpv's `chapter-list`; none on Android) and, for anime, AniSkip. `duration`: the
/// file's length in seconds. Never fails: no answer is an empty list.
#[tauri::command]
pub async fn skip_segments(
    state: Shared<'_>,
    kind: String,
    video_id: String,
    chapters: Vec<Chapter>,
    duration: f64,
) -> CmdResult<Vec<Segment>> {
    Ok(SkipTimes::new(state.client.clone())
        .segments(&state.store, &kind, &video_id, &chapters, duration)
        .await)
}
