//! Sonic analysis, AI DJ, and discovery recommendation commands behind `api.rs`.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::ctx::Ctx;
use crate::mixes::stats_api::profile;
use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SonicStatus {
    pub analyzed: usize,
    pub total: usize,
    pub running: bool,
}

pub fn sonic_status(ctx: &Ctx) -> SonicStatus {
    let state = &ctx.state;
    let lib = state.library.lock();
    let sonic = state.sonic.lock();
    SonicStatus {
        analyzed: lib
            .snapshot
            .tracks
            .iter()
            .filter(|t| !sonic.needs(t))
            .count(),
        total: lib.snapshot.tracks.len(),
        running: lib.listening,
    }
}

/// Runs `f` over every analysed song.
pub(crate) fn with_sonic<T>(state: &AppState, f: impl FnOnce(&[crate::sonic::Item], &crate::state::Library) -> T) -> T {
    let lib = state.library.lock();
    let sonic = state.sonic.lock();
    let items: Vec<_> = lib
        .snapshot
        .tracks
        .iter()
        .filter_map(|t| sonic.features(t).map(|f| crate::sonic::Item { track: t, f }))
        .collect();
    f(&items, &lib)
}

/// Songs that sound like `id`, closest first (empty until the song has been analysed).
/// (A `blocking` command: it compares the song with every analysed one, off the window's thread.)
pub fn similar_tracks(ctx: &Ctx, id: String, limit: Option<usize>) -> Result<Vec<String>, String> {
    let state = &ctx.state;
    Ok(with_sonic(state, |items, lib| {
        let Some(&i) = lib.by_id.get(&id) else {
            return Vec::new();
        };
        crate::sonic::similar(items, &lib.snapshot.tracks[i], limit.unwrap_or(25))
            .into_iter()
            .map(|t| t.id.clone())
            .collect()
    }))
}

/// A radio of songs that sound like `id`, starting with it.
pub fn sound_radio(ctx: &Ctx, id: String, count: Option<usize>) -> Vec<String> {
    let state = &ctx.state;
    with_sonic(state, |items, lib| {
        let Some(&i) = lib.by_id.get(&id) else {
            return Vec::new();
        };
        crate::sonic::radio(items, &lib.snapshot.tracks[i], count.unwrap_or(50))
            .into_iter()
            .map(|t| t.id.clone())
            .collect()
    })
}

/// (`blocking`: clustering the whole library takes a while.)
pub fn sound_mixes(ctx: &Ctx) -> Result<Vec<crate::sonic::Mix>, String> {
    let state = &ctx.state;
    Ok(with_sonic(state, |items, _| crate::sonic::mixes(items)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiInfo {
    pub settings: crate::ai::AiSettings,
    pub has_key: bool,
    /// On and able to answer (a key, or a server on this computer or the home network).
    pub ready: bool,
}

pub fn get_ai_settings(ctx: &Ctx) -> AiInfo {
    let state = &ctx.state;
    // One lock, released before the key lookup (a second lock in the same expression deadlocks).
    let settings = state.settings.lock().ai.clone();
    let has_key = crate::secrets::get(settings.service.key_name()).is_some();
    let ready = crate::ai::ready(&settings);
    AiInfo { settings, has_key, ready }
}

pub fn set_ai_settings(ctx: &Ctx, settings: crate::ai::AiSettings) {
    let state = &ctx.state;
    state.settings.lock().ai = settings;
    state.save_settings_later();
}

/// Saves the API key for the chosen service. Accepts the bare key or a pasted .env file
/// (ANTHROPIC_API_KEY for Claude; ZAI_API_KEY / AI_API_KEY / OPENAI_API_KEY, plus AI_MODEL and
/// AI_BASE_URL, for an OpenAI-compatible service). An Anthropic key (sk-ant-…) switches to Claude.
/// Returns the new settings.
pub fn set_ai_key(ctx: &Ctx, text: String) -> Result<AiInfo, String> {
    let state = &ctx.state;
    let mut vars = env_vars(&text);
    // One line with no variable Cadence knows: a key that happens to look like one.
    let known = ["ANTHROPIC_API_KEY", "ZAI_API_KEY", "AI_API_KEY", "OPENAI_API_KEY", "API_KEY", "AI_MODEL", "AI_BASE_URL"];
    if text.trim().lines().count() == 1 && !known.iter().any(|k| vars.contains_key(*k)) {
        vars.clear();
    }
    // The key goes only where it's safe to send it (checked before anything is saved).
    if let Some(u) = vars.get("AI_BASE_URL").filter(|v| !v.is_empty()) {
        crate::ai::check_url(u)?;
    }
    let claude_env = vars.get("ANTHROPIC_API_KEY").filter(|v| !v.is_empty()).cloned();
    let key = if let Some(k) = &claude_env {
        k.clone()
    } else if vars.is_empty() {
        text.trim().to_string()
    } else {
        ["ZAI_API_KEY", "AI_API_KEY", "OPENAI_API_KEY", "API_KEY"]
            .iter()
            .find_map(|k| vars.get(*k).filter(|v| !v.is_empty()).cloned())
            .ok_or("No API key found. Paste the key itself, or a .env with ANTHROPIC_API_KEY=… or ZAI_API_KEY=…")?
    };
    let service = if claude_env.is_some() || key.starts_with("sk-ant-") {
        crate::ai::Service::Claude
    } else if !vars.is_empty() {
        crate::ai::Service::Openai
    } else {
        state.settings.lock().ai.service
    };
    crate::secrets::set(service.key_name(), &key)?;
    {
        let mut s = state.settings.lock();
        if !key.is_empty() {
            s.ai.service = service;
        }
        if let Some(m) = vars.get("AI_MODEL").filter(|v| !v.is_empty()) {
            s.ai.cloud_model = m.clone();
        }
        if let Some(u) = vars.get("AI_BASE_URL").filter(|v| !v.is_empty()) {
            s.ai.cloud_url = u.clone();
        }
        if !key.is_empty() && s.ai.provider == crate::ai::Provider::Off {
            s.ai.provider = crate::ai::Provider::Cloud;
        }
    }
    state.save_settings();
    Ok(get_ai_settings(ctx))
}

/// The variables of a pasted .env file (`NAME=value`, `export NAME="value"`, # comments). Only
/// lines whose name looks like a variable count: a bare key with "=" in it (base64 padding) is a
/// key, not a file, and gives none.
pub(crate) fn env_vars(text: &str) -> HashMap<String, String> {
    let name_like = |k: &str| {
        let mut c = k.chars();
        c.next().is_some_and(|f| f.is_ascii_uppercase() || f == '_') && k.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    };
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().trim_start_matches("export ").trim(), v))
        .filter(|(k, _)| name_like(k))
        .map(|(k, v)| (k.to_string(), v.trim().trim_matches(['"', '\'']).to_string()))
        .collect()
}

/// Everything the DJ needs, copied out of the app state so the slow request runs without locks.
pub(crate) struct DjInput {
    pub(crate) settings: crate::ai::AiSettings,
    pub(crate) taste: String,
    pub(crate) candidates: Vec<crate::ai::Candidate>,
    pub(crate) history: crate::history::HistoryStats,
}

fn dj_input(state: &AppState, request: &str) -> DjInput {
    let mut input = dj_library(state);
    let all = std::mem::take(&mut input.candidates);
    input.candidates = crate::ai::shortlist(all, request, &input.history, crate::history::now());
    input
}

/// Everything the DJ could pick from: every song not skipped, with its sound words.
pub(crate) fn dj_library(state: &AppState) -> DjInput {
    let rule = state.skip_rule();
    let history = state.history.lock().stats();
    let settings = state.settings.lock().ai.clone();
    let lib = state.library.lock();
    let sonic = state.sonic.lock();
    let items: Vec<_> = lib
        .snapshot
        .tracks
        .iter()
        .filter_map(|t| sonic.features(t).map(|f| crate::sonic::Item { track: t, f }))
        .collect();
    let mut sound = crate::sonic::describe(&items);
    let taste = crate::ai::taste(
        |id| lib.by_id.get(id).map(|&i| &lib.snapshot.tracks[i]),
        &history,
    );
    let candidates = lib
        .snapshot
        .tracks
        .iter()
        .filter(|t| !rule.skips(t))
        .map(|t| crate::ai::Candidate {
            sound: sound.remove(&t.id),
            track: t.clone(),
        })
        .collect();
    DjInput {
        settings,
        taste,
        candidates,
        history,
    }
}

pub fn ai_test(ctx: &Ctx) -> Result<String, String> {
    let state = &ctx.state;
    let settings = state.settings.lock().ai.clone();
    crate::ai::test(&settings).map(|_| "Connected".to_string())
}

/// Exactly what would be sent for this request (shown in Settings).
/// (`blocking`: the library's facts may need working out first.)
pub fn ai_preview(ctx: &Ctx, request: String) -> Result<String, String> {
    let facts = crate::dj::facts(&ctx.state);
    Ok(crate::dj::preview(&facts, &request, &crate::ai::date_and_time_words()))
}

/// Suggestions for the DJ box from what the library has (its languages, decades and genres).
/// (`blocking`: worked out once per library, which may read the saved lyrics' languages.)
pub fn dj_suggestions(ctx: &Ctx) -> Result<Vec<String>, String> {
    Ok(crate::dj::suggestions(&crate::dj::facts(&ctx.state)))
}

/// "Ask the DJ" (dj.rs): the AI plans, Cadence picks the songs, the AI orders and names them.
/// Works without the AI too (a plan from the request's own words).
pub fn ai_ask(ctx: &Ctx, request: String) -> Result<crate::ai::AiMix, String> {
    let state = &ctx.state;
    let facts = crate::dj::facts(state);
    let settings = state.settings.lock().ai.clone();
    let history = state.history.lock().stats();
    let marks = state.marks.lock().view();
    let rule = state.skip_rule();
    let never: HashSet<String> = {
        let lib = state.library.lock();
        lib.snapshot.tracks.iter().filter(|t| rule.skips(t)).map(|t| t.id.clone()).collect()
    };
    let identity = crate::identity::current();
    let credits = || crate::searchkeys::current(ctx).credits.into_iter().collect::<Vec<_>>();
    let llm = crate::dj::AppLlm(settings.clone());
    let ready = crate::ai::ready(&settings);
    let now = crate::history::now();
    let mut mix = crate::dj::ask(
        &facts,
        &crate::dj::Ask {
            request: &request,
            taste: crate::dj::Taste { plays: &history.plays, skips: &history.skips, last: &history.last_played, marks: &marks, now },
            never: &never,
            identity: &identity,
            credits: &credits,
            llm: ready.then_some(&llm as &dyn crate::dj::Llm),
            ai_order: settings.dj_order,
            now_words: &crate::ai::date_and_time_words(),
            seed: crate::shuffle::clock_seed(),
        },
    )?;
    if !mix.discover.is_empty() {
        let library = state.library.lock().snapshot.tracks.clone();
        mix.discover = crate::catalog::check(std::mem::take(&mut mix.discover), &library);
    }
    Ok(mix)
}

/// Today's AI mixes: made once a day (or when `refresh` is set) and kept in ai-mixes.json.
pub fn ai_mixes(ctx: &Ctx, refresh: bool) -> Result<Vec<crate::ai::AiMix>, String> {
    crate::mixes::daily::ai_mixes(ctx, refresh)
}

/// The last Discover search, shown again when the page opens (without what the library has now).
pub fn ai_recommended(ctx: &Ctx) -> crate::ai::RecommendCache {
    let mut last: crate::ai::RecommendCache = crate::state::read_json(&ctx.state.data_dir.join("ai-recommend.json"));
    last.picks = ai_still_new(ctx, last.picks);
    last
}

/// Suggestions the library still doesn't have: the UI asks again when the library changes, so
/// songs downloaded since drop out of Discover and Home.
pub fn ai_still_new(ctx: &Ctx, picks: Vec<crate::ai::Discovery>) -> Vec<crate::ai::Discovery> {
    crate::catalog::still_new(picks, &ctx.state.library.lock().snapshot.tracks)
}

/// A song as Discover remembers it ("artist|title", lower-case).
fn seen_key(d: &crate::ai::Discovery) -> String {
    format!("{}|{}", d.artist.trim().to_lowercase(), d.title.trim().to_lowercase())
}

/// Songs Discover suggested before, oldest first: its own list (ai-recommend-seen.json), plus what
/// earlier versions suggested before that list was kept (the last search, Home's old daily picks).
fn seen_songs(dir: &std::path::Path) -> Vec<String> {
    let mut seen: Vec<String> = crate::state::read_json(&dir.join("ai-recommend-seen.json"));
    for name in ["ai-recommend.json", "ai-discover.json"] {
        let old: crate::ai::RecommendCache = crate::state::read_json(&dir.join(name));
        for d in &old.picks {
            let k = seen_key(d);
            if !seen.contains(&k) {
                seen.insert(0, k);
            }
        }
    }
    seen
}

/// One Discover search: new songs (not in the library, not on an album in it) found by the AI on
/// the web, with how similar and how well rated each is. A song suggested before comes back only
/// when it's rated `REPEAT_AT` or better. What it found is remembered (ai-recommend-seen.json).
fn recommend_now(ctx: &Ctx, basis: &str, value: &str) -> Result<crate::ai::RecommendCache, String> {
    let state = &ctx.state;
    let profile = profile(state);
    let input = dj_input(state, value);
    let library = state.library.lock().snapshot.tracks.clone();
    // The artists played most first: what the AI is told the library has (it can't take them all).
    let plays = state.history.lock().stats().plays;
    let owned = crate::mixes::discover::artists_by_plays(&library, &plays);
    let seen_file = state.data_dir.join("ai-recommend-seen.json");
    let mut seen = seen_songs(&state.data_dir);
    let mut before: Vec<String> = seen.iter().rev().take(60).map(|k| k.replacen('|', " - ", 1)).collect();
    let known: HashSet<String> = seen.iter().cloned().collect();
    let mut picks: Vec<crate::ai::Discovery> = Vec::new();
    let mut failed = None;
    // The filters (owned, suggested before, not in the catalogues) can leave few: then it asks once
    // more, telling it what it suggested already.
    for _ in 0..crate::mixes::discover::ROUNDS {
        let found = match crate::ai::recommend(&input.settings, basis, value, &input.taste, &profile, &owned, &before) {
            Ok(f) => f,
            Err(e) => {
                failed = Some(e);
                break;
            }
        };
        before.extend(found.iter().map(|d| format!("{} - {}", d.artist, d.title)));
        let fresh: Vec<_> = found.into_iter().filter(|d| !known.contains(&seen_key(d)) || d.rating >= crate::ai::REPEAT_AT).collect();
        picks.extend(crate::catalog::check(fresh, &library));
        picks = crate::ai::distinct_picks(picks);
        if picks.len() >= crate::mixes::discover::ENOUGH_PICKS {
            break;
        }
    }
    if picks.is_empty() {
        return Err(failed.unwrap_or_else(|| "Everything the DJ found you already have, or it suggested before. Try again or ask another way.".into()));
    }
    picks.sort_by(|a, b| b.score().cmp(&a.score()));
    for d in &picks {
        let k = seen_key(d);
        if !seen.contains(&k) {
            seen.push(k);
        }
    }
    let excess = seen.len().saturating_sub(800);
    seen.drain(..excess);
    crate::state::write_json(&seen_file, &seen);
    Ok(crate::ai::RecommendCache { basis: basis.to_string(), value: value.to_string(), at: crate::history::now(), picks })
}

/// Discover: new songs for the listener's last 30 days ("month"), an artist, a genre, or a request
/// in words ("search"). The last one is kept in ai-recommend.json, to show again.
pub fn ai_recommend(ctx: &Ctx, basis: String, value: String) -> Result<crate::ai::RecommendCache, String> {
    let value = value.trim().to_string();
    if basis != "month" && value.is_empty() {
        return Err("Pick or type something to base it on.".into());
    }
    let result = recommend_now(ctx, &basis, &value)?;
    crate::state::write_json(&ctx.state.data_dir.join("ai-recommend.json"), &result);
    Ok(result)
}

/// Today's picks, kept in ai-recommend-daily.json.
#[derive(Default, Serialize, serde::Deserialize)]
struct DailyPicks {
    day: u64,
    picks: crate::ai::RecommendCache,
    /// Why today's attempt failed; not tried again automatically until tomorrow.
    error: String,
}

/// Made once at a time: Home and Discover may both ask first thing in the morning.
static DAILY: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

/// Discover's picks for the day: new songs for what the listener plays this month, made once a day
/// (or when `refresh` is set) and kept, so Discover and Home's "New music for you" open at once.
pub fn ai_daily_picks(ctx: &Ctx, refresh: bool) -> Result<crate::ai::RecommendCache, String> {
    let _one = DAILY.lock();
    let file = ctx.state.data_dir.join("ai-recommend-daily.json");
    let mut cache: DailyPicks = crate::state::read_json(&file);
    if !refresh && cache.day == crate::ai::today() {
        if !cache.picks.picks.is_empty() {
            // Without what the library has now: downloaded since, or there under other names
            // (looked up once for picks saved without them). When it has all of them, new ones.
            let library = ctx.state.library.lock().snapshot.tracks.clone();
            if crate::catalog::add_other_names(&mut cache.picks.picks, &library) {
                crate::state::write_json(&file, &cache);
            }
            let mut today = cache.picks;
            today.picks = crate::catalog::still_new(today.picks, &library);
            if !today.picks.is_empty() {
                return Ok(today);
            }
        } else if !cache.error.is_empty() {
            return Err(cache.error);
        }
    }
    let result = recommend_now(ctx, "month", "");
    crate::state::write_json(
        &file,
        &DailyPicks {
            day: crate::ai::today(),
            picks: result.clone().unwrap_or_default(),
            error: result.as_ref().err().cloned().unwrap_or_default(),
        },
    );
    result
}

/// Home's "New music for you": today's Discover picks (one search a day for both).
pub fn ai_discover(ctx: &Ctx, refresh: bool) -> Result<Vec<crate::ai::Discovery>, String> {
    ai_daily_picks(ctx, refresh).map(|r| r.picks)
}
