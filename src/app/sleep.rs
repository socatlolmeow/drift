use std::time::{Duration, Instant};

use super::{App, PlayState, Sleep};
use crate::command::SleepArg;

impl App {
    pub(super) fn set_sleep(&mut self, arg: SleepArg) {
        match arg {
            SleepArg::Show => match self.sleep {
                Some(Sleep::AfterSong) => self.info("Playback will stop after this song"),
                Some(Sleep::At(_)) => {
                    let label = self.sleep_label().unwrap_or_default();
                    self.info(format!("Sleep timer: {label} left"));
                }
                None => self.info("No sleep timer set"),
            },
            SleepArg::Minutes(m) => {
                self.sleep = Some(Sleep::At(Instant::now() + Duration::from_secs(m * 60)));
                self.info(format!("Playback will stop in {m} min"));
            }
            SleepArg::AfterSong => {
                if self.play_state == PlayState::Stopped {
                    return self.error("Nothing is playing");
                }
                self.sleep = Some(Sleep::AfterSong);
                self.info("Playback will stop after this song");
            }
            SleepArg::Off => {
                let message = if self.sleep.take().is_some() {
                    "Sleep timer cancelled"
                } else {
                    "No sleep timer set"
                };
                self.info(message);
            }
        }
    }

    pub(super) fn check_sleep(&mut self) {
        let Some(Sleep::At(at)) = self.sleep else {
            return;
        };
        if Instant::now() < at {
            return;
        }
        let was_playing = self.play_state != PlayState::Stopped;
        self.stop_playback();
        if was_playing {
            self.info("Sleep timer: playback stopped");
        }
    }

    pub fn sleep_label(&self) -> Option<String> {
        match self.sleep? {
            Sleep::AfterSong => Some("song".into()),
            Sleep::At(at) => {
                let secs = at.saturating_duration_since(Instant::now()).as_secs();
                Some(format!("{}m", secs.div_ceil(60)))
            }
        }
    }
}
