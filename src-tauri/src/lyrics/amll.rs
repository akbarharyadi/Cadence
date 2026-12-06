//! Word-by-word lyrics from the AMLL TTML database (`amll-dev/amll-ttml-db`).
//!
//! Privacy: only the shared index (`raw-lyrics-index.jsonl`) is downloaded at most once a week;
//! matching runs locally against the song's artist and title, and at most the single matching `.ttml`
//! file is fetched when a song's lyrics are opened.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

use super::ttml::parse_ttml;
use super::{
    Cached, LOOKUP_VERSION, Lyrics, RETRY_MISSING_DAYS, fits, needs_alignment,
    online as lrclib_online, read_cached, write_cached,
};
use crate::library::Track;

const INDEX_URL: &str =
    "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main/metadata/raw-lyrics-index.jsonl";
const RAW_BASE_URL: &str =
    "https://raw.githubusercontent.com/amll-dev/amll-ttml-db/main/raw-lyrics/";
const INDEX_TTL_SECS: u64 = 7 * 86_400;
const INDEX_MAX_BYTES: u64 = 48 * 1024 * 1024;
const TTML_MAX_BYTES: u64 = 2 * 1024 * 1024;

static INDEX_LOCK: Mutex<()> = Mutex::new(());

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn http() -> Result<reqwest::blocking::Client, &'static str> {
    crate::net::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!(
            "Cadence/",
            env!("CARGO_PKG_VERSION"),
            " (open-source music player)"
        ))
        .build()
        .map_err(|_| "unavailable")
}

/// Downloads `url` up to `limit` bytes with at most two polite retries on 429/503.
fn get_limited(client: &reqwest::blocking::Client, url: &str, limit: u64) -> Result<Vec<u8>, &'static str> {
    let mut wait_ms = 1200u64;
    for attempt in 0..3 {
        let resp = match client.get(url).send() {
            Ok(r) => r,
            Err(e) => {
                log::info!("amll lyrics request failed: {e}");
                return Err("unavailable");
            }
        };
        let code = resp.status().as_u16();
        if matches!(code, 429 | 503) && attempt < 2 {
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .map(|s| s.saturating_mul(1000).clamp(500, 5000));
            std::thread::sleep(Duration::from_millis(retry_after.unwrap_or(wait_ms)));
            wait_ms *= 2;
            continue;
        }
        if code == 404 {
            return Err("missing");
        }
        if !resp.status().is_success() {
            log::info!("amll lyrics answered {}", resp.status());
            return Err("unavailable");
        }
        return crate::net::read_limited(resp, limit).map_err(|e| {
            log::info!("amll lyrics body error: {e}");
            "unavailable"
        });
    }
    Err("unavailable")
}

fn is_fresh(path: &Path, now: u64) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(secs) = modified.duration_since(UNIX_EPOCH).map(|d| d.as_secs()) else {
        return false;
    };
    now.saturating_sub(secs) < INDEX_TTL_SECS
}

/// Returns the cached `amll-index.jsonl`, refreshing it at most once a week.
pub fn ensure_index(data_dir: &Path) -> Result<PathBuf, &'static str> {
    let _guard = INDEX_LOCK.lock();
    let path = data_dir.join("amll-index.jsonl");
    let now = now_secs();
    if is_fresh(&path, now) {
        return Ok(path);
    }
    let client = http()?;
    match get_limited(&client, INDEX_URL, INDEX_MAX_BYTES) {
        Ok(bytes) => {
            if std::fs::create_dir_all(data_dir).is_err() {
                return if path.exists() { Ok(path) } else { Err("unavailable") };
            }
            if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(data_dir) {
                let wrote = tmp.write_all(&bytes).is_ok() && tmp.as_file().sync_all().is_ok();
                if wrote && tmp.persist(&path).is_ok() {
                    return Ok(path);
                }
            }
            if path.exists() { Ok(path) } else { Err("unavailable") }
        }
        Err(_) if path.exists() => Ok(path),
        Err(e) => Err(e),
    }
}

#[derive(Deserialize)]
struct IndexEntry {
    #[serde(rename = "rawLyricFile", default)]
    raw_lyric_file: String,
    #[serde(default)]
    metadata: Vec<(String, Vec<String>)>,
    #[serde(rename = "musicName", default)]
    music_name: Vec<String>,
    #[serde(default)]
    artists: Vec<String>,
    #[serde(default)]
    album: Vec<String>,
}

impl IndexEntry {
    fn values<'a>(&'a self, key: &str, flat: &'a [String]) -> Vec<&'a str> {
        let mut out: Vec<&str> = self
            .metadata
            .iter()
            .filter(|(k, _)| k == key)
            .flat_map(|(_, vals)| vals.iter().map(String::as_str))
            .collect();
        if out.is_empty() {
            out.extend(flat.iter().map(String::as_str));
        }
        out
    }
}

/// Safe normalization for local title/artist/album comparison (keeps kana dakuten intact).
fn norm_key(s: &str) -> String {
    let mut out = String::new();
    for c in s.nfkc() {
        if (c as u32) < 0x250 {
            out.extend(
                std::iter::once(c)
                    .nfkd()
                    .filter(|ch| ch.is_alphanumeric())
                    .flat_map(char::to_lowercase),
            );
        } else if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        }
    }
    out
}

fn core_title(s: &str) -> String {
    let trimmed = s
        .split(['(', '[', '（', '【'])
        .next()
        .unwrap_or(s)
        .trim();
    norm_key(trimmed)
}

fn split_artists(s: &str) -> Vec<&str> {
    s.split([',', '&', '/', ';', '、', '，', '；', '／', '＆'])
        .flat_map(|part| {
            part.split(" feat.")
                .next()
                .into_iter()
                .flat_map(|p| p.split(" ft."))
                .take(1)
        })
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

fn title_matches(want: &str, entry_titles: &[&str]) -> bool {
    let want_full = norm_key(want);
    if want_full.is_empty() {
        return false;
    }
    let want_core = core_title(want);
    let want_core_ok = want_core.chars().count() >= 2;
    entry_titles.iter().any(|cand| {
        let cand_full = norm_key(cand);
        if cand_full == want_full {
            return true;
        }
        let cand_core = core_title(cand);
        want_core_ok && cand_core == want_core
    })
}

fn artist_matches(track_artists: &[&str], entry_artists: &[&str], full_track_artist: &str) -> bool {
    let id = crate::identity::current();
    for ea in entry_artists {
        let e_parts = split_artists(ea);
        let parts = if e_parts.is_empty() { vec![*ea] } else { e_parts };
        for ep in parts {
            let ek = norm_key(ep);
            if ek.is_empty() {
                continue;
            }
            if id.same_artist(full_track_artist, ep) {
                return true;
            }
            if track_artists.iter().any(|ta| {
                let tk = norm_key(ta);
                (!tk.is_empty() && tk == ek) || id.same_artist(ta, ep)
            }) {
                return true;
            }
        }
    }
    false
}

fn safe_lyric_file(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('?')
        && !name.contains('#')
}

/// Streams `index_path` line by line and returns the best strict `rawLyricFile` match.
pub fn find_in_index(index_path: &Path, artist: &str, title: &str, album: &str) -> Option<String> {
    if title.trim().is_empty() || artist.trim().is_empty() {
        return None;
    }
    let file = File::open(index_path).ok()?;
    let reader = BufReader::new(file);
    let track_artists = split_artists(artist);
    let want_album = norm_key(album);
    let mut best: Option<String> = None;

    for line in reader.lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<IndexEntry>(line) else {
            continue;
        };
        if !safe_lyric_file(&entry.raw_lyric_file) {
            continue;
        }
        let titles = entry.values("musicName", &entry.music_name);
        if !title_matches(title, &titles) {
            continue;
        }
        let artists = entry.values("artists", &entry.artists);
        if !artist_matches(&track_artists, &artists, artist) {
            continue;
        }
        let albums = entry.values("album", &entry.album);
        let album_hit = !want_album.is_empty()
            && albums.iter().any(|a| {
                let ak = norm_key(a);
                !ak.is_empty() && (ak == want_album || (ak.len() >= 4 && want_album.len() >= 4 && (ak.contains(&want_album) || want_album.contains(&ak))))
            });
        if album_hit {
            return Some(entry.raw_lyric_file);
        }
        if best.is_none() {
            best = Some(entry.raw_lyric_file);
        }
    }
    best
}

/// Looks up word-by-word lyrics in the local AMLL index cache and fetches the matching `.ttml` file.
pub fn lookup(data_dir: &Path, artist: &str, title: &str, album: &str) -> Result<Option<Lyrics>, &'static str> {
    let index_path = ensure_index(data_dir)?;
    let Some(file) = find_in_index(&index_path, artist, title, album) else {
        return Ok(None);
    };
    let url = format!("{RAW_BASE_URL}{}", urlencoding::encode(&file));
    let client = http()?;
    let bytes = match get_limited(&client, &url, TTML_MAX_BYTES) {
        Ok(b) => b,
        Err("missing") => return Ok(None),
        Err(e) => return Err(e),
    };
    let Ok(xml) = std::str::from_utf8(&bytes) else {
        return Ok(None);
    };
    let Some(lyrics) = parse_ttml(xml) else {
        return Ok(None);
    };
    if !fits(title, &lyrics.plain) {
        return Ok(None);
    }
    Ok(Some(lyrics))
}

fn cache_entry(lyrics: Option<Lyrics>, checked: u64, amll_checked: u64) -> Cached {
    Cached {
        lyrics,
        checked,
        picked: false,
        v: LOOKUP_VERSION,
        hidden: false,
        amll_checked,
    }
}

/// Uses already-cached lyrics if suitable, upgrading line-timed cache with AMLL word timings once stale.
fn resolve_from_cached(
    data_dir: &Path,
    cache_dir: &Path,
    track: &Track,
    c: &Cached,
    amll_on: bool,
    now: u64,
) -> Option<Lyrics> {
    let l = c.lyrics.as_ref().filter(|l| c.picked || fits(&track.title, &l.plain))?;
    let amll_stale = now.saturating_sub(c.amll_checked) >= RETRY_MISSING_DAYS * 86_400;
    if !amll_on || !needs_alignment(l) || l.source == "amll" || !amll_stale {
        return Some(l.clone());
    }
    match lookup(data_dir, &track.artist, &track.title, &track.album) {
        Ok(Some(word_l)) => {
            write_cached(cache_dir, &track.id, &cache_entry(Some(word_l.clone()), c.checked, now));
            crate::lyricindex::touched(&track.id);
            Some(word_l)
        }
        Ok(None) => {
            let mut updated = c.clone();
            updated.amll_checked = now;
            write_cached(cache_dir, &track.id, &updated);
            Some(l.clone())
        }
        Err(_) => Some(l.clone()),
    }
}

/// Resolves online lyrics using AMLL TTML DB first (when enabled) and LRCLIB as fallback.
pub fn resolve_online(
    data_dir: &Path,
    cache_dir: &Path,
    track: &Track,
    lrclib_on: bool,
    amll_on: bool,
) -> Result<Lyrics, &'static str> {
    let now = now_secs();
    let existing = read_cached(cache_dir, &track.id);
    if let Some(ref c) = existing
        && let Some(l) = resolve_from_cached(data_dir, cache_dir, track, c, amll_on, now)
    {
        return Ok(l);
    }

    let mut amll_tried = false;
    let amll_due = existing
        .as_ref()
        .is_none_or(|c| now.saturating_sub(c.amll_checked) >= RETRY_MISSING_DAYS * 86_400);
    if amll_on && amll_due {
        match lookup(data_dir, &track.artist, &track.title, &track.album) {
            Ok(Some(word_l)) => {
                write_cached(cache_dir, &track.id, &cache_entry(Some(word_l.clone()), now, now));
                crate::lyricindex::touched(&track.id);
                return Ok(word_l);
            }
            Ok(None) => amll_tried = true,
            Err(_) => {}
        }
    }

    if lrclib_on {
        let res = lrclib_online(cache_dir, &track.id, &track.artist, &track.title, &track.album, track.duration);
        if amll_tried
            && matches!(res, Ok(_) | Err("missing"))
            && let Some(mut c) = read_cached(cache_dir, &track.id)
        {
            c.amll_checked = now;
            write_cached(cache_dir, &track.id, &c);
        }
        res
    } else if amll_tried {
        write_cached(cache_dir, &track.id, &cache_entry(None, now, now));
        Err("missing")
    } else if !amll_on {
        Err("off")
    } else if existing
        .as_ref()
        .is_some_and(|c| c.lyrics.is_none() && now.saturating_sub(c.amll_checked) < RETRY_MISSING_DAYS * 86_400)
    {
        Err("missing")
    } else {
        Err("unavailable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_strict_artist_and_title_in_jsonl_index_and_prefers_matching_album() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("amll-index.jsonl");
        let lines = [
            r#"{"rawLyricFile":"../escape.ttml","metadata":[["musicName",["Blue Harbor"]],["artists",["North Wind"]],["album",["Harbor"]]]}"#,
            r#"{"rawLyricFile":"wrong-artist.ttml","metadata":[["musicName",["Blue Harbor"]],["artists",["Other Band"]],["album",["Harbor"]]]}"#,
            r#"{"rawLyricFile":"first-match.ttml","metadata":[["musicName",["Blue Harbor"]],["artists",["North Wind"]],["album",["Acoustic EP"]]]}"#,
            r#"{"rawLyricFile":"album-match.ttml","metadata":[["musicName",["Blue Harbor"]],["artists",["North Wind"]],["album",["Northern Tales"]]]}"#,
            r#"{"rawLyricFile":"flat-entry.ttml","musicName":["Paper Boat"],"artists":["River Chorus"],"album":["Drift"]}"#,
        ];
        std::fs::write(&index, lines.join("\n")).unwrap();

        assert_eq!(
            find_in_index(&index, "North Wind", "Blue Harbor", "Northern Tales").as_deref(),
            Some("album-match.ttml")
        );
        assert_eq!(
            find_in_index(&index, "North Wind", "Blue Harbor (Live)", "").as_deref(),
            Some("first-match.ttml")
        );
        assert_eq!(
            find_in_index(&index, "River Chorus", "Paper Boat", "Drift").as_deref(),
            Some("flat-entry.ttml")
        );
        assert!(find_in_index(&index, "Stranger", "Blue Harbor", "Harbor").is_none());
    }
}
