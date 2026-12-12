use super::{App, PlayState, View};
use crate::command::Amount;
use crate::model::Track;

impl App {
    pub(super) fn play_index(&mut self, i: usize) {
        self.start_track(i, false);
    }

    pub(super) fn start_track(&mut self, i: usize, keep_resume: bool) {
        let Some(track) = self.queue.get(i).cloned() else {
            return;
        };
        if !keep_resume {
            self.resume = None;
        }
        self.on_radio = false;
        self.current = Some(i);
        self.played.insert(i);
        self.play_state = PlayState::Loading;
        self.position = match &self.resume {
            Some((id, pos)) if *id == track.id => *pos,
            _ => 0.0,
        };
        self.duration = track.duration.map_or(0.0, f64::from);
        self.info(format!("♪ {}", track.label()));
        self.load_track(&track.id, track.duration);
    }

    pub(super) fn play_default(&mut self) {
        match self.play_state {
            PlayState::Paused => return self.set_pause(false),
            PlayState::Playing | PlayState::Loading => {
                return self.info("Already playing (use :next, :pause, or :play N)");
            }
            PlayState::Stopped => {}
        }
        if self.queue.is_empty() {
            match self.view {
                View::Results if !self.results.is_empty() => {
                    let i = self.selected().min(self.results.len() - 1);
                    self.play_result(i);
                }
                View::Playlists if !self.store.playlists.is_empty() => {
                    let i = self.selected();
                    self.activate_at(View::Playlists, i);
                }
                View::RecentlyPlayed | View::MostPlayed if self.len_of(self.view) > 0 => {
                    self.activate_at(self.view, self.selected());
                }
                _ => self.error("Nothing to play — search first with :search \"query\""),
            }
            return;
        }
        let i = if self.view == View::Queue {
            self.selected()
        } else {
            self.current.unwrap_or(0)
        };
        self.resume_radio = false;
        self.start_track(i.min(self.queue.len() - 1), true);
    }

    pub(super) fn activate(&mut self) {
        let (v, i) = (self.view, self.selected());
        self.activate_at(v, i);
    }

    pub(super) fn activate_at(&mut self, view: View, i: usize) {
        match view {
            View::Results => {
                if i < self.results.len() {
                    self.play_result(i);
                }
            }
            View::Queue => {
                if i < self.queue.len() {
                    self.resume_radio = false;
                    self.play_index(i);
                }
            }
            View::Playlists => {
                if self.in_playlist() {
                    if let Some(name) = self.open.clone() {
                        self.play_playlist_from(&name, i);
                    }
                } else if let Some(name) = self.playlist_name(i) {
                    self.play_playlist_from(&name, 0);
                }
            }
            View::RecentlyPlayed | View::MostPlayed => {
                let tracks = self.history_tracks(view == View::MostPlayed);
                if let Some(track) = tracks.get(i).cloned() {
                    self.play_history_track(track, view == View::MostPlayed);
                }
            }
        }
    }

    pub(super) fn play_history_track(&mut self, track: Track, most_played: bool) {
        self.radio = self.history_tracks(most_played);
        self.radio_played.clear();
        let index = self
            .radio
            .iter()
            .position(|candidate| candidate.id == track.id)
            .unwrap_or(0);
        self.play_radio(index);
    }

    pub(super) fn play_result(&mut self, i: usize) {
        if i >= self.results.len() {
            return;
        }
        self.radio = self.results.clone();
        self.radio_played.clear();
        self.play_radio(i);
    }

    pub(super) fn play_radio(&mut self, i: usize) {
        let Some(track) = self.radio.get(i).cloned() else {
            return;
        };
        if !self.on_radio && self.current.is_some() {
            /* leaving the queue for a list: what is queued now counts as done,
            only songs added from here on play after this one */
            self.current = self.queue.len().checked_sub(1);
            self.played = (0..self.queue.len()).collect();
        }
        self.on_radio = true;
        self.resume_radio = true;
        self.result_cursor = Some(i);
        self.radio_played.insert(i);
        self.resume = None;
        self.play_state = PlayState::Loading;
        self.position = 0.0;
        self.duration = track.duration.map_or(0.0, f64::from);
        self.info(format!("♪ {}", track.label()));
        self.load_track(&track.id, track.duration);
    }

    pub(super) fn set_pause(&mut self, pause: bool) {
        match self.play_state {
            PlayState::Stopped => return self.error("Nothing is playing"),
            PlayState::Loading => return,
            _ => {}
        }
        match self.with_player(|p| p.set_pause(pause)) {
            Ok(()) => {
                self.play_state = if pause {
                    PlayState::Paused
                } else {
                    PlayState::Playing
                };
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    pub(super) fn toggle_pause(&mut self) {
        match self.play_state {
            PlayState::Playing => self.set_pause(true),
            PlayState::Paused => self.set_pause(false),
            PlayState::Loading => {}
            PlayState::Stopped => self.play_default(),
        }
    }

    pub(super) fn stop_playback(&mut self) {
        self.want = None;
        self.resume = None;
        self.sleep = None;
        if let Some(p) = self.player.as_mut() {
            let _ = p.stop();
        }
        self.play_state = PlayState::Stopped;
        self.position = 0.0;
    }

    pub(super) fn seek(&mut self, amount: Amount) {
        if !matches!(self.play_state, PlayState::Playing | PlayState::Paused) {
            return self.error("Nothing is playing");
        }
        let position = match amount {
            Amount::Delta(d) => (self.position + d).max(0.0),
            Amount::Abs(a) => a,
        };
        let value = match amount {
            Amount::Delta(d) => d,
            Amount::Abs(a) => a,
        };
        if !value.is_finite() || !position.is_finite() || position < 0.0 {
            return self.error("Seek position is out of range");
        }
        let r = match amount {
            Amount::Delta(d) => self.with_player(|p| p.seek_relative(d)),
            Amount::Abs(a) => self.with_player(|p| p.seek_absolute(a)),
        };
        match r {
            Ok(()) => {
                self.position = position;
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    pub(super) fn set_volume(&mut self, amount: Amount) {
        let v = match amount {
            Amount::Abs(a) => a,
            Amount::Delta(d) => self.volume as f64 + d,
        }
        .round()
        .clamp(0.0, 100.0) as u8;
        self.volume = v;
        if let Some(p) = self.player.as_mut() {
            if let Err(e) = p.set_volume(v) {
                return self.error(format!("{e:#}"));
            }
        }
        self.info(format!("Volume: {v}%"));
    }

    pub(super) fn set_speed(&mut self, amount: Amount) {
        let v = match amount {
            Amount::Abs(a) => a,
            Amount::Delta(d) => self.speed + d,
        };
        if !v.is_finite() {
            return self.error("Speed is out of range");
        }
        let v = ((v.clamp(0.25, 4.0)) * 100.0).round() / 100.0;
        self.speed = v;
        if let Some(p) = self.player.as_mut() {
            if let Err(e) = p.set_speed(v) {
                return self.error(format!("{e:#}"));
            }
        }
        self.info(format!("Speed: {v}x"));
    }
}
