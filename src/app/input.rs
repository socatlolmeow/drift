use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::{App, Mode, SearchKind, View};
use crate::command::{Amount, DownloadTarget};
use crate::keys::{Action, Key, Lookup};

impl App {
    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        match self.mode {
            Mode::Help => self.key_help(key),
            Mode::Command => self.key_command(key),
            Mode::Filter => self.key_filter(key),
            Mode::ArtistPick => self.key_artist_pick(key),
            Mode::CollectionPick => self.key_collection_pick(key),
            Mode::ConfirmDelete => self.key_confirm_delete(key),
            Mode::Menu => self.key_menu(key),
            Mode::Info => self.key_info(key),
            Mode::Lyrics | Mode::LyricsArtwork | Mode::LyricsStage | Mode::LyricsCard => {
                self.key_lyrics(key)
            }
            Mode::Normal => self.key_normal(key),
        }
    }

    pub(super) fn key_normal(&mut self, key: KeyEvent) {
        let key = Key::from(key);

        if self.pending.is_empty() {
            if let Some(d) = key.digit().filter(|&d| d != 0 || self.count.is_some()) {
                self.count = Some((self.count.unwrap_or(0) * 10 + d).min(9999));
                return;
            }
        }

        self.pending.push(key);
        match self.keymap.lookup(&self.pending) {
            Lookup::Pending => {}
            Lookup::Run(action) => {
                self.pending.clear();
                let n = self.count.take();
                self.run_action(action, n);
            }
            Lookup::Nothing => {
                self.pending.clear();
                self.count = None;
            }
        }
    }

    pub(super) fn run_action(&mut self, action: Action, n: Option<usize>) {
        let times = n.unwrap_or(1);

        if action == Action::Back && self.filter_active() {
            return self.clear_filter();
        }
        let opens_playlist =
            action == Action::SeekForward && self.view == View::Playlists && !self.in_playlist();
        if self.no_rows_shown() && (action.needs_row() || opens_playlist) {
            return;
        }

        if self.view == View::Playlists {
            match action {
                Action::SeekForward if opens_playlist => {
                    return self.open_selected_playlist();
                }
                Action::SeekBack | Action::Back if self.in_playlist() => {
                    return self.close_playlist();
                }
                _ => {}
            }
        }

        match action {
            Action::HalfPageDown => self.move_sel(10),
            Action::HalfPageUp => self.move_sel(-10),
            Action::PageDown => self.move_sel(20),
            Action::PageUp => self.move_sel(-20),
            Action::MoveDown => self.move_sel(times as isize),
            Action::MoveUp => self.move_sel(-(times as isize)),
            Action::GoTop => self.select_position(n.map_or(0, |n| n.saturating_sub(1))),
            Action::GoBottom => self.select_position(n.map_or(usize::MAX, |n| n.saturating_sub(1))),
            Action::Menu => self.open_menu(),
            Action::Delete => self.delete_selected(),

            Action::NextView => self.set_view(View::from_idx(self.view.idx() + 1)),
            Action::PrevView => self.set_view(View::from_idx(self.view.idx() + 4)),
            Action::ViewResults => self.set_view(View::Results),
            Action::ViewQueue => self.set_view(View::Queue),
            Action::ViewPlaylists => self.set_view(View::Playlists),
            Action::ViewRecent => self.set_view(View::RecentlyPlayed),
            Action::ViewMostPlayed => self.set_view(View::MostPlayed),
            Action::ToggleQueueSidebar => {
                self.queue_sidebar = !self.queue_sidebar;
                self.info(if self.queue_sidebar {
                    "Queue sidebar shown"
                } else {
                    "Queue sidebar hidden"
                });
            }

            Action::Activate => self.activate(),
            Action::Pause => self.toggle_pause(),
            Action::Next => self.next(),
            Action::Prev => self.prev(),
            Action::SeekBack => self.seek(Amount::Delta(-self.seek_step * times as f64)),
            Action::SeekForward => self.seek(Amount::Delta(self.seek_step * times as f64)),
            Action::VolumeUp => self.set_volume(Amount::Delta(self.volume_step * times as f64)),
            Action::VolumeDown => self.set_volume(Amount::Delta(-self.volume_step * times as f64)),

            Action::Add => self.add_selected(),
            Action::AddAll => self.add_all_results(),
            Action::PlayAll => self.play_all_results(),
            Action::MoveItemDown => self.move_item(1),
            Action::MoveItemUp => self.move_item(-1),
            Action::Shuffle => self.toggle_shuffle(),
            Action::Repeat => self.cycle_repeat(),

            Action::Search if self.filterable() => self.mode = Mode::Filter,
            Action::Search => {
                self.cmd_buf.clear();
                self.cmd_search = true;
                self.search_kind = SearchKind::Songs;
                self.enter_command_mode();
            }
            Action::Command => {
                self.cmd_buf.clear();
                self.cmd_search = false;
                self.enter_command_mode();
            }
            Action::LyricsPanel => self.lyrics_panel = !self.lyrics_panel,
            Action::ToggleLayout => self.set_layout(None),
            Action::Lyrics => self.open_lyrics(),
            Action::GoArtist => self.go_to_artist(),
            Action::GoSimilar => self.go_similar(),
            Action::GoAlbum => self.go_album(),
            Action::SaveAlbum => self.save_album(None),
            Action::Like => {
                let track = self.target_track();
                self.set_like(track, None);
            }
            Action::Download => self.download(DownloadTarget::Current),
            Action::DownloadSelected => self.download(DownloadTarget::Selected),
            Action::DownloadAll => self.download(DownloadTarget::All),
            Action::Help => self.open_help(),
            Action::Quit => self.should_quit = true,
            Action::Back => self.status = None,
        }
    }
}
