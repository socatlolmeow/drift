use anyhow::Result;

use super::{App, AppEvent, PlayState, Sleep};
use crate::hooks::Event;
use crate::local;
use crate::model::Track;
use crate::player::{self, Player, PlayerEvent};

impl App {
    pub(super) fn ensure_player(&mut self) -> Result<&mut Player> {
        if let Some(p) = self.player.as_mut() {
            if !p.is_alive() {
                self.player = None;
            }
        }
        if self.player.is_none() {
            self.player_gen += 1;
            let generation = self.player_gen;
            let tx = self.tx.clone();
            let p = Player::spawn(self.volume, move |ev| {
                let _ = tx.send(AppEvent::Player(generation, ev));
            })?;
            self.player = Some(p);
            if self.speed != 1.0 {
                let speed = self.speed;
                if let Some(p) = self.player.as_mut() {
                    let _ = p.set_speed(speed);
                }
            }
        }
        Ok(self.player.as_mut().expect("player was just created"))
    }

    pub(super) fn with_player(&mut self, f: impl Fn(&mut Player) -> Result<()>) -> Result<()> {
        match self.ensure_player().and_then(&f) {
            Ok(()) => Ok(()),
            Err(_) => {
                self.player = None;
                self.ensure_player().and_then(f)
            }
        }
    }

    pub(super) fn on_player(&mut self, ev: PlayerEvent) {
        // While resolving the next track, mpv can still report events for
        // the previous one. Those must not update or advance the new track.
        if (self.want.is_some() || self.play_state == PlayState::Stopped)
            && matches!(
                &ev,
                PlayerEvent::Position(_)
                    | PlayerEvent::Duration(_)
                    | PlayerEvent::FileLoaded
                    | PlayerEvent::EndOfFile
                    | PlayerEvent::LoadError(_)
            )
        {
            return;
        }
        match ev {
            PlayerEvent::Position(Some(p)) => self.position = p,
            PlayerEvent::Position(None) => {}
            PlayerEvent::Duration(Some(d)) => self.duration = d,
            PlayerEvent::Duration(None) => {}
            PlayerEvent::Paused(p) => match (self.play_state, p) {
                (PlayState::Playing, true) => self.play_state = PlayState::Paused,
                (PlayState::Paused, false) => self.play_state = PlayState::Playing,
                _ => {}
            },
            PlayerEvent::Volume(v) => self.volume = v.round().clamp(0.0, 130.0) as u8,
            PlayerEvent::FileLoaded => {
                self.play_state = PlayState::Playing;
                self.fail_streak = 0;
                self.record_play();
                self.fire_hook(Event::SongStart);
                self.prefetch_next();
                if let Some((id, pos)) = self.resume.take() {
                    let ok = self.now_track().is_some_and(|t| {
                        t.id == id && t.duration.is_none_or(|d| pos < f64::from(d) - 1.0)
                    });
                    if ok && pos > 1.0 {
                        let _ = self.with_player(|p| p.seek_absolute(pos));
                        self.position = pos;
                    }
                }
            }
            PlayerEvent::EndOfFile => {
                if self.play_state != PlayState::Stopped {
                    self.fire_hook(Event::SongEnd);
                    if self.sleep == Some(Sleep::AfterSong) {
                        self.stop_playback();
                        self.info("Sleep timer: playback stopped");
                    } else {
                        self.advance(true);
                    }
                }
            }
            PlayerEvent::LoadError(msg) => {
                let name = self.now_track().map(Track::label).unwrap_or_default();
                self.fail_streak += 1;
                if self.fail_streak >= 3 {
                    self.stop_playback();
                    self.error(format!("Playback failed 3 times in a row: {msg}"));
                } else {
                    self.error(format!(
                        "Can't play \u{201c}{name}\u{201d} ({msg}) — skipping"
                    ));
                    self.advance(true);
                }
            }
            PlayerEvent::Died => {
                self.player = None;
                if self.play_state != PlayState::Stopped && self.want.is_none() {
                    self.play_state = PlayState::Stopped;
                    self.error("mpv exited unexpectedly; it will restart on next play");
                }
            }
        }
    }

    pub(super) fn record_play(&mut self) {
        let Some(track) = self.now_track().cloned() else {
            return;
        };
        self.history_data.record(&track);
        if let Err(e) = self.history_data.save() {
            self.error(format!("Could not save history: {e:#}"));
        }
        if let Some(s) = self.scrobbler.as_mut() {
            s.start(&track);
        }
    }

    pub(super) fn fetch_audio(&mut self, id: &str) {
        if self.fetching.as_deref() == Some(id) {
            return;
        }
        self.fetching = Some(id.to_string());
        let tx = self.tx.clone();
        let id = id.to_string();
        let audio = self.audio.clone();
        std::thread::spawn(move || {
            let result = player::fetch_audio(&id, &audio);
            let _ = tx.send(AppEvent::Audio { id, result });
        });
    }

    pub(super) fn load_track(&mut self, id: &str, duration: Option<u32>) {
        self.want = Some(id.to_string());
        /* boot mpv while the stream URL resolves */
        let _ = self.ensure_player();
        let on_disk = if self.local.prefer_local || local::is_local_id(id) {
            local::path_for(id)
        } else {
            None
        };
        match on_disk.or_else(|| player::cached_audio(id)) {
            Some(path) => self.on_audio(id.to_string(), Ok(path)),
            None if local::is_local_id(id) => self.on_audio(
                id.to_string(),
                Err("This file is gone from your music folder (try :scan)".into()),
            ),
            None if self.audio.should_download(duration) => self.fetch_audio(id),
            None => self.resolve_stream(id),
        }
    }

    /* Start playing from the network right away; no full download first. */

    pub(super) fn resolve_stream(&mut self, id: &str) {
        if self.resolving.as_deref() == Some(id) {
            return;
        }
        self.resolving = Some(id.to_string());
        let tx = self.tx.clone();
        let id = id.to_string();
        let audio = self.audio.clone();
        std::thread::spawn(move || {
            let result = player::resolve_stream(&id, &audio);
            let _ = tx.send(AppEvent::Stream { id, result });
        });
    }

    pub(super) fn on_stream(&mut self, id: String, result: Result<player::Stream, String>) {
        if self.resolving.as_deref() == Some(id.as_str()) {
            self.resolving = None;
        }
        if self.want.as_deref() != Some(id.as_str()) {
            return;
        }
        self.want = None;
        match result {
            Ok(stream) => {
                if let Err(e) =
                    self.with_player(|p| p.load_with_agent(&stream.url, stream.user_agent))
                {
                    self.play_state = PlayState::Stopped;
                    self.error(format!("Playback failed: {e:#}"));
                }
            }
            Err(msg) => self.on_player(PlayerEvent::LoadError(msg)),
        }
    }

    pub(super) fn on_audio(&mut self, id: String, result: Result<std::path::PathBuf, String>) {
        if self.fetching.as_deref() == Some(id.as_str()) {
            self.fetching = None;
        }
        if self.want.as_deref() != Some(id.as_str()) {
            return;
        }
        self.want = None;
        match result {
            Ok(path) => {
                let path = path.to_string_lossy().into_owned();
                if let Err(e) = self.with_player(|p| p.load(&path)) {
                    self.play_state = PlayState::Stopped;
                    self.error(format!("Playback failed: {e:#}"));
                }
            }
            Err(msg) => self.on_player(PlayerEvent::LoadError(msg)),
        }
    }

    pub(super) fn prefetch_next(&mut self) {
        if self.shuffle || self.on_radio || self.fetching.is_some() {
            return;
        }
        let Some(next) = self.current.and_then(|c| self.queue.get(c + 1)) else {
            return;
        };
        let id = next.id.clone();
        if local::is_local_id(&id) || (self.local.prefer_local && local::path_for(&id).is_some()) {
            return;
        }
        if !self.audio.should_download(next.duration) {
            let audio = self.audio.clone();
            std::thread::spawn(move || player::warm_stream(&id, &audio));
            return;
        }
        if player::cached_audio(&id).is_none() {
            self.fetch_audio(&id);
        }
    }
}
