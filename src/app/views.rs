use ratatui_image::picker::Picker;

use super::{App, Mode, View};
use crate::cover;

impl App {
    pub(super) fn set_view(&mut self, v: View) {
        if v != self.view {
            self.clear_filter();
        }
        if v != View::Playlists {
            self.open = None;
        }
        self.view = v;
        let sel = self.selected();
        self.set_selected(sel);
    }

    pub fn screen_key(&self) -> (Mode, View, bool, u8) {
        (self.mode, self.view, self.lyrics_panel, self.layout)
    }

    pub fn panel_layout(&self) -> bool {
        self.layout == 2 && !self.mode.is_lyrics()
    }

    pub(super) fn set_layout(&mut self, layout: Option<u8>) {
        let layout = layout.unwrap_or(if self.layout == 1 { 2 } else { 1 });
        self.layout = layout;
        self.info(format!("Layout {layout}"));
    }

    pub fn set_image_picker(&mut self, picker: Picker) {
        if cover::supports_protocol(picker.protocol_type()) {
            self.image_picker = Some(picker);
        }
    }
}
