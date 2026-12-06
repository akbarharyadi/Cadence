//! Worker command handling and queue / DSP state transitions.

use super::*;

impl Worker {
    pub(super) fn handle(&mut self, cmd: Cmd) {
        self.dirty = true;
        self.note_heard();
        match cmd {
            Cmd::Load { .. }
            | Cmd::LoadShuffled(_)
            | Cmd::PlayAlbums { .. }
            | Cmd::Extend { .. }
            | Cmd::AlbumsDone { .. }
            | Cmd::Restore { .. }
            | Cmd::UpdateGains(_)
            | Cmd::Replace(_) => self.handle_queue_cmd(cmd),
            Cmd::StopAt(_)
            | Cmd::SetShuffleMode(_)
            | Cmd::SetAutoplay(_)
            | Cmd::ClearAutoplay
            | Cmd::StopAfter(_)
            | Cmd::SetRepeat(_)
            | Cmd::SetShuffle(_) => self.handle_mode_cmd(cmd),
            Cmd::Play
            | Cmd::Pause
            | Cmd::Toggle
            | Cmd::Next
            | Cmd::Prev
            | Cmd::Seek(_)
            | Cmd::SeekBy(_)
            | Cmd::Jump(_) => self.handle_transport_cmd(cmd),
            Cmd::Enqueue { .. }
            | Cmd::Insert { .. }
            | Cmd::ClearUpNext
            | Cmd::Move { .. }
            | Cmd::Remove(_) => self.handle_edit_cmd(cmd),
            Cmd::SetVolume(_)
            | Cmd::SetVolumeFor { .. }
            | Cmd::SetDsp(_)
            | Cmd::SetDspFor { .. }
            | Cmd::SetDevice(_)
            | Cmd::UseDefaultForNow
            | Cmd::CheckDevices
            | Cmd::SetProfiles(_) => self.handle_device_cmd(cmd),
        }
    }

    fn handle_queue_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Load { mut items, mut index } => {
                self.new_queue();
                if self.shuffle && index < items.len() && items.len() > 1 {
                    let first = items.remove(index);
                    items.rotate_left(index);
                    self.set_unshuffled(items.iter().map(|q| q.id.clone()).collect());
                    shuffle_items(self.shuffle_mode, &mut items, Some(&first));
                    items.insert(0, first);
                    index = 0;
                }
                self.queue = items;
                if index < self.queue.len() {
                    self.start_at(index, 0.0, true);
                }
            }
            Cmd::LoadShuffled(mut items) => {
                self.new_queue();
                if items.is_empty() {
                    return;
                }
                if self.shuffle {
                    self.set_unshuffled(items.iter().map(|q| q.id.clone()).collect());
                }
                shuffle_items(self.shuffle_mode, &mut items, None);
                self.queue = items;
                self.start_at(0, 0.0, true);
            }
            Cmd::PlayAlbums { items, more } => {
                self.new_queue();
                if items.is_empty() {
                    return;
                }
                self.albums = more;
                self.queue = items;
                self.start_at(0, 0.0, true);
            }
            Cmd::Extend { items, auto, queue } => {
                if queue.is_none_or(|q| q == self.queue_gen) {
                    self.extend(items, auto);
                }
            }
            Cmd::AlbumsDone { queue } => {
                if queue == self.queue_gen && self.albums {
                    log::info!("album shuffle: every album has played");
                    self.albums = false;
                }
            }
            Cmd::Restore { items, index, position, unshuffled, autoplay_from } => {
                self.new_queue();
                self.queue = items;
                if self.shuffle {
                    self.set_unshuffled(unshuffled);
                }
                if let Some(from) = autoplay_from.filter(|&f| f > index) {
                    for q in self.queue.iter_mut().skip(from) {
                        q.auto = true;
                    }
                }
                if let Some(item) = self.queue.get(index) {
                    let at = position.clamp(0.0, (item.duration - 2.0).max(0.0));
                    self.start_at(index, at, false);
                }
            }
            Cmd::UpdateGains(gains) => {
                for (id, gain) in gains {
                    for q in self.queue.iter_mut().filter(|q| q.id == id) {
                        q.gain = gain;
                    }
                }
            }
            Cmd::Replace(pairs) => {
                for q in self.queue.iter_mut() {
                    if let Some((_, new)) = pairs.iter().find(|(old, _)| *old == q.id) {
                        *q = new.clone();
                    }
                }
                if !self.unshuffled.is_empty() {
                    let mut ids = (*self.unshuffled).clone();
                    for id in ids.iter_mut() {
                        if let Some((_, new)) = pairs.iter().find(|(old, _)| old == id) {
                            *id = new.id.clone();
                        }
                    }
                    self.set_unshuffled(ids);
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn handle_mode_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::StopAt(at) => {
                self.stop_mark = at.filter(|&i| i < self.queue.len() && self.play_index.is_some_and(|pi| i >= pi));
            }
            Cmd::SetShuffleMode(mode) => self.shuffle_mode = mode,
            Cmd::SetAutoplay(on) => {
                self.autoplay = on;
                if !on {
                    self.clear_autoplay();
                }
            }
            Cmd::ClearAutoplay => {
                self.clear_autoplay();
                self.autoplay_held = true;
            }
            Cmd::StopAfter(rule) => self.stop = rule,
            Cmd::SetRepeat(r) => {
                let before = self.play_index.map(|i| self.auto_next(i));
                self.repeat = r;
                if let Some(pi) = self.play_index
                    && before != Some(self.auto_next(pi))
                    && self.moved_on(pi)
                {
                    self.restart_here(None);
                }
            }
            Cmd::SetShuffle(on) => self.set_shuffle(on),
            _ => {}
        }
    }

    fn handle_transport_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Play => self.play(),
            Cmd::Pause => {
                self.shared.playing.store(false, Ordering::Relaxed);
                if let Some(w) = self.missing.as_mut() {
                    w.resume = false;
                }
            }
            Cmd::Toggle => {
                if self.shared.playing.load(Ordering::Relaxed) {
                    self.shared.playing.store(false, Ordering::Relaxed);
                } else if let Some(w) = self.missing.as_mut().filter(|w| w.resume) {
                    w.resume = false;
                } else {
                    self.play();
                }
            }
            Cmd::Next => {
                if let Some(i) = self.play_index {
                    match self.manual_next(i) {
                        Some(n) => self.start_at(n, 0.0, true),
                        None => self.start_at(i, 0.0, false),
                    }
                }
            }
            Cmd::Prev => {
                if let Some(i) = self.play_index {
                    let target = if self.position > 3.0 {
                        i
                    } else if i > 0 {
                        i - 1
                    } else if self.repeat == Repeat::All {
                        self.queue.len().saturating_sub(1)
                    } else {
                        i
                    };
                    self.start_at(target, 0.0, true);
                }
            }
            Cmd::Seek(secs) => self.restart_here(Some(secs)),
            Cmd::SeekBy(delta) => self.restart_here(Some((self.position + delta).max(0.0))),
            Cmd::Jump(i) if i < self.queue.len() => self.start_at(i, 0.0, true),
            _ => {}
        }
    }

    fn handle_edit_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Enqueue { items, next } => {
                if self.queue.is_empty() || self.play_index.is_none() {
                    self.new_queue();
                    self.queue = items;
                    self.start_at(0, 0.0, true);
                    return;
                }
                let at = if next {
                    self.play_index.unwrap() + 1
                } else {
                    self.auto_start().unwrap_or(self.queue.len())
                };
                self.insert_items(at, items);
            }
            Cmd::Insert { at, items } if self.play_index.is_some() => self.insert_items(at, items),
            Cmd::ClearUpNext => {
                if let Some(pi) = self.play_index
                    && self.queue.len() > pi + 1
                {
                    let prepared = self.next_is_prepared(pi);
                    self.queue.truncate(pi + 1);
                    self.set_unshuffled(Vec::new());
                    self.albums = false;
                    self.stop_mark = self.stop_mark.filter(|&m| m <= pi);
                    if prepared {
                        self.restart_here(None);
                    }
                }
            }
            Cmd::Move { from, to } => {
                let Some(pi) = self.play_index else { return };
                let n = self.queue.len();
                if from == to || from <= pi || to <= pi || from >= n || to >= n {
                    return;
                }
                let prepared = self.next_is_prepared(pi);
                let marked = self.stop_mark == Some(from);
                let item = self.queue.remove(from);
                self.shift_indices(from + 1, -1);
                self.queue.insert(to, item);
                self.shift_indices(to, 1);
                if marked {
                    self.stop_mark = Some(to);
                }
                let after = self.queue.get(to + 1).map_or(self.queue[to - 1].auto, |q| q.auto);
                self.queue[to].auto = after;
                if prepared && (from == pi + 1 || to == pi + 1) {
                    self.restart_here(None);
                }
            }
            Cmd::Remove(i) => {
                if i >= self.queue.len() || Some(i) == self.play_index {
                    return;
                }
                if self.stop_mark == Some(i) {
                    self.stop_mark = None;
                }
                self.queue.remove(i);
                let was_prepared = (self.decoding && self.dec_index == i)
                    || self.crossfade.as_ref().is_some_and(|x| x.index == i)
                    || self.switch_pending == Some(i)
                    || self.boundaries.iter().any(|b| b.index == i);
                self.shift_indices(i + 1, -1);
                if was_prepared {
                    self.restart_here(None);
                }
            }
            _ => {}
        }
    }

    fn handle_device_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::SetVolume(v) => self.user_volume(v),
            Cmd::SetVolumeFor { volume, device_gen } => {
                if self.for_this_device(device_gen, "volume") {
                    self.user_volume(volume);
                }
            }
            Cmd::SetDsp(dsp) => self.user_dsp(dsp),
            Cmd::SetDspFor { dsp, device_gen } => {
                if self.for_this_device(device_gen, "sound settings") {
                    self.user_dsp(dsp);
                } else {
                    self.profile_seq += 1;
                }
            }
            Cmd::SetDevice(choice) => {
                let same = choice.as_ref().map(|d| &d.id) == self.choice.as_ref().map(|d| &d.id);
                if same && !self.stand_in && self.missing.is_none() && self.out.is_some() {
                    return;
                }
                self.choice = choice;
                self.stand_in = false;
                let playing = self.shared.playing.load(Ordering::Relaxed) || self.missing.take().is_some_and(|w| w.resume);
                self.missing = None;
                self.reopen_with(playing);
            }
            Cmd::UseDefaultForNow => {
                if self.missing.take().is_some() {
                    log::info!("playing on the system default until the chosen device is back");
                    self.stand_in = true;
                    self.reopen_with(true);
                }
            }
            Cmd::CheckDevices => self.devices_changed(false),
            Cmd::SetProfiles(source) => {
                self.profiles = source;
                self.profiles_came();
            }
            _ => {}
        }
    }

    /// New sound settings. Returns whether the song must restart (only when the output mode
    /// changes); EQ, crossfeed, vocal cut, Sound Check and per-song tone update live.
    pub(super) fn set_dsp(&mut self, dsp: DspSettings) -> bool {
        let (restart, mode_changed) = self.take_dsp(dsp);
        if mode_changed {
            #[cfg(target_os = "android")]
            if !self.exclusive {
                usb_dac::give_back(true);
            }
            if self.play_index.is_none() && !self.exclusive {
                self.open_output(None);
            }
        }
        restart
    }

    /// Takes new sound settings (filters, Sound Check and tone change live); doesn't touch the
    /// output. Returns (the song must restart, the output mode changed).
    pub(super) fn take_dsp(&mut self, dsp: DspSettings) -> (bool, bool) {
        self.applied_dsp = dsp.clone();
        let leveling_changed = dsp.leveling != self.leveling || dsp.tone != self.tone_settings;
        self.tone_settings = dsp.tone;
        let mode_changed = dsp.exclusive != self.exclusive
            || (dsp.exclusive && dsp.exclusive_rate != self.exclusive_rate);
        self.exclusive = dsp.exclusive;
        self.exclusive_rate = dsp.exclusive_rate;
        if mode_changed {
            self.note = None;
            self.plain = false;
            self.quick_failures = 0;
            self.close_output();
            self.next_device_gen();
        }
        self.vocals.set_amount(dsp.vocal_cut);
        self.eq.set_settings(dsp.eq);
        self.crossfeed.set_settings(dsp.crossfeed);
        self.crossfade_settings = dsp.crossfade;
        self.leveling = dsp.leveling;
        if leveling_changed && !mode_changed {
            self.apply_live_leveling();
        }
        (mode_changed, mode_changed)
    }

    fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        self.dirty = true;
        self.albums = false;
        let Some(pi) = self.play_index else {
            self.set_unshuffled(Vec::new());
            return;
        };
        let marked = self.stop_mark.filter(|&m| m > pi).and_then(|m| self.queue.get(m)).map(|q| q.id.clone());
        let tail = self.queue.split_off(self.auto_start().unwrap_or(self.queue.len()));
        let mut rest = self.queue.split_off(pi + 1);
        if on {
            self.set_unshuffled(rest.iter().map(|q| q.id.clone()).collect());
            shuffle_items(self.shuffle_mode, &mut rest, self.queue.get(pi));
        } else {
            let ids: Vec<&str> = rest.iter().map(|q| q.id.as_str()).collect();
            let order = crate::shuffle::unshuffle_order(&ids, &self.unshuffled);
            crate::shuffle::apply(&mut rest, &order);
            self.set_unshuffled(Vec::new());
        }
        self.queue.append(&mut rest);
        self.queue.extend(tail);
        if let Some(id) = marked {
            self.stop_mark = self.queue.iter().skip(pi + 1).position(|q| q.id == id).map(|k| k + pi + 1);
        }
        if self.next_is_prepared(pi) {
            self.restart_here(None);
        }
    }

    fn new_queue(&mut self) {
        self.queue_gen += 1;
        self.set_unshuffled(Vec::new());
        self.stop_mark = None;
        self.albums = false;
        self.ran_dry = false;
        self.autoplay_held = false;
    }

    fn set_unshuffled(&mut self, ids: Vec<String>) {
        if ids.is_empty() && self.unshuffled.is_empty() {
            return;
        }
        self.unshuffled = Arc::new(ids);
        *self.memory.lock() = self.unshuffled.clone();
    }

    pub(super) fn auto_start(&self) -> Option<usize> {
        let pi = self.play_index?;
        let mut start = self.queue.len();
        while start > pi + 1 && self.queue[start - 1].auto {
            start -= 1;
        }
        (start < self.queue.len()).then_some(start)
    }

    fn clear_autoplay(&mut self) {
        let (Some(pi), Some(start)) = (self.play_index, self.auto_start()) else { return };
        let prepared = self.next_is_prepared(pi);
        self.queue.truncate(start);
        self.stop_mark = self.stop_mark.filter(|&m| m < start);
        if prepared && start == pi + 1 {
            self.restart_here(None);
        }
    }

    pub(super) fn wants_more(&self) -> Option<More> {
        let pi = self.play_index?;
        if !self.shared.playing.load(Ordering::Relaxed) || self.stop.is_some() || self.stop_mark.is_some() || self.repeat == Repeat::One {
            return None;
        }
        if self.albums {
            let album = &self.queue.get(pi)?.album_id;
            return self.queue.iter().skip(pi + 1).all(|q| &q.album_id == album).then_some(More::Albums);
        }
        (self.autoplay && !self.autoplay_held && self.repeat == Repeat::Off && self.queue.len() <= pi + 2).then_some(More::Similar)
    }

    fn extend(&mut self, items: Vec<QueueItem>, auto: bool) {
        if items.is_empty() || self.queue.is_empty() {
            return;
        }
        let at = self.queue.len();
        let before = self.play_index.map(|pi| self.auto_next(pi));
        let wrapped = self.play_index.is_some_and(|pi| self.boundaries.iter().skip(1).any(|b| b.index <= pi));
        self.queue.extend(items.into_iter().map(|mut q| {
            q.auto = auto;
            q
        }));
        let last = Some(at - 1);
        if self.finished && self.ran_dry && self.play_index == last {
            self.ran_dry = false;
            self.start_at(at, 0.0, true);
        } else if !self.finished && !wrapped && !self.decoding && self.switch_pending.is_none() && self.play_index.is_some() && self.dec_index + 1 == at && self.crossfade.is_none() {
            self.finish_track();
        } else if let Some(pi) = self.play_index
            && !self.finished
            && before != Some(self.auto_next(pi))
            && self.moved_on(pi)
        {
            self.restart_here(None);
        }
        if !auto && self.albums {
            self.trim_played_albums();
        }
    }

    pub(super) fn trim_played_albums(&mut self) {
        let Some(pi) = self.play_index else { return };
        let start_of = |q: &[QueueItem], mut i: usize| {
            while i > 0 && q[i - 1].album_id == q[i].album_id {
                i -= 1;
            }
            i
        };
        let playing = start_of(&self.queue, pi.min(self.queue.len().saturating_sub(1)));
        if playing == 0 {
            return;
        }
        let keep = start_of(&self.queue, playing - 1);
        let prepared_before = self.dec_index < keep
            || self.switch_pending.is_some_and(|i| i < keep)
            || self.crossfade.as_ref().is_some_and(|x| x.index < keep)
            || self.boundaries.iter().any(|b| b.index < keep);
        if keep == 0 || prepared_before {
            return;
        }
        log::info!("album shuffle: {keep} songs of albums already played leave the queue");
        self.queue.drain(..keep);
        self.shift_indices(keep, -(keep as isize));
    }

    fn next_is_prepared(&self, pi: usize) -> bool {
        self.dec_index != pi || self.boundaries.iter().any(|b| b.index != pi) || self.switch_pending.is_some()
    }

    fn moved_on(&self, pi: usize) -> bool {
        !self.decoding
            || self.dec_index != pi
            || self.boundaries.len() > 1
            || self.crossfade.is_some()
            || self.switch_pending.is_some()
    }

    fn insert_items(&mut self, at: usize, items: Vec<QueueItem>) {
        self.autoplay_held = false;
        let pi = self.play_index.unwrap_or(0);
        let at = at.clamp(pi + 1, self.queue.len());
        let n = items.len();
        let prepared = self.next_is_prepared(pi);
        self.queue.splice(at..at, items);
        self.shift_indices(at, n as isize);
        if prepared && at == pi + 1 {
            self.restart_here(None);
        }
    }

    pub(super) fn stop_here(&mut self, old: Option<usize>, new: usize) -> bool {
        if old.is_some() && self.stop_mark == old {
            self.stop_mark = None;
            return true;
        }
        let stop = self.sleep_rule_stops(old, new);
        if stop {
            self.stop = None;
        }
        stop
    }

    fn sleep_rule_stops(&mut self, old: Option<usize>, new: usize) -> bool {
        match self.stop.clone() {
            None => false,
            Some(StopAfter::Songs { left }) => {
                if left <= 1 {
                    true
                } else {
                    self.stop = Some(StopAfter::Songs { left: left - 1 });
                    false
                }
            }
            Some(StopAfter::Album) => {
                let album = |i: usize| self.queue.get(i).map(|q| q.album_id.as_str());
                old.and_then(album) != album(new)
            }
        }
    }
}
