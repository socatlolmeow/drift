use std::collections::HashSet;

use super::{App, AppEvent, LyricsState, View, FIRST_PAGE};
use crate::cover;
use crate::hooks::Event;
use crate::model::Track;

impl App {
    pub fn on_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::Scrobble(msg) | AppEvent::Hook(msg) => self.error(msg),
            AppEvent::Results { id, title, result } => {
                if id != self.search_id {
                    return;
                }
                self.busy = None;
                let autoplay = self.similar_load.take() == Some(id);
                match result {
                    Ok(page) if page.tracks.is_empty() => self.info("No results found."),
                    Ok(page) => {
                        let mut tracks = page.tracks;
                        self.buffered = match page.next {
                            Some(_) if tracks.len() > FIRST_PAGE => tracks.split_off(FIRST_PAGE),
                            _ => Vec::new(),
                        };
                        self.next_page = page.next;
                        self.loading_more = false;
                        self.results_gen += 1;
                        let n = tracks.len();
                        self.results = tracks;
                        self.results_title = title;
                        self.states[View::Results.idx()].select(Some(0));
                        self.set_view(View::Results);
                        self.info(format!("{n} results — Enter plays, a queues, ? for help"));
                        if autoplay {
                            self.play_result(0);
                        }
                    }
                    Err(e) => self.error(e),
                }
            }
            AppEvent::More { generation, result } => {
                if generation != self.results_gen {
                    return;
                }
                self.loading_more = false;
                match result {
                    Ok(page) => {
                        let mut known: HashSet<String> = self
                            .results
                            .iter()
                            .chain(&self.buffered)
                            .map(|t| t.id.clone())
                            .collect();
                        let fresh: Vec<Track> = page
                            .tracks
                            .into_iter()
                            .filter(|t| known.insert(t.id.clone()))
                            .collect();
                        // A repeated token cannot advance the search.
                        let repeated = page.next.is_some() && page.next == self.next_page;
                        self.buffered.extend(fresh);
                        self.next_page = if repeated { None } else { page.next };
                        self.reveal_buffered();
                    }
                    Err(e) => {
                        self.next_page = None;
                        self.error(format!("Could not load more results: {e}"));
                    }
                }
            }
            AppEvent::Collections { id, title, result } => {
                if id != self.search_id {
                    return;
                }
                self.busy = None;
                match result {
                    Ok(list) if list.is_empty() => self.info("Nothing found."),
                    Ok(list) => {
                        self.picks = list;
                        self.pick_sel = 0;
                        self.pick_title = title;
                    }
                    Err(e) => self.error(e),
                }
            }
            AppEvent::DownloadProgress { completed, total } => {
                self.download_status = Some(format!("Downloading {}/{total}", completed + 1));
            }
            AppEvent::DownloadFinished { directory, result } => {
                self.download_status = None;
                // new files may now be playable from disk
                let _ = self.rescan_local();
                let context = self
                    .hook_context(None)
                    .var("directory", directory.display().to_string());
                let context = match &result {
                    Ok(summary) => context
                        .var("saved", summary.saved.to_string())
                        .var("failed", summary.failed.to_string()),
                    Err(error) => context.var("error", error.as_str()),
                };
                self.hooks.fire(Event::DownloadFinished, context);
                match result {
                    Ok(summary) if summary.failed == 0 => self.info(format!(
                        "Saved {} songs to {} (existing files kept)",
                        summary.saved,
                        directory.display()
                    )),
                    Ok(summary) => self.error(format!(
                        "Saved {}, failed {}: {}",
                        summary.saved,
                        summary.failed,
                        summary.first_error.as_deref().unwrap_or("Download failed")
                    )),
                    Err(error) => self.error(format!("Download failed: {error}")),
                }
            }
            AppEvent::Media(cmd) => self.on_media(cmd),
            AppEvent::SavePlaylist { name, result } => {
                self.busy = None;
                match result {
                    Ok(tracks) if tracks.is_empty() => {
                        self.error(format!("Album \u{201c}{name}\u{201d} contains no tracks"));
                    }
                    Ok(tracks) => {
                        let n = tracks.len();
                        let key = self.store.resolve_exact(&name).unwrap_or(name);
                        if !self.is_read_only(&key) {
                            self.store.playlists.insert(key.clone(), tracks);
                            if self.persist() {
                                self.info(format!(
                                    "Saved {n} tracks to playlist \u{201c}{key}\u{201d}"
                                ));
                                let sel = self.selected();
                                self.set_selected(sel);
                            }
                        }
                    }
                    Err(e) => {
                        self.error(format!("Could not save album \u{201c}{name}\u{201d}: {e}"))
                    }
                }
            }
            AppEvent::Lyrics { id, result } => {
                if self.lyrics_id.as_deref() != Some(id.as_str()) {
                    return;
                }
                self.lyrics = match result {
                    Ok(Some(l)) => LyricsState::Ready(l),
                    Ok(None) => LyricsState::Missing,
                    Err(e) => LyricsState::Failed(e),
                };
            }
            AppEvent::Cover { id, image } => {
                if self.cover_id.as_deref() == Some(id.as_str()) {
                    match (&self.image_picker, image) {
                        (Some(picker), Some(image)) => {
                            self.cover = Some(
                                picker.new_resize_protocol(image::DynamicImage::ImageRgb8(image)),
                            );
                        }
                        (None, Some(image)) => self.cover_thumb = Some(cover::thumbnail(&image)),
                        _ => {}
                    }
                    self.cover_loading = false;
                }
            }
            AppEvent::Audio { id, result } => self.on_audio(id, result),
            AppEvent::Stream { id, result } => self.on_stream(id, result),
            AppEvent::Player(generation, pe) => {
                if generation == self.player_gen {
                    self.on_player(pe);
                }
            }
        }
    }
}
