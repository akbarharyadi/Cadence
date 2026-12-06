//! Library, folder, and file-opening commands behind `api.rs`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::audio::Cmd;
use crate::ctx::Ctx;
use crate::jobs::{start_analysis, start_scan};
use crate::library::Snapshot;
use crate::state::AppState;

pub fn get_library(ctx: &Ctx) -> Snapshot {
    let state = &ctx.state;
    state.library.lock().snapshot.clone()
}

/// Only some songs and their albums (the mini player asks for the song playing, not the library).
pub fn get_library_part(ctx: &Ctx, track_ids: Vec<String>) -> Snapshot {
    ctx.state.library.lock().part(&track_ids)
}

pub fn get_folders(ctx: &Ctx) -> Vec<String> {
    let state = &ctx.state;
    state.settings.lock().folders.clone()
}

pub(crate) fn track_of(state: &AppState, id: &str) -> Result<crate::library::Track, String> {
    let lib = state.library.lock();
    lib.by_id
        .get(id)
        .map(|&i| lib.snapshot.tracks[i].clone())
        .ok_or_else(|| "Unknown song".to_string())
}

/// `child` is a file or folder somewhere inside the folder `parent`.
fn inside(child: &str, parent: &str) -> bool {
    child.starts_with(&format!("{parent}\\")) || child.starts_with(&format!("{parent}/"))
}

/// Adds folders (or the folders of dropped files) to the library and rescans.
pub fn add_folders(ctx: &Ctx, paths: Vec<String>) -> Vec<String> {
    let state = &ctx.state;
    {
        let mut s = state.settings.lock();
        for p in paths {
            // Rebuilding from components normalizes separators ("C:/x" → "C:\x" on Windows).
            let path: PathBuf = Path::new(&p).components().collect();
            if !path.exists() {
                log::warn!("ignoring missing path {p}");
                continue;
            }
            let folder = if path.is_dir() {
                path
            } else {
                path.parent().map(Path::to_path_buf).unwrap_or(path)
            };
            let folder = folder.to_string_lossy().into_owned();
            // Skip folders already covered by a parent folder; replace folders this one covers.
            if !s.folders.iter().any(|f| folder == *f || inside(&folder, f)) {
                s.folders.retain(|f| !inside(f, &folder));
                s.folders.push(folder);
            }
        }
    }
    state.save_settings();
    start_scan(ctx.clone());
    crate::jobs::watch_folders(ctx.clone());
    state.settings.lock().folders.clone()
}

/// What opening a song from another app did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub id: String,
    /// The song wasn't in the library: it was added, on its own.
    pub added: bool,
}

/// Plays a song opened from another app ("Open with Cadence" in a file manager). A song outside
/// the music folders is added to the library on its own (not its whole folder, which may be
/// Downloads or voice messages), and plays as soon as it has been read.
pub fn open_file(ctx: &Ctx, path: String) -> Result<Opened, String> {
    let state = &ctx.state;
    let path: PathBuf = Path::new(&path).components().collect();
    // "/sdcard/..." is "/storage/emulated/0/...", as the library knows it.
    #[cfg(unix)]
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    if !path.is_file() || !crate::library::is_audio(&path) {
        return Err(format!("Cadence can't play {}", path.display()));
    }
    let key = path.to_string_lossy().into_owned();
    // Songs are known by their path (see library::read_track), except those of a single-file
    // album (CUE sheet): the file's first song plays.
    let id = {
        let lib = state.library.lock();
        lib.snapshot
            .tracks
            .iter()
            .filter(|t| t.path == key && t.cue.is_some())
            .min_by(|a, b| a.cue.map_or(0.0, |c| c.start).total_cmp(&b.cue.map_or(0.0, |c| c.start)))
            .map(|t| t.id.clone())
            .unwrap_or_else(|| crate::library::short_hash(&key))
    };
    let mut added = false;
    if !state.library.lock().by_id.contains_key(&id) {
        {
            let mut s = state.settings.lock();
            if !s.folders.iter().any(|f| *f == key || inside(&key, f)) {
                s.folders.push(key.clone());
                added = true;
            }
        }
        if added {
            state.save_settings();
            crate::jobs::watch_folders(ctx.clone());
        }
        // Also when it's in a music folder already: a song copied there just now isn't read yet.
        start_scan(ctx.clone());
    }
    let state = state.clone();
    let wanted = id.clone();
    std::thread::spawn(move || {
        for _ in 0..600 {
            if state.library.lock().by_id.contains_key(&wanted) {
                let items = state.queue_items(&[wanted]);
                state.engine.send(Cmd::Load { items, index: 0 });
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        log::warn!("opened song {wanted} never showed up in the library");
    });
    Ok(Opened { id, added })
}

/// Android updates: downloads the new APK into the app's cache (the app then hands it to Android's
/// installer), reporting progress as `update-progress` events (0..1).
pub fn download_update_apk(ctx: &Ctx, url: String) -> Result<String, String> {
    use std::io::{Read, Write};
    // GitHub names are case-insensitive (the repository is now "Cadence"; it was "cadence").
    if !url.to_ascii_lowercase().starts_with("https://github.com/akbarharyadi/cadence/releases/") {
        return Err("Updates only come from Cadence's GitHub releases.".into());
    }
    let dir = ctx.host().cache_dir();
    (move || {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("cadence-update.apk");
        let mut r = crate::net::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .map_err(|e| e.to_string())?
            .get(&url)
            .send()
            .map_err(|e| e.to_string())?;
        if !r.status().is_success() {
            return Err(format!("Download failed ({})", r.status()));
        }
        let total = r.content_length().unwrap_or(0) as f64;
        let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0f64;
        let mut last = 0f64;
        loop {
            let n = r.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            done += n as f64;
            if total > 0.0 && done / total - last >= 0.02 {
                last = done / total;
                ctx.emit("update-progress", last);
            }
        }
        Ok(path.to_string_lossy().into_owned())
    })()
}

/// A folder in the in-app folder browser (phones have no usable system folder picker).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    /// Music files directly inside (not in subfolders).
    pub songs: usize,
    pub has_folders: bool,
}

/// An SD card or USB drive, as Android lists it.
#[derive(serde::Deserialize)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct Volume {
    pub path: String,
    pub name: String,
}

/// The subfolders of `path`, or with no path the places to start from: internal storage and any
/// SD card or USB drive (on Android, which lists them in `volumes`), or the user's home elsewhere.
pub fn list_dirs(_ctx: &Ctx, path: Option<String>, volumes: Option<Vec<Volume>>) -> Result<Vec<DirEntry>, String> {
    const AUDIO: [&str; 10] = ["flac", "alac", "wav", "aif", "aiff", "mp3", "m4a", "aac", "ogg", "opus"];
    let is_audio = |p: &Path| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| AUDIO.contains(&e.to_ascii_lowercase().as_str()))
    };
    let entry = |dir: PathBuf, name: String| {
        let mut songs = 0;
        let mut has_folders = false;
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    has_folders = true;
                } else if is_audio(&p) {
                    songs += 1;
                }
            }
        }
        DirEntry { name, path: dir.to_string_lossy().into_owned(), songs, has_folders }
    };
    let Some(path) = path else {
        let mut roots = Vec::new();
        #[cfg(target_os = "android")]
        {
            roots.push(entry(PathBuf::from("/storage/emulated/0"), "Phone storage".into()));
            for v in volumes.unwrap_or_default() {
                if !roots.iter().any(|r| r.path == v.path) {
                    roots.push(entry(PathBuf::from(&v.path), v.name));
                }
            }
            // SD cards and USB drives are /storage/XXXX-XXXX, though newer Android versions don't
            // let apps list /storage (hence the volumes from Android itself).
            if let Ok(rd) = std::fs::read_dir("/storage") {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let known = roots.iter().any(|r| Path::new(&r.path) == e.path());
                    if name != "emulated" && name != "self" && !known && e.path().is_dir() {
                        roots.push(entry(e.path(), format!("SD card ({name})")));
                    }
                }
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = volumes;
        #[cfg(not(target_os = "android"))]
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            roots.push(entry(PathBuf::from(home), "Home".into()));
        }
        return Ok(roots);
    };
    let rd = std::fs::read_dir(&path).map_err(|e| format!("Can't open {path}: {e}"))?;
    let mut dirs: Vec<DirEntry> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // Hidden and app-private folders are never music folders.
            (!name.starts_with('.') && name != "Android").then(|| entry(e.path(), name))
        })
        .collect();
    dirs.sort_by_key(|d| d.name.to_lowercase());
    Ok(dirs)
}

pub fn remove_folder(ctx: &Ctx, path: String) -> Vec<String> {
    let state = &ctx.state;
    state.settings.lock().folders.retain(|f| *f != path);
    state.save_settings();
    start_scan(ctx.clone());
    crate::jobs::watch_folders(ctx.clone());
    state.settings.lock().folders.clone()
}

pub fn rescan(ctx: &Ctx) {
    // Folders that couldn't be watched before (e.g. no permission yet on a phone) are retried too.
    crate::jobs::watch_folders(ctx.clone());
    start_scan(ctx.clone());
}

/// Forgets Cadence's loudness measurements and measures everything again.
pub fn reanalyze(ctx: &Ctx) {
    let state = &ctx.state;
    {
        let mut lib = state.library.lock();
        for t in lib.snapshot.tracks.iter_mut().filter(|t| t.gain_measured) {
            t.gain = Default::default();
            t.gain_measured = false;
        }
    }
    start_analysis(ctx.clone());
}
