//! Lyrics lookup, search, singing-alignment, romanization, and translation commands behind `api.rs`.

use std::path::Path;

use crate::ctx::Ctx;
use crate::library::api::track_of;
use crate::state::AppState;

/// Lyrics for a song: from the file or a .lrc next to it, else LRCLIB (if allowed). Placed on the
/// singing when Cadence has listened to the song (see `voice`).
pub fn get_lyrics(ctx: &Ctx, track_id: String) -> Result<crate::lyrics::Lyrics, String> {
    let state = &ctx.state;
    let voice = &ctx.voice;
    let track = track_of(state, &track_id)?;
    let (state, voice) = (state.clone(), voice.clone());
    let lyrics = voice.apply(&track, resolve_lyrics(&state, &track));
    // Lyrics from the song's own file join the lyrics search (saved ones are in it already).
    crate::lyricindex::seen(&track.id, &lyrics);
    // Followed before Cadence told singers apart: their voices once more (separating only).
    if !lyrics.voice.is_empty() && lyrics.singers.is_empty() && state.settings.lock().voice_auto && voice.installed() && !voice.has_voices(&track) && voice.several_singers(&track) {
        crate::voice::request(ctx, track_id, resolve_lyrics);
    }
    Ok(lyrics)
}

/// The lyrics the lyrics view shows for a song (before placing them on the singing). Blocking:
/// may ask LRCLIB.
pub(crate) fn resolve_lyrics(state: &AppState, track: &crate::library::Track) -> crate::lyrics::Lyrics {
    let (online, amll_online) = {
        let s = state.settings.lock();
        (s.lyrics_online, s.amll_lyrics_online)
    };
    let cache = state.data_dir.join("lyrics");
    if crate::lyrics::is_hidden(&cache, &track.id) {
        return crate::lyrics::Lyrics {
            lookup: "hidden".into(),
            ..Default::default()
        };
    }
    if let Some(l) = crate::lyrics::picked(&cache, &track.id) {
        return l;
    }
    // Lyrics in the file win when they're timed. Untimed ones (common in tags) can't follow
    // the song, so timed lyrics from the saved store, AMLL or LRCLIB are preferred when there are any.
    // (Not for a song of a single-file album: lyrics in or beside the file are the whole album's.)
    let local = if track.cue.is_some() { None } else { crate::lyrics::local(Path::new(&track.path)) };
    if let Some(l) = local.as_ref().filter(|l| !l.synced.is_empty()) {
        return l.clone();
    }
    let found = crate::lyrics::amll::resolve_online(&state.data_dir, &cache, track, online, amll_online);
    match (found, local) {
        (Ok(l), _) if !l.synced.is_empty() => l,
        (_, Some(l)) => l,
        (Ok(l), None) => l,
        (Err(why), None) => crate::lyrics::Lyrics {
            lookup: why.into(),
            ..Default::default()
        },
    }
}

/// Finds out who sings a song's lines: the AI names the singers (and the parts, when published
/// lyrics mark them), and Cadence tells their voices apart in the singing if it hasn't yet
/// (a "voice-done" event follows then).
pub fn find_singers(ctx: &Ctx, track_id: String) -> Result<crate::lyrics::Lyrics, String> {
    let state = ctx.state.clone();
    let voice = ctx.voice.clone();
    let track = track_of(&state, &track_id)?;
    let lyrics = resolve_lyrics(&state, &track);
    let shown = voice.apply(&track, lyrics.clone());
    if shown.synced.is_empty() {
        return Err("Singers can be shown on timed lyrics only.".into());
    }
    if shown.singers_from == "lyrics" {
        return Ok(shown);
    }
    // Tells the voices apart, if the song is known to have several singers and that hasn't been done.
    let listen = |voice: &crate::voice::Voice| {
        if voice.installed() && voice.several_singers(&track) && !voice.has_voices(&track) {
            crate::voice::request(ctx, track_id.clone(), resolve_lyrics);
        }
    };
    let settings = state.settings.lock().ai.clone();
    if settings.provider == crate::ai::Provider::Off {
        listen(&voice);
        return Ok(shown);
    }
    // The lines as saved (before placing on the singing: the same text).
    let texts: Vec<String> = lyrics.synced.iter().map(|l| l.text.clone()).collect();
    let found = crate::ai::find_singers(&settings, &track, &texts)?;
    log::info!(
        "AI singers for {}: {} ({} parts)",
        track.title,
        found.singers.iter().map(|s| format!("{} [{}]", s.name, s.voice)).collect::<Vec<_>>().join(", "),
        found.parts.iter().filter(|p| !p.is_empty()).count()
    );
    voice.save_ai_singers(&track.id, &texts, found.singers, found.parts);
    listen(&voice);
    Ok(voice.apply(&track, lyrics))
}

/// Lyrics lines in Latin letters (Japanese romaji, Chinese pinyin, Korean); empty for lines
/// that need none.
pub fn romanize_lyrics(_ctx: &Ctx, lines: Vec<String>) -> Result<Vec<String>, String> {
    Ok(crate::romanize::lines(&lines))
}

/// Readings above the characters of each line (furigana over kanji, pinyin over hanzi); an empty
/// list for lines that need none.
pub fn ruby_lyrics(_ctx: &Ctx, lines: Vec<String>) -> Result<Vec<Vec<crate::romanize::RubyPart>>, String> {
    Ok(crate::romanize::ruby(&lines))
}

/// The translation of a song's lyrics (as the lyrics view shows them) into `lang`: the one that
/// came with them, one made before, or the AI's (only when it's set up; asked once per lyrics
/// and language, then kept). Another song's request (or `translate_cancel`) stops it.
pub fn translate_lyrics(ctx: &Ctx, track_id: String, lang: String) -> Result<crate::translate::Translation, String> {
    let state = ctx.state.clone();
    let track = track_of(&state, &track_id)?;
    crate::translate::begin(&track_id);
    let lyrics = ctx.voice.apply(&track, resolve_lyrics(&state, &track));
    let lines: Vec<String> = if lyrics.instrumental {
        Vec::new()
    } else if !lyrics.synced.is_empty() {
        lyrics.synced.iter().map(|l| l.text.clone()).collect()
    } else {
        lyrics.plain.split('\n').map(str::to_string).collect()
    };
    let bundled: &[String] = if lyrics.translation.len() == lyrics.synced.len() && !lyrics.synced.is_empty() { &lyrics.translation } else { &[] };
    let song = crate::translate::Song { title: &track.title, artist: &track.artist, lines: &lines, bundled, bundled_lang: &lyrics.translation_lang };
    let settings = state.settings.lock().ai.clone();
    let ai = crate::ai::ready(&settings).then(|| crate::translate::Ai(settings));
    let cancelled = || !crate::translate::is_wanted(&track_id);
    let out = crate::translate::translate(&state.data_dir.join("lyrics"), &track_id, &song, &lang, ai.as_ref().map(|a| a as &dyn crate::translate::Model), &cancelled);
    if let Ok(t) = &out {
        log::info!("translation of {} into {lang}: {} ({} lines)", track.title, t.from, t.lines.len());
    }
    out
}

/// The lyrics view moved on from this song: its translation isn't asked for any more.
pub fn translate_cancel(_ctx: &Ctx, track_id: String) {
    crate::translate::cancel(&track_id);
}

/// Songs with a line of their lyrics matching `query`, with the line and where it's sung.
pub fn lyric_search(ctx: &Ctx, query: String, limit: Option<usize>) -> Result<crate::lyricindex::Found, String> {
    Ok(crate::lyricindex::search(ctx, &query, limit.unwrap_or(20).min(100)))
}

/// Searches LRCLIB for a song's lyrics by its title, artist and album (as the listener typed
/// them: tags can be wrong), best first: our artist, then the song's length (from `track_id`).
pub fn search_lyrics(ctx: &Ctx, track_id: String, title: String, artist: String, album: String) -> Result<Vec<crate::lyrics::Hit>, String> {
    let duration = track_of(&ctx.state, &track_id).map(|t| t.duration).unwrap_or(0.0);
    let mut hits = crate::lyrics::search_song(&title, &artist, &album)?;
    crate::lyrics::rank_hits(&mut hits, &crate::lyrics::Wanted { title: &title, artist: &artist, album: &album, duration });
    Ok(hits)
}

/// Uses an LRCLIB search result as this song's lyrics (kept for next time).
pub fn use_lyrics(ctx: &Ctx, track_id: String, hit_id: u64) -> Result<crate::lyrics::Lyrics, String> {
    let state = &ctx.state;
    let voice = &ctx.voice;
    let cache = state.data_dir.join("lyrics");
    let track = track_of(state, &track_id)?;
    let voice = voice.clone();
    (move || {
        let l = crate::lyrics::fetch(hit_id)?;
        crate::lyrics::pick(&cache, &track_id, &l);
        Ok(voice.apply(&track, l))
    })()
}

/// Marks this song's lyrics as wrong, so they aren't shown (or looked up) again.
pub fn hide_lyrics(ctx: &Ctx, track_id: String) {
    let state = &ctx.state;
    crate::lyrics::hide(&state.data_dir.join("lyrics"), &track_id);
}

/// Uses pasted text (LRC or plain) as this song's lyrics.
pub fn paste_lyrics(ctx: &Ctx, track_id: String, text: String) -> Result<crate::lyrics::Lyrics, String> {
    let state = &ctx.state;
    let voice = &ctx.voice;
    let l = crate::lyrics::from_pasted(&text).ok_or("There’s no text to use.")?;
    crate::lyrics::pick(&state.data_dir.join("lyrics"), &track_id, &l);
    let track = track_of(state, &track_id)?;
    Ok(voice.apply(&track, l))
}

/// Lets the AI find lyrics: it suggests better searches for LRCLIB (for time-synced lyrics) and
/// looks the lyrics up on the web as a fallback.
pub fn ai_find_lyrics(ctx: &Ctx, track_id: String) -> Result<crate::lyrics::Lyrics, String> {
    let state = &ctx.state;
    let voice = &ctx.voice;
    let track = track_of(state, &track_id)?;
    let settings = state.settings.lock().ai.clone();
    let cache = state.data_dir.join("lyrics");
    let voice = voice.clone();
    (move || {
        let found = crate::ai::find_lyrics(&settings, &track)?;
        // Synced lyrics from LRCLIB beat anything else, so try the AI's searches there first.
        for q in &found.queries {
            if let Ok(hits) = crate::lyrics::search(q) {
                let wanted = crate::lyrics::Wanted {
                    title: &track.title,
                    artist: &track.artist,
                    album: &track.album,
                    duration: track.duration,
                };
                if let Some(hit) = crate::lyrics::best_hit(&hits, &wanted)
                    && let Ok(l) = crate::lyrics::fetch(hit.id) {
                        crate::lyrics::pick(&cache, &track.id, &l);
                        return Ok(voice.apply(&track, l));
                    }
            }
        }
        let l = if found.instrumental {
            crate::lyrics::Lyrics {
                source: "ai".into(),
                instrumental: true,
                ..Default::default()
            }
        } else {
            crate::lyrics::from_ai(&found.lrc)
                .filter(|l| !l.synced.is_empty())
                .or_else(|| crate::lyrics::from_ai(&found.plain))
                .ok_or("The AI couldn’t find lyrics for this song.")?
        };
        crate::lyrics::pick(&cache, &track.id, &l);
        Ok(voice.apply(&track, l))
    })()
}
