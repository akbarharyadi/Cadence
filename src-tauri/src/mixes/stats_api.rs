//! Listening stats, profile, and artist credit aggregation behind `api.rs`.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::ctx::Ctx;
use crate::state::AppState;

/// Splits a genre tag into genres ("J-Pop; Anime" → two), trimmed.
fn genres_of(tag: &str) -> impl Iterator<Item = &str> {
    tag.split([';', '/', ',', '|']).map(str::trim).filter(|g| g.len() >= 2)
}

/// Adds up plays per name, case-insensitively (the first spelling seen is kept), most first.
fn tally<'a>(items: impl Iterator<Item = (&'a str, u32)>) -> Vec<crate::ai::Count> {
    let mut by: HashMap<String, crate::ai::Count> = HashMap::new();
    for (name, n) in items {
        by.entry(name.to_lowercase())
            .or_insert_with(|| crate::ai::Count { name: name.to_string(), plays: 0 })
            .plays += n;
    }
    let mut v: Vec<_> = by.into_values().collect();
    v.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.name.cmp(&b.name)));
    v.truncate(30);
    v
}

/// What the listener plays most: in the last 30 days ("this month") and all time, by artist,
/// genre and song. A play counts when half the song (or 30 s) was heard and it wasn't skipped.
/// (`blocking`: it goes through the whole history and library.)
pub fn listening_profile(ctx: &Ctx) -> Result<crate::ai::Profile, String> {
    Ok(profile(&ctx.state))
}

pub(crate) fn profile(state: &AppState) -> crate::ai::Profile {
    let since = crate::history::now().saturating_sub(30 * 86_400);
    let (month, all) = {
        let h = state.history.lock();
        let mut m: HashMap<String, u32> = HashMap::new();
        for e in h.events.iter().filter(|e| e.at >= since && !e.skipped && (e.listened >= 30.0 || e.listened >= e.duration * 0.5)) {
            *m.entry(e.track_id.clone()).or_insert(0) += 1;
        }
        (m, h.stats().plays)
    };
    let marks = state.marks.lock().view();
    let lib = state.library.lock();
    let track = |id: &str| lib.by_id.get(id).map(|&i| &lib.snapshot.tracks[i]);
    let m: Vec<_> = month.iter().filter_map(|(id, &n)| track(id).map(|t| (t, n))).collect();
    let a: Vec<_> = all.iter().filter_map(|(id, &n)| track(id).map(|t| (t, n))).collect();
    let mut songs: Vec<crate::ai::Count> = m
        .iter()
        .map(|(t, n)| crate::ai::Count { name: format!("{} - {}", t.artist, t.title), plays: *n })
        .collect();
    songs.sort_by(|x, y| y.plays.cmp(&x.plays).then_with(|| x.name.cmp(&y.name)));
    songs.truncate(30);
    crate::ai::Profile {
        month_artists: tally(m.iter().map(|(t, n)| (t.artist.as_str(), *n))),
        month_genres: tally(m.iter().flat_map(|(t, n)| genres_of(&t.genre).map(move |g| (g, *n)))),
        month_songs: songs,
        artists: tally(a.iter().map(|(t, n)| (t.artist.as_str(), *n))),
        // Every genre in the library, weighted by plays (+1, so unplayed genres are listed too).
        genres: tally(lib.snapshot.tracks.iter().flat_map(|t| {
            let n = all.get(&t.id).copied().unwrap_or(0) + 1;
            genres_of(&t.genre).map(move |g| (g, n))
        })),
        favorites: crate::mixes::discover::favorites(&lib.snapshot.tracks, &marks, &all),
    }
}

/// A song, artist or album in the listening stats.
#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StatItem {
    /// Track or album id; the name for an artist.
    pub id: String,
    pub name: String,
    /// The artist (songs, albums).
    pub sub: String,
    /// Plays heard to the end.
    pub finished: u32,
    /// All plays, finished or not.
    pub plays: u32,
    pub minutes: u32,
}

/// What was played in a time range ("week", "month", "year", "all"), and what most often to the end.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListeningStats {
    pub range: String,
    pub plays: u32,
    /// Heard to the end (90% of the song, or within 10 s of the end, and not skipped).
    pub finished: u32,
    pub skipped: u32,
    pub minutes: u32,
    pub songs: u32,
    pub artists: u32,
    pub albums: u32,
    pub top_songs: Vec<StatItem>,
    pub top_artists: Vec<StatItem>,
    pub top_albums: Vec<StatItem>,
    /// Listening minutes per day (week, month) or per 30 days (year), oldest first; empty for "all".
    pub timeline: Vec<u32>,
    // The sections below (stats.rs): over the whole history (archive included); the range ones
    // say so.
    /// Songs played on this date in earlier years.
    pub on_this_day: Vec<crate::stats::DayItem>,
    /// Songs played often, loved or rated 4–5 stars, not played for 180 days.
    pub forgotten: Vec<crate::stats::Forgotten>,
    /// Plays per local hour, 0–23 (the range).
    pub clock: Vec<u32>,
    /// Plays per weekday, Monday first (the range).
    pub weekdays: Vec<u32>,
    pub streak: Option<crate::stats::Streaks>,
    /// New artists per month, the last 12 months.
    pub discovery: Vec<crate::stats::MonthCount>,
    pub first_song: Option<crate::stats::FirstSong>,
    /// Albums heard through in one go (the range); `finished` = how often.
    pub complete_albums: Vec<StatItem>,
    /// Plays by the decade of the songs' year (the range).
    pub decades: Vec<crate::stats::Decade>,
    /// Plays by the songs' language (the range), most played first.
    pub languages: Vec<crate::stats::Language>,
    /// Unix seconds of the first play recorded (0: none).
    pub history_from: u64,
}

/// (`blocking`: it goes through the whole history, the archive's year files summarised once and
/// kept, see stats.rs.)
pub fn listening_stats(ctx: &Ctx, range: String) -> Result<ListeningStats, String> {
    Ok(crate::stats::listening_stats(&ctx.state, range))
}

/// The names in a credit like "A, B & C feat. D", split as the window's `splitCredit` (api.ts)
/// splits them: at , ; / &, "feat." / "ft." / "featuring" and a lone x or ×.
pub(crate) fn split_credit_like_ui(credit: &str) -> Vec<String> {
    let chars: Vec<char> = credit.chars().collect();
    let lower: Vec<char> = chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let at = |i: usize, s: &str| s.chars().enumerate().all(|(k, c)| lower.get(i + k) == Some(&c));
    let space_at = |i: usize| chars.get(i).is_some_and(|c| c.is_whitespace());
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut i = 0;
    while i < chars.len() {
        let starts_word = i == 0 || !word(chars[i - 1]);
        // "feat" / "ft", an optional dot, then a space (the space stays, trimmed away below).
        let abbreviation = |s: &str| {
            let n = s.chars().count();
            if !at(i, s) {
                return 0;
            }
            let n = if chars.get(i + n) == Some(&'.') { n + 1 } else { n };
            if space_at(i + n) { n } else { 0 }
        };
        let len = if matches!(chars[i], ',' | ';' | '/' | '&' | '、' | '，' | '；' | '／' | '＆') {
            1
        } else if space_at(i) && matches!(lower.get(i + 1), Some('x' | '×')) && space_at(i + 2) {
            3
        } else if starts_word {
            match abbreviation("feat") {
                0 => match abbreviation("ft") {
                    0 if at(i, "featuring") && !chars.get(i + 9).is_some_and(|&c| word(c)) => 9,
                    n => n,
                },
                n => n,
            }
        } else {
            0
        };
        if len > 0 {
            parts.push(std::mem::take(&mut part));
            i += len;
        } else {
            part.push(chars[i]);
            i += 1;
        }
    }
    parts.push(part);
    parts.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

/// Each album-artist credit → the artists it's listed under, as the window's `artistIndex` does it:
/// a credit is split only into parts that are artists in the library (credited alone somewhere,
/// or in two or more credits), so "Simon & Garfunkel" stays one artist.
pub(crate) fn artist_index<'a>(credits: impl Iterator<Item = &'a str>) -> HashMap<String, Vec<String>> {
    let unique: Vec<&str> = {
        let mut seen = HashSet::new();
        credits.filter(|c| seen.insert(*c)).collect()
    };
    let split: Vec<Vec<String>> = unique.iter().map(|c| split_credit_like_ui(c)).collect();
    let standalone: HashSet<String> = unique.iter().zip(&split).filter(|(_, p)| p.len() == 1).map(|(c, _)| c.to_lowercase()).collect();
    let mut uses: HashMap<String, usize> = HashMap::new();
    for parts in &split {
        for p in parts.iter().map(|p| p.to_lowercase()).collect::<HashSet<_>>() {
            *uses.entry(p).or_default() += 1;
        }
    }
    unique
        .iter()
        .zip(split)
        .map(|(c, parts)| {
            let known: Vec<String> = if parts.len() > 1 {
                parts
                    .into_iter()
                    .filter(|p| standalone.contains(&p.to_lowercase()) || uses.get(&p.to_lowercase()).copied().unwrap_or(0) >= 2)
                    .collect()
            } else {
                Vec::new()
            };
            (c.to_string(), if known.is_empty() { vec![c.to_string()] } else { known })
        })
        .collect()
}

/// Every artist page the window shows (the names `artist_index` lists credits under), by their
/// lower-case name.
pub(crate) fn artist_pages(credits: &HashMap<String, Vec<String>>) -> HashMap<String, String> {
    credits.values().flatten().map(|n| (n.to_lowercase(), n.clone())).collect()
}

/// An album credit that names no one: compilations ("Various Artists", "VA", 群星…) or none.
pub(crate) fn no_one(credit: &str) -> bool {
    let n = crate::state::match_key(credit);
    ["", "variousartists", "various", "va", "compilation", "compilations", "unknownartist", "unknown", "群星", "ヴァリアスアーティスト", "オムニバス"]
        .contains(&n.as_str())
}

/// The artists a play counts under in the stats, each an artist page that exists: the album's
/// artist credit, split as the artist list splits it ("A & B" under A and B when both are artists
/// in the library). On a compilation ("Various Artists") it's the song's own performers instead,
/// those of them that have a page; when none has one, the compilation's page.
pub(crate) fn stat_artists(track_artist: &str, album_credit: &str, credits: &HashMap<String, Vec<String>>, pages: &HashMap<String, String>) -> Vec<String> {
    if no_one(album_credit) {
        let mut performers: Vec<String> = Vec::new();
        // The whole credit when it's an artist's page ("Simon & Garfunkel"), else its names.
        let whole = pages.get(&track_artist.trim().to_lowercase()).filter(|p| !no_one(p));
        let names = match whole {
            Some(page) => vec![page.clone()],
            None => split_credit_like_ui(track_artist),
        };
        for n in names {
            if let Some(page) = pages.get(&n.to_lowercase())
                && !no_one(page) && !performers.contains(page) {
                    performers.push(page.clone());
                }
        }
        if !performers.is_empty() {
            return performers;
        }
    }
    match credits.get(album_credit) {
        Some(names) => names.clone(),
        None => vec![album_credit.to_string()],
    }
}
