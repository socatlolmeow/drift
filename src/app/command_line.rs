use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{is_ctrl, App, Mode, SearchKind, View};
use crate::command::{self, Command, COMMAND_NAMES};
use crate::ytmusic::Kind;

impl App {
    pub(super) fn enter_command_mode(&mut self) {
        self.mode = Mode::Command;
        self.hist_pos = None;
        self.cmd_cycle = None;
        self.cmd_sel = 0;
    }

    /// Commands matching what is typed so far (only while typing the command name).
    pub fn command_matches(&self) -> Vec<&'static str> {
        if self.cmd_search || self.cmd_buf.contains(' ') {
            return Vec::new();
        }
        let prefix = self.cmd_cycle.as_deref().unwrap_or(self.cmd_buf.as_str());
        COMMAND_NAMES
            .iter()
            .copied()
            .filter(|c| c.starts_with(prefix))
            .collect()
    }

    /// True while Tab / Shift-Tab is stepping through the suggestion list.
    pub fn cycling(&self) -> bool {
        self.cmd_cycle.is_some()
    }

    /// Most recent searches, newest first (shown in the `/` popup).
    pub fn recent_searches(&self, n: usize) -> Vec<&str> {
        self.history
            .iter()
            .rev()
            .filter_map(|h| {
                h.strip_prefix("search ")
                    .or_else(|| h.strip_prefix("album "))
                    .or_else(|| h.strip_prefix("playlist "))
            })
            .take(n)
            .collect()
    }

    pub(super) fn search_history_entry(line: &str) -> Option<(SearchKind, &str)> {
        if let Some(q) = line.strip_prefix("search ") {
            Some((SearchKind::Songs, q))
        } else if let Some(q) = line.strip_prefix("album ") {
            Some((SearchKind::Albums, q))
        } else {
            line.strip_prefix("playlist ")
                .map(|q| (SearchKind::Playlists, q))
        }
    }

    pub(super) fn cycle_search_kind(&mut self, delta: isize) {
        self.search_kind = self.search_kind.cycle(delta);
        self.hist_pos = None;
    }

    pub(super) fn key_command(&mut self, key: KeyEvent) {
        let ctrl = is_ctrl(&key);
        let cycling = matches!(key.code, KeyCode::Tab | KeyCode::BackTab)
            || (ctrl && matches!(key.code, KeyCode::Char('n') | KeyCode::Char('p')));
        if !cycling {
            self.cmd_cycle = None;
        }
        match key.code {
            KeyCode::Esc => {
                self.mode = Mode::Normal;
                self.cmd_buf.clear();
            }
            KeyCode::Enter => {
                let line = std::mem::take(&mut self.cmd_buf);
                self.mode = Mode::Normal;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    return;
                }
                let search_kind = self.search_kind;
                let full = if self.cmd_search {
                    match search_kind {
                        SearchKind::Songs => format!("search {trimmed}"),
                        SearchKind::Albums => format!("album {trimmed}"),
                        SearchKind::Playlists => format!("playlist {trimmed}"),
                    }
                } else {
                    trimmed.to_string()
                };
                if self.history.last() != Some(&full) {
                    self.history.push(full.clone());
                }
                if self.cmd_search {
                    match search_kind {
                        SearchKind::Songs => self.start_search(trimmed.to_string()),
                        SearchKind::Albums => {
                            self.start_collection_search(trimmed.to_string(), Kind::Album)
                        }
                        SearchKind::Playlists => {
                            self.start_collection_search(trimmed.to_string(), Kind::Playlist)
                        }
                    }
                } else {
                    self.run_command(&full);
                }
            }
            KeyCode::Backspace => {
                if self.cmd_buf.is_empty() {
                    self.mode = Mode::Normal;
                } else {
                    self.cmd_buf.pop();
                }
            }
            KeyCode::Char('u') if ctrl => self.cmd_buf.clear(),
            KeyCode::Char('w') if ctrl => {
                let trimmed = self.cmd_buf.trim_end().len();
                let cut = self.cmd_buf[..trimmed].rfind(' ').map_or(0, |i| i + 1);
                self.cmd_buf.truncate(cut);
            }
            KeyCode::Up if self.cmd_search && !ctrl => self.cycle_search_kind(-1),
            KeyCode::Down if self.cmd_search && !ctrl => self.cycle_search_kind(1),
            KeyCode::Up if self.cmd_search && ctrl => self.history_step(-1),
            KeyCode::Down if self.cmd_search && ctrl => self.history_step(1),
            KeyCode::Up => self.history_step(-1),
            KeyCode::Down => self.history_step(1),
            KeyCode::Tab => self.complete(1),
            KeyCode::BackTab => self.complete(-1),
            KeyCode::Char('n') if ctrl => self.complete(1),
            KeyCode::Char('p') if ctrl => self.complete(-1),
            KeyCode::Char(c) if !ctrl => self.cmd_buf.push(c),
            _ => {}
        }
    }

    pub(super) fn history_step(&mut self, dir: isize) {
        let search = self.cmd_search;
        let entries: Vec<(String, Option<SearchKind>)> = self
            .history
            .iter()
            .filter_map(|h| {
                if search {
                    Self::search_history_entry(h).map(|(kind, q)| (q.to_string(), Some(kind)))
                } else {
                    Some((h.clone(), None))
                }
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        let len = entries.len() as isize;
        let pos = match (self.hist_pos, dir) {
            (None, -1) => len - 1,
            (None, _) => return,
            (Some(p), d) => p as isize + d,
        };
        if pos >= len {
            self.hist_pos = None;
            self.cmd_buf.clear();
        } else {
            let pos = pos.max(0) as usize;
            self.hist_pos = Some(pos);
            self.cmd_buf = entries[pos].0.clone();
            if let Some(kind) = entries[pos].1 {
                self.search_kind = kind;
            }
        }
    }

    /// Tab / Shift-Tab: cycle through the commands matching the typed prefix.
    pub(super) fn complete(&mut self, dir: isize) {
        if self.cmd_search || self.cmd_buf.contains(' ') {
            return;
        }
        if self.cmd_cycle.is_none() {
            self.cmd_cycle = Some(self.cmd_buf.clone());
            self.cmd_sel = if dir < 0 { usize::MAX } else { 0 };
        } else {
            let n = self.command_matches().len().max(1) as isize;
            self.cmd_sel = (self.cmd_sel as isize + dir).rem_euclid(n) as usize;
        }
        let matches = self.command_matches();
        if matches.is_empty() {
            self.cmd_cycle = None;
            return;
        }
        if self.cmd_sel >= matches.len() {
            self.cmd_sel = matches.len() - 1;
        }
        let pick = matches[self.cmd_sel];
        if matches.len() == 1 {
            self.cmd_buf = format!("{pick} ");
            self.cmd_cycle = None;
        } else {
            self.cmd_buf = pick.to_string();
        }
    }

    pub fn run_command(&mut self, line: &str) {
        if self.no_rows_shown() {
            self.clear_filter();
        }
        match command::parse(line) {
            Ok(Some(cmd)) => self.exec(cmd),
            Ok(None) => {}
            Err(e) => self.error(e),
        }
    }

    pub(super) fn exec(&mut self, cmd: Command) {
        match cmd {
            Command::Search(q) => self.start_search(q),
            Command::Play(None) => self.play_default(),
            Command::Play(Some(n)) => {
                let len = self.cur_len();
                if n > len {
                    self.error(format!("no row {n} (only {len} here)"));
                } else {
                    let v = self.view;
                    self.activate_at(v, n - 1);
                }
            }
            Command::Pause => self.set_pause(true),
            Command::Resume => self.set_pause(false),
            Command::Toggle => self.toggle_pause(),
            Command::Stop => self.stop_playback(),
            Command::Next => self.next(),
            Command::Prev => self.prev(),
            Command::Quit => self.should_quit = true,
            Command::Add(None) => self.add_selected(),
            Command::Add(Some(n)) => match self.results.get(n - 1).cloned() {
                Some(t) => self.enqueue(t),
                None => self.error(format!("no result #{n}")),
            },
            Command::AddAll => self.add_all_results(),
            Command::PlayAll => self.play_all_results(),
            Command::Download(target) => self.download(target),
            Command::Remove(Some(n)) => self.remove_from_queue(n - 1),
            Command::Remove(None) if self.view == View::Queue => {
                let i = self.selected();
                self.remove_from_queue(i);
            }
            Command::Remove(None) => self.error("Open the queue or give a row number: :remove N"),
            Command::Clear => self.clear_queue(),
            Command::ShowResults => self.set_view(View::Results),
            Command::ShowQueue => self.set_view(View::Queue),
            Command::ShowPlaylists => self.set_view(View::Playlists),
            Command::ShowRecent => self.set_view(View::RecentlyPlayed),
            Command::ShowMostPlayed => self.set_view(View::MostPlayed),
            Command::Volume(a) => self.set_volume(a),
            Command::Speed(a) => self.set_speed(a),
            Command::Sleep(a) => self.set_sleep(a),
            Command::Seek(a) => self.seek(a),
            Command::Shuffle => self.toggle_shuffle(),
            Command::Repeat(m) => {
                self.repeat = m.unwrap_or_else(|| self.repeat.cycle());
                self.info(format!("Repeat: {}", self.repeat.label()));
            }
            Command::Save(name) => self.save_playlist(&name, false),
            Command::SaveForce(name) => self.save_playlist(&name, true),
            Command::SaveAlbum(name) => self.save_album(name),
            Command::SaveResults(name) => self.save_results_as_playlist(name),
            Command::Load(name) => match self.store.resolve(&name) {
                Some(n) => self.load_playlist(&n, true),
                None => self.error(format!("no playlist named '{name}'")),
            },
            Command::Append(name) => match self.store.resolve(&name) {
                Some(n) => self.load_playlist(&n, false),
                None => self.error(format!("no playlist named '{name}'")),
            },
            Command::DeletePlaylist(name) => match self.store.resolve(&name) {
                Some(n) => self.delete_playlist(&n),
                None => self.error(format!("no playlist named '{name}'")),
            },
            Command::RenamePlaylist(name, new_name) => match self.store.resolve(&name) {
                Some(n) => self.rename_playlist(&n, &new_name),
                None => self.error(format!("no playlist named '{name}'")),
            },
            Command::AddTo(name) => self.add_to_playlist(&name),
            Command::Like(liked) => {
                let track = self.target_track();
                self.set_like(track, Some(liked));
            }
            Command::Import(url) => self.start_import(url),
            Command::Artist => self.go_to_artist(),
            Command::Similar => self.go_similar(),
            Command::Album(Some(q)) => self.start_collection_search(q, Kind::Album),
            Command::Album(None) => self.go_album(),
            Command::PlaylistSearch(q) => self.start_collection_search(q, Kind::Playlist),
            Command::Lyrics => self.lyrics_panel = !self.lyrics_panel,
            Command::Layout(layout) => self.set_layout(layout),
            Command::Scan => self.scan_command(),
            Command::Help => self.open_help(),
        }
    }
}
