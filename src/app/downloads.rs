use anyhow::Result;

use super::{App, AppEvent, View};
use crate::command::DownloadTarget;
use crate::model::Track;
use crate::{download, local, player};

impl App {
    pub(super) fn download_tracks(&self, target: DownloadTarget) -> Result<Vec<Track>, String> {
        let tracks = match target {
            DownloadTarget::Current => vec![self
                .now_track()
                .cloned()
                .ok_or_else(|| "No current song to download".to_string())?],
            DownloadTarget::Selected => vec![self.selected_track().ok_or_else(|| {
                "No song selected; use gD to download a whole playlist".to_string()
            })?],
            DownloadTarget::All => match self.view {
                View::Results => self.results.iter().chain(&self.buffered).cloned().collect(),
                View::Queue => self.queue.clone(),
                View::Playlists => {
                    let name = self
                        .open
                        .clone()
                        .or_else(|| self.playlist_name(self.selected()));
                    name.and_then(|name| self.store.playlists.get(&name).cloned())
                        .unwrap_or_default()
                }
                View::RecentlyPlayed => self.history_tracks(false),
                View::MostPlayed => self.history_tracks(true),
            },
        };
        // files that never came from YouTube have nothing to download
        let tracks: Vec<Track> = tracks
            .into_iter()
            .filter(|track| !local::is_local_id(&track.id))
            .collect();
        if tracks.is_empty() {
            return Err("No songs to download".into());
        }
        Ok(tracks)
    }

    pub(super) fn download(&mut self, target: DownloadTarget) {
        match self.download_tracks(target) {
            Ok(tracks) => self.start_download(move || Ok(tracks)),
            Err(error) => self.error(error),
        }
    }

    pub(super) fn start_download(
        &mut self,
        load: impl FnOnce() -> Result<Vec<Track>, String> + Send + 'static,
    ) {
        if self.download_status.is_some() {
            return self.error("A download is already running; wait for it to finish");
        }
        let directory = match self.audio.download_directory() {
            Ok(directory) => directory,
            Err(error) => return self.error(error),
        };
        self.download_status = Some("Preparing download".into());
        self.info(format!("Downloading to {}", directory.display()));
        let audio = self.audio.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = load().and_then(|tracks| {
                download::run(
                    tracks,
                    |track| player::download_track(track, &audio, &directory),
                    |completed, total| {
                        tx.send(AppEvent::DownloadProgress { completed, total })
                            .is_ok()
                    },
                )
            });
            let _ = tx.send(AppEvent::DownloadFinished { directory, result });
        });
    }
}
