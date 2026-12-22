//! Plays follow their song: when a file is replaced, renamed or moved, its song gets a new id, and
//! the plays in the history (history.json and the archive's year files) are pointed at it. Only
//! when it's certain which song it is now (`state::Finder`); the others keep their old id.
//!
//! A song's new file may arrive long after the old one went, so songs that went away with plays
//! are remembered in `gone-songs.json` and looked for again after each rescan, for `KEEP_DAYS`. A
//! copy on another album gets the plays only after a day: the song's own new file may still come. The first time, the file is filled from the automatic backups, which
//! know the names of songs that went away before Cadence kept this list.
//!
//! Which plays went where is kept too, for `KEEP_MOVED_DAYS`: when the old file comes back (Undo of a
//! removed copy), it gets exactly its own plays back.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::backup::Link;
use crate::ctx::Ctx;
use crate::history::{PlayEvent, archive_files, read_archive_from};
use crate::library::Track;
use crate::state::{AppState, Finder, Was};

const FILE: &str = "gone-songs.json";
const KEEP_DAYS: u64 = 90;
const KEEP_MOVED_DAYS: u64 = 365;
const DAY: u64 = 86_400;

/// A song that went away: what it was, and when (unix seconds).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Gone {
    since: u64,
    link: Link,
    /// Its plays went to another song (None: still looked for).
    #[serde(skip_serializing_if = "Option::is_none")]
    moved: Option<Moved>,
}

/// Where a song's plays went, and when each of them started (unix seconds).
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Moved {
    to: String,
    plays: Vec<u64>,
}

/// The songs of `old` that aren't in `new`.
pub fn gone(old: &[Track], new: &[Track]) -> Vec<Track> {
    let now: HashSet<&str> = new.iter().map(|t| t.id.as_str()).collect();
    old.iter().filter(|t| !now.contains(t.id.as_str())).cloned().collect()
}

/// After a rescan: the plays of songs that went away (`gone`: in this rescan) follow them.
pub fn after_scan(ctx: &Ctx, gone: &[Track]) {
    let plays = follow(&ctx.state, gone, crate::history::now());
    if plays > 0 {
        log::info!("{plays} plays follow songs whose files moved or were replaced");
        crate::stats::invalidate(&ctx.state.data_dir);
        ctx.emit("history-changed", ());
    }
}

/// Returns how many plays were pointed at their song's new id.
fn follow(state: &AppState, gone: &[Track], now: u64) -> usize {
    let file = state.data_dir.join(FILE);
    let first = !file.exists();
    let mut waiting: HashMap<String, Gone> = if first { HashMap::new() } else { crate::state::read_json(&file) };
    if !first && waiting.is_empty() && gone.is_empty() {
        return 0;
    }
    let returned = give_back(state, &waiting);
    let mut save = first;
    if first || !gone.is_empty() {
        let heard = heard(state);
        if first {
            let lost: HashSet<String> = {
                let lib = state.library.lock();
                heard.iter().filter(|id| !lib.by_id.contains_key(*id)).cloned().collect()
            };
            let known = crate::backup::snapshot_links(&state.data_dir, &lost);
            // One without its file's path (a song of a single-file album) can't be checked: left alone.
            waiting.extend(known.into_iter().filter(|(_, l)| !l.path.is_empty()).map(|(id, link)| (id, Gone { since: now, link, moved: None })));
        }
        // The queue's too: the one playing now is saved when it ends.
        let queue = state.engine.status().queue;
        for t in gone.iter().filter(|t| heard.contains(&t.id) || queue.contains(&t.id)) {
            // With the path also for a song of a single-file album, so it's followed only when that
            // file is really gone, not merely out of reach (`state::really_gone`).
            waiting.insert(t.id.clone(), Gone { since: now, link: Link { path: t.path.clone(), ..Link::of(t) }, moved: None });
            save = true;
        }
    }
    let folders = state.settings.lock().folders.clone();
    let tracks = {
        let lib = state.library.lock();
        // A song that came back under its own id needs nothing.
        let before = waiting.len();
        waiting.retain(|id, g| {
            let days = if g.moved.is_some() { KEEP_MOVED_DAYS } else { KEEP_DAYS };
            !lib.by_id.contains_key(id) && now.saturating_sub(g.since) <= days * DAY
        });
        save |= waiting.len() != before;
        // A copy: looking for a song asks the disk, which can take long on a share that's down.
        if waiting.is_empty() { Vec::new() } else { lib.snapshot.tracks.clone() }
    };
    let pairs = find(state, &waiting, &tracks, &folders, now);
    let mut plays = returned;
    if !pairs.is_empty() {
        crate::state::remember_moves(pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())));
        let moved: HashMap<String, String> = pairs.into_iter().collect();
        let (count, mut times) = move_noting(state, &moved);
        plays += count;
        // Done: no longer looked for (they could make a later move look unsure).
        for (old, to) in moved {
            if let Some(g) = waiting.get_mut(&old) {
                let mut plays = g.moved.take().map(|m| m.plays).unwrap_or_default();
                plays.extend(times.remove(&old).unwrap_or_default());
                g.moved = Some(Moved { to, plays });
            }
        }
        save = true;
    }
    if save {
        crate::state::write_json(&file, &waiting);
    }
    plays
}

/// (old id, new id) of the songs of `waiting` that are in the library (`tracks`) for certain.
fn find(state: &AppState, waiting: &HashMap<String, Gone>, tracks: &[Track], folders: &[String], now: u64) -> Vec<(String, String)> {
    // Plays saved under the old id after the others moved (it was still playing) go the same way.
    let mut pairs: Vec<(String, String)> = {
        let h = state.history.lock();
        let late: HashSet<&str> = h.events.iter().filter(|e| waiting.get(&e.track_id).is_some_and(|g| g.moved.is_some())).map(|e| e.track_id.as_str()).collect();
        late.into_iter().filter_map(|id| Some((id.to_string(), waiting.get(id)?.moved.as_ref()?.to.clone()))).collect()
    };
    pairs.retain(|(_, to)| tracks.iter().any(|t| t.id == *to));
    let songs: Vec<Track> = waiting.iter().filter(|(_, g)| g.moved.is_none()).map(|(id, g)| g.link.track(id)).collect();
    if songs.is_empty() {
        return pairs;
    }
    let finder = Finder::new(tracks, folders, crate::libfix::artist_aliases(&state.data_dir));
    let mut elsewhere: Vec<&Track> = Vec::new();
    for t in &songs {
        match finder.on_own_album(&Was::of(t)) {
            Some(new) => pairs.push((t.id.clone(), new.id.clone())),
            None => elsewhere.push(t),
        }
    }
    let settled = |old: &str| waiting.get(old).is_some_and(|g| now.saturating_sub(g.since) >= DAY);
    let same_album = |old: &str, new: &str| {
        let (Some(g), Some(t)) = (waiting.get(old), finder.track(new)) else { return false };
        crate::state::match_key(&g.link.album) == crate::state::match_key(&t.album)
    };
    pairs.extend(crate::state::moved_songs(&elsewhere, &finder).into_iter().filter(|(old, new)| settled(old) || same_album(old, new)));
    pairs
}

/// A play that ended after its song's file was replaced goes to the song's new id. One followed to
/// another album is left as it is: `follow` moves it once that's certain.
pub fn to_current(state: &AppState, e: &mut PlayEvent) {
    let lib = state.library.lock();
    if lib.by_id.contains_key(&e.track_id) {
        return;
    }
    if let Some(new) = crate::state::moved_to(&e.track_id)
        && let Some(&i) = lib.by_id.get(&new)
        && lib.snapshot.tracks[i].album_id == e.album_id {
            e.track_id = new;
        }
}

/// The ids of every song in the history, the archive included.
fn heard(state: &AppState) -> HashSet<String> {
    let mut ids: HashSet<String> = state.history.lock().events.iter().map(|e| e.track_id.clone()).collect();
    for f in archive_files(&state.data_dir) {
        let _ = read_archive_from(&f, 0, |e| {
            ids.insert(e.track_id);
        });
    }
    ids
}

/// Points the plays of moved songs (old id → new id) at them, in history.json and the archive.
/// Returns how many plays changed.
pub fn move_plays(state: &AppState, moved: &HashMap<String, String>) -> usize {
    move_noting(state, moved).0
}

/// `move_plays`, also returning when each old id's plays started, to give them back (`give_back`).
fn move_noting(state: &AppState, moved: &HashMap<String, String>) -> (usize, HashMap<String, Vec<u64>>) {
    let albums = albums_of(state, moved.values());
    let times: RefCell<HashMap<String, Vec<u64>>> = RefCell::default();
    let count = rewrite(state, &|e| {
        let Some(new) = moved.get(&e.track_id) else { return false };
        times.borrow_mut().entry(e.track_id.clone()).or_default().push(e.at);
        point_at(e, new, &albums);
        true
    });
    (count, times.into_inner())
}

/// Songs whose file came back (Undo of a removed copy) get back the plays that went to another.
/// Returns how many plays changed.
fn give_back(state: &AppState, waiting: &HashMap<String, Gone>) -> usize {
    let back: Vec<(&String, &Moved)> = {
        let lib = state.library.lock();
        waiting.iter().filter(|(id, _)| lib.by_id.contains_key(*id)).filter_map(|(id, g)| Some((id, g.moved.as_ref()?))).collect()
    };
    if back.is_empty() {
        return 0;
    }
    // Who has each play now → whose it was.
    let mut owner: HashMap<&str, HashMap<u64, &String>> = HashMap::new();
    for (id, m) in &back {
        // The song that got them may have been replaced since (a loop can't go on forever).
        let mut holder = &m.to;
        for _ in 0..8 {
            match waiting.get(holder).and_then(|g| g.moved.as_ref()) {
                Some(next) => holder = &next.to,
                None => break,
            }
        }
        owner.entry(holder).or_default().extend(m.plays.iter().map(|at| (*at, *id)));
    }
    let albums = albums_of(state, back.iter().map(|(id, _)| *id));
    rewrite(state, &|e| {
        let Some(id) = owner.get(e.track_id.as_str()).and_then(|plays| plays.get(&e.at)) else { return false };
        point_at(e, id, &albums);
        true
    })
}

/// The songs' albums, read before the history is locked (the library is never locked while
/// holding the history).
fn albums_of<'a>(state: &AppState, ids: impl Iterator<Item = &'a String>) -> HashMap<String, String> {
    let lib = state.library.lock();
    ids.filter_map(|id| lib.by_id.get(id).map(|&i| (id.clone(), lib.snapshot.tracks[i].album_id.clone()))).collect()
}

fn point_at(e: &mut PlayEvent, id: &str, albums: &HashMap<String, String>) {
    e.track_id = id.to_string();
    if let Some(a) = albums.get(id) {
        e.album_id = a.clone();
    }
}

/// Changes plays with `point` (true: changed) in history.json and the archive's year files.
/// Returns how many changed.
fn rewrite(state: &AppState, point: &impl Fn(&mut PlayEvent) -> bool) -> usize {
    let mut h = state.history.lock();
    let changed: Vec<bool> = h.events.iter_mut().map(point).collect();
    let mut count = changed.iter().filter(|c| **c).count();
    if count > 0 {
        drop_doubles(&mut h.events, &changed);
        crate::state::write_json(&state.data_dir.join("history.json"), &*h);
    }
    // Under the history's lock: nothing is archived meanwhile.
    for f in archive_files(&state.data_dir) {
        let Ok(text) = std::fs::read(&f) else { continue };
        let (out, n) = move_lines(&text, point);
        if n == 0 {
            continue;
        }
        match crate::state::write_file(&f, &out, true) {
            Ok(()) => count += n,
            Err(e) => log::warn!("can't save {}: {e}", f.display()),
        }
    }
    count
}

/// Drops a changed play when its song already had one that started at that very second: the same
/// listen, which the phone sent back under the new id.
fn drop_doubles(events: &mut Vec<PlayEvent>, changed: &[bool]) {
    let doubles: Vec<bool> = {
        let had: HashSet<(&str, u64)> = events.iter().zip(changed).filter(|(_, c)| !**c).map(|(e, _)| (e.track_id.as_str(), e.at)).collect();
        events.iter().zip(changed).map(|(e, c)| *c && had.contains(&(e.track_id.as_str(), e.at))).collect()
    };
    let mut double = doubles.into_iter();
    events.retain(|_| !double.next().unwrap_or(false));
}

/// A year file's lines with their plays changed by `point`; every other line (damaged ones too)
/// stays byte for byte as it was. Returns the text and how many plays changed.
fn move_lines(text: &[u8], point: &impl Fn(&mut PlayEvent) -> bool) -> (Vec<u8>, usize) {
    let (mut out, mut n) = (Vec::with_capacity(text.len()), 0);
    for line in text.split_inclusive(|b| *b == b'\n') {
        let new = serde_json::from_slice::<PlayEvent>(line).ok().and_then(|mut e| if point(&mut e) { serde_json::to_vec(&e).ok() } else { None });
        match new {
            Some(l) => {
                out.extend_from_slice(&l);
                out.push(b'\n');
                n += 1;
            }
            None => out.extend_from_slice(line),
        }
    }
    (out, n)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet;
    impl crate::ctx::Host for Quiet {
        fn emit(&self, _: &str, _: serde_json::Value) {}
    }

    fn core(name: &str) -> (Ctx, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("cadence-playfollow-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("data")).unwrap();
        (crate::hub::open(base.join("data"), &base.join("local"), std::sync::Arc::new(Quiet)).0, base)
    }

    fn song(id: &str, title: &str, album: &str) -> Track {
        Track { id: id.into(), title: title.into(), artist: "Someone".into(), album: album.into(), album_id: format!("al-{album}"), duration: 200.0, ..Default::default() }
    }

    fn play(id: &str, at: u64) -> PlayEvent {
        PlayEvent { track_id: id.into(), album_id: "a".into(), at, listened: 200.0, duration: 200.0, skipped: false }
    }

    fn library(ctx: &Ctx, tracks: Vec<Track>) {
        ctx.state.library.lock().set_tracks(tracks, Vec::new());
    }

    fn ids(ctx: &Ctx) -> Vec<String> {
        ctx.state.history.lock().events.iter().map(|e| e.track_id.clone()).collect()
    }

    fn at(t: Track, path: &std::path::Path) -> Track {
        Track { path: path.to_string_lossy().into_owned(), ..t }
    }

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn plays_follow_a_replaced_file_in_the_history_and_the_archive() {
        let (ctx, base) = core("replaced");
        ctx.state.history.lock().events = vec![play("pf1-old", 1), play("pf1-other", 2)];
        let year = crate::history::archive_dir(&ctx.state.data_dir).join("1970.jsonl");
        std::fs::create_dir_all(year.parent().unwrap()).unwrap();
        std::fs::write(&year, format!("damaged\n{}\n", serde_json::to_string(&play("pf1-old", 0)).unwrap())).unwrap();
        library(&ctx, vec![song("pf1-new", "Harbour", "Tides")]);
        assert_eq!(follow(&ctx.state, &[song("pf1-old", "Harbour", "Tides")], NOW), 2);
        assert_eq!(ids(&ctx), ["pf1-new", "pf1-other"]);
        assert_eq!(ctx.state.history.lock().events[0].album_id, "al-Tides");
        let text = std::fs::read_to_string(&year).unwrap();
        assert!(text.starts_with("damaged\n") && text.contains("pf1-new") && !text.contains("pf1-old"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_new_file_that_arrives_later_still_gets_the_plays() {
        let (ctx, base) = core("later");
        ctx.state.history.lock().events = vec![play("pf2-old", 1)];
        library(&ctx, vec![]);
        assert_eq!(follow(&ctx.state, &[song("pf2-old", "Harbour", "Tides")], NOW), 0);
        library(&ctx, vec![song("pf2-new", "Harbour", "Tides")]);
        assert_eq!(follow(&ctx.state, &[], NOW + 60), 1);
        assert_eq!(ids(&ctx), ["pf2-new"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn plays_stay_when_two_songs_could_be_it_or_too_much_time_passed() {
        let (ctx, base) = core("unsure");
        ctx.state.history.lock().events = vec![play("pf3-old", 1)];
        library(&ctx, vec![song("pf3-a", "Harbour", "Live"), song("pf3-b", "Harbour", "Best")]);
        assert_eq!(follow(&ctx.state, &[song("pf3-old", "Harbour", "Tides")], NOW), 0);
        assert_eq!(follow(&ctx.state, &[], NOW + 2 * DAY), 0);
        library(&ctx, vec![song("pf3-new", "Harbour", "Tides")]);
        assert_eq!(follow(&ctx.state, &[], NOW + (KEEP_DAYS + 1) * DAY), 0);
        assert_eq!(ids(&ctx), ["pf3-old"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_copy_on_another_album_waits_a_day_for_the_songs_own_new_file() {
        let (ctx, base) = core("album");
        ctx.state.history.lock().events = vec![play("pf5-old", 1), play("pf5-gone", 2)];
        library(&ctx, vec![song("pf5-best", "Harbour", "Best"), song("pf5-live", "Lantern", "Live")]);
        assert_eq!(follow(&ctx.state, &[song("pf5-old", "Harbour", "Tides"), song("pf5-gone", "Lantern", "Tides")], NOW), 0);
        library(&ctx, vec![song("pf5-best", "Harbour", "Best"), song("pf5-new", "Harbour", "Tides"), song("pf5-live", "Lantern", "Live")]);
        assert_eq!(follow(&ctx.state, &[], NOW + 60), 1);
        assert_eq!(follow(&ctx.state, &[], NOW + DAY), 1);
        assert_eq!(ids(&ctx), ["pf5-new", "pf5-live"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_song_of_a_single_file_album_keeps_its_plays_while_the_file_is_there() {
        let (ctx, base) = core("cue");
        let folder = base.join("music");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("album.flac");
        std::fs::write(&file, b"x").unwrap();
        ctx.state.settings.lock().folders = vec![folder.to_string_lossy().into_owned()];
        ctx.state.history.lock().events = vec![play("pf6-old", 1)];
        library(&ctx, vec![song("pf6-other", "Harbour", "Tides")]);
        let old = Track { cue: Some(crate::cue::Span { start: 0.0, end: None }), ..at(song("pf6-old", "Harbour", "Tides"), &file) };
        assert_eq!(follow(&ctx.state, &[old], NOW), 0);
        assert_eq!(follow(&ctx.state, &[], NOW + 2 * DAY), 0);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(follow(&ctx.state, &[], NOW + 2 * DAY), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_play_that_ends_after_its_file_was_replaced_goes_to_the_new_song() {
        let (ctx, base) = core("running");
        library(&ctx, vec![song("pf8-new", "Harbour", "Tides")]);
        crate::state::remember_moves([("pf8-old", "pf8-new")]);
        let mut e = PlayEvent { album_id: "al-Tides".into(), ..play("pf8-old", 1) };
        to_current(&ctx.state, &mut e);
        assert_eq!(e.track_id, "pf8-new");
        let mut other = PlayEvent { album_id: "al-Best".into(), ..play("pf8-old", 1) };
        to_current(&ctx.state, &mut other);
        assert_eq!(other.track_id, "pf8-old", "another album: not certain yet");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_removed_copy_that_comes_back_gets_its_own_plays_back() {
        let (ctx, base) = core("undo");
        let (a, b, c) = (song("pf9-a", "Harbour", "Tides"), song("pf9-b", "Harbour", "Tides"), song("pf9-c", "Harbour", "Tides"));
        ctx.state.history.lock().events = vec![play("pf9-a", 1), play("pf9-b", 2), play("pf9-a", 3)];
        library(&ctx, vec![b.clone()]);
        assert_eq!(follow(&ctx.state, &[a.clone()], NOW), 2);
        assert_eq!(ids(&ctx), ["pf9-b", "pf9-b", "pf9-b"]);
        // The copy that stayed is replaced as well, then the first file comes back.
        library(&ctx, vec![c.clone()]);
        assert_eq!(follow(&ctx.state, &[b], NOW + 60), 3);
        library(&ctx, vec![a, c]);
        assert_eq!(follow(&ctx.state, &[], NOW + 120), 2);
        assert_eq!(ids(&ctx), ["pf9-a", "pf9-c", "pf9-a"]);
        assert_eq!(follow(&ctx.state, &[], NOW + 180), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_play_the_phone_sent_back_under_the_new_id_counts_once() {
        let (ctx, base) = core("double");
        ctx.state.history.lock().events = vec![play("pf10-old", 1), play("pf10-new", 1), play("pf10-old", 5)];
        library(&ctx, vec![song("pf10-new", "Harbour", "Tides")]);
        follow(&ctx.state, &[song("pf10-old", "Harbour", "Tides")], NOW);
        let at: Vec<u64> = ctx.state.history.lock().events.iter().map(|e| e.at).collect();
        assert_eq!((ids(&ctx), at), (vec!["pf10-new".to_string(), "pf10-new".into()], vec![1, 5]));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_playlist_song_followed_to_another_album_still_gets_its_own_new_file() {
        let (ctx, base) = core("listed");
        ctx.state.history.lock().events = vec![play("pf11-old", 1)];
        let old = song("pf11-old", "Harbour", "Tides");
        library(&ctx, vec![song("pf11-best", "Harbour", "Best")]);
        ctx.state.follow_moved(&[], std::slice::from_ref(&old));
        assert_eq!(crate::state::moved_to("pf11-old").as_deref(), Some("pf11-best"));
        assert_eq!(follow(&ctx.state, &[old], NOW), 0);
        library(&ctx, vec![song("pf11-best", "Harbour", "Best"), song("pf11-new", "Harbour", "Tides")]);
        assert_eq!(follow(&ctx.state, &[], NOW + 60), 1);
        assert_eq!(ids(&ctx), ["pf11-new"]);
        // A play saved late under the old id goes there too.
        ctx.state.history.lock().events.push(play("pf11-old", 9));
        assert_eq!(follow(&ctx.state, &[], NOW + 120), 1);
        assert_eq!(ids(&ctx), ["pf11-new", "pf11-new"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_song_replaced_twice_keeps_its_plays() {
        let (ctx, base) = core("twice");
        ctx.state.history.lock().events = vec![play("pf7-a", 1)];
        library(&ctx, vec![song("pf7-b", "Harbour", "Tides Deluxe")]);
        follow(&ctx.state, &[song("pf7-a", "Harbour", "Tides")], NOW);
        assert_eq!(follow(&ctx.state, &[], NOW + DAY), 1);
        library(&ctx, vec![song("pf7-c", "Harbour", "Tides Deluxe")]);
        assert_eq!(follow(&ctx.state, &[song("pf7-b", "Harbour", "Tides Deluxe")], NOW + 2 * DAY), 1);
        assert_eq!(ids(&ctx), ["pf7-c"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn plays_lost_before_are_found_through_the_backups_once() {
        let (ctx, base) = core("seed");
        let folder = base.join("music");
        std::fs::create_dir_all(&folder).unwrap();
        ctx.state.settings.lock().folders = vec![folder.to_string_lossy().into_owned()];
        library(&ctx, vec![at(song("pf4-old", "Harbour", "Tides"), &folder.join("gone.m4a"))]);
        ctx.state.history.lock().events = vec![play("pf4-old", 1)];
        ctx.state.save_history();
        crate::backup::snapshot(&ctx.state, "auto").unwrap();
        library(&ctx, vec![song("pf4-new", "Harbour", "Tides")]);
        assert_eq!(follow(&ctx.state, &[], NOW), 1);
        assert_eq!(ids(&ctx), ["pf4-new"]);
        assert!(ctx.state.data_dir.join(FILE).exists());
        assert_eq!(follow(&ctx.state, &[], NOW), 0);
        let _ = std::fs::remove_dir_all(&base);
    }
}
