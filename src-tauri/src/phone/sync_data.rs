//! Two-way listening data sync between computer and paired phone (history, favorites/ratings,
//! skip marks, and playlists + tombstones). Songs are matched by their blake3 key first, then by
//! strict metadata matching (`state::Finder`: same title, artist across spellings, close duration;
//! ambiguous means no match).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::plan::{self, Ledger};
use crate::ctx::Ctx;
use crate::history::PlayEvent;
use crate::library::Track;
use crate::playlists::Playlist;
use crate::state::{Finder, Was};

/// How to find a song on the other device: by its blake3 key first, then strict tag match.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SongRef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncPlay {
    pub song: SongRef,
    pub at: u64,
    pub listened: f64,
    pub skipped: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncMark {
    pub song: SongRef,
    pub rating: u8,
    pub loved: bool,
    pub changed: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncSkip {
    pub song: SongRef,
    pub skipped: bool,
    pub changed: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncPlaylist {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smart: Option<serde_json::Value>,
    pub created: u64,
    pub updated: u64,
    pub tracks: Vec<SongRef>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncPayload {
    pub since: u64,
    pub plays: Vec<SyncPlay>,
    pub marks: Vec<SyncMark>,
    pub skips: Vec<SyncSkip>,
    pub playlists: Vec<SyncPlaylist>,
    pub deleted_playlists: HashMap<String, u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncApplied {
    pub plays_added: usize,
    pub marks_updated: usize,
    pub skips_updated: usize,
    pub playlists_updated: usize,
}

/// Computer side: `(track_id -> key, key -> track_id)` from cached file keys.
pub fn pc_key_maps(ctx: &Ctx) -> (HashMap<String, String>, HashMap<String, String>) {
    let tracks = ctx.state.library.lock().snapshot.tracks.clone();
    let refs: Vec<&Track> = tracks.iter().collect();
    let id_to_key = super::keys::known(&ctx.state.data_dir, &refs);
    let key_to_id = id_to_key.iter().map(|(id, k)| (k.clone(), id.clone())).collect();
    (id_to_key, key_to_id)
}

/// Phone side: `(track_id -> key, key -> track_id)` from the sync ledger's held files.
pub fn phone_key_maps(ctx: &Ctx, root: &Path, ledger: &Ledger) -> (HashMap<String, String>, HashMap<String, String>) {
    let lib = ctx.state.library.lock();
    let by_path: HashMap<&Path, &str> = lib.snapshot.tracks.iter().map(|t| (Path::new(&t.path), t.id.as_str())).collect();
    let mut id_to_key = HashMap::new();
    let mut key_to_id = HashMap::new();
    for (key, held) in &ledger.files {
        if let Some(full) = plan::safe_rel(root, &held.path)
            && let Some(&id) = by_path.get(full.as_path())
        {
            id_to_key.insert(id.to_string(), key.clone());
            key_to_id.insert(key.clone(), id.to_string());
        }
    }
    (id_to_key, key_to_id)
}

fn ref_of(t: &Track, id_to_key: &HashMap<String, String>) -> SongRef {
    SongRef {
        key: id_to_key.get(&t.id).cloned(),
        title: t.title.clone(),
        artist: t.artist.clone(),
        album: t.album.clone(),
        duration: t.duration,
    }
}

/// Builds the outgoing sync payload of plays since `since` plus marks, skip states, and playlists.
pub fn build_payload(ctx: &Ctx, since: u64, id_to_key: &HashMap<String, String>) -> SyncPayload {
    let state = &ctx.state;
    let tracks = state.library.lock().snapshot.tracks.clone();
    let by_id: HashMap<&str, &Track> = tracks.iter().map(|t| (t.id.as_str(), t)).collect();
    let cutoff = since.saturating_sub(3600);
    let plays = state
        .history
        .lock()
        .events
        .iter()
        .filter(|e| e.at >= cutoff)
        .filter_map(|e| {
            let t = by_id.get(e.track_id.as_str())?;
            Some(SyncPlay { song: ref_of(t, id_to_key), at: e.at, listened: e.listened, skipped: e.skipped })
        })
        .collect();
    let marks = state
        .marks
        .lock()
        .sync_entries()
        .into_iter()
        .map(|m| SyncMark {
            song: SongRef { key: id_to_key.get(&m.track_id).cloned(), title: m.title, artist: m.artist, album: m.album, duration: m.duration },
            rating: m.rating,
            loved: m.loved,
            changed: m.changed,
        })
        .collect();
    let skips = {
        let s = state.settings.lock();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut out = Vec::new();
        for id in s.skipped.iter().chain(s.skipped_changed.keys()) {
            if !seen.insert(id.as_str()) {
                continue;
            }
            if let Some(t) = by_id.get(id.as_str()) {
                out.push(SyncSkip {
                    song: ref_of(t, id_to_key),
                    skipped: s.skipped.contains(id),
                    changed: s.skipped_changed.get(id).copied().unwrap_or(0),
                });
            }
        }
        out
    };
    let (playlists, deleted_playlists) = {
        let pl = state.playlists.lock();
        let list = pl
            .items
            .iter()
            .map(|p| SyncPlaylist {
                id: p.id.clone(),
                name: p.name.clone(),
                smart: p.smart.clone(),
                created: p.created,
                updated: p.updated,
                tracks: p.track_ids.iter().filter_map(|id| by_id.get(id.as_str()).map(|t| ref_of(t, id_to_key))).collect(),
            })
            .collect();
        (list, pl.deleted.clone())
    };
    SyncPayload { since: super::now(), plays, marks, skips, playlists, deleted_playlists }
}

fn resolve_song<'a>(r: &SongRef, tracks: &'a [Track], by_id: &HashMap<&str, usize>, key_to_id: &HashMap<String, String>, finder: &Finder<'a>) -> Option<&'a Track> {
    if let Some(key) = &r.key
        && let Some(id) = key_to_id.get(key)
        && let Some(&idx) = by_id.get(id.as_str())
    {
        return tracks.get(idx);
    }
    let was = Was { id: "", path: "", cue: false, title: &r.title, artist: &r.artist, album: &r.album, duration: r.duration };
    finder.find(&was).map(|(t, _)| t)
}

/// Merges an incoming sync payload into this device's history, marks, skips, and playlists.
pub fn apply_payload(ctx: &Ctx, incoming: SyncPayload, key_to_id: &HashMap<String, String>) -> SyncApplied {
    let state = &ctx.state;
    let (tracks, folders) = {
        let lib = state.library.lock();
        let folders = state.settings.lock().folders.clone();
        (lib.snapshot.tracks.clone(), folders)
    };
    let by_id: HashMap<&str, usize> = tracks.iter().enumerate().map(|(i, t)| (t.id.as_str(), i)).collect();
    let finder = Finder::new(&tracks, &folders, crate::libfix::artist_aliases(&state.data_dir));
    let mut out = SyncApplied::default();

    let events: Vec<PlayEvent> = incoming
        .plays
        .iter()
        .filter_map(|p| {
            let t = resolve_song(&p.song, &tracks, &by_id, key_to_id, &finder)?;
            Some(PlayEvent { track_id: t.id.clone(), album_id: t.album_id.clone(), at: p.at, listened: p.listened, duration: t.duration, skipped: p.skipped })
        })
        .collect();
    if !events.is_empty() {
        // A play kept under the old id of a replaced file is that same play, not a new one.
        let songs = crate::lbimport::library_songs(state);
        match crate::history::merge_resolved(&state.history, &state.data_dir, events, &songs, || Ok(())) {
            Ok(m) if m.added > 0 => {
                state.save_history();
                ctx.emit("history-changed", ());
                out.plays_added = m.added;
            }
            Ok(_) => {}
            Err(e) => log::warn!("phone sync history merge: {e}"),
        }
    }

    {
        let mut marks = state.marks.lock();
        for m in &incoming.marks {
            if let Some(t) = resolve_song(&m.song, &tracks, &by_id, key_to_id, &finder)
                && marks.apply_sync(t, m.rating, m.loved, m.changed)
            {
                out.marks_updated += 1;
            }
        }
    }
    if out.marks_updated > 0 {
        state.save_marks();
        ctx.emit("marks-changed", ());
    }

    {
        let mut s = state.settings.lock();
        for sk in &incoming.skips {
            let Some(t) = resolve_song(&sk.song, &tracks, &by_id, key_to_id, &finder) else { continue };
            let local_at = s.skipped_changed.get(&t.id).copied().unwrap_or(0);
            let first_legacy = sk.changed == 0 && local_at == 0 && sk.skipped && !s.skipped.contains(&t.id);
            if sk.changed > local_at || first_legacy {
                if sk.skipped {
                    s.skipped.insert(t.id.clone());
                } else {
                    s.skipped.remove(&t.id);
                }
                s.skipped_changed.insert(t.id.clone(), sk.changed);
                out.skips_updated += 1;
            }
        }
    }
    if out.skips_updated > 0 {
        state.save_settings_later();
        ctx.emit("skips-changed", ());
    }

    out.playlists_updated = merge_playlists(ctx, &incoming, &tracks, &by_id, key_to_id, &finder);
    if out.playlists_updated > 0 {
        state.save_playlists();
        ctx.emit("playlists-changed", ());
    }
    out
}

fn merge_playlists(
    ctx: &Ctx,
    incoming: &SyncPayload,
    tracks: &[Track],
    by_id: &HashMap<&str, usize>,
    key_to_id: &HashMap<String, String>,
    finder: &Finder<'_>,
) -> usize {
    let mut pl = ctx.state.playlists.lock();
    let mut changed = 0;
    for (id, &del_at) in &incoming.deleted_playlists {
        let local_upd = pl.items.iter().find(|p| &p.id == id).map_or(0, |p| p.updated);
        let local_del = pl.deleted.get(id).copied().unwrap_or(0);
        if pl.items.iter().any(|p| &p.id == id) && del_at > local_upd {
            pl.remove_at(id, del_at);
            changed += 1;
        } else if del_at > local_del && local_upd == 0 {
            pl.deleted.insert(id.clone(), del_at);
        }
    }
    for sp in &incoming.playlists {
        if sp.id.is_empty() {
            continue;
        }
        if pl.deleted.get(&sp.id).is_some_and(|&d| d >= sp.updated) {
            continue;
        }
        let local_upd = pl.items.iter().find(|p| p.id == sp.id).map_or(0, |p| p.updated);
        let missing = !pl.items.iter().any(|p| p.id == sp.id);
        if missing || sp.updated > local_upd {
            let track_ids: Vec<String> = sp.tracks.iter().filter_map(|r| resolve_song(r, tracks, by_id, key_to_id, finder).map(|t| t.id.clone())).collect();
            pl.upsert_synced(Playlist { id: sp.id.clone(), name: sp.name.clone(), track_ids, smart: sp.smart.clone(), created: sp.created, updated: sp.updated });
            changed += 1;
        }
    }
    changed
}

/// Plain-words summary of synced listening data (empty when nothing changed).
pub fn summary_note(a: &SyncApplied) -> String {
    let part = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
    let parts: Vec<String> = [
        part(a.plays_added, "play", "plays"),
        part(a.marks_updated, "favorite", "favorites"),
        part(a.skips_updated, "skip", "skips"),
        part(a.playlists_updated, "playlist", "playlists"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() { String::new() } else { format!("Synced {}.", parts.join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track { id: id.into(), path: format!("D:/Music/{id}.flac"), title: title.into(), artist: artist.into(), album: "Al".into(), album_id: "al1".into(), duration: 200.0, ..Default::default() }
    }

    #[test]
    fn resolves_by_key_first_then_strict_metadata() {
        let t1 = track("pc1", "Lemon", "Kenshi Yonezu");
        let t2 = track("pc2", "Intro", "Artist");
        let tracks = [t1, t2];
        let by_id: HashMap<&str, usize> = tracks.iter().enumerate().map(|(i, t)| (t.id.as_str(), i)).collect();
        let finder = Finder::new(&tracks, &[], Default::default());
        let mut key_to_id = HashMap::new();
        key_to_id.insert("k_lemon".into(), "pc1".into());

        // Key match works even if tags differ slightly.
        let by_key = SongRef { key: Some("k_lemon".into()), title: "Other".into(), artist: "Other".into(), album: "".into(), duration: 200.0 };
        assert_eq!(resolve_song(&by_key, &tracks, &by_id, &key_to_id, &finder).map(|t| t.id.as_str()), Some("pc1"));

        // Strict metadata fallback finds pc2 without key.
        let by_meta = SongRef { key: None, title: "Intro".into(), artist: "Artist".into(), album: "Al".into(), duration: 200.5 };
        assert_eq!(resolve_song(&by_meta, &tracks, &by_id, &key_to_id, &finder).map(|t| t.id.as_str()), Some("pc2"));
    }

    #[test]
    fn a_play_kept_under_a_replaced_files_old_id_is_not_added_again() {
        let base = std::env::temp_dir().join(format!("cadence-sync-old-id-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("data")).unwrap();
        struct Quiet;
        impl crate::ctx::Host for Quiet {
            fn emit(&self, _: &str, _: serde_json::Value) {}
        }
        let ctx = crate::hub::open(base.join("data"), &base.join("local"), std::sync::Arc::new(Quiet)).0;
        ctx.state.library.lock().set_tracks(vec![track("sd-new", "Harbour", "Someone")], Vec::new());
        ctx.state.history.lock().events = vec![PlayEvent { track_id: "sd-old".into(), album_id: "a".into(), at: 1_800_000_000, listened: 200.0, duration: 200.0, skipped: false }];
        let sent = |at| SyncPlay { song: SongRef { key: Some("k".into()), title: "Harbour".into(), artist: "Someone".into(), album: "Al".into(), duration: 200.0 }, at, listened: 200.0, skipped: false };
        let payload = SyncPayload { since: 0, plays: vec![sent(1_800_000_000), sent(1_800_000_900)], marks: Vec::new(), skips: Vec::new(), playlists: Vec::new(), deleted_playlists: Default::default() };
        let keys = HashMap::from([("k".to_string(), "sd-new".to_string())]);
        assert_eq!(apply_payload(&ctx, payload, &keys).plays_added, 1);
        assert_eq!(ctx.state.history.lock().events.len(), 2);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn summary_note_formats_changed_counts() {
        assert_eq!(summary_note(&SyncApplied::default()), "");
        assert_eq!(summary_note(&SyncApplied { plays_added: 3, marks_updated: 1, skips_updated: 0, playlists_updated: 2 }), "Synced 3 plays, 1 favorite, 2 playlists.");
    }
}
