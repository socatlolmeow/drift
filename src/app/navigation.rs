use super::App;
use crate::command::Amount;
use crate::model::RepeatMode;

impl App {
    pub(super) fn next(&mut self) {
        if self.queue.is_empty() && self.result_cursor.is_none() {
            return self.error("Queue is empty");
        }
        self.advance(false);
    }

    pub(super) fn prev(&mut self) {
        if let Some(cursor) = self.result_cursor.filter(|_| self.on_radio) {
            if self.position > 3.0 {
                return self.seek(Amount::Abs(0.0));
            }
            if cursor > 0 {
                self.play_radio(cursor - 1);
            } else {
                self.seek(Amount::Abs(0.0));
            }
            return;
        }
        let Some(c) = self.current else {
            return self.error("Nothing is playing");
        };
        if self.position > 3.0 {
            return self.seek(Amount::Abs(0.0));
        }
        if c > 0 {
            self.play_index(c - 1);
        } else if self.repeat == RepeatMode::All && !self.queue.is_empty() {
            self.play_index(self.queue.len() - 1);
        } else {
            self.seek(Amount::Abs(0.0));
        }
    }

    pub(super) fn rand_below(&mut self, n: usize) -> usize {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }

    pub(super) fn advance(&mut self, auto: bool) {
        if auto && self.repeat == RepeatMode::One {
            if self.on_radio {
                if let Some(c) = self.result_cursor {
                    return self.play_radio(c);
                }
            } else if let Some(c) = self.current {
                return self.play_index(c);
            }
        }

        let len = self.queue.len();
        let wrap = self.repeat == RepeatMode::All && !(self.on_radio || self.resume_radio);
        let next = if len == 0 {
            None
        } else if self.shuffle {
            let mut pool: Vec<usize> = (0..len).filter(|i| !self.played.contains(i)).collect();
            if pool.is_empty() && wrap {
                self.played.clear();
                pool = (0..len).filter(|i| Some(*i) != self.current).collect();
                if pool.is_empty() {
                    pool = vec![0];
                }
            }
            if pool.is_empty() {
                None
            } else {
                let k = self.rand_below(pool.len());
                Some(pool[k])
            }
        } else {
            match self.current {
                Some(c) if c + 1 < len => Some(c + 1),
                Some(_) if wrap => Some(0),
                Some(_) => None,
                None => Some(0),
            }
        };
        match next {
            Some(i) => self.play_index(i),
            None => self.advance_radio(auto),
        }
    }

    pub(super) fn advance_radio(&mut self, auto: bool) {
        let cursor = self
            .result_cursor
            .filter(|_| self.on_radio || self.resume_radio || self.autoplay);
        match cursor.and_then(|c| self.next_in_radio(c)) {
            Some(i) => self.play_radio(i),
            None if auto => {
                self.stop_playback();
                self.info("Finished playing");
            }
            None => self.info("End of the list"),
        }
    }

    pub(super) fn next_in_radio(&mut self, cursor: usize) -> Option<usize> {
        let len = self.radio.len();
        if !self.shuffle {
            return match cursor + 1 {
                n if n < len => Some(n),
                _ if self.repeat == RepeatMode::All && len > 0 => Some(0),
                _ => None,
            };
        }
        let mut pool: Vec<usize> = (0..len)
            .filter(|i| !self.radio_played.contains(i))
            .collect();
        if pool.is_empty() && self.repeat == RepeatMode::All {
            self.radio_played.clear();
            pool = (0..len).filter(|&i| i != cursor).collect();
            if pool.is_empty() {
                pool = vec![cursor];
            }
        }
        if pool.is_empty() {
            return None;
        }
        let k = self.rand_below(pool.len());
        Some(pool[k])
    }

    pub(super) fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.played.clear();
        if let Some(c) = self.current {
            self.played.insert(c);
        }
        self.radio_played.clear();
        if let Some(c) = self.result_cursor {
            self.radio_played.insert(c);
        }
        self.info(format!(
            "Shuffle: {}",
            if self.shuffle { "on" } else { "off" }
        ));
    }

    pub(super) fn cycle_repeat(&mut self) {
        self.repeat = self.repeat.cycle();
        self.info(format!("Repeat: {}", self.repeat.label()));
    }
}
