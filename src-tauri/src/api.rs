//! Everything the UI can ask of Cadence, as plain functions over `Ctx`. The Tauri app wraps them
//! as commands (commands.rs) from the list at the end (`cadence_commands!`). Heavy bodies live in
//! the domain `api` / `data` modules and are re-exported here so external callers keep working.

use crate::audio::{Cmd, DspSettings, Repeat, Status};
use crate::ctx::Ctx;
use crate::data::not_while_restoring;

#[cfg(test)]
pub(crate) use crate::data::without_skipped;
#[cfg(test)]
pub(crate) use crate::mixes::ai_api::env_vars;
#[cfg(test)]
pub(crate) use crate::mixes::stats_api::split_credit_like_ui;

pub use crate::data::{
    AppSettings, OutputDevices, ParametricImport, Preset, QueueOptions, Skips,
    connect_listenbrainz, debug_tap, disconnect_listenbrainz, enqueue, eq_presets, get_app_settings,
    get_queue_options, get_skips, hotkey, list_output_devices, parse_eq_file, play_shuffled,
    play_tracks, player, save_playlist, set_listenbrainz_loved, set_loved, set_queue_options,
    set_rating, set_skipped, set_sleep_timer,
};

pub use crate::library::api::{
    DirEntry, Opened, Volume, add_folders, download_update_apk, get_folders, get_library,
    get_library_part, list_dirs, open_file, reanalyze, remove_folder, rescan,
};
pub use crate::library::edit_api::{
    CoverResults, SongInfoResults, TagsSaved, album_plan, artist_images, find_album_info,
    find_artist_photos, find_covers, find_song_info, reset_artist_image, save_album_info,
    save_song_info, set_album_cover, set_artist_image, write_tags,
};
pub(crate) use crate::library::edit_api::not_all_saved;

pub(crate) use crate::lyrics::api::resolve_lyrics;
pub use crate::lyrics::api::{
    ai_find_lyrics, find_singers, get_lyrics, hide_lyrics, lyric_search, paste_lyrics,
    romanize_lyrics, ruby_lyrics, search_lyrics, translate_cancel, translate_lyrics, use_lyrics,
};

pub(crate) use crate::mixes::ai_api::{dj_library, with_sonic};
pub use crate::mixes::ai_api::{
    AiInfo, SonicStatus, ai_ask, ai_daily_picks, ai_discover, ai_mixes, ai_preview, ai_recommend,
    ai_recommended, ai_still_new, ai_test, dj_suggestions, get_ai_settings, set_ai_key,
    set_ai_settings, similar_tracks, sound_mixes, sound_radio, sonic_status,
};
pub use crate::mixes::stats_api::{ListeningStats, StatItem, listening_profile, listening_stats};
pub(crate) use crate::mixes::stats_api::{artist_index, artist_pages, no_one, stat_artists};

// ---------- waveform seek bar ----------

pub fn waveform(ctx: &Ctx, track_id: String) -> Vec<u8> { crate::waveform::for_track(ctx, &track_id) }
pub fn waveforms_prepare(ctx: &Ctx) -> bool { crate::waveform::prepare_all(ctx) }
pub fn waveforms_pause(ctx: &Ctx, paused: bool) { crate::waveform::pause(ctx, paused); }
pub fn waveforms_stop(ctx: &Ctx) { crate::waveform::stop(ctx); }
pub fn waveforms_status(_ctx: &Ctx) -> crate::waveform::JobStatus { crate::waveform::status() }

// ---------- sync with phone (phone::commands) ----------

pub fn phone_summary(ctx: &Ctx) -> Result<crate::phone::Summary, String> { Ok(crate::phone::commands::summary(ctx)) }
pub fn phone_kept(ctx: &Ctx) -> crate::phone::commands::Kept { crate::phone::commands::kept(ctx) }
pub fn phone_keep(ctx: &Ctx, kind: crate::phone::Kind, id: String, keep: bool) { crate::phone::commands::keep(ctx, kind, &id, keep); }
pub fn phone_set_top(ctx: &Ctx, top: u32) { crate::phone::commands::set_top(ctx, top); }
pub fn phone_service(ctx: &Ctx) -> crate::phone::commands::Service { crate::phone::commands::service(ctx) }
pub fn set_phone_sync(ctx: &Ctx, enabled: bool) -> crate::phone::commands::Service { crate::phone::commands::set_enabled(ctx, enabled) }
pub fn phone_pair(ctx: &Ctx) -> Result<crate::phone::commands::Service, String> { crate::phone::commands::pair(ctx) }
pub fn phone_unpair(ctx: &Ctx, phone_id: String) -> Result<crate::phone::commands::Service, String> { crate::phone::commands::unpair(ctx, &phone_id) }
pub fn phone_pair_offer(_ctx: &Ctx, link: String) -> Result<crate::phone::pair_link::Offer, String> { crate::phone::commands::pair_offer(&link) }
pub fn phone_link(ctx: &Ctx) -> crate::phone::commands::LinkView { crate::phone::commands::link_view(ctx) }
pub fn phone_link_pair(ctx: &Ctx, address: String, code: String, name: String) -> Result<crate::phone::commands::LinkView, String> {
    crate::phone::commands::link_pair(ctx, &address, &code, &name)
}
pub fn phone_link_forget(ctx: &Ctx) -> Result<crate::phone::commands::LinkView, String> { crate::phone::commands::link_forget(ctx) }
pub fn phone_sync_now(ctx: &Ctx) -> Result<bool, String> { crate::phone::commands::sync_now(ctx) }
pub fn phone_pause(ctx: &Ctx, paused: bool) { crate::phone::commands::pause(ctx, paused); }
pub fn phone_sync_stop(ctx: &Ctx) { crate::phone::commands::sync_stop(ctx); }
pub fn set_phone_auto_sync(ctx: &Ctx, enabled: bool) -> crate::phone::commands::LinkView { crate::phone::commands::set_auto_sync(ctx, enabled) }

// ---------- player & sound controls ----------

pub fn seek(ctx: &Ctx, position: f64) { ctx.state.engine.send(Cmd::Seek(position)); }
pub fn jump(ctx: &Ctx, index: usize) { ctx.state.engine.send(Cmd::Jump(index)); }
pub fn remove_from_queue(ctx: &Ctx, index: usize) { ctx.state.engine.send(Cmd::Remove(index)); }
pub fn clear_up_next(ctx: &Ctx) { ctx.state.engine.send(Cmd::ClearUpNext); }
pub fn move_in_queue(ctx: &Ctx, from: usize, to: usize) { ctx.state.engine.send(Cmd::Move { from, to }); }
pub fn insert_in_queue(ctx: &Ctx, at: usize, ids: Vec<String>) {
    let items = ctx.state.queue_items(&ids);
    ctx.state.engine.send(Cmd::Insert { at, items });
}
pub fn get_sleep_timer(ctx: &Ctx) -> Option<u64> { ctx.state.sleep.ends_at() }
pub fn set_volume(ctx: &Ctx, volume: f32, device_gen: Option<u64>) {
    crate::profiles::set_volume(&ctx.state, volume, device_gen);
    ctx.state.save_settings_later();
}
pub fn set_repeat(ctx: &Ctx, repeat: Repeat) {
    ctx.state.engine.send(Cmd::SetRepeat(repeat));
    ctx.state.settings.lock().repeat = repeat;
    ctx.state.save_settings_later();
}
pub fn set_shuffle(ctx: &Ctx, on: bool) {
    ctx.state.engine.send(Cmd::SetShuffle(on));
    ctx.state.settings.lock().shuffle = on;
    ctx.state.save_settings_later();
}
pub fn shuffle_albums(ctx: &Ctx, album_ids: Vec<String>) -> bool { crate::upnext::shuffle_albums(ctx, album_ids) }
pub fn surprise_album(ctx: &Ctx, album_ids: Vec<String>) -> Option<String> { crate::upnext::surprise_album(ctx, album_ids) }
pub fn stop_after_song(ctx: &Ctx, index: Option<usize>) { ctx.state.engine.send(Cmd::StopAt(index)); }
pub fn clear_autoplay(ctx: &Ctx) { ctx.state.engine.send(Cmd::ClearAutoplay); }
pub fn get_status(ctx: &Ctx) -> Status { ctx.state.engine.status() }
pub fn get_dsp(ctx: &Ctx) -> DspSettings { ctx.state.settings.lock().dsp.clone() }
pub fn set_dsp(ctx: &Ctx, dsp: DspSettings, device_gen: Option<u64>) {
    crate::profiles::set_dsp(&ctx.state, dsp, device_gen);
    ctx.state.save_settings_later();
}
pub fn set_output_device(ctx: &Ctx, device: Option<crate::audio::DeviceRef>) {
    let device = device.filter(|d| !d.id.is_empty());
    ctx.state.settings.lock().output_device = device.clone();
    ctx.state.save_settings_later();
    ctx.state.engine.send(Cmd::SetDevice(device));
}
pub fn output_use_default(ctx: &Ctx) { ctx.state.engine.send(Cmd::UseDefaultForNow); }
pub fn set_device_profiles(ctx: &Ctx, enabled: bool) {
    let device = ctx.state.engine.status().device.map(|d| crate::audio::DeviceRef { id: d.id, name: d.name });
    crate::profiles::set_enabled(&ctx.state, enabled, device.as_ref());
    ctx.state.save_settings_later();
}

// ---------- history, settings, health, attention ----------

pub fn get_history(ctx: &Ctx) -> crate::history::HistoryStats { ctx.state.history.lock().stats() }
pub fn health_report(ctx: &Ctx) -> crate::health::Report { crate::health::report(&ctx.state) }
pub fn health_duplicates(ctx: &Ctx) -> Vec<crate::health::DupGroup> { crate::health::duplicates(&ctx.state.library.lock().snapshot.tracks) }
pub fn health_start(ctx: &Ctx, kind: String) -> bool {
    let kind = match kind.as_str() {
        "quality" => crate::health::Kind::Quality,
        "integrity" => crate::health::Kind::Integrity,
        _ => return false,
    };
    crate::health::start(ctx.clone(), kind)
}
pub fn health_stop(ctx: &Ctx) { crate::health::stop(&ctx.state); }
pub fn health_remove(ctx: &Ctx, ids: Vec<String>) -> Result<crate::health::Removed, String> { Ok(crate::health::remove(ctx, &ids)) }
pub fn delete_skipped_songs(ctx: &Ctx, ids: Vec<String>) -> Result<crate::health::Removed, String> {
    Ok(crate::library::remove_skipped::delete_skipped(ctx, &ids))
}
pub fn attention_state(ctx: &Ctx) -> crate::attention::Attention { crate::attention::load(&ctx.state.data_dir) }
pub fn attention_ignore(ctx: &Ctx, keys: Vec<String>, ignored: bool) -> crate::attention::Attention { crate::attention::ignore(ctx, keys, ignored) }
pub fn attention_hide(ctx: &Ctx, kind: String, hidden: bool) -> crate::attention::Attention { crate::attention::hide(ctx, kind, hidden) }
pub fn covers_start(ctx: &Ctx, album_ids: Vec<String>) -> bool { crate::libfix::covers_start(ctx.clone(), album_ids) }
pub fn covers_stop(_ctx: &Ctx) { crate::libfix::covers_stop(); }
pub fn covers_list(_ctx: &Ctx) -> crate::libfix::CoversFound { crate::libfix::covers_list() }
pub fn covers_save(ctx: &Ctx, album_ids: Vec<String>) -> Result<crate::libfix::CoversSaved, String> { crate::libfix::covers_save(ctx, album_ids) }
pub fn covers_discard(ctx: &Ctx) { crate::libfix::covers_discard(ctx); }
pub fn set_global_hotkeys(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().global_hotkeys = enabled;
    ctx.state.save_settings_later();
    ctx.host().set_hotkeys(enabled);
}
pub fn set_lyrics_online(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().lyrics_online = enabled;
    ctx.state.save_settings_later();
}
pub fn set_amll_lyrics_online(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().amll_lyrics_online = enabled;
    ctx.state.save_settings_later();
}
pub fn get_marks(ctx: &Ctx) -> std::collections::HashMap<String, crate::marks::Mark> { ctx.state.marks.lock().view() }
pub fn set_skip_instrumentals(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().skip_instrumentals = enabled;
    ctx.state.save_settings_later();
}
pub fn set_fix_tags_online(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().fix_tags_online = enabled;
    ctx.state.save_settings_later();
    if !enabled {
        crate::libfix::fix_tags_online_off();
    }
}
pub fn set_close_to_tray(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().close_to_tray = enabled;
    ctx.state.save_settings_later();
}
pub fn set_new_releases_online(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().new_releases_online = enabled;
    ctx.state.save_settings_later();
}

// ---------- artist identity, voice, playlists, scrobbling, libfix, backup ----------

pub fn set_artist_names_online(ctx: &Ctx, enabled: bool) -> Result<(), String> {
    ctx.state.settings.lock().artist_names_online = enabled;
    ctx.state.save_settings_later();
    if enabled { crate::musicbrainz::auto(ctx); } else { crate::musicbrainz::turned_off(); }
    Ok(())
}
pub fn artist_identity(_ctx: &Ctx) -> crate::identity::IdentityView { crate::identity::view(&crate::identity::current()) }
pub fn search_keys(ctx: &Ctx) -> Result<crate::searchkeys::SearchKeys, String> { Ok(crate::searchkeys::current(ctx)) }
pub fn artist_mark_same(ctx: &Ctx, a: String, b: String) -> Result<(), String> {
    not_while_restoring()?;
    crate::libfix::artist_mark_same(ctx, a, b);
    Ok(())
}
pub fn artist_mark_different(ctx: &Ctx, name: String, others: Vec<String>) -> Result<Vec<[String; 2]>, String> {
    not_while_restoring()?;
    Ok(crate::libfix::artist_mark_different(ctx, name, others))
}
pub fn artist_forget(ctx: &Ctx, pairs: Vec<[String; 2]>) -> Result<(), String> {
    not_while_restoring()?;
    crate::libfix::artist_forget(ctx, pairs);
    Ok(())
}
pub fn artist_names_status(ctx: &Ctx) -> Result<crate::musicbrainz::Status, String> { Ok(crate::musicbrainz::status(ctx)) }
pub fn artist_names_pause(ctx: &Ctx, paused: bool) -> Result<(), String> { crate::musicbrainz::set_paused(ctx, paused); Ok(()) }
pub fn artist_names_stop(ctx: &Ctx) -> Result<(), String> { crate::musicbrainz::stop(ctx); Ok(()) }
pub fn voice_status(ctx: &Ctx) -> crate::voice::Status { ctx.voice.status(ctx.state.settings.lock().voice_auto) }
pub fn voice_install(ctx: &Ctx) { crate::voice::install(ctx); }
pub fn voice_remove(ctx: &Ctx) { crate::voice::remove(&ctx.voice); }
pub fn voice_set_auto(ctx: &Ctx, enabled: bool) {
    ctx.state.settings.lock().voice_auto = enabled;
    ctx.state.save_settings_later();
}
pub fn voice_follow(ctx: &Ctx, track_id: String) { crate::voice::request(ctx, track_id, resolve_lyrics); }
pub fn voice_batch(ctx: &Ctx) { crate::voice::start_batch(ctx, resolve_lyrics); }
pub fn ui_busy(ctx: &Ctx) { ctx.voice.ui_busy(1_200); }
pub fn voice_batch_stop(ctx: &Ctx) { crate::voice::stop_batch(ctx); }
pub fn voice_use(ctx: &Ctx, track_id: String, on: bool) -> Result<crate::lyrics::Lyrics, String> {
    let track = crate::library::api::track_of(&ctx.state, &track_id)?;
    ctx.voice.set_on(&track.id, on);
    Ok(ctx.voice.apply(&track, resolve_lyrics(&ctx.state, &track)))
}
pub fn get_playlists(ctx: &Ctx) -> Vec<crate::playlists::Playlist> { ctx.state.playlists.lock().items.clone() }
pub fn get_song_languages(ctx: &Ctx) -> Result<crate::library::languages::SongLanguages, String> { crate::library::languages::get_song_languages(ctx) }
pub fn set_song_languages(ctx: &Ctx, ids: Vec<String>, lang: Option<String>) -> Result<crate::library::languages::SongLanguages, String> {
    crate::library::languages::set_song_languages(ctx, ids, lang)
}
pub fn delete_playlist(ctx: &Ctx, id: String) {
    ctx.state.playlists.lock().remove(&id);
    ctx.state.save_playlists();
}
pub fn playlist_export(ctx: &Ctx, name: String, ids: Vec<String>, path: Option<String>, options: crate::playlist_io::ExportOptions) -> Result<crate::playlist_io::ExportDone, String> {
    crate::playlist_io::export_one(ctx, &name, &ids, path, &options)
}
pub fn playlist_export_all(ctx: &Ctx, items: Vec<crate::playlist_io::ExportItem>, folder: Option<String>, options: crate::playlist_io::ExportOptions) -> Result<crate::playlist_io::ExportAllDone, String> {
    crate::playlist_io::export_all(ctx, &items, folder, &options)
}
pub fn playlist_import(ctx: &Ctx, paths: Vec<String>) -> Result<Vec<crate::playlist_io::ImportPreview>, String> { Ok(crate::playlist_io::import_files(ctx, &paths)) }
pub fn playlist_import_files(_ctx: &Ctx) -> Result<crate::playlist_io::ImportFiles, String> { Ok(crate::playlist_io::import_candidates()) }
pub fn playlist_missing_save(ctx: &Ctx, source: String, path: Option<String>) -> Result<crate::playlist_io::SavedFile, String> {
    crate::playlist_io::save_missing(ctx, &source, path)
}
pub fn lb_import_status(ctx: &Ctx) -> Result<crate::lbimport::Status, String> { Ok(crate::lbimport::status(ctx)) }
pub fn lb_import_start(ctx: &Ctx) -> Result<crate::lbimport::Status, String> { crate::lbimport::start(ctx) }
pub fn lb_import_pause(ctx: &Ctx) -> Result<(), String> { crate::lbimport::pause(ctx); Ok(()) }
pub fn lb_import_discard(ctx: &Ctx) -> Result<(), String> { crate::lbimport::discard(ctx); Ok(()) }
pub fn lb_import_apply(ctx: &Ctx) -> Result<crate::lbimport::Applied, String> { crate::lbimport::apply(ctx) }
pub fn lb_import_save_unmatched(ctx: &Ctx, path: Option<String>) -> Result<crate::playlist_io::SavedFile, String> { crate::lbimport::save_unmatched(ctx, path) }
pub fn lb_loved_preview(ctx: &Ctx) -> Result<crate::lbloved::SyncPreview, String> { crate::lbloved::preview(ctx) }
pub fn lb_loved_apply(ctx: &Ctx) -> Result<crate::lbloved::SyncDone, String> { crate::lbloved::apply(ctx) }
pub fn lb_loved_waiting(_ctx: &Ctx) -> usize { crate::lbloved::waiting() }
pub fn new_releases(ctx: &Ctx) -> Result<crate::lbreleases::View, String> { Ok(crate::lbreleases::for_discover(ctx, true)) }
pub fn new_releases_cached(ctx: &Ctx) -> Result<crate::lbreleases::View, String> { Ok(crate::lbreleases::for_discover(ctx, false)) }
pub fn fix_all_start(ctx: &Ctx) -> bool { crate::libfix::fix_all_start(ctx.clone()) }
pub fn fix_all_stop(_ctx: &Ctx) { crate::libfix::fix_all_stop(); }
pub fn fix_all_found(_ctx: &Ctx) -> Vec<crate::libfix::FoundInfo> { crate::libfix::fix_all_found() }
pub fn fix_all_save(ctx: &Ctx, ids: Vec<String>) -> Result<crate::libfix::FixAllSaved, String> { crate::libfix::fix_all_save(ctx, ids) }
pub fn fix_all_discard(ctx: &Ctx) { crate::libfix::fix_all_discard(ctx); }
pub fn recent_changes(ctx: &Ctx) -> Vec<crate::changes::ChangeInfo> { crate::changes::recent(ctx) }
pub fn undo_change(ctx: &Ctx, id: String) -> Result<usize, String> { crate::changes::undo(ctx, &id) }
pub fn artist_check_start(ctx: &Ctx) -> bool { crate::libfix::artist_check_start(ctx.clone()) }
pub fn artist_check_stop(_ctx: &Ctx) { crate::libfix::artist_check_stop(); }
pub fn artist_pairs(ctx: &Ctx) -> crate::libfix::ArtistPairs { crate::libfix::artist_pairs(ctx) }
pub fn artist_pair_dismiss(ctx: &Ctx, native: String, latin: String) { crate::libfix::artist_pair_dismiss(ctx, native, latin); }
pub fn merge_artist(ctx: &Ctx, from: String, to: String) -> Result<crate::libfix::Renamed, String> { crate::libfix::merge_artist(ctx, from, to) }
pub fn backup_info(ctx: &Ctx) -> Result<crate::backup::BackupInfo, String> { Ok(crate::backup::info(&ctx.state.data_dir)) }
pub fn backup_create(ctx: &Ctx, path: Option<String>, lyric_offsets: Option<String>) -> Result<crate::backup::Made, String> {
    crate::backup::create_now(&ctx.state, path, lyric_offsets)
}
pub fn backup_preview(_ctx: &Ctx, path: String) -> Result<crate::backup::Preview, String> { crate::backup::preview(std::path::Path::new(&path)) }
pub fn backup_restore(ctx: &Ctx, path: String) -> Result<crate::backup::Restored, String> { crate::backup::restore(ctx, std::path::Path::new(&path)) }
pub fn backup_set_folder(ctx: &Ctx, folder: Option<String>) -> Result<crate::backup::BackupInfo, String> { crate::backup::set_folder(&ctx.state.data_dir, folder) }
pub fn backup_keep_offsets(ctx: &Ctx, lyric_offsets: String) -> Result<(), String> { crate::backup::keep_offsets(&ctx.state.data_dir, &lyric_offsets) }

/// Every command (made into Tauri commands by commands.rs).
/// `plain` returns a value, `fallible` a Result, `blocking` a Result after slow work (network,
/// files, AI), which Tauri runs on a worker thread. Argument names are the UI's, in camelCase.
#[macro_export]
macro_rules! cadence_commands {
    ($m:ident) => {
        $m! {
            plain get_library() -> $crate::library::Snapshot;
            plain get_library_part(track_ids: Vec<String>) -> $crate::library::Snapshot;
            plain get_folders() -> Vec<String>;
            plain add_folders(paths: Vec<String>) -> Vec<String>;
            fallible open_file(path: String) -> $crate::api::Opened;
            blocking download_update_apk(url: String) -> String;
            fallible list_dirs(path: Option<String>, volumes: Option<Vec<$crate::api::Volume>>) -> Vec<$crate::api::DirEntry>;
            plain remove_folder(path: String) -> Vec<String>;
            plain rescan() -> ();
            plain reanalyze() -> ();
            plain sonic_status() -> $crate::api::SonicStatus;
            blocking similar_tracks(id: String, limit: Option<usize>) -> Vec<String>;
            plain sound_radio(id: String, count: Option<usize>) -> Vec<String>;
            blocking sound_mixes() -> Vec<$crate::sonic::Mix>;
            plain get_ai_settings() -> $crate::api::AiInfo;
            plain set_ai_settings(settings: $crate::ai::AiSettings) -> ();
            fallible set_ai_key(text: String) -> $crate::api::AiInfo;
            blocking ai_test() -> String;
            blocking ai_preview(request: String) -> String;
            blocking ai_ask(request: String) -> $crate::ai::AiMix;
            blocking dj_suggestions() -> Vec<String>;
            blocking ai_mixes(refresh: bool) -> Vec<$crate::ai::AiMix>;
            blocking ai_discover(refresh: bool) -> Vec<$crate::ai::Discovery>;
            blocking listening_profile() -> $crate::ai::Profile;
            plain ui_busy() -> ();
            blocking listening_stats(range: String) -> $crate::api::ListeningStats;
            plain ai_recommended() -> $crate::ai::RecommendCache;
            plain ai_still_new(picks: Vec<$crate::ai::Discovery>) -> Vec<$crate::ai::Discovery>;
            blocking ai_daily_picks(refresh: bool) -> $crate::ai::RecommendCache;
            blocking ai_recommend(basis: String, value: String) -> $crate::ai::RecommendCache;
            plain play_tracks(ids: Vec<String>, start: usize, picked: Option<bool>) -> ();
            plain enqueue(ids: Vec<String>, next: bool) -> ();
            plain player(action: String) -> ();
            plain seek(position: f64) -> ();
            plain jump(index: usize) -> ();
            plain remove_from_queue(index: usize) -> ();
            plain clear_up_next() -> ();
            plain move_in_queue(from: usize, to: usize) -> ();
            plain insert_in_queue(at: usize, ids: Vec<String>) -> ();
            plain set_sleep_timer(kind: String, amount: Option<u32>) -> ();
            plain get_sleep_timer() -> Option<u64>;
            plain set_volume(volume: f32, device_gen: Option<u64>) -> ();
            plain set_repeat(repeat: $crate::audio::Repeat) -> ();
            plain set_shuffle(on: bool) -> ();
            plain play_shuffled(ids: Vec<String>) -> ();
            plain shuffle_albums(album_ids: Vec<String>) -> bool;
            plain surprise_album(album_ids: Vec<String>) -> Option<String>;
            plain stop_after_song(index: Option<usize>) -> ();
            plain clear_autoplay() -> ();
            plain get_queue_options() -> $crate::api::QueueOptions;
            plain set_queue_options(options: $crate::api::QueueOptions) -> ();
            plain get_status() -> $crate::audio::Status;
            plain get_dsp() -> $crate::audio::DspSettings;
            plain set_dsp(dsp: $crate::audio::DspSettings, device_gen: Option<u64>) -> ();
            blocking list_output_devices() -> $crate::api::OutputDevices;
            plain set_output_device(device: Option<$crate::audio::DeviceRef>) -> ();
            plain output_use_default() -> ();
            plain set_device_profiles(enabled: bool) -> ();
            plain eq_presets() -> Vec<$crate::api::Preset>;
            fallible parse_eq_file(text: Option<String>, path: Option<String>) -> $crate::api::ParametricImport;
            plain get_history() -> $crate::history::HistoryStats;
            plain get_app_settings() -> $crate::api::AppSettings;
            plain set_close_to_tray(enabled: bool) -> ();
            plain set_global_hotkeys(enabled: bool) -> ();
            plain health_report() -> $crate::health::Report;
            plain health_duplicates() -> Vec<$crate::health::DupGroup>;
            plain health_start(kind: String) -> bool;
            plain health_stop() -> ();
            blocking health_remove(ids: Vec<String>) -> $crate::health::Removed;
            blocking delete_skipped_songs(ids: Vec<String>) -> $crate::health::Removed;
            plain attention_state() -> $crate::attention::Attention;
            plain attention_ignore(keys: Vec<String>, ignored: bool) -> $crate::attention::Attention;
            plain attention_hide(kind: String, hidden: bool) -> $crate::attention::Attention;
            plain covers_start(album_ids: Vec<String>) -> bool;
            plain covers_stop() -> ();
            plain covers_list() -> $crate::libfix::CoversFound;
            blocking covers_save(album_ids: Vec<String>) -> $crate::libfix::CoversSaved;
            plain covers_discard() -> ();
            plain set_lyrics_online(enabled: bool) -> ();
            plain set_amll_lyrics_online(enabled: bool) -> ();
            plain set_fix_tags_online(enabled: bool) -> ();
            plain get_skips() -> $crate::api::Skips;
            plain set_skipped(ids: Vec<String>, skip: bool) -> ();
            plain set_skip_instrumentals(enabled: bool) -> ();
            plain get_marks() -> std::collections::HashMap<String, $crate::marks::Mark>;
            blocking get_song_languages() -> $crate::library::languages::SongLanguages;
            blocking set_song_languages(ids: Vec<String>, lang: Option<String>) -> $crate::library::languages::SongLanguages;
            plain set_rating(ids: Vec<String>, rating: u8) -> ();
            plain set_loved(ids: Vec<String>, loved: bool) -> ();
            blocking get_lyrics(track_id: String) -> $crate::lyrics::Lyrics;
            plain voice_status() -> $crate::voice::Status;
            plain voice_install() -> ();
            plain voice_remove() -> ();
            plain voice_set_auto(enabled: bool) -> ();
            plain voice_follow(track_id: String) -> ();
            plain voice_batch() -> ();
            plain voice_batch_stop() -> ();
            blocking voice_use(track_id: String, on: bool) -> $crate::lyrics::Lyrics;
            plain get_playlists() -> Vec<$crate::playlists::Playlist>;
            plain save_playlist(playlist: $crate::playlists::Playlist) -> $crate::playlists::Playlist;
            plain delete_playlist(id: String) -> ();
            blocking playlist_export(name: String, ids: Vec<String>, path: Option<String>, options: $crate::playlist_io::ExportOptions) -> $crate::playlist_io::ExportDone;
            blocking playlist_export_all(items: Vec<$crate::playlist_io::ExportItem>, folder: Option<String>, options: $crate::playlist_io::ExportOptions) -> $crate::playlist_io::ExportAllDone;
            blocking playlist_import(paths: Vec<String>) -> Vec<$crate::playlist_io::ImportPreview>;
            blocking playlist_import_files() -> $crate::playlist_io::ImportFiles;
            blocking playlist_missing_save(source: String, path: Option<String>) -> $crate::playlist_io::SavedFile;
            blocking connect_listenbrainz(token: String) -> String;
            fallible disconnect_listenbrainz() -> ();
            plain set_listenbrainz_loved(enabled: bool) -> ();
            plain set_new_releases_online(enabled: bool) -> ();
            blocking lb_import_status() -> $crate::lbimport::Status;
            blocking lb_import_start() -> $crate::lbimport::Status;
            blocking lb_import_pause() -> ();
            blocking lb_import_discard() -> ();
            blocking lb_import_apply() -> $crate::lbimport::Applied;
            blocking lb_import_save_unmatched(path: Option<String>) -> $crate::playlist_io::SavedFile;
            blocking lb_loved_preview() -> $crate::lbloved::SyncPreview;
            blocking lb_loved_apply() -> $crate::lbloved::SyncDone;
            plain lb_loved_waiting() -> usize;
            blocking new_releases() -> $crate::lbreleases::View;
            blocking new_releases_cached() -> $crate::lbreleases::View;
            blocking write_tags(ids: Vec<String>, changes: $crate::tagedit::TagChanges) -> $crate::api::TagsSaved;
            blocking find_song_info(id: String, query: Option<String>) -> $crate::api::SongInfoResults;
            blocking save_song_info(id: String, info: $crate::autotag::Candidate, keep_title: bool, whole_album: bool) -> $crate::autotag::Saved;
            blocking find_album_info(album_id: String, query: Option<String>) -> $crate::libfix::AlbumResults;
            blocking album_plan(album_id: String, album_ref: String) -> $crate::libfix::AlbumPlan;
            blocking save_album_info(album_id: String, album: $crate::libfix::AlbumCandidate, songs: Vec<$crate::autotag::AlbumSong>, assign: Vec<$crate::libfix::Assign>, keep_titles: bool) -> $crate::libfix::AlbumSaved;
            plain fix_all_start() -> bool;
            plain fix_all_stop() -> ();
            plain artist_check_start() -> bool;
            plain artist_check_stop() -> ();
            plain artist_pairs() -> $crate::libfix::ArtistPairs;
            plain artist_pair_dismiss(native: String, latin: String) -> ();
            blocking merge_artist(from: String, to: String) -> $crate::libfix::Renamed;
            blocking set_artist_names_online(enabled: bool) -> ();
            plain artist_identity() -> $crate::identity::IdentityView;
            blocking search_keys() -> $crate::searchkeys::SearchKeys;
            blocking artist_mark_same(a: String, b: String) -> ();
            blocking artist_mark_different(name: String, others: Vec<String>) -> Vec<[String; 2]>;
            blocking artist_forget(pairs: Vec<[String; 2]>) -> ();
            blocking artist_names_status() -> $crate::musicbrainz::Status;
            blocking artist_names_pause(paused: bool) -> ();
            blocking artist_names_stop() -> ();
            plain fix_all_found() -> Vec<$crate::libfix::FoundInfo>;
            blocking fix_all_save(ids: Vec<String>) -> $crate::libfix::FixAllSaved;
            plain fix_all_discard() -> ();
            plain recent_changes() -> Vec<$crate::changes::ChangeInfo>;
            blocking undo_change(id: String) -> usize;
            blocking romanize_lyrics(lines: Vec<String>) -> Vec<String>;
            blocking ruby_lyrics(lines: Vec<String>) -> Vec<Vec<$crate::romanize::RubyPart>>;
            blocking translate_lyrics(track_id: String, lang: String) -> $crate::translate::Translation;
            plain translate_cancel(track_id: String) -> ();
            blocking lyric_search(query: String, limit: Option<usize>) -> $crate::lyricindex::Found;
            blocking find_covers(album_id: String, query: Option<String>) -> $crate::api::CoverResults;
            blocking set_album_cover(album_id: String, source: $crate::artists::Source) -> $crate::covers::Changed;
            plain artist_images() -> std::collections::HashMap<String, $crate::artists::ArtistImage>;
            blocking find_artist_photos(name: String) -> Vec<$crate::artists::Photo>;
            blocking set_artist_image(name: String, source: $crate::artists::Source) -> $crate::artists::ArtistImage;
            plain reset_artist_image(name: String) -> ();
            blocking search_lyrics(track_id: String, title: String, artist: String, album: String) -> Vec<$crate::lyrics::Hit>;
            blocking use_lyrics(track_id: String, hit_id: u64) -> $crate::lyrics::Lyrics;
            plain hide_lyrics(track_id: String) -> ();
            fallible paste_lyrics(track_id: String, text: String) -> $crate::lyrics::Lyrics;
            blocking ai_find_lyrics(track_id: String) -> $crate::lyrics::Lyrics;
            blocking find_singers(track_id: String) -> $crate::lyrics::Lyrics;
            plain debug_tap(on: bool) -> String;
            blocking backup_info() -> $crate::backup::BackupInfo;
            blocking backup_create(path: Option<String>, lyric_offsets: Option<String>) -> $crate::backup::Made;
            blocking backup_preview(path: String) -> $crate::backup::Preview;
            blocking backup_restore(path: String) -> $crate::backup::Restored;
            blocking backup_set_folder(folder: Option<String>) -> $crate::backup::BackupInfo;
            blocking backup_keep_offsets(lyric_offsets: String) -> ();
            bytes waveform(track_id: String) -> Vec<u8>;
            plain waveforms_prepare() -> bool;
            plain waveforms_pause(paused: bool) -> ();
            plain waveforms_stop() -> ();
            plain waveforms_status() -> $crate::waveform::JobStatus;
            blocking phone_summary() -> $crate::phone::Summary;
            plain phone_kept() -> $crate::phone::commands::Kept;
            plain phone_keep(kind: $crate::phone::Kind, id: String, keep: bool) -> ();
            plain phone_set_top(top: u32) -> ();
            plain phone_service() -> $crate::phone::commands::Service;
            plain set_phone_sync(enabled: bool) -> $crate::phone::commands::Service;
            fallible phone_pair() -> $crate::phone::commands::Service;
            fallible phone_unpair(phone_id: String) -> $crate::phone::commands::Service;
            fallible phone_pair_offer(link: String) -> $crate::phone::pair_link::Offer;
            plain phone_link() -> $crate::phone::commands::LinkView;
            blocking phone_link_pair(address: String, code: String, name: String) -> $crate::phone::commands::LinkView;
            fallible phone_link_forget() -> $crate::phone::commands::LinkView;
            fallible phone_sync_now() -> bool;
            plain phone_pause(paused: bool) -> ();
            plain phone_sync_stop() -> ();
            plain set_phone_auto_sync(enabled: bool) -> $crate::phone::commands::LinkView;
        }
    };
}

#[cfg(test)]
mod tests {
    use super::{artist_index, artist_pages, env_vars, not_all_saved, split_credit_like_ui, stat_artists, without_skipped};

    #[test]
    fn credits_split_like_the_window_splits_them() {
        let s = |c: &str| split_credit_like_ui(c);
        assert_eq!(s("A, B & C feat. D"), ["A", "B", "C", "D"]);
        assert_eq!(s("Hikaru Utada ft. Kenshi Yonezu"), ["Hikaru Utada", "Kenshi Yonezu"]);
        assert_eq!(s("Kenshi Yonezu featuring DAOKO"), ["Kenshi Yonezu", "DAOKO"]);
        assert_eq!(s("Hoshimachi Suisei x Kenshi"), ["Hoshimachi Suisei", "Kenshi"]);
        assert_eq!(s("A × B"), ["A", "B"]);
        assert_eq!(s("鳴潮＆やなぎなぎ"), ["鳴潮", "やなぎなぎ"]);
        assert_eq!(s("鸣潮先约电台／jixwang、VISION SOUND"), ["鸣潮先约电台", "jixwang", "VISION SOUND"]);
        assert_eq!(s("鳴潮feat. Laco"), ["鳴潮", "Laco"]);
        // Inside words, nothing splits.
        assert_eq!(s("Defeat the Night"), ["Defeat the Night"]);
        assert_eq!(s("Rex Orange County"), ["Rex Orange County"]);
        assert_eq!(s("Featured"), ["Featured"]);
    }

    #[test]
    fn stats_artists_are_the_artist_pages() {
        let credits = ["Kenshi Yonezu", "Kenshi Yonezu & Masaki Suda", "Simon & Garfunkel", "Wuthering Waves & Crywolf", "Wuthering Waves"];
        let index = artist_index(credits.iter().copied());
        assert_eq!(index["Kenshi Yonezu & Masaki Suda"], ["Kenshi Yonezu"]);
        assert_eq!(index["Simon & Garfunkel"], ["Simon & Garfunkel"]);
        assert_eq!(index["Wuthering Waves & Crywolf"], ["Wuthering Waves"]);
        assert_eq!(index["Kenshi Yonezu"], ["Kenshi Yonezu"]);
    }

    #[test]
    fn compilation_plays_count_under_their_performers() {
        let credits = ["Kenshi Yonezu", "Various Artists", "YOASOBI", "Simon & Garfunkel"];
        let index = artist_index(credits.iter().copied());
        let pages = artist_pages(&index);
        let under = |artist: &str, album: &str| stat_artists(artist, album, &index, &pages);
        // A compilation: its performers, each one a page.
        assert_eq!(under("Kenshi Yonezu", "Various Artists"), ["Kenshi Yonezu"]);
        assert_eq!(under("YOASOBI & kenshi yonezu", "Various Artists"), ["YOASOBI", "Kenshi Yonezu"], "the page's spelling");
        assert_eq!(under("Simon & Garfunkel", "VA"), ["Simon & Garfunkel"], "a page's own name isn't split");
        // A performer without a page of their own: the compilation's page (it exists).
        assert_eq!(under("Nobody Here", "Various Artists"), ["Various Artists"]);
        // No album artist: the song's artist when it has a page.
        assert_eq!(under("YOASOBI", ""), ["YOASOBI"]);
        // An ordinary album stays under its album artist (a guest isn't counted).
        assert_eq!(under("Kenshi Yonezu feat. Hatsune Miku", "Kenshi Yonezu"), ["Kenshi Yonezu"]);
        // Every name returned is a page.
        for (a, b) in [("Kenshi Yonezu", "Various Artists"), ("Nobody", "Various Artists"), ("YOASOBI", "YOASOBI")] {
            for n in under(a, b) {
                assert!(pages.contains_key(&n.to_lowercase()), "{n}");
            }
        }
    }

    #[test]
    fn a_key_with_equals_signs_is_a_key() {
        assert!(env_vars("c2stYWJjZGVm==").is_empty());
        assert!(env_vars("sk-proj-abc=def").is_empty());
        let v = env_vars("# mine\nexport ZAI_API_KEY=\"abc==\"\nAI_MODEL=glm-5\n");
        assert_eq!(v["ZAI_API_KEY"], "abc==");
        assert_eq!(v["AI_MODEL"], "glm-5");
    }

    #[test]
    fn says_which_files_werent_saved() {
        let msg = not_all_saved(2, 3, &[("D:/Music/Lemon.flac".into(), "Access is denied.".into())]);
        assert_eq!(msg, "Saved 2 of 3. Couldn't save: Lemon.flac (Access is denied.).");
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn skipped_songs_leave_lists() {
        let skips = |id: &str| id.starts_with('x');
        // Play / Shuffle: skipped songs are left out, even the first one.
        let (list, start) = without_skipped(ids(&["x1", "a", "x2", "b"]), 0, false, skips);
        assert_eq!(list, ids(&["a", "b"]));
        assert_eq!(start.as_deref(), Some("a"));
        // Picking a skipped song plays it, the rest still skip.
        let (list, start) = without_skipped(ids(&["a", "x1", "b", "x2"]), 1, true, skips);
        assert_eq!(list, ids(&["a", "x1", "b"]));
        assert_eq!(start.as_deref(), Some("x1"));
        // Starting on a skipped song that wasn't picked moves on to the next one.
        let (_, start) = without_skipped(ids(&["a", "x1", "b"]), 1, false, skips);
        assert_eq!(start.as_deref(), Some("b"));
        // Everything skipped: nothing plays.
        let (list, start) = without_skipped(ids(&["x1", "x2"]), 0, false, skips);
        assert!(list.is_empty() && start.is_none());
    }
}
