//! Tag editing, song/album info fixing, album covers, and artist photo commands behind `api.rs`.

use std::path::Path;

use serde::Serialize;

use crate::ctx::Ctx;
use crate::jobs::start_scan;
use crate::library::api::track_of;

#[derive(Serialize)]
pub struct TagsSaved {
    pub saved: usize,
    /// Songs playing now: shown changed already, their files are written when they stop.
    pub later: usize,
    /// The change, to undo it.
    pub change: Option<String>,
}

/// Writes the changed fields into each song's file, then rescans so the library shows them.
pub fn write_tags(ctx: &Ctx, ids: Vec<String>, changes: crate::tagedit::TagChanges) -> Result<TagsSaved, String> {
    let state = &ctx.state;
    crate::tagedit::check(&changes)?;
    {
        let lib = state.library.lock();
        if ids.iter().any(|id| lib.by_id.get(id).is_some_and(|&i| lib.snapshot.tracks[i].cue.is_some())) {
            return Err("Songs from a single-file album (CUE sheet) take their info from the .cue file, which Cadence doesn't edit.".into());
        }
    }
    let playing = {
        let s = state.engine.status();
        s.index.and_then(|i| s.queue.get(i).cloned())
    };
    let songs: Vec<(String, String)> = {
        let lib = state.library.lock();
        ids.iter()
            .filter_map(|id| {
                lib.by_id
                    .get(id)
                    .map(|&i| (id.clone(), lib.snapshot.tracks[i].path.clone()))
            })
            .collect()
    };
    // What the files are like now, to undo the change.
    let mut rec = crate::changes::Recorder::new(
        ctx,
        if songs.len() == 1 { "Edited song info".to_string() } else { format!("Edited the info of {} songs", songs.len()) },
    );
    for (_, path) in &songs {
        rec.add(path, false);
    }
    let change = rec.finish(ctx);
    let (later, now): (Vec<_>, Vec<_>) = songs
        .into_iter()
        .partition(|(id, _)| Some(id) == playing.as_ref());

    // The playing song's file can't be rewritten under the decoder: show the changes now and
    // write them when the song stops (held on disk, in case Cadence closes first).
    for (id, path) in &later {
        crate::tagedit::hold(&state.data_dir, path, &changes);
        {
            let mut lib = state.library.lock();
            if let Some(&i) = lib.by_id.get(id) {
                crate::tagedit::show(&mut lib.snapshot.tracks[i], &changes);
                let mut tracks = lib.snapshot.tracks.clone();
                let albums = crate::library::build_albums(&mut tracks, &state.art_dir());
                lib.set_tracks(tracks, albums);
            }
        }
        let (ctx2, dir, path) = (ctx.clone(), state.data_dir.clone(), path.clone());
        crate::autotag::after_song(
            id,
            Box::new(move || match crate::tagedit::write_held(&dir, &path) {
                Ok(true) => start_scan(ctx2),
                Ok(false) => {}
                Err(e) => log::warn!("{e}"),
            }),
        );
    }
    if !later.is_empty() {
        state.save_library();
        ctx.emit("library-changed", ());
    }

    // Every file is tried: one that's locked or read-only doesn't stop the rest.
    let mut shown = Vec::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    for (id, p) in &now {
        match crate::tagedit::write(Path::new(p), &changes) {
            Ok(()) => shown.push((id.clone(), changes.clone())),
            Err(e) => {
                log::warn!("couldn't save the info of {p}: {e}");
                // ("Couldn't save a.flac: Access is denied" → "Access is denied": the name is shown already.)
                let why = e.split_once(": ").map_or(e.clone(), |(_, why)| why.to_string());
                failed.push((p.clone(), why));
            }
        }
    }
    let written = shown.len();
    if written > 0 {
        // Shown at once; the rescan reads the files back (it can take a while in a big library).
        crate::tagedit::show_now(state, &shown);
        ctx.emit("library-changed", ());
        start_scan(ctx.clone());
    }
    if !failed.is_empty() {
        return Err(not_all_saved(written + later.len(), written + later.len() + failed.len(), &failed));
    }
    Ok(TagsSaved {
        saved: written + later.len(),
        later: later.len(),
        change,
    })
}

/// "Saved 3 of 5. Couldn't save: a.flac (it's read-only), b.flac (…)." `failed`: (path, reason).
pub(crate) fn not_all_saved(saved: usize, total: usize, failed: &[(String, String)]) -> String {
    let name = |p: &str| Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string());
    let list: Vec<String> = failed.iter().take(5).map(|(p, why)| format!("{} ({why})", name(p))).collect();
    let more = if failed.len() > 5 { format!(" and {} more", failed.len() - 5) } else { String::new() };
    format!("Saved {saved} of {total}. Couldn't save: {}{more}.", list.join(", "))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongInfoResults {
    pub term: String,
    pub results: Vec<crate::autotag::Candidate>,
}

/// Fix Song Info: catalogue matches for a song (searching `query`, or its name).
pub fn find_song_info(ctx: &Ctx, id: String, query: Option<String>) -> Result<SongInfoResults, String> {
    let state = &ctx.state;
    let track = track_of(state, &id)?;
    (move || {
        let term = query
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty())
            .unwrap_or_else(|| crate::autotag::search_term(&track));
        let results = crate::autotag::candidates(&track, &term)?;
        Ok(SongInfoResults { term, results })
    })()
}

/// Saves the match picked in Fix Song Info (keeping the song's own title, and for the other songs
/// of its album too, when asked).
pub fn save_song_info(
    ctx: &Ctx,
    id: String,
    info: crate::autotag::Candidate,
    keep_title: bool,
    whole_album: bool,
) -> Result<crate::autotag::Saved, String> {
    crate::autotag::save_choice(ctx, &id, info, keep_title, whole_album)
}

/// Fix Album Info: catalogue albums for an album (searching `query`, or its artist and name).
pub fn find_album_info(ctx: &Ctx, album_id: String, query: Option<String>) -> Result<crate::libfix::AlbumResults, String> {
    crate::libfix::find_album_info(ctx, &album_id, query)
}

/// Fix Album Info: the catalogue album's songs, lined up with the album's files.
pub fn album_plan(ctx: &Ctx, album_id: String, album_ref: String) -> Result<crate::libfix::AlbumPlan, String> {
    crate::libfix::album_plan(ctx, &album_id, &album_ref)
}

/// Fix Album Info: writes the picked album's info into the album's files.
pub fn save_album_info(
    ctx: &Ctx,
    album_id: String,
    album: crate::libfix::AlbumCandidate,
    songs: Vec<crate::autotag::AlbumSong>,
    assign: Vec<crate::libfix::Assign>,
    keep_titles: bool,
) -> Result<crate::libfix::AlbumSaved, String> {
    crate::libfix::save_album_info(ctx, &album_id, album, songs, assign, keep_titles)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverResults {
    pub term: String,
    pub results: Vec<crate::covers::Cover>,
}

/// Change Cover: covers from the online catalogues for an album (searching `query`, or its
/// artist and title).
pub fn find_covers(ctx: &Ctx, album_id: String, query: Option<String>) -> Result<CoverResults, String> {
    let state = &ctx.state;
    let (title, artist) = {
        let lib = state.library.lock();
        let a = lib.snapshot.albums.iter().find(|a| a.id == album_id).ok_or("Unknown album")?;
        (a.title.clone(), a.artist.clone())
    };
    (move || {
        // The user's words, or (when the full name finds nothing) shorter ones.
        let terms = match query.map(|q| q.trim().to_string()).filter(|q| !q.is_empty()) {
            Some(q) => vec![q],
            None => crate::covers::search_terms(&artist, &title),
        };
        let mut last = (terms[0].clone(), Vec::new());
        for term in terms {
            let results = crate::covers::search(&term, &artist, &title)?;
            let found = !results.is_empty();
            last = (term, results);
            if found {
                break;
            }
        }
        Ok(CoverResults { term: last.0, results: last.1 })
    })()
}

/// Sets an album's cover (shown at once, and written into its songs' files).
pub fn set_album_cover(ctx: &Ctx, album_id: String, source: crate::artists::Source) -> Result<crate::covers::Changed, String> {
    crate::covers::set(ctx, &album_id, source)
}

pub fn artist_images(ctx: &Ctx) -> std::collections::HashMap<String, crate::artists::ArtistImage> {
    let state = &ctx.state;
    crate::artists::all(&state.data_dir)
}

/// Photos of this artist from the online catalogue.
pub fn find_artist_photos(_ctx: &Ctx, name: String) -> Result<Vec<crate::artists::Photo>, String> {
    crate::artists::search(&name)
}

pub fn set_artist_image(ctx: &Ctx, name: String, source: crate::artists::Source) -> Result<crate::artists::ArtistImage, String> {
    let state = &ctx.state;
    let (data, art) = (state.data_dir.clone(), state.art_dir());
    crate::artists::set(&data, &art, &name, source)
}

pub fn reset_artist_image(ctx: &Ctx, name: String) {
    let state = &ctx.state;
    crate::artists::reset(&state.data_dir, &name);
}
