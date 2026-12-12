use anyhow::Result;

use super::{App, AppEvent, View, LOAD_AHEAD, NEXT_PAGE};
use crate::ytmusic::{self, Page};

impl App {
    pub(super) fn go_similar(&mut self) {
        let Some(track) = self.target_track() else {
            return self.error("No song selected");
        };
        let busy = format!("Finding songs like \u{201c}{}\u{201d}", track.title);
        let title = format!("Similar to {}", track.title);
        let id = track.id;
        self.spawn_loader(title, busy, move || ytmusic::radio(&id).map(Page::from));
        self.similar_load = Some(self.search_id);
    }

    pub(super) fn start_search(&mut self, query: String) {
        self.spawn_loader(
            format!("Search: {query}"),
            format!("Searching \u{201c}{query}\u{201d}"),
            move || ytmusic::search_page(&query),
        );
    }

    pub(super) fn start_import(&mut self, url: String) {
        self.spawn_loader(
            "Imported playlist".into(),
            "Importing playlist".into(),
            move || ytmusic::import(&url).map(Page::from),
        );
    }

    pub(super) fn spawn_loader<F>(&mut self, title: String, busy: String, work: F)
    where
        F: FnOnce() -> Result<Page, String> + Send + 'static,
    {
        self.search_id += 1;
        let id = self.search_id;
        self.busy = Some(busy);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = work();
            let _ = tx.send(AppEvent::Results { id, title, result });
        });
    }

    pub(super) fn reveal_buffered(&mut self) {
        let n = NEXT_PAGE.min(self.buffered.len());
        self.results.extend(self.buffered.drain(..n));
    }

    pub(super) fn load_more(&mut self) {
        if self.view != View::Results
            || self.results.is_empty()
            || self.selected() + LOAD_AHEAD < self.results.len()
        {
            return;
        }
        if !self.buffered.is_empty() {
            return self.reveal_buffered();
        }
        let Some(token) = self.next_page.clone() else {
            return;
        };
        if self.loading_more {
            return;
        }
        self.loading_more = true;
        let generation = self.results_gen;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = ytmusic::search_more(&token);
            let _ = tx.send(AppEvent::More { generation, result });
        });
    }
}
