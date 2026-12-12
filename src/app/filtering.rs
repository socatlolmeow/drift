use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{is_ctrl, matching_rows, App, Mode, View};
use crate::filter::Query;

impl App {
    pub fn filterable(&self) -> bool {
        matches!(self.view, View::Queue | View::Playlists)
    }

    pub(super) fn filter_query(&self) -> Option<Query> {
        self.filterable()
            .then(|| Query::parse(&self.filter_buf))
            .flatten()
    }

    pub fn filter_active(&self) -> bool {
        self.filter_query().is_some()
    }

    pub(super) fn no_rows_shown(&self) -> bool {
        self.filter_active() && self.visible_rows().is_empty()
    }

    pub fn visible_rows(&self) -> Vec<usize> {
        let Some(query) = self.filter_query() else {
            return (0..self.cur_len()).collect();
        };
        match self.view {
            View::Playlists if self.in_playlist() => {
                matching_rows(self.open_tracks(), |track| query.matches_track(track))
            }
            View::Playlists => matching_rows(&self.store.names(), |name| query.matches_text(name)),
            _ => matching_rows(&self.queue, |track| query.matches_track(track)),
        }
    }

    pub(super) fn refilter(&mut self) {
        *self.list_state().offset_mut() = 0;
        self.set_selected(0);
    }

    pub(super) fn clear_filter(&mut self) {
        if self.filter_buf.is_empty() {
            return;
        }
        let keep = self.selected();
        self.filter_buf.clear();
        *self.list_state().offset_mut() = 0;
        self.set_selected(keep);
    }

    pub(super) fn key_filter(&mut self, key: KeyEvent) {
        let ctrl = is_ctrl(&key);
        match key.code {
            KeyCode::Esc => {
                self.clear_filter();
                self.mode = Mode::Normal;
            }
            KeyCode::Enter => {
                if !self.filter_active() {
                    self.filter_buf.clear();
                }
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                if self.filter_buf.pop().is_none() {
                    self.mode = Mode::Normal;
                } else {
                    self.refilter();
                }
            }
            KeyCode::Char('u') if ctrl => {
                self.filter_buf.clear();
                self.refilter();
            }
            KeyCode::Char('w') if ctrl => {
                let kept = self.filter_buf.trim_end().len();
                let cut = self.filter_buf[..kept].rfind(' ').map_or(0, |i| i + 1);
                self.filter_buf.truncate(cut);
                self.refilter();
            }
            KeyCode::Down => self.move_sel(1),
            KeyCode::Up => self.move_sel(-1),
            KeyCode::Char('n') if ctrl => self.move_sel(1),
            KeyCode::Char('p') if ctrl => self.move_sel(-1),
            KeyCode::Char(c) if !ctrl => {
                self.filter_buf.push(c);
                self.refilter();
            }
            _ => {}
        }
    }
}
