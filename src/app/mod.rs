mod command_line;
mod downloads;
mod engine;
mod events;
mod filtering;
mod input;
mod integrations;
mod library;
mod lifecycle;
mod loading;
mod menu;
mod navigation;
mod panels;
mod pickers;
mod playback;
mod playlists;
mod queue;
mod selection;
mod sleep;
mod types;
mod views;

#[cfg(test)]
mod tests;

pub use types::{
    AppEvent, Level, LyricsState, MenuAction, MenuItem, Mode, PlayState, SearchKind, SixelImage,
    Sleep, Status, View, NO_KEY,
};

use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::crossterm::event::{KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::StatefulProtocol;

use crate::config::{self, Audio, Config};
use crate::discord::Discord;
use crate::history::History;
use crate::hooks::{Event, Hooks};
use crate::keys::{Key, Keymap};
use crate::local;
use crate::model::{Collection, RepeatMode, Track};
use crate::mpris::Mpris;
use crate::player::Player;
use crate::scrobble::Scrobbler;
use crate::session::Session;
use crate::store::Store;

const FIRST_PAGE: usize = 20;
const NEXT_PAGE: usize = 10;
const LOAD_AHEAD: usize = 3;

fn matching_rows<T>(items: &[T], keep: impl Fn(&T) -> bool) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| keep(item))
        .map(|(row, _)| row)
        .collect()
}

/// Ctrl held without Alt. Windows reports AltGr (needed for `@ \\ { [ ~` and
/// friends on many layouts) as Ctrl+Alt, which must still count as typing.
fn is_ctrl(key: &KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && !key.modifiers.contains(KeyModifiers::ALT)
}

fn menu_item(key: char, label: &str, action: MenuAction) -> MenuItem {
    MenuItem {
        key,
        label: label.to_string(),
        detail: String::new(),
        action,
    }
}

pub struct App {
    pub view: View,
    pub mode: Mode,
    pub results: Vec<Track>,
    pub results_title: String,
    pub queue: Vec<Track>,
    pub current: Option<usize>,
    pub store: Store,
    pub history_data: History,
    pub states: [TableState; 5],
    pub queue_sidebar: bool,
    pub open: Option<String>,
    pub pl_state: TableState,

    pub cmd_buf: String,
    pub cmd_search: bool,
    pub filter_buf: String,
    pub search_kind: SearchKind,
    pub menu_items: Vec<MenuItem>,
    pub menu_sel: usize,
    pub menu_title: String,
    pub menu_sub: bool,
    pub menu_track: Option<Track>,
    pub cmd_sel: usize,
    cmd_cycle: Option<String>,
    pub artist_opts: Vec<String>,
    pub info_track: Option<Track>,
    pub artist_sel: usize,
    pub picks: Vec<Collection>,
    pub pick_sel: usize,
    pub pick_title: String,
    pub pending_delete: Option<String>,
    pub help_scroll: usize,
    pub help_page: usize,
    pub lyrics: LyricsState,
    pub lyrics_panel: bool,
    pub lyrics_scroll: usize,
    pub lyrics_id: Option<String>,
    pub cover: Option<StatefulProtocol>,
    pub sixel: Option<SixelImage>,
    /* Small cover for terminals without image support, drawn with half blocks. */
    pub cover_thumb: Option<image::RgbImage>,
    pub image_picker: Option<Picker>,
    pub cover_id: Option<String>,
    pub cover_loading: bool,
    history: Vec<String>,
    hist_pos: Option<usize>,
    pub count: Option<usize>,
    pub pending: Vec<Key>,

    pub play_state: PlayState,
    pub position: f64,
    pub duration: f64,
    pub volume: u8,
    pub speed: f64,
    pub sleep: Option<Sleep>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub accent: ratatui::style::Color,
    pub layout: u8,
    played: HashSet<usize>,
    radio_played: HashSet<usize>,
    resume_radio: bool,
    fail_streak: u8,
    want: Option<String>,
    fetching: Option<String>,
    resolving: Option<String>,
    audio: Audio,
    local: config::Local,
    result_cursor: Option<usize>,
    buffered: Vec<Track>,
    next_page: Option<String>,
    loading_more: bool,
    results_gen: u64,
    radio: Vec<Track>,
    on_radio: bool,
    similar_load: Option<u64>,
    mpris: Option<Mpris>,
    discord: Option<Discord>,
    scrobbler: Option<Scrobbler>,
    hooks: Hooks,
    hooked_state: PlayState,
    owns_session: bool,
    keymap: Keymap,
    seek_step: f64,
    volume_step: f64,
    autoplay: bool,
    popular_first: bool,
    resume: Option<(String, f64)>,
    saved: String,
    save_failed: bool,

    pub status: Option<Status>,
    pub busy: Option<String>,
    pub download_status: Option<String>,
    pub tick: usize,
    pub should_quit: bool,

    search_id: u64,
    player: Option<Player>,
    player_gen: u64,
    tx: Sender<AppEvent>,
    rng: u64,
}

impl App {
    pub fn new(tx: Sender<AppEvent>) -> App {
        let (mut store, store_warning) = Store::load();
        config::migrate_legacy();
        let (cfg, cfg_warning) = Config::load();
        let (history_data, history_warning) = History::load();
        let p = cfg.playback;
        let local_warning = local::refresh(&mut store, &cfg.local, &cfg.audio).err();
        let (hooks, hooks_warning) = {
            let t = tx.clone();
            Hooks::new(&cfg.hooks, move |msg| {
                let _ = t.send(AppEvent::Hook(msg));
            })
        };
        let warning = cfg_warning
            .or(store_warning)
            .or(history_warning)
            .or(local_warning)
            .or(hooks_warning);
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15)
            | 1;
        let mpris = {
            let t = tx.clone();
            Mpris::new(move |c| {
                let _ = t.send(AppEvent::Media(c));
            })
        };
        let discord = Discord::new(&cfg.discord.client_id);
        let owns_session = Session::claim();
        let scrobbler = {
            let t = tx.clone();
            Scrobbler::new(&cfg, owns_session, move |msg| {
                let _ = t.send(AppEvent::Scrobble(msg));
            })
        };
        let mut app = App {
            view: View::Results,
            mode: Mode::Normal,
            results: Vec::new(),
            results_title: "Results".into(),
            queue: Vec::new(),
            current: None,
            store,
            history_data,
            states: Default::default(),
            queue_sidebar: true,
            open: None,
            pl_state: TableState::default(),
            cmd_buf: String::new(),
            cmd_search: false,
            filter_buf: String::new(),
            search_kind: SearchKind::Songs,
            menu_items: Vec::new(),
            menu_sel: 0,
            menu_title: String::new(),
            menu_sub: false,
            menu_track: None,
            cmd_sel: 0,
            cmd_cycle: None,
            artist_opts: Vec::new(),
            info_track: None,
            artist_sel: 0,
            picks: Vec::new(),
            pick_sel: 0,
            pick_title: String::new(),
            pending_delete: None,
            help_scroll: 0,
            help_page: 0,
            lyrics: LyricsState::Idle,
            lyrics_panel: false,
            lyrics_scroll: 0,
            lyrics_id: None,
            cover: None,
            sixel: None,
            cover_thumb: None,
            image_picker: None,
            cover_id: None,
            cover_loading: false,
            history: Vec::new(),
            hist_pos: None,
            count: None,
            pending: Vec::new(),
            keymap: cfg.keymap.clone(),
            play_state: PlayState::Stopped,
            position: 0.0,
            duration: 0.0,
            volume: p.volume,
            speed: 1.0,
            sleep: None,
            shuffle: p.shuffle,
            repeat: p.repeat,
            accent: cfg.ui.accent,
            layout: cfg.ui.layout,
            played: HashSet::new(),
            radio_played: HashSet::new(),
            resume_radio: false,
            fail_streak: 0,
            want: None,
            fetching: None,
            resolving: None,
            audio: cfg.audio.clone(),
            local: cfg.local.clone(),
            result_cursor: None,
            buffered: Vec::new(),
            next_page: None,
            loading_more: false,
            results_gen: 0,
            radio: Vec::new(),
            on_radio: false,
            similar_load: None,
            mpris,
            discord,
            scrobbler,
            hooks,
            hooked_state: PlayState::Stopped,
            owns_session,
            seek_step: p.seek_step,
            volume_step: p.volume_step,
            autoplay: p.autoplay,
            popular_first: cfg.artist.popular_first,
            resume: None,
            saved: String::new(),
            save_failed: false,
            status: None,
            busy: None,
            download_status: None,
            tick: 0,
            should_quit: false,
            search_id: 0,
            player: None,
            player_gen: 0,
            tx,
            rng: seed,
        };
        if p.restore_session && owns_session {
            let s = Session::load();
            app.resume = s
                .current
                .and_then(|c| s.queue.get(c))
                .map(|t| (t.id.clone(), s.position));
            app.current = s.current;
            app.queue = s.queue;
            if !app.queue.is_empty() {
                app.states[View::Queue.idx()].select(Some(app.current.unwrap_or(0)));
            }
        }
        match warning {
            Some(w) => app.error(w),
            None => app.info("Hello! Press / to search, and ? for help"),
        }
        app.hooks.fire(Event::Start, app.hook_context(None));
        app
    }
}
