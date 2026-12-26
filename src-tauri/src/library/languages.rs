//! Song languages as the UI sees them, plus the listener's manual language overrides.
//!
//! Automatic guesses come from `songlang` through `dj::facts` (on this computer: script, saved
//! lyrics, artist country, album/artist majority). Overrides are kept in `language-overrides.json`
//! (backed up), keyed by song id with the song's tags and file path so they follow moved files.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::ctx::Ctx;
use crate::library::Track;
use crate::songlang::Lang;
use crate::state::{AppState, match_key};

pub const FILE: &str = "language-overrides.json";

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Override {
    pub lang: Lang,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    /// Empty for songs in a single-file album (CUE) or older entries.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
}

impl Override {
    pub fn of(t: &Track, lang: Lang) -> Self {
        Self {
            lang,
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            duration: t.duration,
            path: if t.cue.is_none() { t.path.clone() } else { String::new() },
        }
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LanguageOverrides {
    pub items: HashMap<String, Override>,
}

impl LanguageOverrides {
    pub fn set(&mut self, t: &Track, lang: Lang) {
        self.items.insert(t.id.clone(), Override::of(t, lang));
    }

    pub fn clear(&mut self, id: &str) -> bool {
        self.items.remove(id).is_some()
    }

    pub fn langs(&self) -> HashMap<String, Lang> {
        self.items.iter().map(|(id, o)| (id.clone(), o.lang)).collect()
    }

    /// Each overridden song as it is remembered, for relinking after a restore.
    pub fn as_tracks(&self) -> Vec<Track> {
        self.items
            .iter()
            .map(|(id, o)| Track {
                id: id.clone(),
                title: o.title.clone(),
                artist: o.artist.clone(),
                album: o.album.clone(),
                duration: o.duration,
                path: o.path.clone(),
                ..Default::default()
            })
            .collect()
    }

    /// Notes the file path for entries saved without one.
    pub fn note_paths<'a>(&mut self, lookup: impl Fn(&str) -> Option<&'a Track>) -> usize {
        let mut noted = 0;
        for (id, o) in self.items.iter_mut().filter(|(_, o)| o.path.is_empty()) {
            if let Some(t) = lookup(id).filter(|t| t.cue.is_none()) {
                o.path = t.path.clone();
                noted += 1;
            }
        }
        noted
    }

    pub fn has_gone(&self, known: impl Fn(&str) -> bool) -> bool {
        self.items.keys().any(|id| !known(id))
    }

    /// Moves entries to their song's new id unless the new id already has an override.
    pub(crate) fn follow<'a>(&mut self, moved: &HashMap<String, String>, lookup: impl Fn(&str) -> Option<&'a Track>) -> usize {
        let mut n = 0;
        for (old, new) in moved {
            if old == new || self.items.contains_key(new) || !self.items.contains_key(old) {
                continue;
            }
            let Some(t) = lookup(new) else { continue };
            let Some(old_entry) = self.items.remove(old) else { continue };
            self.items.insert(new.clone(), Override::of(t, old_entry.lang));
            n += 1;
        }
        n
    }

    /// Relinks entries whose song id disappeared (moved/renamed/replaced), keeping ambiguous
    /// matches and entries on unplugged drives untouched.
    pub(crate) fn relink(&mut self, finder: &crate::state::Finder) -> usize {
        use crate::state::Found;
        let found: Vec<(String, &Track, Found, String)> = self
            .items
            .iter()
            .filter(|(id, _)| finder.track(id).is_none())
            .filter_map(|(id, o)| {
                let was = crate::state::Was {
                    id,
                    path: &o.path,
                    cue: o.path.is_empty(),
                    title: &o.title,
                    artist: &o.artist,
                    album: &o.album,
                    duration: o.duration,
                };
                finder.find(&was).map(|(new, how)| (id.clone(), new, how, match_key(&o.album)))
            })
            .collect();
        let mut moved = 0;
        for (old_id, new, how, album) in &found {
            if *how == Found::Same && found.iter().any(|(o, n, _, a)| n.id == new.id && o != old_id && a != album) {
                continue;
            }
            if self.items.contains_key(&new.id) {
                continue;
            }
            let Some(old_entry) = self.items.remove(old_id.as_str()) else { continue };
            self.items.insert(new.id.clone(), Override::of(new, old_entry.lang));
            moved += 1;
        }
        moved
    }
}

/// Detected and user-set languages sent to the UI.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongLanguages {
    /// Track id → language code (omits `"unknown"` so the map stays small).
    pub langs: HashMap<String, String>,
    /// Track id → overridden language code (includes `"unknown"`).
    pub overrides: HashMap<String, String>,
}

/// Effective language for a song, matching `dj::Facts::sung_in`.
pub fn effective_lang(s: &crate::dj::Song) -> Lang {
    if s.lang != Lang::Unknown && s.lang_conf >= crate::dj::LANG_MIN {
        s.lang
    } else if s.artist_lang != Lang::Unknown {
        s.artist_lang
    } else {
        Lang::Unknown
    }
}

/// Builds the current language snapshot without holding library or override locks during `dj::facts`.
pub fn snapshot(state: &AppState) -> SongLanguages {
    let facts = crate::dj::facts(state);
    let mut langs = HashMap::new();
    for s in &facts.songs {
        let lang = effective_lang(s);
        if lang != Lang::Unknown {
            langs.insert(s.id.clone(), lang.code().to_string());
        }
    }
    let overrides = state
        .language_overrides
        .lock()
        .items
        .iter()
        .map(|(id, o)| (id.clone(), o.lang.code().to_string()))
        .collect();
    SongLanguages { langs, overrides }
}

pub fn get_song_languages(ctx: &Ctx) -> Result<SongLanguages, String> {
    Ok(snapshot(&ctx.state))
}

fn parse_choice(lang: Option<&str>) -> Result<Option<Lang>, String> {
    let Some(raw) = lang else { return Ok(None) };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    if trimmed.eq_ignore_ascii_case("unknown") {
        return Ok(Some(Lang::Unknown));
    }
    Lang::parse(trimmed).map(Some).ok_or_else(|| format!("Unknown language “{trimmed}”"))
}

pub fn save(state: &AppState) {
    crate::state::write_json(&state.data_dir.join(FILE), &*state.language_overrides.lock());
}

/// Notes missing paths and relinks moved/replaced songs; called from `AppState::follow_moved`.
pub(crate) fn follow_moved(state: &AppState, folders: &[String]) {
    let changed = {
        let lib = state.library.lock();
        let mut overrides = state.language_overrides.lock();
        let lookup = |id: &str| lib.by_id.get(id).map(|&i| &lib.snapshot.tracks[i]);
        let mut changed = overrides.note_paths(lookup) > 0;
        if overrides.has_gone(|id| lib.by_id.contains_key(id)) {
            let finder = crate::state::Finder::new(&lib.snapshot.tracks, folders, crate::libfix::artist_aliases(&state.data_dir));
            changed |= overrides.relink(&finder) > 0;
        }
        changed
    };
    if changed {
        save(state);
    }
}

pub fn set_song_languages(ctx: &Ctx, ids: Vec<String>, lang: Option<String>) -> Result<SongLanguages, String> {
    crate::data::not_while_restoring()?;
    let choice = parse_choice(lang.as_deref())?;
    {
        let lib = ctx.state.library.lock();
        let mut overrides = ctx.state.language_overrides.lock();
        for id in &ids {
            match choice {
                Some(l) => {
                    if let Some(&idx) = lib.by_id.get(id)
                        && let Some(t) = lib.snapshot.tracks.get(idx)
                    {
                        overrides.set(t, l);
                    }
                }
                None => {
                    overrides.clear(id);
                }
            }
        }
    }
    save(&ctx.state);
    crate::dj::invalidate();
    crate::stats::invalidate(&ctx.state.data_dir);
    let out = snapshot(&ctx.state);
    ctx.emit("song-languages-changed", ());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctx::Host;
    use std::sync::Arc;

    struct SilentHost;
    impl Host for SilentHost {
        fn emit(&self, _event: &str, _payload: serde_json::Value) {}
    }

    fn song(id: &str, title: &str, artist: &str, album: &str, duration: f64) -> Track {
        Track { id: id.into(), title: title.into(), artist: artist.into(), album: album.into(), album_artist: artist.into(), album_id: format!("al-{album}"), duration, ..Default::default() }
    }

    fn test_ctx(name: &str) -> (Ctx, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("cadence-lang-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let (ctx, _rx) = crate::hub::open(data, &base.join("local"), Arc::new(SilentHost));
        (ctx, base)
    }

    #[test]
    fn set_and_clear_override_round_trip() {
        let t = song("s1", "Night Walk", "Nocturne Band", "City", 210.0);
        let mut overrides = LanguageOverrides::default();
        overrides.set(&t, Lang::Ja);
        let json = serde_json::to_string(&overrides).unwrap();
        let loaded: LanguageOverrides = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.langs().get("s1"), Some(&Lang::Ja));
        let mut loaded = loaded;
        assert!(loaded.clear("s1"));
        assert!(!loaded.clear("s1"));
        assert!(loaded.items.is_empty());
    }

    #[test]
    fn overrides_follow_moved_songs_and_survive_unplugged_drives() {
        let old = song("old", "Moonlight", "Silver Trio", "Dusk", 195.0);
        let mut overrides = LanguageOverrides::default();
        overrides.set(&old, Lang::Zh);
        let library = vec![
            song("cover", "Moonlight", "Other Group", "Covers", 195.0),
            song("new", "Moonlight", "Silver Trio", "Dusk", 195.3),
        ];
        let finder = crate::state::Finder::new(&library, &[], Default::default());
        assert_eq!(overrides.relink(&finder), 1);
        assert_eq!(overrides.langs().get("new"), Some(&Lang::Zh));
        assert!(!overrides.items.contains_key("old"));

        // Unplugged folder: entry stays intact.
        let base = std::env::temp_dir().join(format!("cadence-lang-offline-{}", std::process::id()));
        let folder = base.join("Unplugged");
        let mut offline = song("off1", "Horizon", "Sky Band", "West", 200.0);
        offline.path = folder.join("Horizon.flac").to_string_lossy().into_owned();
        let mut overrides = LanguageOverrides::default();
        overrides.set(&offline, Lang::Id);
        let elsewhere = [song("elsewhere", "Horizon", "Sky Band", "West", 200.0)];
        let finder = crate::state::Finder::new(&elsewhere, &[folder.to_string_lossy().into_owned()], Default::default());
        assert_eq!(overrides.relink(&finder), 0);
        assert_eq!(overrides.langs().get("off1"), Some(&Lang::Id));
    }

    #[test]
    fn manual_override_and_explicit_unknown_reflect_in_snapshot_and_reject_bad_code() {
        let (ctx, base) = test_ctx("snapshot");
        let t1 = song("l1", "よるのうた", "Kana Band", "Album1", 200.0);
        let t2 = song("l2", "あさのうた", "Kana Band", "Album1", 200.0);
        let t3 = song("l3", "Aurora", "Kana Band", "Album1", 200.0);
        ctx.state.library.lock().set_tracks(vec![t1, t2, t3], Vec::new());

        let initial = get_song_languages(&ctx).unwrap();
        assert_eq!(initial.langs.get("l1").map(String::as_str), Some("ja"));
        assert_eq!(initial.langs.get("l3").map(String::as_str), Some("ja"), "takes album majority");

        // Override l1 to English.
        let after_en = set_song_languages(&ctx, vec!["l1".into()], Some("en".into())).unwrap();
        assert_eq!(after_en.langs.get("l1").map(String::as_str), Some("en"));
        assert_eq!(after_en.overrides.get("l1").map(String::as_str), Some("en"));

        // Override l3 to explicit Unknown: must stay omitted from langs and present in overrides.
        let after_unknown = set_song_languages(&ctx, vec!["l3".into()], Some("unknown".into())).unwrap();
        assert!(!after_unknown.langs.contains_key("l3"));
        assert_eq!(after_unknown.overrides.get("l3").map(String::as_str), Some("unknown"));

        // Clear l1 back to Automatic (Japanese).
        let after_auto = set_song_languages(&ctx, vec!["l1".into()], None).unwrap();
        assert_eq!(after_auto.langs.get("l1").map(String::as_str), Some("ja"));
        assert!(!after_auto.overrides.contains_key("l1"));

        // Invalid code returns an error.
        assert!(set_song_languages(&ctx, vec!["l1".into()], Some("klingon".into())).is_err());

        crate::dj::invalidate();
        crate::stats::invalidate(&ctx.state.data_dir);
        let _ = std::fs::remove_dir_all(&base);
    }
}
