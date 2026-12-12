use ratatui::widgets::TableState;

use super::{App, View};
use crate::model::Track;

impl App {
    pub fn len_of(&self, v: View) -> usize {
        match v {
            View::Results => self.results.len(),
            View::Queue => self.queue.len(),
            View::Playlists => self.store.playlists.len(),
            View::RecentlyPlayed | View::MostPlayed => self.history_data.entries.len(),
        }
    }

    pub fn history_tracks(&self, most_played: bool) -> Vec<Track> {
        self.history_data
            .sorted(most_played)
            .into_iter()
            .map(|entry| entry.track.clone())
            .collect()
    }

    pub fn in_playlist(&self) -> bool {
        self.view == View::Playlists
            && self
                .open
                .as_ref()
                .is_some_and(|n| self.store.playlists.contains_key(n))
    }

    pub fn open_len(&self) -> usize {
        self.open
            .as_ref()
            .and_then(|n| self.store.playlists.get(n))
            .map_or(0, |t| t.len())
    }

    pub(super) fn cur_len(&self) -> usize {
        if self.in_playlist() {
            self.open_len()
        } else {
            self.len_of(self.view)
        }
    }

    pub fn selected(&self) -> usize {
        if self.in_playlist() {
            return self.pl_state.selected().unwrap_or(0);
        }
        self.states[self.view.idx()].selected().unwrap_or(0)
    }

    pub(super) fn list_state(&mut self) -> &mut TableState {
        if self.in_playlist() {
            &mut self.pl_state
        } else {
            &mut self.states[self.view.idx()]
        }
    }

    pub(super) fn set_selected(&mut self, i: usize) {
        let rows = self.visible_rows();
        let row = rows
            .iter()
            .copied()
            .find(|&row| row >= i)
            .or_else(|| rows.last().copied());
        self.list_state().select(row);
    }

    pub(super) fn select_position(&mut self, position: usize) {
        let rows = self.visible_rows();
        let last = rows.len().saturating_sub(1);
        let row = rows.get(position.min(last)).copied();
        self.list_state().select(row);
    }

    pub(super) fn move_sel(&mut self, delta: isize) {
        let rows = self.visible_rows();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let at = rows.partition_point(|&row| row < self.selected());
        let to = at.saturating_add_signed(delta).min(last);
        self.list_state().select(Some(rows[to]));
    }

    pub(super) fn open_tracks(&self) -> &[Track] {
        self.open
            .as_ref()
            .and_then(|name| self.store.playlists.get(name))
            .map_or(&[][..], Vec::as_slice)
    }

    pub fn playlist_name(&self, i: usize) -> Option<String> {
        self.store.names().get(i).map(|name| name.to_string())
    }

    pub fn now_track(&self) -> Option<&Track> {
        if self.on_radio {
            return self.result_cursor.and_then(|i| self.radio.get(i));
        }
        self.current.and_then(|i| self.queue.get(i))
    }

    /// The song under the cursor (no fallback to the playing song).
    pub(super) fn selected_track(&self) -> Option<Track> {
        let sel = self.selected();
        match self.view {
            View::Results => self.results.get(sel).cloned(),
            View::Queue => self.queue.get(sel).cloned(),
            View::Playlists if self.in_playlist() => self
                .open
                .as_ref()
                .and_then(|n| self.store.playlists.get(n))
                .and_then(|t| t.get(sel))
                .cloned(),
            View::Playlists => None,
            View::RecentlyPlayed => self.history_tracks(false).get(sel).cloned(),
            View::MostPlayed => self.history_tracks(true).get(sel).cloned(),
        }
    }

    /// The highlighted song, or the playing one when nothing is highlighted.
    pub(super) fn target_track(&self) -> Option<Track> {
        let sel = self.selected();
        let history_tracks = (self.view == View::RecentlyPlayed || self.view == View::MostPlayed)
            .then(|| self.history_tracks(self.view == View::MostPlayed));
        let highlighted = match self.view {
            View::Results => self.results.get(sel),
            View::Queue => self.queue.get(sel),
            View::Playlists if self.in_playlist() => self
                .open
                .as_ref()
                .and_then(|n| self.store.playlists.get(n))
                .and_then(|t| t.get(sel)),
            View::Playlists => None,
            View::RecentlyPlayed | View::MostPlayed => {
                history_tracks.as_deref().and_then(|t| t.get(sel))
            }
        };
        highlighted.or_else(|| self.now_track()).cloned()
    }
}
