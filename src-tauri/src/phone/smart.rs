//! Smart playlist evaluation in Rust so smart playlists kept on the phone sync their matching
//! songs just like hand-made playlists (mirrors `src/lib/smart.ts`).

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use crate::history::HistoryStats;
use crate::library::Track;
use crate::marks::Mark;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Smart {
    #[serde(rename = "match")]
    match_mode: String,
    #[serde(default)]
    rules: Vec<Rule>,
    #[serde(default)]
    limit: usize,
    #[serde(default)]
    sort: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    field: String,
    op: String,
    #[serde(default)]
    value: String,
}

/// Evaluates `val` against `tracks` using `history`, `marks`, and `langs`; `None` when `val` isn't a valid smart rule set.
pub fn evaluate<'a>(
    val: &Value,
    tracks: &'a [Track],
    history: &HistoryStats,
    marks: &HashMap<String, Mark>,
    langs: &HashMap<String, String>,
    now: u64,
    seed: &str,
) -> Option<Vec<&'a Track>> {
    let smart: Smart = serde_json::from_value(val.clone()).ok()?;
    let rules: Vec<&Rule> = smart.rules.iter().filter(|r| !r.value.trim().is_empty()).collect();
    let mut out: Vec<&Track> = if rules.is_empty() {
        tracks.iter().collect()
    } else if smart.match_mode == "any" {
        tracks.iter().filter(|t| rules.iter().any(|r| matches_rule(t, r, history, marks, langs, now))).collect()
    } else {
        tracks.iter().filter(|t| rules.iter().all(|r| matches_rule(t, r, history, marks, langs, now))).collect()
    };
    sort_tracks(&mut out, &smart.sort, history, marks, now, seed);
    if smart.limit > 0 && out.len() > smart.limit {
        out.truncate(smart.limit);
    }
    Some(out)
}

fn quality_of(t: &Track) -> &'static str {
    if !crate::health::is_lossless(&t.codec) {
        return "lossy";
    }
    if t.sample_rate.unwrap_or(0) > 48_000 { "hires" } else { "lossless" }
}

fn matches_rule(t: &Track, r: &Rule, h: &HistoryStats, marks: &HashMap<String, Mark>, langs: &HashMap<String, String>, now: u64) -> bool {
    match r.field.as_str() {
        "loved" => {
            let yes = marks.get(&t.id).is_some_and(|m| m.loved);
            if r.value == "no" { !yes } else { yes }
        }
        "language" => {
            let lang = langs.get(&t.id).map(String::as_str).unwrap_or("unknown");
            let m = lang == r.value.trim();
            if r.op == "isNot" { !m } else { m }
        }
        "genre" => match_genre(&t.genre, &r.value, &r.op),
        "title" | "artist" | "albumArtist" | "album" | "codec" => {
            let v = match r.field.as_str() {
                "title" => &t.title,
                "artist" => &t.artist,
                "albumArtist" => &t.album_artist,
                "album" => &t.album,
                _ => &t.codec,
            }
            .to_lowercase();
            let q = r.value.trim().to_lowercase();
            match r.op.as_str() {
                "contains" => v.contains(&q),
                "notContains" => !v.contains(&q),
                _ => v == q,
            }
        }
        "quality" => {
            let q = quality_of(t);
            let m = if r.value == "lossless" { q != "lossy" } else { q == r.value };
            if r.op == "isNot" { !m } else { m }
        }
        "lastPlayed" | "added" => {
            let ts = if r.field == "added" { t.added } else { h.last_played.get(&t.id).copied().unwrap_or(0) };
            let days: u64 = r.value.trim().parse::<f64>().ok().filter(|d| d.is_finite() && *d >= 0.0).map(|d| (d * 86_400.0) as u64).unwrap_or(0);
            let within = ts > 0 && now >= ts && now - ts <= days;
            if r.op == "inLast" { within } else { !within }
        }
        _ => {
            let Ok(v) = r.value.trim().parse::<f64>() else { return true };
            if !v.is_finite() {
                return true;
            }
            let n = number_of(t, &r.field, h, marks);
            match r.op.as_str() {
                "gt" => n > v,
                "lt" => n < v,
                _ => n.round() == v,
            }
        }
    }
}

fn match_genre(track_genre: &str, query: &str, op: &str) -> bool {
    let raw_t = track_genre.to_lowercase();
    let raw_q = query.trim().to_lowercase();
    let q_key = crate::mixes::genres::key(query);
    let keys: Vec<String> = track_genre
        .split([';', '/', ',', '|'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crate::mixes::genres::key)
        .filter(|k| !k.is_empty())
        .collect();
    if op == "is" {
        return raw_t == raw_q || (!q_key.is_empty() && keys.iter().any(|k| k == &q_key));
    }
    let hit = raw_t.contains(&raw_q) || (!q_key.is_empty() && keys.iter().any(|k| k == &q_key || k.contains(&q_key)));
    if op == "notContains" { !hit } else { hit }
}

fn number_of(t: &Track, field: &str, h: &HistoryStats, marks: &HashMap<String, Mark>) -> f64 {
    match field {
        "year" => f64::from(t.year.unwrap_or(0)),
        "plays" => f64::from(h.plays.get(&t.id).copied().unwrap_or(0)),
        "skips" => f64::from(h.skips.get(&t.id).copied().unwrap_or(0)),
        "rating" => f64::from(marks.get(&t.id).map_or(0, |m| m.rating)),
        "sampleRate" => f64::from(t.sample_rate.unwrap_or(0)) / 1000.0,
        "bitDepth" => f64::from(t.bit_depth.unwrap_or(0)),
        "bitrate" => f64::from(t.bitrate.unwrap_or(0)),
        _ => t.duration / 60.0,
    }
}

fn sort_tracks(out: &mut [&Track], sort: &str, h: &HistoryStats, marks: &HashMap<String, Mark>, now: u64, seed: &str) {
    let plays = |t: &Track| h.plays.get(&t.id).copied().unwrap_or(0);
    let last = |t: &Track| h.last_played.get(&t.id).copied().unwrap_or(0);
    let stars = |t: &Track| marks.get(&t.id).map_or(0, |m| m.rating);
    match sort {
        "random" => {
            let mut hash: u32 = 2166136261;
            let day = now / 86_400;
            for b in format!("{seed}{day}").as_bytes() {
                hash = (hash ^ u32::from(*b)).wrapping_mul(16777619);
            }
            for i in (1..out.len()).rev() {
                hash = (hash ^ (hash >> 15)).wrapping_mul(2246822507);
                hash = (hash ^ (hash >> 13)).wrapping_mul(3266489909);
                let j = ((hash ^ (hash >> 16)) as usize) % (i + 1);
                out.swap(i, j);
            }
        }
        "mostPlayed" => out.sort_by(|a, b| plays(b).cmp(&plays(a)).then_with(|| last(b).cmp(&last(a)))),
        "topRated" => out.sort_by(|a, b| stars(b).cmp(&stars(a)).then_with(|| plays(b).cmp(&plays(a))).then_with(|| last(b).cmp(&last(a)))),
        "recentlyPlayed" => out.sort_by(|a, b| last(b).cmp(&last(a))),
        "notPlayedLately" => out.sort_by(|a, b| last(a).cmp(&last(b))),
        "recentlyAdded" => out.sort_by(|a, b| b.added.cmp(&a.added)),
        "title" => out.sort_by(|a, b| a.title.cmp(&b.title)),
        "album" => out.sort_by(|a, b| a.album.cmp(&b.album).then_with(|| a.disc_no.unwrap_or(1).cmp(&b.disc_no.unwrap_or(1))).then_with(|| a.track_no.unwrap_or(0).cmp(&b.track_no.unwrap_or(0)))),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn song(id: &str, genre: &str, codec: &str, rate: u32) -> Track {
        Track { id: id.into(), title: format!("T {id}"), genre: genre.into(), codec: codec.into(), sample_rate: Some(rate), duration: 180.0, ..Default::default() }
    }

    #[test]
    fn evaluates_smart_rules_including_marks_quality_and_localized_genres() {
        let tracks = vec![
            song("a", "アニメ", "FLAC", 96_000),
            song("b", "Rock", "FLAC", 44_100),
            song("c", "Anime", "MP3", 44_100),
        ];
        let mut marks = HashMap::new();
        marks.insert("a".into(), Mark { rating: 5, loved: true });
        marks.insert("c".into(), Mark { rating: 4, loved: true });
        let mut history = HistoryStats::default();
        history.plays.insert("a".into(), 10);
        history.plays.insert("c".into(), 20);
        history.last_played.insert("a".into(), 900);

        let val = json!({
            "match": "all",
            "rules": [
                { "field": "genre", "op": "is", "value": "Anime" },
                { "field": "loved", "op": "is", "value": "yes" },
                { "field": "quality", "op": "is", "value": "lossless" },
                { "field": "lastPlayed", "op": "inLast", "value": "2" }
            ],
            "limit": 5,
            "sort": "mostPlayed"
        });
        let matched = evaluate(&val, &tracks, &history, &marks, &HashMap::new(), 1000, "p1").unwrap();
        assert_eq!(matched.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["a"]);

        let limited = evaluate(&json!({ "match": "any", "rules": [{ "field": "loved", "op": "is", "value": "yes" }], "limit": 1, "sort": "mostPlayed" }), &tracks, &history, &marks, &HashMap::new(), 1000, "p1").unwrap();
        assert_eq!(limited.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["c"]);
    }

    #[test]
    fn evaluates_language_rules_for_is_is_not_and_unknown() {
        let tracks = vec![
            song("en1", "Pop", "FLAC", 44_100),
            song("ja1", "Rock", "FLAC", 44_100),
            song("u1", "Other", "FLAC", 44_100),
        ];
        let langs: HashMap<String, String> = [("en1".into(), "en".into()), ("ja1".into(), "ja".into())].into();
        let (history, marks) = (HistoryStats::default(), HashMap::new());
        let rule = |op: &str, value: &str| json!({ "match": "all", "rules": [{ "field": "language", "op": op, "value": value }], "limit": 0, "sort": "title" });
        let ids = |op: &str, value: &str| evaluate(&rule(op, value), &tracks, &history, &marks, &langs, 1000, "p1").unwrap().into_iter().map(|t| t.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("is", "ja"), ["ja1"]);
        assert_eq!(ids("isNot", "en"), ["ja1", "u1"]);
        assert_eq!(ids("is", "unknown"), ["u1"]);
    }
}
