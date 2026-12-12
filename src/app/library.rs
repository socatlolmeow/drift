use anyhow::Result;

use super::{App, View};
use crate::hooks::Event;
use crate::local;
use crate::model::Track;
use crate::store::LIKED_SONGS;

impl App {
    /// Rebuild the local playlist from the music folder and keep the cursor valid.
    pub(super) fn rescan_local(&mut self) -> Result<usize, String> {
        let result = local::refresh(&mut self.store, &self.local, &self.audio);
        if self
            .open
            .as_ref()
            .is_some_and(|name| !self.store.playlists.contains_key(name))
        {
            self.open = None;
        }
        let sel = self.selected();
        self.set_selected(sel);
        result
    }

    /// `:scan`
    pub(super) fn scan_command(&mut self) {
        if !self.local.enabled {
            return self
                .error("Local files are off; set enabled = true under [local] in config.toml");
        }
        match self.rescan_local() {
            Ok(0) => {
                let dir = self.local.directory(&self.audio).unwrap_or_default();
                self.info(format!("No songs found in {}", dir.display()));
            }
            Ok(n) => self.info(format!(
                "Found {n} local songs in \u{201c}{}\u{201d}",
                self.local.playlist_name()
            )),
            Err(error) => self.error(error),
        }
    }

    /// The local playlist mirrors the music folder, so it can't be edited.
    pub(super) fn is_read_only(&mut self, name: &str) -> bool {
        let local = self.store.is_local(name);
        if local {
            self.error(format!(
                "\u{201c}{name}\u{201d} mirrors your music folder and can't be changed here"
            ));
        }
        local
    }

    pub(super) fn persist(&mut self) -> bool {
        match self.store.save() {
            Ok(()) => true,
            Err(e) => {
                self.error(format!("Could not save playlists: {e:#}"));
                false
            }
        }
    }

    /// Likes or unlikes `track`; `None` for `want` flips its current state.
    pub(super) fn set_like(&mut self, track: Option<Track>, want: Option<bool>) {
        let Some(track) = track else {
            return self.error("No song selected");
        };
        let liked = self.store.is_liked(&track.id);
        let want = want.unwrap_or(!liked);
        if want == liked {
            let msg = if liked {
                "Already in Liked Songs"
            } else {
                "Not in Liked Songs"
            };
            return self.info(msg);
        }
        let had_list = self.store.playlists.contains_key(LIKED_SONGS);
        self.store.set_liked(&track, want);
        if self.persist() {
            let event = if want { Event::Like } else { Event::Unlike };
            self.hooks.fire(event, self.hook_context(Some(&track)));
            let label = track.label();
            self.info(if want {
                format!("Liked {label}")
            } else {
                format!("Removed {label} from Liked Songs")
            });
        }
        // unliking inside the open Liked Songs list removes the row under the cursor
        let mut sel = self.selected();
        // a new Liked Songs list is pinned first, so keep the cursor on the same playlist
        if !had_list && self.view == View::Playlists && !self.in_playlist() {
            sel += 1;
        }
        self.set_selected(sel);
    }
}
