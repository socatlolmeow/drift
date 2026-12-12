use std::time::Instant;

use anyhow::Result;

use super::{App, Level, Mode, PlayState, Status};
use crate::hooks::{Context, Event};
use crate::model::Track;
use crate::session::Session;

impl App {
    pub(super) fn hook_context(&self, track: Option<&Track>) -> Context {
        Context::default()
            .track(track)
            .var("position", (self.position.max(0.0) as u64).to_string())
            .var("volume", self.volume.to_string())
    }

    pub(super) fn fire_hook(&self, event: Event) {
        self.hooks.fire(event, self.hook_context(self.now_track()));
    }

    pub(super) fn sync_hooks(&mut self) {
        let previous = std::mem::replace(&mut self.hooked_state, self.play_state);
        let event = match (previous, self.play_state) {
            (PlayState::Playing, PlayState::Paused) => Event::Pause,
            (PlayState::Paused, PlayState::Playing) => Event::Resume,
            (PlayState::Playing | PlayState::Paused | PlayState::Loading, PlayState::Stopped) => {
                Event::Stop
            }
            _ => return,
        };
        self.fire_hook(event);
    }

    pub fn shutdown(&mut self) {
        self.hooks
            .fire_and_wait(Event::Quit, self.hook_context(self.now_track()));
        if let Err(e) = self.save_session(true) {
            eprintln!("drift: could not save session: {e:#}");
        }
        self.player = None;
        self.mpris = None;
        self.discord = None;
        /* dropping it gives the worker a moment to send what is still queued */
        self.scrobbler = None;
    }

    pub(super) fn save_session(&mut self, force: bool) -> Result<()> {
        if !self.owns_session {
            return Ok(());
        }
        let session = Session {
            queue: self.queue.clone(),
            current: self.current,
            position: if self.on_radio { 0.0 } else { self.position },
        };
        let text = session.render()?;
        if !force && text == self.saved {
            return Ok(());
        }
        Session::write(&text)?;
        self.saved = text;
        Ok(())
    }

    pub fn info(&mut self, msg: impl Into<String>) {
        self.set_status(msg.into(), Level::Info);
    }

    pub fn error(&mut self, msg: impl Into<String>) {
        self.set_status(msg.into(), Level::Error);
    }

    pub(super) fn set_status(&mut self, text: String, level: Level) {
        self.status = Some(Status {
            text,
            level,
            at: Instant::now(),
        });
    }

    pub fn visible_status(&self) -> Option<&Status> {
        self.status
            .as_ref()
            .filter(|s| s.at.elapsed().as_secs() < if s.level == Level::Error { 12 } else { 6 })
    }

    pub fn on_tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        self.load_more();
        self.sync_lyrics();
        self.sync_cover();
        self.sync_mpris();
        self.sync_discord();
        self.sync_scrobbler();
        self.sync_hooks();
        self.check_sleep();
        /* open the picker once nothing else is being typed, so keys aren't hijacked */
        if self.mode == Mode::Normal && !self.picks.is_empty() {
            self.mode = Mode::CollectionPick;
        }
        if self.tick.is_multiple_of(50) {
            match self.save_session(false) {
                Ok(()) => self.save_failed = false,
                Err(e) if !self.save_failed => {
                    self.save_failed = true;
                    self.error(format!("Could not save session: {e:#}"));
                }
                Err(_) => {}
            }
        }
    }
}
