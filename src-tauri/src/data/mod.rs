//! Player queue, sound controls, settings, marks, playlists, ListenBrainz, and debug helpers behind `api.rs`.

use serde::Serialize;

use crate::audio::eq::{Filter, parse_parametric, presets};
use crate::audio::Cmd;
use crate::ctx::Ctx;

/// Plays a list from `start`. Skipped songs are left out, except the one the user picked (`picked`).
pub fn play_tracks(ctx: &Ctx, ids: Vec<String>, start: usize, picked: Option<bool>) {
    let state = &ctx.state;
    let rule = state.skip_rule();
    let (ids, start_id) = {
        let lib = state.library.lock();
        without_skipped(ids, start, picked.unwrap_or(false), |id| {
            lib.by_id.get(id).is_some_and(|&k| rule.skips(&lib.snapshot.tracks[k]))
        })
    };
    if ids.is_empty() {
        return; // Everything in the list is skipped: keep playing what's on.
    }
    let items = state.queue_items(&ids);
    let start = start_id
        .and_then(|id| items.iter().position(|q| q.id == id))
        .unwrap_or(0);
    state.engine.send(Cmd::Load {
        items,
        index: start,
    });
}

/// The list without skipped songs, and the song to start with: the one at `start` if the user
/// picked it, else the first one from there that isn't skipped.
pub(crate) fn without_skipped(
    ids: Vec<String>,
    start: usize,
    picked: bool,
    skips: impl Fn(&str) -> bool,
) -> (Vec<String>, Option<String>) {
    let kept: Vec<(usize, String)> = ids
        .into_iter()
        .enumerate()
        .filter(|(i, id)| (picked && *i == start) || !skips(id))
        .collect();
    let start_id = kept
        .iter()
        .find(|(i, _)| *i >= start)
        .or(kept.first())
        .map(|(_, id)| id.clone());
    (kept.into_iter().map(|(_, id)| id).collect(), start_id)
}

pub fn enqueue(ctx: &Ctx, ids: Vec<String>, next: bool) {
    let state = &ctx.state;
    let items = state.queue_items(&ids);
    state.engine.send(Cmd::Enqueue { items, next });
}

pub fn player(ctx: &Ctx, action: String) {
    let state = &ctx.state;
    let cmd = match action.as_str() {
        "play" => Cmd::Play,
        "pause" => Cmd::Pause,
        "toggle" => Cmd::Toggle,
        "next" => Cmd::Next,
        "prev" => Cmd::Prev,
        _ => return,
    };
    state.engine.send(cmd);
}

/// The sleep timer. `kind`: "off", "minutes" (`amount` minutes, the sound fades out), "songs"
/// (pause after `amount` songs; 1 = the end of this one) or "album" (when the album ends).
pub fn set_sleep_timer(ctx: &Ctx, kind: String, amount: Option<u32>) {
    let state = &ctx.state;
    state.sleep.cancel();
    state.engine.send(Cmd::StopAfter(None));
    match kind.as_str() {
        "minutes" => state.sleep.start_minutes(ctx, amount.unwrap_or(30)),
        "songs" => state.engine.send(Cmd::StopAfter(Some(crate::audio::StopAfter::Songs { left: amount.unwrap_or(1).max(1) }))),
        "album" => engine_stop_album(state),
        _ => {}
    }
    ctx.emit("sleep-timer", state.sleep.ends_at());
}

fn engine_stop_album(state: &crate::state::AppState) {
    state.engine.send(Cmd::StopAfter(Some(crate::audio::StopAfter::Album)));
}

/// Plays a whole list shuffled (the balanced or the fully random shuffle, as set); skipped songs
/// are left out.
pub fn play_shuffled(ctx: &Ctx, ids: Vec<String>) {
    let state = &ctx.state;
    let rule = state.skip_rule();
    let (ids, _) = {
        let lib = state.library.lock();
        without_skipped(ids, 0, false, |id| lib.by_id.get(id).is_some_and(|&k| rule.skips(&lib.snapshot.tracks[k])))
    };
    if ids.is_empty() {
        return;
    }
    state.engine.send(Cmd::LoadShuffled(state.queue_items(&ids)));
}

/// How shuffle plays, and what happens when the queue ends.
#[derive(Clone, Copy, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueOptions {
    pub shuffle_mode: crate::shuffle::ShuffleMode,
    /// When the queue ends: keep playing songs like the last ones (false: stop).
    pub autoplay: bool,
}

pub fn get_queue_options(ctx: &Ctx) -> QueueOptions {
    let s = ctx.state.settings.lock();
    QueueOptions { shuffle_mode: s.shuffle_mode, autoplay: s.autoplay }
}

pub fn set_queue_options(ctx: &Ctx, options: QueueOptions) {
    let state = &ctx.state;
    state.engine.send(Cmd::SetShuffleMode(options.shuffle_mode));
    state.engine.send(Cmd::SetAutoplay(options.autoplay));
    {
        let mut s = state.settings.lock();
        s.shuffle_mode = options.shuffle_mode;
        s.autoplay = options.autoplay;
    }
    state.save_settings_later();
}

#[derive(Serialize)]
pub struct Preset {
    pub name: &'static str,
    pub gains: [f64; 10],
}

/// The Sound page's output device picker.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevices {
    /// Cadence chooses the device here (not on Android, which routes to its devices itself).
    pub supported: bool,
    /// Connected devices, then remembered ones that aren't (`present: false`).
    pub devices: Vec<crate::audio::devices::Entry>,
    /// The chosen device (None: the system default).
    pub chosen: Option<crate::audio::DeviceRef>,
    /// "Remember sound settings per device".
    pub profiles: bool,
}

/// (`blocking`: it asks the system for its devices.)
pub fn list_output_devices(ctx: &Ctx) -> Result<OutputDevices, String> {
    let state = &ctx.state;
    let (chosen, profiles, remembered, direct) = {
        let s = state.settings.lock();
        let remembered: Vec<(String, String)> = s.sound_profiles.devices.iter().map(|(id, p)| (id.clone(), p.name.clone())).collect();
        (s.output_device.clone(), s.device_profiles, remembered, s.dsp.exclusive)
    };
    let supported = !cfg!(target_os = "android");
    if !supported {
        return Ok(OutputDevices { supported, devices: Vec::new(), chosen, profiles });
    }
    let present = crate::audio::list_output_devices().map_err(|e| format!("Couldn't list the output devices: {e}"))?;
    // Linux: a sound card's raw ALSA entries only open with Direct output while a sound server runs.
    let present = crate::audio::devices::for_picker(present, direct);
    // Where the system doesn't tell Cadence about devices (not Windows), a chosen one that's back
    // is found this way.
    state.engine.send(Cmd::CheckDevices);
    let devices = crate::audio::devices::entries(&present, chosen.as_ref(), remembered.iter().map(|(id, name)| (id.as_str(), name.as_str())));
    Ok(OutputDevices { supported, devices, chosen, profiles })
}

pub fn eq_presets(_ctx: &Ctx) -> Vec<Preset> {
    presets()
        .into_iter()
        .map(|(name, gains)| Preset { name, gains })
        .collect()
}

#[derive(Serialize)]
pub struct ParametricImport {
    pub preamp: f64,
    pub filters: Vec<Filter>,
}

/// Parses an AutoEq / Equalizer APO `ParametricEQ.txt` (text pasted or read from a file).
pub fn parse_eq_file(_ctx: &Ctx, text: Option<String>, path: Option<String>) -> Result<ParametricImport, String> {
    let text = match (text, path) {
        (Some(t), _) => t,
        (None, Some(p)) => {
            std::fs::read_to_string(&p).map_err(|e| format!("Couldn't read the file: {e}"))?
        }
        _ => return Err("Nothing to import".into()),
    };
    let (preamp, filters) = parse_parametric(&text)?;
    Ok(ParametricImport { preamp, filters })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub close_to_tray: bool,
    pub global_hotkeys: bool,
    pub lyrics_online: bool,
    /// Look up word-by-word lyrics in the community AMLL TTML database.
    pub amll_lyrics_online: bool,
    pub fix_tags_online: bool,
    pub listenbrainz_user: String,
    /// Learn the artists' other names from MusicBrainz.
    pub artist_names_online: bool,
    /// Hearts are sent to ListenBrainz as loved songs.
    pub listenbrainz_loved: bool,
    /// New releases by the library's artists are looked up once a day (Discover).
    pub new_releases_online: bool,
    /// Paired phones can sync from this computer (a local network port is open).
    pub phone_sync: bool,
}

pub fn get_app_settings(ctx: &Ctx) -> AppSettings {
    let state = &ctx.state;
    let s = state.settings.lock();
    AppSettings {
        close_to_tray: s.close_to_tray,
        global_hotkeys: s.global_hotkeys,
        lyrics_online: s.lyrics_online,
        amll_lyrics_online: s.amll_lyrics_online,
        fix_tags_online: s.fix_tags_online,
        listenbrainz_user: s.listenbrainz_user.clone(),
        artist_names_online: s.artist_names_online,
        listenbrainz_loved: s.listenbrainz_loved,
        new_releases_online: s.new_releases_online,
        phone_sync: s.phone_sync,
    }
}

/// A global hotkey was pressed (see hotkeys.rs).
pub fn hotkey(ctx: &Ctx, action: &str) {
    let state = &ctx.state;
    match action {
        "toggle" | "next" | "prev" => player(ctx, action.to_string()),
        // Steps on the volume slider, for the device the volume was read from (one snapshot).
        "volume up" | "volume down" => {
            let step = if action == "volume up" { 0.05 } else { -0.05 };
            let (volume, device_gen) = crate::profiles::volume_step(&state.engine.status(), step);
            crate::profiles::set_volume(state, volume, Some(device_gen));
            state.save_settings_later();
        }
        "favorite" => {
            let status = state.engine.status();
            let Some(id) = status.index.and_then(|i| status.queue.get(i)).cloned() else { return };
            let loved = state.marks.lock().view().get(&id).is_some_and(|m| m.loved);
            set_loved(ctx, vec![id], !loved);
            ctx.emit("marks-changed", ());
        }
        _ => {}
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skips {
    pub ids: Vec<String>,
    pub instrumentals: bool,
}

pub fn get_skips(ctx: &Ctx) -> Skips {
    let state = &ctx.state;
    let s = state.settings.lock();
    Skips {
        ids: s.skipped.iter().cloned().collect(),
        instrumentals: s.skip_instrumentals,
    }
}

/// Marks songs to be skipped (or not). Newly skipped songs also leave the queue; if one is
/// playing, Cadence moves on to the next song.
pub fn set_skipped(ctx: &Ctx, ids: Vec<String>, skip: bool) {
    let state = &ctx.state;
    let at = crate::history::now();
    {
        let mut s = state.settings.lock();
        for id in &ids {
            if skip {
                s.skipped.insert(id.clone());
            } else {
                s.skipped.remove(id);
            }
            s.skipped_changed.insert(id.clone(), at);
        }
        if s.skipped_changed.len() > 2000 {
            let skipped = s.skipped.clone();
            s.skipped_changed.retain(|id, ts| skipped.contains(id) || ts.saturating_add(90 * 86_400) >= at);
        }
    }
    state.save_settings_later();
    if !skip {
        return;
    }
    let status = state.engine.status();
    let Some(current) = status.index else {
        return;
    };
    for (i, id) in status.queue.iter().enumerate().rev() {
        if i > current && ids.contains(id) {
            state.engine.send(Cmd::Remove(i));
        }
    }
    if status.queue.get(current).is_some_and(|id| ids.contains(id)) {
        state.engine.send(Cmd::Next);
    }
}

/// Rates songs 1–5 stars (0 clears the rating).
pub fn set_rating(ctx: &Ctx, ids: Vec<String>, rating: u8) {
    let state = &ctx.state;
    change_marks(state, &ids, |marks, t| marks.set_rating(t, rating));
}

/// Adds songs to the favourites, or takes them out.
pub fn set_loved(ctx: &Ctx, ids: Vec<String>, loved: bool) {
    let state = &ctx.state;
    change_marks(state, &ids, |marks, t| marks.set_loved(t, loved));
    // Told to ListenBrainz too, when that's on (kept and sent in the background: never waits).
    let (user, on) = {
        let s = state.settings.lock();
        (s.listenbrainz_user.clone(), s.listenbrainz_loved)
    };
    if let (true, false, Some(sc)) = (on, user.is_empty(), crate::scrobble::running()) {
        let lib = state.library.lock();
        for id in &ids {
            if let Some(&k) = lib.by_id.get(id) {
                sc.loved(crate::lbloved::Item::of(&lib.snapshot.tracks[k], &user, i8::from(loved)));
            }
        }
    }
}

fn change_marks(state: &crate::state::AppState, ids: &[String], change: impl Fn(&mut crate::marks::Marks, &crate::library::Track)) {
    {
        let lib = state.library.lock();
        let mut marks = state.marks.lock();
        for id in ids {
            if let Some(&k) = lib.by_id.get(id) {
                change(&mut marks, &lib.snapshot.tracks[k]);
            }
        }
    }
    state.save_marks();
}

/// A decision about artists can't be written while a restore replaces them.
pub(crate) fn not_while_restoring() -> Result<(), String> {
    if crate::backup::restoring() {
        return Err("A backup is being restored. Try again when it has finished.".into());
    }
    Ok(())
}

/// Creates (empty id) or updates a playlist; returns it with its id.
pub fn save_playlist(ctx: &Ctx, playlist: crate::playlists::Playlist) -> crate::playlists::Playlist {
    let state = &ctx.state;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Songs that moved since the window loaded the playlist keep following their files.
    let mut playlist = playlist;
    state.follow_moves(&mut playlist);
    let saved = state.playlists.lock().upsert(playlist, now);
    state.save_playlists();
    saved
}

/// Checks the token with ListenBrainz, then stores it in Credential Manager. Returns the user name.
pub fn connect_listenbrainz(ctx: &Ctx, token: String) -> Result<String, String> {
    let state = &ctx.state;
    let t = token.clone();
    let user = crate::scrobble::validate(&t)?;
    crate::secrets::set(crate::scrobble::TOKEN_SECRET, &token)?;
    state.settings.lock().listenbrainz_user = user.clone();
    state.save_settings();
    Ok(user)
}

pub fn disconnect_listenbrainz(ctx: &Ctx) -> Result<(), String> {
    let state = &ctx.state;
    crate::secrets::set(crate::scrobble::TOKEN_SECRET, "")?;
    state.settings.lock().listenbrainz_user.clear();
    state.save_settings();
    // Listens still waiting were this account's: an account connected later mustn't get them.
    crate::scrobble::clear(&state.data_dir.join("scrobble-queue.json"));
    Ok(())
}

pub fn set_listenbrainz_loved(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().listenbrainz_loved = enabled;
    ctx.state.save_settings_later();
    // The sender checks it before each turn (hearts already waiting aren't sent while it's off).
    crate::lbloved::set_sending(enabled);
    if enabled && let Some(s) = crate::scrobble::running() {
        s.wake();
    }
}

/// Diagnostics: records what goes to the device into `%TEMP%\cadence-tap.f32` while on.
pub fn debug_tap(ctx: &Ctx, on: bool) -> String {
    let state = &ctx.state;
    state.engine.tap(on);
    std::env::temp_dir().join("cadence-tap.f32").display().to_string()
}
