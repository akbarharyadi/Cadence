//! What Discover suggested before, and when, so a song doesn't come back too soon. The songs are in
//! `ai-recommend-seen.json` ("artist|title", oldest first, as earlier versions wrote it), the times
//! in `ai-recommend-dates.json` beside it.

use std::collections::HashMap;
use std::path::Path;

use crate::ai::{Discovery, REPEAT_AT};
use crate::catalog::core_title;
use crate::identity::Identity;

const SONGS: &str = "ai-recommend-seen.json";
const DATES: &str = "ai-recommend-dates.json";
/// A suggested song isn't suggested again for this many days, however well it's rated.
pub const WAIT_DAYS: u64 = 60;
/// Songs remembered; more only while they still have to wait, up to `AT_MOST`.
const KEEP: usize = 800;
const AT_MOST: usize = 5_000;
/// Songs the AI is told not to suggest again.
const TOLD: usize = 150;

pub struct Suggested {
    songs: Vec<String>,
    /// Song → when it was last suggested (unix seconds).
    dates: HashMap<String, u64>,
}

fn key(d: &Discovery) -> String {
    format!("{}|{}", d.artist.trim().to_lowercase(), d.title.trim().to_lowercase())
}

/// A title to compare: without "(feat. …)" and the like, or whole when nothing else is left.
fn title(s: &str) -> String {
    let core = core_title(s);
    if core.is_empty() { crate::state::match_key(s) } else { core }
}

/// Whether a remembered song is this suggestion, also under its or its artist's other names.
fn same(song: &str, d: &Discovery, who: &Identity) -> bool {
    let Some((artist, name)) = song.split_once('|') else { return false };
    let name = title(name);
    std::iter::once(&d.title).chain(&d.other_names.titles).any(|t| title(t) == name)
        && std::iter::once(&d.artist).chain(&d.other_names.artists).any(|a| crate::state::same_artist(a, artist, who))
}

impl Suggested {
    /// Songs without a time (suggested before times were kept) count as suggested now.
    pub fn load(dir: &Path, now: u64) -> Self {
        let mut songs: Vec<String> = crate::state::read_json(&dir.join(SONGS));
        // What earlier versions suggested before the list was kept (once: songs forgotten since
        // mustn't come back with today's date).
        let old_files: &[&str] = if dir.join(DATES).exists() { &[] } else { &["ai-recommend.json", "ai-discover.json"] };
        for name in old_files {
            let old: crate::ai::RecommendCache = crate::state::read_json(&dir.join(name));
            for k in old.picks.iter().map(key) {
                if !songs.contains(&k) {
                    songs.insert(0, k);
                }
            }
        }
        let mut dates: HashMap<String, u64> = crate::state::read_json(&dir.join(DATES));
        for s in &songs {
            dates.entry(s.clone()).or_insert(now);
        }
        Suggested { songs, dates }
    }

    fn waits(&self, song: &str, now: u64) -> bool {
        self.dates.get(song).is_some_and(|at| now.saturating_sub(*at) < WAIT_DAYS * 86_400)
    }

    /// Whether Discover may show it: new, or suggested long enough ago and rated `REPEAT_AT` or better.
    pub fn may_show(&self, d: &Discovery, now: u64) -> bool {
        let who = crate::identity::current();
        let mut before = self.songs.iter().filter(|s| same(s, d, &who)).peekable();
        before.peek().is_none() || d.rating >= REPEAT_AT && !before.any(|s| self.waits(s, now))
    }

    /// The newest songs that have to wait, as the AI is told them ("artist - title").
    pub fn waiting(&self, now: u64) -> Vec<String> {
        self.songs.iter().rev().filter(|s| self.waits(s, now)).take(TOLD).map(|s| s.replacen('|', " - ", 1)).collect()
    }

    /// Remembers what was suggested now, as the newest.
    fn add(&mut self, picks: &[Discovery], now: u64) {
        for k in picks.iter().map(key) {
            self.songs.retain(|s| *s != k);
            self.dates.insert(k.clone(), now);
            self.songs.push(k);
        }
        let (mut excess, mut over) = (self.songs.len().saturating_sub(KEEP), self.songs.len().saturating_sub(AT_MOST));
        let songs = std::mem::take(&mut self.songs);
        for s in songs {
            // The oldest first.
            if over > 0 || excess > 0 && !self.waits(&s, now) {
                self.dates.remove(&s);
                over = over.saturating_sub(1);
                excess = excess.saturating_sub(1);
            } else {
                self.songs.push(s);
            }
        }
    }

    /// Adds `picks` to what's saved now: another search may have saved its own since this one began.
    pub fn remember(dir: &Path, picks: &[Discovery], now: u64) {
        static SAVING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let _one = SAVING.lock();
        let mut s = Self::load(dir, now);
        s.add(picks, now);
        s.save(dir);
    }

    fn save(&self, dir: &Path) {
        crate::state::write_json(&dir.join(SONGS), &self.songs);
        crate::state::write_json(&dir.join(DATES), &self.dates);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 86_400;

    fn pick(artist: &str, title: &str, rating: u8) -> Discovery {
        Discovery { artist: artist.into(), title: title.into(), rating, ..Default::default() }
    }

    fn empty() -> Suggested {
        Suggested { songs: Vec::new(), dates: HashMap::new() }
    }

    #[test]
    fn a_song_waits_sixty_days_however_well_it_is_rated() {
        let mut s = empty();
        assert!(s.may_show(&pick("Someone", "Harbour", 10), NOW));
        s.add(&[pick("Someone", "Harbour", 99)], NOW);
        assert!(!s.may_show(&pick("Someone", "Harbour", 99), NOW + 59 * DAY));
        assert!(s.may_show(&pick("Someone", "Harbour", REPEAT_AT), NOW + 60 * DAY));
        assert!(!s.may_show(&pick("Someone", "Harbour", REPEAT_AT - 1), NOW + 60 * DAY));
    }

    #[test]
    fn a_full_list_forgets_only_songs_that_waited_long_enough() {
        let mut s = empty();
        s.add(&[pick("Someone", "Old", 90)], NOW - 61 * DAY);
        s.add(&(0..KEEP + 100).map(|i| pick("Someone", &format!("Harbour {i}"), 90)).collect::<Vec<_>>(), NOW);
        assert!(s.may_show(&pick("Someone", "Old", 10), NOW), "forgotten: new again");
        assert!(!s.may_show(&pick("Someone", "Harbour 0", 99), NOW));
    }

    #[test]
    fn two_searches_at_once_both_remember_their_songs() {
        let dir = std::env::temp_dir().join(format!("cadence-suggested-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Suggested::remember(&dir, &[pick("Someone", "Harbour", 90)], NOW);
        Suggested::remember(&dir, &[pick("Someone", "Lantern", 90)], NOW);
        assert_eq!(Suggested::load(&dir, NOW).songs, ["someone|harbour", "someone|lantern"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_spelling_of_the_song_waits_too_but_not_another_artists() {
        let mut s = empty();
        s.add(&[pick("Someone", "Harbour (feat. Guest)", 90)], NOW);
        assert!(!s.may_show(&pick("SOMEONE", "Harbour", 90), NOW + DAY));
        let mut other = pick("Dareka", "Minato", 90);
        other.other_names.artists = vec!["Someone".into()];
        other.other_names.titles = vec!["Harbour".into()];
        assert!(!s.may_show(&other, NOW + DAY));
        assert!(s.may_show(&pick("Nobody", "Harbour", 90), NOW + DAY));
    }

    #[test]
    fn songs_saved_without_a_time_start_waiting_now_and_times_are_kept() {
        let dir = std::env::temp_dir().join(format!("cadence-suggested-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(SONGS), r#"["someone|harbour"]"#).unwrap();
        let s = Suggested::load(&dir, NOW);
        assert_eq!(s.waiting(NOW), ["someone - harbour"]);
        s.save(&dir);
        let later = Suggested::load(&dir, NOW + 61 * DAY);
        assert!(later.waiting(NOW + 61 * DAY).is_empty());
        assert!(later.may_show(&pick("Someone", "Harbour", 90), NOW + 61 * DAY));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
