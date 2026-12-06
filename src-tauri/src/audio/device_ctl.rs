//! Output device selection, opening, watching, fallback recovery, and volume-safety handoff.
//!
//! Every output open/close routes through [`Worker::open_output`] -> `opened` and `close_output`.

use super::*;

impl Worker {
    /// Opens the output: exclusive at `rate` when that's enabled (falling back to shared mode),
    /// else shared, passing every open through `hold_to_limit` before the first sample.
    pub(super) fn open_output(&mut self, rate: Option<u32>) {
        let previous = self.close_output();
        if !self.opened_at.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            self.quick_failures = 0;
        }
        let auto_move = std::mem::take(&mut self.auto_move);
        let Ok(device) = self.device_to_open() else {
            self.dirty = true;
            return;
        };
        let before = self.volume;
        let key = self.key_for(device.as_ref(), previous.as_ref());
        let rec = self.recorded(key.as_deref());
        let moved = match &device {
            Some(d) => self.switched_to(d),
            None => false,
        };
        let direct = self.exclusive && !self.plain && rate.is_some();
        self.hold_to_limit(rec, direct, before);
        if moved && auto_move {
            self.hold_if_unsafe(rec.get(direct).is_some(), before, device.as_ref());
        }
        let opening = opened::Opening { key, rec, previous };
        #[cfg(test)]
        if self.null_output && self.fail_opens {
            let chosen = !self.stand_in && device.as_ref().is_some_and(|d| self.choice.as_ref().is_some_and(|c| c.id == d.id));
            self.open_failed(device, chosen, anyhow::anyhow!("the test device won't open"));
            self.dirty = true;
            return;
        }
        #[cfg(test)]
        if self.null_output {
            let (prod, _) = ringbuf::traits::Split::split(ringbuf::HeapRb::<f32>::new(1 << 16));
            let exclusive = direct && !self.direct_fails;
            let out = Output { backend: output::Backend::Null, prod, rate: rate.unwrap_or(44_100), channels: 2, device: format!("test exclusive={exclusive}"), bits: None };
            self.opened(out, exclusive, opening);
            self.opens += 1;
            return;
        }
        let mut id: Option<&str> = match &device {
            Some(d) if cfg!(windows) || (self.choice.is_some() && !self.stand_in) => Some(d.id.as_str()),
            _ => None,
        };
        const RAW_NOTE: &str = "can only be played on with Direct output (the sound server holds the card), so Cadence is playing on the system default.";
        if self.note.as_deref().is_some_and(|n| n.ends_with(RAW_NOTE)) {
            self.note = None;
        }
        if !direct && id.is_some_and(devices::raw_hardware) && devices::sound_server(&self.listed) {
            let name = device.as_ref().map(|d| devices::display_name(&d.name)).unwrap_or_default();
            log::warn!("{name} is a sound card's own entry, which the sound server holds: playing on the system default");
            self.note = Some(format!("“{name}” {RAW_NOTE}"));
            id = None;
        }
        let opened = self.open_platform_output(rate, id);
        let chosen = !self.stand_in && id.is_some() && device.as_ref().is_some_and(|d| self.choice.as_ref().is_some_and(|c| c.id == d.id));
        match opened {
            Ok(out) => {
                log::info!("output: {} @ {} Hz, {} ch, exclusive={}", out.device, out.rate, out.channels, out.exclusive());
                let real = out.exclusive();
                self.opened(out, real, opening);
                self.error = None;
            }
            Err(e) => self.open_failed(device, chosen, e),
        }
        self.dirty = true;
    }

    fn open_platform_output(&mut self, rate: Option<u32>, id: Option<&str>) -> Result<Output> {
        match (self.exclusive, rate) {
            _ if self.plain => output::open_shared(self.shared.clone(), id),
            #[cfg(windows)]
            (true, Some(rate)) => match exclusive::open(self.shared.clone(), self.device_rate(rate), id) {
                Ok(o) => {
                    self.note = None;
                    Ok(o)
                }
                Err(e) => {
                    log::warn!("exclusive mode failed: {e:#}");
                    self.note = Some(format!(
                        "Exclusive mode isn’t available right now ({e}), so Cadence is playing through the Windows mixer."
                    ));
                    output::open_shared(self.shared.clone(), id)
                }
            },
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            (true, Some(rate)) => match output::open_direct(self.shared.clone(), self.device_rate(rate), id) {
                Ok(o) => {
                    self.note = None;
                    Ok(o)
                }
                Err(e) => {
                    log::warn!("direct output failed: {e:#}");
                    self.note = Some(format!(
                        "Direct output isn’t available right now ({e}), so Cadence is playing through the system mixer."
                    ));
                    output::open_shared(self.shared.clone(), id)
                }
            },
            #[cfg(target_os = "android")]
            (true, Some(rate)) => match android_direct::open(self.shared.clone(), self.device_rate(rate)).or_else(|e| {
                log::info!("no bit-perfect USB from Android ({e:#}); trying Cadence's own driver");
                usb_dac::open(self.shared.clone(), self.device_rate(rate))
            }) {
                Ok(o) => {
                    self.note = None;
                    Ok(o)
                }
                Err(e) => {
                    log::warn!("direct output failed: {e:#}");
                    self.note = Some(format!(
                        "Direct output isn’t available right now ({e}), so Cadence is playing through Android’s mixer, at the song’s own rate."
                    ));
                    android_direct::open_native(self.shared.clone(), self.device_rate(rate))
                }
            },
            #[cfg(target_os = "android")]
            (false, Some(rate)) => android_direct::open_native(self.shared.clone(), rate),
            #[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "android")))]
            (true, Some(_)) => {
                self.note = Some("Direct output isn’t available here; Cadence is playing through the system mixer.".into());
                output::open_shared(self.shared.clone(), id)
            }
            _ => output::open_shared(self.shared.clone(), id),
        }
    }

    pub(super) fn open_failed(&mut self, device: Option<DeviceRef>, chosen: bool, e: anyhow::Error) {
        self.close_output();
        match device.filter(|_| chosen) {
            Some(d) => {
                log::warn!("{} couldn't be opened ({e:#}): waiting for it", d.name);
                self.listed_seen = None;
                let fallback = self.listed.default_name();
                self.wait_for(d, fallback);
            }
            None => {
                log::error!("no output device: {e:#}");
                self.error = Some(format!("No audio output: {e}"));
            }
        }
    }

    pub(super) fn user_dsp(&mut self, dsp: DspSettings) {
        if self.set_dsp(dsp) {
            self.restart_here(None);
        }
        self.book_dirty = true;
    }

    pub(super) fn for_this_device(&mut self, stamp: u64, what: &str) -> bool {
        let now = self.device_gen.load(Ordering::Acquire);
        if stamp == now {
            return true;
        }
        log::info!("a {what} change meant for the output before ({stamp}, now {now}) was left out");
        self.book_dirty = true;
        self.book_sync = true;
        false
    }

    pub(super) fn next_device_gen(&mut self) {
        self.device_gen.fetch_add(1, Ordering::AcqRel);
        self.dirty = true;
    }

    #[cfg(windows)]
    pub(super) fn keep_watching(&mut self) {
        if self.watcher.is_some() || !self.watch_next.is_some_and(|t| Instant::now() >= t) {
            return;
        }
        match devices::watch::start() {
            Some(w) => {
                if self.watch_tries > 0 {
                    log::info!("hearing about output device changes now (after {} failed tries)", self.watch_tries);
                }
                self.events = Some(w.events.clone());
                self.watcher = Some(w);
                self.devices_seen = 0;
                self.listed_seen = None;
                self.watch_next = None;
                if self.watch_tries > 0 {
                    self.devices_seq += 1;
                    self.devices_changed(true);
                }
                self.watch_tries = 0;
            }
            None => {
                self.watch_tries += 1;
                self.watch_next = devices::watch_retry_delay(self.watch_tries).map(|d| {
                    log::warn!("the output device watcher didn't start (try {}); trying again in {d:?}", self.watch_tries);
                    Instant::now() + d
                });
                if self.watch_next.is_none() {
                    log::error!(
                        "the output device watcher couldn't be started after {} tries: until Cadence restarts it won't follow the system default, nor carry on by itself when the chosen device is back (the Sound page's device list and Play still find it)",
                        self.watch_tries
                    );
                }
            }
        }
    }

    pub(super) fn recover_output(&mut self) {
        let quick = self.opened_at.is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        self.quick_failures = if quick { self.quick_failures + 1 } else { 0 };
        #[cfg(target_os = "android")]
        if let Some(o) = self.out.as_ref().filter(|_| quick) {
            android_direct::interrupted(o);
        }
        if self.quick_failures >= 3 && !self.plain {
            log::warn!("the output keeps failing right after opening; using plain shared mode");
            self.plain = true;
            self.note = Some(format!(
                "Playback kept being interrupted, so Cadence is playing through the {} at its usual rate.",
                if cfg!(target_os = "android") { "Android mixer" } else { "system mixer" }
            ));
        }
        self.listed_seen = None;
        self.reopen(true);
    }

    pub(super) fn reopen(&mut self, settle: bool) {
        let playing = self.shared.playing.load(Ordering::Relaxed);
        self.close_output();
        if settle {
            std::thread::sleep(Duration::from_millis(300));
        }
        self.reopen_with(playing);
    }

    pub(super) fn reopen_with(&mut self, play: bool) {
        self.close_output();
        match self.play_index {
            Some(i) => self.start_at(i, self.position, play),
            None if !self.exclusive => self.open_output(None),
            None => {}
        }
        self.auto_move = false;
        self.hold = false;
    }

    pub(super) fn move_by_itself(&mut self, play: bool) {
        self.auto_move = play;
        self.reopen_with(play);
    }

    fn device_to_open(&mut self) -> Result<Option<DeviceRef>, ()> {
        if cfg!(target_os = "android") {
            return Ok(None);
        }
        let chosen = if self.stand_in { None } else { self.choice.clone() };
        let present = match self.present_devices() {
            Ok(p) => p,
            Err(e) => {
                log::warn!("can't list the output devices: {e:#}");
                if chosen.is_none() && !cfg!(windows) {
                    return Ok(None);
                }
                devices::Present::default()
            }
        };
        match devices::choose(chosen.as_ref(), &present) {
            devices::Target::Open(d) => {
                self.missing = None;
                Ok(Some(d))
            }
            devices::Target::Missing(d) => {
                self.wait_for(d, present.default_name());
                Err(())
            }
            devices::Target::Nothing => {
                self.error = Some("No audio output: no output device is connected".into());
                Err(())
            }
        }
    }

    fn present_devices(&mut self) -> Result<devices::Present> {
        let seen = self.events.as_ref().map(|e| e.changed.load(Ordering::Acquire));
        if seen.is_some() && seen == self.listed_seen {
            return Ok(self.listed.clone());
        }
        let present = (self.list_devices)()?;
        self.listed = present.clone();
        self.listed_seen = seen;
        Ok(present)
    }

    pub(super) fn wait_for(&mut self, device: DeviceRef, fallback: Option<String>) {
        let playing = self.shared.playing.load(Ordering::Relaxed);
        match &mut self.missing {
            Some(w) if w.device.id == device.id => {
                w.fallback = fallback;
                w.resume |= playing;
            }
            _ => {
                log::warn!("{} isn't connected: paused until it's back", device.name);
                self.missing = Some(devices::Waiting {
                    device,
                    fallback,
                    since: Instant::now(),
                    resume: playing,
                });
            }
        }
        self.dirty = true;
    }

    fn switched_to(&mut self, d: &DeviceRef) -> bool {
        if let Some(cur) = self.device.as_mut().filter(|c| c.id == d.id) {
            if !d.name.trim().is_empty() {
                cur.name = d.name.clone();
            }
            return false;
        }
        log::info!("output device: {}", d.name);
        let from = self.device.replace(d.clone());
        self.next_device_gen();
        let profile = match self.profiles.as_mut() {
            Some(b) => b.moved(from.as_ref(), d, &self.applied_dsp, self.volume),
            None => None,
        };
        if let Some((dsp, volume)) = profile {
            self.profile_seq += 1;
            self.set_volume(volume);
            self.take_dsp(dsp);
        }
        self.book_dirty = true;
        self.book_sync = true;
        true
    }

    pub(super) fn profiles_came(&mut self) {
        let Some(device) = self.device.clone() else { return };
        let (before, mode) = (self.volume, self.level_mode());
        let rec = self.recorded(Some(&device.id));
        let profile = self.profiles.as_mut().and_then(|b| b.moved(None, &device, &self.applied_dsp, self.volume));
        if let Some((dsp, volume)) = profile {
            self.profile_seq += 1;
            let v = self.held(volume, rec, mode, before);
            self.set_volume(v);
            self.remember_level();
            if self.set_dsp(dsp) {
                self.restart_here(None);
            }
            self.book_sync = true;
        }
        self.hold_to_limit(rec, mode, before);
        self.book_dirty = true;
    }

    pub(super) fn devices_changed(&mut self, default_changed: bool) {
        self.dirty = true;
        let following = self.choice.is_none() || self.stand_in;
        if self.missing.is_none() && !self.stand_in && !(default_changed && following) {
            return;
        }
        self.listed_seen = None;
        let Ok(present) = self.present_devices() else { return };
        if let Some(w) = self.missing.clone() {
            if present.has(&w.device.id) {
                let resume = w.resumes(Instant::now());
                log::info!("{} is back{}", w.device.name, if resume { "; playing on" } else { "" });
                self.missing = None;
                if resume {
                    self.reopen_with(true);
                    if let Some(m) = self.missing.as_mut().filter(|m| m.device.id == w.device.id) {
                        m.since = w.since;
                        m.resume = w.resume;
                    }
                }
            } else if let Some(m) = self.missing.as_mut() {
                m.fallback = present.default_name();
            }
            return;
        }
        if self.stand_in && self.choice.as_ref().is_some_and(|c| present.has(&c.id)) {
            log::info!("the chosen output device is back; playing there again");
            self.stand_in = false;
            let playing = self.shared.playing.load(Ordering::Relaxed);
            self.move_by_itself(playing);
            return;
        }
        let new = present.default.as_ref().map(|d| d.id.as_str());
        if default_changed && following && self.out.is_some() && new.is_some() && new != self.device.as_ref().map(|d| d.id.as_str()) {
            log::info!("the default output changed; playing there");
            let playing = self.shared.playing.load(Ordering::Relaxed);
            self.move_by_itself(playing);
        }
    }

    pub(super) fn set_volume(&mut self, v: f32) {
        if !v.is_finite() {
            log::warn!("ignored volume {v}");
            return;
        }
        self.volume = v.clamp(0.0, 1.0);
        self.shared.volume.store(self.volume.to_bits(), Ordering::Relaxed);
    }

    pub(super) fn needs_reopen(&self, rate: u32, gapless: bool) -> bool {
        if self.plain {
            return self.out.is_none();
        }
        !self.out.as_ref().is_some_and(|o| {
            let mode_fits = o.exclusive() == self.exclusive || (gapless && self.exclusive);
            let follows = o.exclusive() || cfg!(target_os = "android");
            let wanted = if self.exclusive { self.device_rate(rate) } else { rate };
            mode_fits && (!follows || o.rate == wanted)
        })
    }

    fn device_rate(&self, rate: u32) -> u32 {
        if self.exclusive_rate > 0 { self.exclusive_rate } else { rate }
    }

    pub(super) fn release_if_idle(&mut self) {
        if !self.open_now().is_some_and(|o| o.direct) {
            self.idle_since = None;
            return;
        }
        if self.shared.playing.load(Ordering::Relaxed) {
            self.idle_since = None;
        } else if self.idle_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(20) {
            log::info!("released the device while paused");
            self.close_output();
            self.idle_since = None;
            self.dirty = true;
        }
    }

    pub(super) fn has_room(&self) -> bool {
        self.out.as_ref().is_some_and(|o| o.prod.vacant_len() >= 4096 * o.channels)
    }

    pub(super) fn flush_output(&mut self) {
        self.shared.flush.store(true, Ordering::Release);
        let deadline = Instant::now() + Duration::from_millis(250);
        #[cfg(test)]
        if self.null_output {
            self.shared.flush.store(false, Ordering::Release);
        }
        while self.out.is_some()
            && self.shared.flush.load(Ordering::Acquire)
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.pending.clear();
        self.written = 0;
        self.boundaries.clear();
        self.shared.consumed.store(0, Ordering::Release);
    }
}
