use super::{App, Mode, PlayState, View};
use crate::model::Track;

impl App {
    pub(super) fn play_next(&mut self, t: Track) {
        let label = t.label();
        let len = self.queue.len();
        let at = self.current.map_or(0, |c| (c + 1).min(len));
        self.queue.insert(at, t);
        self.played = self
            .played
            .iter()
            .map(|&i| if i >= at { i + 1 } else { i })
            .collect();
        self.info(format!("Playing next: {label}"));
    }

    pub(super) fn enqueue(&mut self, t: Track) {
        let label = t.label();
        self.queue.push(t);
        self.info(format!("Queued: {label}"));
    }

    pub(super) fn add_selected(&mut self) {
        let i = self.selected();
        match self.view {
            View::Results => match self.results.get(i).cloned() {
                Some(t) => self.enqueue(t),
                None => self.error("No result selected"),
            },
            View::Playlists if self.in_playlist() => {
                let track = self
                    .open
                    .as_ref()
                    .and_then(|n| self.store.playlists.get(n))
                    .and_then(|l| l.get(i))
                    .cloned();
                match track {
                    Some(t) => self.enqueue(t),
                    None => self.error("No track selected"),
                }
            }
            View::Playlists => match self.playlist_name(i) {
                Some(n) => self.load_playlist(&n, false),
                None => self.error("No playlist selected"),
            },
            View::RecentlyPlayed | View::MostPlayed => match self.selected_track() {
                Some(t) => self.enqueue(t),
                None => self.error("No history entry selected"),
            },
            View::Queue => self.info("Already in the queue"),
        }
    }

    pub(super) fn add_all_results(&mut self) {
        if self.results.is_empty() {
            return self.error("No results to add");
        }
        let n = self.results.len();
        self.queue.extend(self.results.iter().cloned());
        self.info(format!("Queued {n} tracks"));
    }

    pub(super) fn play_all_results(&mut self) {
        if self.results.is_empty() {
            return self.error("No results to play");
        }
        let start = if self.view == View::Results {
            self.selected()
        } else {
            0
        };
        self.play_result(start.min(self.results.len() - 1));
    }

    pub(super) fn clear_queue(&mut self) {
        self.queue.clear();
        self.current = None;
        self.played.clear();
        if !self.on_radio {
            self.stop_playback();
        }
        self.states[View::Queue.idx()].select(None);
        self.info("Cleared queue");
    }

    pub(super) fn remove_from_queue(&mut self, i: usize) {
        if i >= self.queue.len() {
            return self.error("No such queue entry");
        }
        let removed = self.queue.remove(i);
        // Keep shuffle history attached to the same songs after indices shift.
        self.played = self
            .played
            .iter()
            .filter_map(|&index| match index.cmp(&i) {
                std::cmp::Ordering::Less => Some(index),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(index - 1),
            })
            .collect();
        let active = self.play_state != PlayState::Stopped;
        match self.current {
            Some(c) if c == i && self.on_radio => self.current = i.checked_sub(1),
            Some(c) if c == i => {
                if self.queue.is_empty() {
                    self.current = None;
                    self.stop_playback();
                } else if active {
                    self.play_index(i.min(self.queue.len() - 1));
                } else {
                    self.current = Some(i.min(self.queue.len() - 1));
                }
            }
            Some(c) if c > i => self.current = Some(c - 1),
            _ => {}
        }
        let sel = self.states[View::Queue.idx()].selected().unwrap_or(0);
        let len = self.queue.len();
        self.states[View::Queue.idx()].select(if len == 0 {
            None
        } else {
            Some(sel.min(len - 1))
        });
        self.info(format!("Removed: {}", removed.label()));
    }

    pub(super) fn move_queue_item(&mut self, dir: isize) {
        if self.view != View::Queue {
            return;
        }
        let i = self.selected();
        let j = i as isize + dir;
        if i >= self.queue.len() || j < 0 || j as usize >= self.queue.len() {
            return;
        }
        let j = j as usize;
        self.queue.swap(i, j);
        self.played = self
            .played
            .iter()
            .map(|&index| {
                if index == i {
                    j
                } else if index == j {
                    i
                } else {
                    index
                }
            })
            .collect();
        if self.current == Some(i) {
            self.current = Some(j);
        } else if self.current == Some(j) {
            self.current = Some(i);
        }
        self.set_selected(j);
    }

    pub(super) fn delete_selected(&mut self) {
        let i = self.selected();
        match self.view {
            View::Queue => self.remove_from_queue(i),
            View::Playlists if self.in_playlist() => self.remove_playlist_track(i),
            View::Playlists => {
                if let Some(name) = self.playlist_name(i) {
                    self.pending_delete = Some(name);
                    self.mode = Mode::ConfirmDelete;
                }
            }
            View::Results => {
                self.info("Results can't be deleted — they are replaced by the next search")
            }
            View::RecentlyPlayed | View::MostPlayed => {
                self.info("History entries are kept for play counts and cannot be deleted")
            }
        }
    }

    pub(super) fn move_item(&mut self, dir: isize) {
        if self.filter_active() {
            return self.info("Clear the filter before reordering");
        }
        if self.in_playlist() {
            return self.move_playlist_track(dir);
        }
        self.move_queue_item(dir);
    }
}
