use std::collections::HashSet;

use anyhow::Result;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{App, AppEvent, Mode, View};
use crate::command::DownloadTarget;
use crate::model::Track;
use crate::ytmusic::{self, Kind, Page};

impl App {
    pub(super) fn go_to_artist(&mut self) {
        let Some(track) = self.target_track() else {
            return self.error("No song selected");
        };
        let names = track.artist_names();
        if names.is_empty() || track.artist == "Unknown artist" {
            return self.error("No artist known for this song");
        }
        if names.len() == 1 {
            return self.search_artist(names[0].clone());
        }
        let mut opts = names;
        opts.push(track.artist.trim().to_string());
        self.artist_opts = opts;
        self.artist_sel = 0;
        self.mode = Mode::ArtistPick;
    }

    pub(super) fn key_artist_pick(&mut self, key: KeyEvent) {
        let len = self.artist_opts.len();
        if len == 0 {
            self.mode = Mode::Normal;
            return;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_artist_pick(),
            KeyCode::Char('j') | KeyCode::Down => {
                self.artist_sel = (self.artist_sel + 1).min(len - 1)
            }
            KeyCode::Char('k') | KeyCode::Up => self.artist_sel = self.artist_sel.saturating_sub(1),
            KeyCode::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                if i < len {
                    self.artist_sel = i;
                    self.confirm_artist();
                }
            }
            KeyCode::Enter => self.confirm_artist(),
            _ => {}
        }
    }

    pub(super) fn close_artist_pick(&mut self) {
        self.mode = Mode::Normal;
        self.artist_opts.clear();
        self.artist_sel = 0;
    }

    pub(super) fn confirm_artist(&mut self) {
        let name = self.artist_opts.get(self.artist_sel).cloned();
        self.close_artist_pick();
        if let Some(name) = name {
            self.search_artist(name);
        }
    }

    pub(super) fn search_artist(&mut self, name: String) {
        let busy = format!("Loading songs by \u{201c}{name}\u{201d}");
        let title = format!("Artist: {name}");
        let popular_first = self.popular_first;
        self.spawn_loader(title, busy, move || {
            let wanted = name.to_lowercase();
            let mut tracks = if popular_first {
                ytmusic::artist_top_songs(&name).unwrap_or_default()
            } else {
                Vec::new()
            };
            let found = match ytmusic::search(&name) {
                Ok(found) => found,
                Err(e) if tracks.is_empty() => return Err(e),
                Err(_) => Vec::new(),
            };
            let known: HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
            tracks.extend(found.into_iter().filter(|t| {
                !known.contains(&t.id)
                    && (t.artist.to_lowercase() == wanted
                        || t.artist_names().iter().any(|a| a.to_lowercase() == wanted))
            }));
            Ok(tracks.into())
        });
    }

    pub(super) fn go_album(&mut self) {
        let Some(track) = self.target_track() else {
            return self.error("No song selected");
        };
        let Some(album) = track.album.clone() else {
            return self.error("No album known for this song");
        };
        let artist = track.artist_names().into_iter().next().unwrap_or_default();
        let busy = format!("Loading album \u{201c}{album}\u{201d}");
        let title = format!("Album: {album}");
        self.spawn_loader(title, busy, move || {
            let found = ytmusic::search_collections(&format!("{album} {artist}"), Kind::Album)?;
            let want = album.to_lowercase();
            let pick = found
                .iter()
                .find(|c| c.title.to_lowercase() == want)
                .or(found.first())
                .ok_or_else(|| "album not found".to_string())?;
            ytmusic::browse_tracks(&pick.browse_id, &pick.title, &pick.artist).map(Page::from)
        });
    }

    pub(super) fn save_album(&mut self, name: Option<String>) {
        if self.view == View::Results
            && self.results_title.starts_with("Album: ")
            && !self.results.is_empty()
        {
            return self.save_results_as_playlist(name);
        }

        if let Some(track) = self.target_track() {
            if let Some(album) = track.album.clone() {
                let target_name = name.unwrap_or(album);
                return self.save_album_background(track, target_name);
            }
        }

        if self.view == View::Results && !self.results.is_empty() {
            return self.save_results_as_playlist(name);
        }

        self.error("No album to save — open an album or select a song with an album");
    }

    pub(super) fn save_album_background(&mut self, track: Track, target_name: String) {
        let artist = track.artist_names().into_iter().next().unwrap_or_default();
        let Some(album) = track.album else {
            return self.error("No album known for this song");
        };
        self.busy = Some(format!("Saving album \u{201c}{album}\u{201d}"));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<Vec<Track>, String> {
                let found = ytmusic::search_collections(&format!("{album} {artist}"), Kind::Album)?;
                let want = album.to_lowercase();
                let pick = found
                    .iter()
                    .find(|c| c.title.to_lowercase() == want)
                    .or(found.first())
                    .ok_or_else(|| "album not found".to_string())?;
                ytmusic::browse_tracks(&pick.browse_id, &pick.title, &pick.artist)
            })();
            let _ = tx.send(AppEvent::SavePlaylist {
                name: target_name,
                result,
            });
        });
    }

    pub(super) fn start_collection_search(&mut self, query: String, kind: Kind) {
        let (what, title) = match kind {
            Kind::Album => ("albums", format!("Albums: {query}")),
            Kind::Playlist => ("playlists", format!("Playlists: {query}")),
        };
        self.search_id += 1;
        let id = self.search_id;
        self.busy = Some(format!("Searching {what} for \u{201c}{query}\u{201d}"));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = ytmusic::search_collections(&query, kind);
            let _ = tx.send(AppEvent::Collections { id, title, result });
        });
    }

    pub(super) fn key_collection_pick(&mut self, key: KeyEvent) {
        let len = self.picks.len();
        if len == 0 {
            self.mode = Mode::Normal;
            return;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_collection_pick(),
            KeyCode::Char('s') | KeyCode::Char('S') => self.save_picked_collection(),
            KeyCode::Char('d') => self.download_picked_collection(),
            KeyCode::Char('D') => self.download(DownloadTarget::Current),
            KeyCode::Char('j') | KeyCode::Down => self.pick_sel = (self.pick_sel + 1).min(len - 1),
            KeyCode::Char('k') | KeyCode::Up => self.pick_sel = self.pick_sel.saturating_sub(1),
            KeyCode::Char('g') | KeyCode::Home => self.pick_sel = 0,
            KeyCode::Char('G') | KeyCode::End => self.pick_sel = len - 1,
            KeyCode::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                if i < len {
                    self.pick_sel = i;
                    self.confirm_collection();
                }
            }
            KeyCode::Enter => self.confirm_collection(),
            _ => {}
        }
    }

    pub(super) fn close_collection_pick(&mut self) {
        self.mode = Mode::Normal;
        self.picks.clear();
        self.pick_sel = 0;
    }

    pub(super) fn confirm_collection(&mut self) {
        let c = self.picks.get(self.pick_sel).cloned();
        self.close_collection_pick();
        let Some(c) = c else { return };
        let kind = if c.browse_id.starts_with("VL") {
            "Playlist"
        } else {
            "Album"
        };
        let busy = format!("Loading \u{201c}{}\u{201d}", c.title);
        let title = format!("{kind}: {}", c.title);
        self.spawn_loader(title, busy, move || {
            ytmusic::browse_tracks(&c.browse_id, &c.title, &c.artist).map(Page::from)
        });
    }

    pub(super) fn download_picked_collection(&mut self) {
        if self.download_status.is_some() {
            return self.error("A download is already running; wait for it to finish");
        }
        let Some(collection) = self.picks.get(self.pick_sel).cloned() else {
            return self.error("No album or playlist selected");
        };
        self.start_download(move || {
            ytmusic::browse_tracks(&collection.browse_id, &collection.title, &collection.artist)
        });
        if self.download_status.is_some() {
            self.close_collection_pick();
        }
    }

    pub(super) fn save_picked_collection(&mut self) {
        let c = self.picks.get(self.pick_sel).cloned();
        self.close_collection_pick();
        let Some(c) = c else { return };
        let kind = if c.browse_id.starts_with("VL") {
            "Playlist"
        } else {
            "Album"
        };
        let target_name = c.title.clone();
        self.busy = Some(format!("Saving {kind} \u{201c}{target_name}\u{201d}"));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = ytmusic::browse_tracks(&c.browse_id, &c.title, &c.artist);
            let _ = tx.send(AppEvent::SavePlaylist {
                name: target_name,
                result,
            });
        });
    }
}
