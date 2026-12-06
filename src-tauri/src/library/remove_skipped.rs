//! Moving skipped songs' files to the Recycle Bin (deleted on phones), with undo via `changes`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::ctx::Ctx;
use crate::health::Removed;
use crate::library::Track;

/// Splits `ids` into songs safe to remove (skipped, non-CUE, not playing, inside music folders)
/// and human-readable reasons for any that were left alone.
pub(crate) fn classify<'a>(
    ids: &[String],
    tracks: &'a HashMap<String, usize>,
    all: &'a [Track],
    folders: &[String],
    playing: Option<&str>,
    is_skipped: impl Fn(&Track) -> bool,
) -> (Vec<&'a Track>, Vec<String>) {
    let mut seen = HashSet::new();
    let mut doomed = Vec::new();
    let mut left_alone = Vec::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            continue;
        }
        let Some(t) = tracks.get(id).and_then(|&i| all.get(i)) else { continue };
        let name = if crate::autotag::untagged(t) { t.title.clone() } else { format!("{} – {}", t.artist, t.title) };
        let inside = folders.iter().any(|f| Path::new(&t.path).starts_with(f));
        if !is_skipped(t) {
            left_alone.push(format!("{name}: not marked as skipped"));
        } else if t.cue.is_some() {
            left_alone.push(format!("{name}: part of a single-file album, its file holds the whole album"));
        } else if playing == Some(t.id.as_str()) {
            left_alone.push(format!("{name}: it's playing"));
        } else if !inside {
            left_alone.push(format!("{name}: not inside your music folders"));
        } else {
            doomed.push(t);
        }
    }
    (doomed, left_alone)
}

/// Moves skipped songs' files to the Recycle Bin (deleted on phones) and removes them from the
/// skip list; leaves CUE-split, non-skipped, currently playing, and out-of-folder songs alone.
pub fn delete_skipped(ctx: &Ctx, ids: &[String]) -> Removed {
    let state = &ctx.state;
    let folders: Vec<String> = state.settings.lock().folders.clone();
    let rule = state.skip_rule();
    let playing = {
        let s = state.engine.status();
        s.index.and_then(|i| s.queue.get(i)).cloned()
    };
    let recycled = !cfg!(any(target_os = "android", target_os = "ios"));
    let (doomed, skipped) = {
        let lib = state.library.lock();
        let (list, left_alone) = classify(ids, &lib.by_id, &lib.snapshot.tracks, &folders, playing.as_deref(), |t| rule.skips(t));
        (list.into_iter().cloned().collect::<Vec<_>>(), left_alone)
    };
    let mut out = Removed { deleted: 0, freed: 0, skipped, change: None, recycled };
    let n = doomed.len();
    let mut rec = crate::changes::Recorder::new(ctx, format!("Removed {n} skipped {}", if n == 1 { "song" } else { "songs" }));
    let mut removed_ids = Vec::new();
    for t in doomed {
        match crate::changes::to_recycle_bin(Path::new(&t.path)) {
            Ok(()) => {
                out.deleted += 1;
                out.freed += t.size;
                rec.removed(&t.path);
                removed_ids.push(t.id);
            }
            Err(e) => out.skipped.push(format!("{} – {}: {e}", t.artist, t.title)),
        }
    }
    if !removed_ids.is_empty() {
        {
            let mut s = state.settings.lock();
            for id in &removed_ids {
                s.skipped.remove(id);
            }
        }
        state.save_settings_later();
        log::info!("removed {} skipped files ({} bytes)", out.deleted, out.freed);
        if recycled && crate::changes::CAN_BRING_BACK {
            out.change = rec.finish(ctx);
        }
        crate::jobs::start_scan(ctx.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::classify;
    use crate::cue::Span;
    use crate::library::Track;
    use std::collections::{HashMap, HashSet};

    fn song(id: &str, path: &str, cue: bool) -> Track {
        Track {
            id: id.into(),
            path: path.into(),
            title: format!("Title {id}"),
            artist: "Artist".into(),
            cue: cue.then_some(Span { start: 0.0, end: Some(100.0) }),
            ..Default::default()
        }
    }

    #[test]
    fn classifies_skipped_songs_safely() {
        let all = vec![
            song("ok", "D:/Music/ok.flac", false),
            song("keep", "D:/Music/keep.flac", false),
            song("cue", "D:/Music/cue.flac", true),
            song("play", "D:/Music/play.flac", false),
            song("ext", "D:/Elsewhere/ext.flac", false),
        ];
        let by_id: HashMap<String, usize> = all.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect();
        let skipped: HashSet<&str> = ["ok", "cue", "play", "ext"].into_iter().collect();
        let folders = vec!["D:/Music".to_string()];
        let ids: Vec<String> = ["ok", "ok", "keep", "cue", "play", "ext", "missing"].iter().map(|s| (*s).into()).collect();

        let (doomed, left_alone) = classify(&ids, &by_id, &all, &folders, Some("play"), |t| skipped.contains(t.id.as_str()));
        assert_eq!(doomed.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["ok"]);
        assert_eq!(left_alone.len(), 4);
        assert!(left_alone[0].contains("not marked as skipped"));
        assert!(left_alone[1].contains("single-file album"));
        assert!(left_alone[2].contains("playing"));
        assert!(left_alone[3].contains("music folders"));
    }
}
