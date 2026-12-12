use super::{App, PlayState};
use crate::command::Amount;
use crate::mpris::Cmd;

impl App {
    pub(super) fn on_media(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Play => match self.play_state {
                PlayState::Stopped => self.play_default(),
                _ => self.set_pause(false),
            },
            Cmd::Pause => {
                if self.play_state != PlayState::Stopped {
                    self.set_pause(true);
                }
            }
            Cmd::Toggle => self.toggle_pause(),
            Cmd::Stop => self.stop_playback(),
            Cmd::Next => self.next(),
            Cmd::Prev => self.prev(),
            Cmd::SeekBy(d) => self.seek(Amount::Delta(d)),
            Cmd::SeekTo(p) => self.seek(Amount::Abs(p)),
            Cmd::Quit => self.should_quit = true,
        }
    }

    pub(super) fn sync_mpris(&mut self) {
        if let Some(mut m) = self.mpris.take() {
            m.update(self.now_track(), self.play_state, self.position);
            self.mpris = Some(m);
        }
    }

    pub(super) fn sync_discord(&mut self) {
        if let Some(mut d) = self.discord.take() {
            d.update(self.now_track(), self.play_state, self.position);
            self.discord = Some(d);
        }
    }

    pub(super) fn sync_scrobbler(&mut self) {
        if let Some(s) = self.scrobbler.as_mut() {
            s.tick(self.play_state, self.position, self.duration);
        }
    }
}
