use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{is_ctrl, App, AppEvent, LyricsState, Mode, PlayState};
use crate::command::{Amount, DownloadTarget};
use crate::{cover, lyrics};

impl App {
    pub(super) fn open_help(&mut self) {
        self.help_scroll = 0;
        self.help_page = 0;
        self.mode = Mode::Help;
    }

    pub(super) fn key_info(&mut self, _key: KeyEvent) {
        self.mode = Mode::Normal;
        self.info_track = None;
    }

    pub(super) fn open_lyrics(&mut self) {
        self.mode = Mode::Lyrics;
    }

    pub(super) fn key_lyrics(&mut self, key: KeyEvent) {
        let scroll = self.lyrics_scroll;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'L') => self.mode = Mode::Normal,
            KeyCode::Char('F') => {
                self.mode = match self.mode {
                    Mode::Lyrics => Mode::LyricsArtwork,
                    Mode::LyricsArtwork => Mode::LyricsStage,
                    Mode::LyricsStage => Mode::LyricsCard,
                    _ => Mode::Normal,
                };
            }
            KeyCode::Char('D') => self.download(DownloadTarget::Current),
            KeyCode::Char('f') => {
                let track = self.now_track().cloned();
                self.set_like(track, None);
            }
            KeyCode::Char('j') | KeyCode::Down => self.lyrics_scroll = scroll.saturating_add(1),
            KeyCode::Char('k') | KeyCode::Up => self.lyrics_scroll = scroll.saturating_sub(1),
            KeyCode::Char(' ') => self.toggle_pause(),
            KeyCode::Char('n') | KeyCode::Char('>') => self.next(),
            KeyCode::Char('N') | KeyCode::Char('<') => self.prev(),
            KeyCode::Char('s') => self.toggle_shuffle(),
            KeyCode::Char('r') => self.cycle_repeat(),
            KeyCode::Char('h') | KeyCode::Left => self.seek(Amount::Delta(-self.seek_step)),
            KeyCode::Char('l') | KeyCode::Right => self.seek(Amount::Delta(self.seek_step)),
            KeyCode::Char('+') | KeyCode::Char('=') => {
                self.set_volume(Amount::Delta(self.volume_step))
            }
            KeyCode::Char('-') | KeyCode::Char('_') => {
                self.set_volume(Amount::Delta(-self.volume_step))
            }
            _ => {}
        }
    }

    pub(super) fn sync_lyrics(&mut self) {
        if !self.lyrics_panel && !self.mode.is_lyrics() && !self.panel_layout() {
            return;
        }
        let Some(track) = self
            .now_track()
            .filter(|_| self.play_state != PlayState::Stopped)
            .cloned()
        else {
            return;
        };
        if self.lyrics_id.as_deref() == Some(track.id.as_str()) {
            return;
        }
        self.lyrics_id = Some(track.id.clone());
        self.lyrics = LyricsState::Loading;
        self.lyrics_scroll = 0;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = lyrics::fetch(&track);
            let _ = tx.send(AppEvent::Lyrics {
                id: track.id,
                result,
            });
        });
    }

    pub(super) fn sync_cover(&mut self) {
        if !(self.mode.shows_cover() || self.panel_layout())
            || self.play_state == PlayState::Stopped
        {
            return;
        }
        let Some(id) = self.now_track().map(|track| track.id.clone()) else {
            return;
        };
        if self.cover_id.as_ref() == Some(&id) {
            return;
        }
        self.cover_id = Some(id.clone());
        self.cover = None;
        self.cover_thumb = None;
        self.cover_loading = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let image = cover::fetch(&id);
            let _ = tx.send(AppEvent::Cover { id, image });
        });
    }

    pub(super) fn help_goto(&mut self, page: usize) {
        if page < crate::ui::help_page_count() {
            self.help_page = page;
            self.help_scroll = 0;
        }
    }

    pub(super) fn help_turn(&mut self, step: isize) {
        let count = crate::ui::help_page_count() as isize;
        self.help_goto((self.help_page as isize + step).rem_euclid(count) as usize);
    }

    pub(super) fn key_help(&mut self, key: KeyEvent) {
        let ctrl = is_ctrl(&key);
        let s = self.help_scroll;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') | KeyCode::Enter => {
                self.mode = Mode::Normal
            }
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => self.help_turn(1),
            KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => self.help_turn(-1),
            KeyCode::Char(c @ '1'..='9') => self.help_goto(c as usize - '1' as usize),
            KeyCode::Char('j') | KeyCode::Down => self.help_scroll = s.saturating_add(1),
            KeyCode::Char('k') | KeyCode::Up => self.help_scroll = s.saturating_sub(1),
            KeyCode::Char('d') if ctrl => self.help_scroll = s.saturating_add(10),
            KeyCode::Char('u') if ctrl => self.help_scroll = s.saturating_sub(10),
            KeyCode::PageDown | KeyCode::Char(' ') => self.help_scroll = s.saturating_add(10),
            KeyCode::PageUp => self.help_scroll = s.saturating_sub(10),
            KeyCode::Char('g') | KeyCode::Home => self.help_scroll = 0,
            KeyCode::Char('G') | KeyCode::End => self.help_scroll = usize::MAX,
            _ => {}
        }
    }
}
