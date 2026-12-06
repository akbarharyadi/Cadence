//! Playback position tracking, status emission (`player-status`), and device-profile syncing.

use super::*;

impl Worker {
    /// Tells the book what's in effect now (it writes it into the settings).
    pub(super) fn sync_book(&mut self) {
        self.book_dirty = false;
        let in_use = std::mem::take(&mut self.book_sync);
        // (A level only for the device open now, in the mode it really runs in: `opened`.)
        let device = self.device.clone();
        // (Nor a volume not recorded yet: `remember_level`.)
        let mode = self
            .open_now()
            .filter(|o| {
                !o.unrecorded
                    && o.key.is_some()
                    && o.key.as_deref() == device.as_ref().map(|d| d.id.as_str())
            })
            .map(|o| o.direct);
        if let Some(b) = self.profiles.as_mut() {
            b.applied(device.as_ref(), mode, &self.applied_dsp, self.volume, in_use);
        }
    }

    pub(super) fn update_position(&mut self) {
        let Some(out) = self.out.as_ref() else { return };
        let consumed = self.shared.consumed.load(Ordering::Acquire);
        if let Some(pos) = self.boundaries.iter().rposition(|b| b.start <= consumed) {
            let (index, offset, start) = {
                let b = &self.boundaries[pos];
                (b.index, b.offset, b.start)
            };
            let old = self.play_index;
            if self.play_index != Some(index) {
                self.play_index = Some(index);
                self.dirty = true;
            }
            self.position = offset + (consumed - start) as f64 / out.rate as f64;
            if pos > 0 {
                self.boundaries.drain(..pos);
                // Playback just crossed into the next song (same index when it repeats).
                if self.stop_here(old, index) {
                    self.shared.playing.store(false, Ordering::Relaxed);
                    self.start_at(index, 0.0, false);
                    return;
                }
                self.dirty = true;
            }
        }
        let ended = !self.decoding && self.pending.is_empty() && consumed >= self.written;
        if ended && self.shared.playing.load(Ordering::Relaxed) && self.play_index.is_some() {
            self.drained();
        }
    }

    /// Everything decoded has been played and nothing more was queued up for the device: switch
    /// the device's rate for the next song (exclusive mode), or stop at the end of the queue.
    pub(super) fn drained(&mut self) {
        if let Some(n) = self.switch_pending.take() {
            let play = !self.stop_here(self.play_index, n);
            if !play {
                self.shared.playing.store(false, Ordering::Relaxed);
            }
            self.start_at(n, 0.0, play);
            return;
        }
        self.ran_dry = self.wants_more().is_some();
        self.stop = None;
        self.stop_mark = None;
        self.shared.playing.store(false, Ordering::Relaxed);
        if let Some(i) = self.play_index {
            self.start_at(i, 0.0, false);
            self.finished = true;
        }
    }

    fn build_output_info(
        &self,
        current: Option<&Boundary>,
        clipping: bool,
    ) -> OutputInfo {
        let eq_on = !self.eq.settings().is_transparent();
        let resampling = current.is_some_and(|b| b.resampling);
        let leveling = current.and_then(|b| b.gain_db);
        let tone = current.and_then(|b| b.tone.clone());
        self.out
            .as_ref()
            .map(|o| {
                let remixing = current.is_some_and(|b| b.info.channels != o.channels);
                #[cfg(target_os = "android")]
                let device_volume_db = matches!(o.backend, output::Backend::Usb(_))
                    .then(usb_dac::volume_db)
                    .flatten();
                #[cfg(not(target_os = "android"))]
                let device_volume_db = None;
                let unaltered = !resampling
                    && !eq_on
                    && tone.is_none()
                    && !self.vocals.active()
                    && !self.crossfeed.enabled()
                    && !remixing
                    && leveling.is_none_or(|g| g == 0.0)
                    && self.volume >= 1.0
                    && f32::from_bits(self.shared.fade_gain.load(Ordering::Relaxed)) >= 1.0
                    && device_volume_db.is_none();
                OutputInfo {
                    device: o.device.clone(),
                    sample_rate: o.rate,
                    channels: o.channels,
                    mode: if o.exclusive() { "exclusive" } else { "shared" }.into(),
                    resampling,
                    eq: eq_on,
                    eq_headroom: self.eq.auto_headroom_db(),
                    crossfeed: self.crossfeed.enabled(),
                    leveling,
                    tone,
                    remixing,
                    unaltered,
                    bit_perfect: unaltered && o.exclusive(),
                    bits: o.bits,
                    device_volume_db,
                    note: self.note.clone(),
                    peak_db: if self.peak > 0.0 { 20.0 * self.peak.log10() } else { -120.0 },
                    clipping,
                }
            })
            .unwrap_or_default()
    }

    pub(super) fn emit(&mut self) {
        self.dirty = false;
        self.last_emit = Instant::now();
        self.peak = self.shared.take_peak();
        let underrun = self.shared.underrun.swap(0, Ordering::Relaxed);
        let clipped = self.shared.clipped.swap(0, Ordering::Relaxed);
        if underrun > 0 || clipped > 0 {
            log::warn!(
                "output glitch at song {:?} {:.2}s: {underrun} frames missing (buffer ran empty), {clipped} samples clipped, decoding={}",
                self.play_index,
                self.position,
                self.decoding
            );
        }
        if self.peak >= CLIP_THRESHOLD {
            self.last_clip = Some(Instant::now());
        }
        let clipping = self
            .last_clip
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        let current = self.boundaries.first();
        let duration = self
            .play_index
            .and_then(|i| self.queue.get(i))
            .map(|q| q.duration)
            .unwrap_or(0.0);
        let output = self.build_output_info(current, clipping);
        let status = Status {
            queue: self.queue.iter().map(|q| q.id.clone()).collect(),
            index: self.play_index,
            playing: self.shared.playing.load(Ordering::Relaxed),
            position: self
                .position
                .min(if duration > 0.0 { duration } else { f64::MAX }),
            duration,
            volume: self.volume,
            repeat: self.repeat,
            shuffle: self.shuffle,
            source: current.map(|b| b.info.clone()),
            output,
            error: self.error.clone().or_else(|| self.skipped.take()).or_else(|| self.notice.take()),
            stop_after: self.stop.clone(),
            stop_mark: self.stop_mark,
            autoplay_from: self.auto_start(),
            album_shuffle: self.albums,
            more: self.wants_more(),
            device: self.device.as_ref().map(|d| DeviceStatus {
                id: d.id.clone(),
                name: devices::display_name(&d.name),
                chosen: !self.stand_in && self.choice.as_ref().is_some_and(|c| c.id == d.id),
                profile: self.profile_seq,
            }),
            device_missing: self.missing.as_ref().map(|w| DeviceMissing {
                name: devices::display_name(&w.device.name),
                fallback: w.fallback.clone(),
                resume: w.resume,
            }),
            devices: self.devices_seq,
            device_gen: self.device_gen.load(Ordering::Acquire),
            queue_gen: self.queue_gen,
        };
        (self.on_status)(&status);
        *self.status.lock() = status;
    }
}
