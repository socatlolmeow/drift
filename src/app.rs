use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::widgets::TableState;

use crate::command::{self, Amount, Command, DownloadTarget, SleepArg, COMMAND_NAMES};
use crate::config::{self, Audio, Config};
use crate::cover;
use crate::discord::Discord;
use crate::download;
use crate::filter::Query;
use crate::history::History;
use crate::hooks::{Context, Event, Hooks};
use crate::keys::{Action, Key, Keymap, Lookup};
use crate::local;
use crate::lyrics::{self, Lyrics};
use crate::model::{Collection, RepeatMode, Track};
use crate::mpris::{Cmd, Mpris};
use crate::player::{self, Player, PlayerEvent};
use crate::scrobble::Scrobbler;
use crate::session::Session;
use crate::store::{Store, LIKED_SONGS};
use crate::ytmusic::{self, Kind, Page};
use ratatui_image::picker::Picker;
use ratatui_image::protocol::StatefulProtocol;

pub enum AppEvent {
    Player(u64, PlayerEvent),
    /// a message from a scrobbling worker thread worth showing
    Scrobble(String),
    Hook(String),
    Results {
        id: u64,
        title: String,
        result: Result<Page, String>,
    },
    More {
        generation: u64,
        result: Result<Page, String>,
    },
    Lyrics {
        id: String,
        result: Result<Option<Lyrics>, String>,
    },
    Cover {
        id: String,
        image: Option<image::RgbImage>,
    },
    Collections {
        id: u64,
        title: String,
        result: Result<Vec<Collection>, String>,
    },
    SavePlaylist {
        name: String,
        result: Result<Vec<Track>, String>,
    },
    DownloadProgress {
        completed: usize,
        total: usize,
    },
    DownloadFinished {
        directory: std::path::PathBuf,
        result: Result<download::Summary, String>,
    },
    Media(Cmd),
    Audio {
        id: String,
        result: Result<std::path::PathBuf, String>,
    },
    Stream {
        id: String,
        result: Result<player::Stream, String>,
    },
}

const FIRST_PAGE: usize = 20;
const NEXT_PAGE: usize = 10;
const LOAD_AHEAD: usize = 3;

pub struct SixelImage {
    pub x: u16,
    pub y: u16,
    pub data: String,
}

impl SixelImage {
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        (self.x, self.y, &self.data).hash(&mut hasher);
        hasher.finish()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Results,
    Queue,
    Playlists,
    RecentlyPlayed,
    MostPlayed,
}

impl View {
    pub fn idx(self) -> usize {
        match self {
            View::Results => 0,
            View::Queue => 1,
            View::Playlists => 2,
            View::RecentlyPlayed => 3,
            View::MostPlayed => 4,
        }
    }
    fn from_idx(i: usize) -> View {
        [
            View::Results,
            View::Queue,
            View::Playlists,
            View::RecentlyPlayed,
            View::MostPlayed,
        ][i % 5]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Command,
    Filter,
    ArtistPick,
    CollectionPick,
    ConfirmDelete,
    Help,
    Menu,
    Info,
    Lyrics,
    LyricsArtwork,
    LyricsStage,
    LyricsCard,
}

impl Mode {
    pub fn is_lyrics(self) -> bool {
        matches!(
            self,
            Self::Lyrics | Self::LyricsArtwork | Self::LyricsStage | Self::LyricsCard
        )
    }

    /* The fullscreen views that draw their own track details and cover. */
    pub fn shows_cover(self) -> bool {
        matches!(
            self,
            Self::LyricsArtwork | Self::LyricsStage | Self::LyricsCard
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    Songs,
    Albums,
    Playlists,
}

impl SearchKind {
    pub const ALL: [SearchKind; 3] = [SearchKind::Songs, SearchKind::Albums, SearchKind::Playlists];

    pub fn label(self) -> &'static str {
        match self {
            SearchKind::Songs => "Songs",
            SearchKind::Albums => "Albums",
            SearchKind::Playlists => "Playlists",
        }
    }

    fn cycle(self, delta: isize) -> Self {
        let i = Self::ALL.iter().position(|kind| *kind == self).unwrap_or(0) as isize;
        Self::ALL[(i + delta).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sleep {
    At(Instant),
    AfterSong,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Stopped,
    Loading,
    Playing,
    Paused,
}

pub enum LyricsState {
    Idle,
    Loading,
    Ready(Lyrics),
    Missing,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Error,
}

/// Hotkey value meaning "this menu entry has no hotkey".
pub const NO_KEY: char = '\0';

#[derive(Clone, PartialEq, Eq)]
pub enum MenuAction {
    Play,
    PlayNext,
    Queue,
    Artist,
    Similar,
    Album,
    SaveTrackAlbum,
    SaveAlbum,
    SaveResults,
    PlaylistMenu,
    Like,
    PickPlaylist(String),
    NewPlaylist,
    Remove,
    Info,
    QueueAll,
    PlayAll,
    Download,
    DownloadAll,
    ClearQueue,
    SaveQueue,
    OpenPlaylist,
    AppendPlaylist,
    DeletePlaylist,
    RenamePlaylist,
}

#[derive(Clone)]
pub struct MenuItem {
    pub key: char,
    pub label: String,
    pub detail: String,
    pub action: MenuAction,
}

/// Ctrl held without Alt. Windows reports AltGr (needed for `@ \\ { [ ~` and
/// friends on many layouts) as Ctrl+Alt, which must still count as typing.
fn matching_rows<T>(items: &[T], keep: impl Fn(&T) -> bool) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| keep(item))
        .map(|(row, _)| row)
        .collect()
}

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

pub struct Status {
    pub text: String,
    pub level: Level,
    pub at: Instant,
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

    fn hook_context(&self, track: Option<&Track>) -> Context {
        Context::default()
            .track(track)
            .var("position", (self.position.max(0.0) as u64).to_string())
            .var("volume", self.volume.to_string())
    }

    fn fire_hook(&self, event: Event) {
        self.hooks.fire(event, self.hook_context(self.now_track()));
    }

    fn sync_hooks(&mut self) {
        let previous = std::mem::replace(&mut self.hooked_state, self.play_state);
        let event = match (previous, self.play_state) {
            (PlayState::Playing, PlayState::Paused) => Event::Pause,
            (PlayState::Paused, PlayState::Playing) => Event::Resume,
            (PlayState::Playing | PlayState::Paused | PlayState::Loading, PlayState::Stopped) => {
                Event::Stop
            }
            _ => return,
        };
        self.fire_hook(event);
    }

    pub fn shutdown(&mut self) {
        self.hooks
            .fire_and_wait(Event::Quit, self.hook_context(self.now_track()));
        if let Err(e) = self.save_session(true) {
            eprintln!("drift: could not save session: {e:#}");
        }
        self.player = None;
        self.mpris = None;
        self.discord = None;
        /* dropping it gives the worker a moment to send what is still queued */
        self.scrobbler = None;
    }

    fn save_session(&mut self, force: bool) -> Result<()> {
        if !self.owns_session {
            return Ok(());
        }
        let session = Session {
            queue: self.queue.clone(),
            current: self.current,
            position: if self.on_radio { 0.0 } else { self.position },
        };
        let text = session.render()?;
        if !force && text == self.saved {
            return Ok(());
        }
        Session::write(&text)?;
        self.saved = text;
        Ok(())
    }

    pub fn info(&mut self, msg: impl Into<String>) {
        self.set_status(msg.into(), Level::Info);
    }

    pub fn error(&mut self, msg: impl Into<String>) {
        self.set_status(msg.into(), Level::Error);
    }

    fn set_status(&mut self, text: String, level: Level) {
        self.status = Some(Status {
            text,
            level,
            at: Instant::now(),
        });
    }

    pub fn visible_status(&self) -> Option<&Status> {
        self.status
            .as_ref()
            .filter(|s| s.at.elapsed().as_secs() < if s.level == Level::Error { 12 } else { 6 })
    }

    pub fn on_tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        self.load_more();
        self.sync_lyrics();
        self.sync_cover();
        self.sync_mpris();
        self.sync_discord();
        self.sync_scrobbler();
        self.sync_hooks();
        self.check_sleep();
        /* open the picker once nothing else is being typed, so keys aren't hijacked */
        if self.mode == Mode::Normal && !self.picks.is_empty() {
            self.mode = Mode::CollectionPick;
        }
        if self.tick.is_multiple_of(50) {
            match self.save_session(false) {
                Ok(()) => self.save_failed = false,
                Err(e) if !self.save_failed => {
                    self.save_failed = true;
                    self.error(format!("Could not save session: {e:#}"));
                }
                Err(_) => {}
            }
        }
    }

    pub fn len_of(&self, v: View) -> usize {
        match v {
            View::Results => self.results.len(),
            View::Queue => self.queue.len(),
            View::Playlists => self.store.playlists.len(),
            View::RecentlyPlayed | View::MostPlayed => self.history_data.entries.len(),
        }
    }

    pub fn history_tracks(&self, most_played: bool) -> Vec<Track> {
        self.history_data
            .sorted(most_played)
            .into_iter()
            .map(|entry| entry.track.clone())
            .collect()
    }

    pub fn in_playlist(&self) -> bool {
        self.view == View::Playlists
            && self
                .open
                .as_ref()
                .is_some_and(|n| self.store.playlists.contains_key(n))
    }

    pub fn open_len(&self) -> usize {
        self.open
            .as_ref()
            .and_then(|n| self.store.playlists.get(n))
            .map_or(0, |t| t.len())
    }

    fn cur_len(&self) -> usize {
        if self.in_playlist() {
            self.open_len()
        } else {
            self.len_of(self.view)
        }
    }

    pub fn selected(&self) -> usize {
        if self.in_playlist() {
            return self.pl_state.selected().unwrap_or(0);
        }
        self.states[self.view.idx()].selected().unwrap_or(0)
    }

    fn list_state(&mut self) -> &mut TableState {
        if self.in_playlist() {
            &mut self.pl_state
        } else {
            &mut self.states[self.view.idx()]
        }
    }

    fn set_selected(&mut self, i: usize) {
        let rows = self.visible_rows();
        let row = rows
            .iter()
            .copied()
            .find(|&row| row >= i)
            .or_else(|| rows.last().copied());
        self.list_state().select(row);
    }

    fn select_position(&mut self, position: usize) {
        let rows = self.visible_rows();
        let last = rows.len().saturating_sub(1);
        let row = rows.get(position.min(last)).copied();
        self.list_state().select(row);
    }

    fn move_sel(&mut self, delta: isize) {
        let rows = self.visible_rows();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let at = rows.partition_point(|&row| row < self.selected());
        let to = at.saturating_add_signed(delta).min(last);
        self.list_state().select(Some(rows[to]));
    }

    pub fn filterable(&self) -> bool {
        matches!(self.view, View::Queue | View::Playlists)
    }

    fn filter_query(&self) -> Option<Query> {
        self.filterable()
            .then(|| Query::parse(&self.filter_buf))
            .flatten()
    }

    pub fn filter_active(&self) -> bool {
        self.filter_query().is_some()
    }

    fn no_rows_shown(&self) -> bool {
        self.filter_active() && self.visible_rows().is_empty()
    }

    fn open_tracks(&self) -> &[Track] {
        self.open
            .as_ref()
            .and_then(|name| self.store.playlists.get(name))
            .map_or(&[][..], Vec::as_slice)
    }

    pub fn visible_rows(&self) -> Vec<usize> {
        let Some(query) = self.filter_query() else {
            return (0..self.cur_len()).collect();
        };
        match self.view {
            View::Playlists if self.in_playlist() => {
                matching_rows(self.open_tracks(), |track| query.matches_track(track))
            }
            View::Playlists => matching_rows(&self.store.names(), |name| query.matches_text(name)),
            _ => matching_rows(&self.queue, |track| query.matches_track(track)),
        }
    }

    fn refilter(&mut self) {
        *self.list_state().offset_mut() = 0;
        self.set_selected(0);
    }

    fn clear_filter(&mut self) {
        if self.filter_buf.is_empty() {
            return;
        }
        let keep = self.selected();
        self.filter_buf.clear();
        *self.list_state().offset_mut() = 0;
        self.set_selected(keep);
    }

    fn key_filter(&mut self, key: KeyEvent) {
        let ctrl = is_ctrl(&key);
        match key.code {
            KeyCode::Esc => {
                self.clear_filter();
                self.mode = Mode::Normal;
            }
            KeyCode::Enter => {
                if !self.filter_active() {
                    self.filter_buf.clear();
                }
                self.mode = Mode::Normal;
            }
            KeyCode::Backspace => {
                if self.filter_buf.pop().is_none() {
                    self.mode = Mode::Normal;
                } else {
                    self.refilter();
                }
            }
            KeyCode::Char('u') if ctrl => {
                self.filter_buf.clear();
                self.refilter();
            }
            KeyCode::Char('w') if ctrl => {
                let kept = self.filter_buf.trim_end().len();
                let cut = self.filter_buf[..kept].rfind(' ').map_or(0, |i| i + 1);
                self.filter_buf.truncate(cut);
                self.refilter();
            }
            KeyCode::Down => self.move_sel(1),
            KeyCode::Up => self.move_sel(-1),
            KeyCode::Char('n') if ctrl => self.move_sel(1),
            KeyCode::Char('p') if ctrl => self.move_sel(-1),
            KeyCode::Char(c) if !ctrl => {
                self.filter_buf.push(c);
                self.refilter();
            }
            _ => {}
        }
    }

    fn set_view(&mut self, v: View) {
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

    pub fn playlist_name(&self, i: usize) -> Option<String> {
        self.store.names().get(i).map(|name| name.to_string())
    }

    pub fn now_track(&self) -> Option<&Track> {
        if self.on_radio {
            return self.result_cursor.and_then(|i| self.radio.get(i));
        }
        self.current.and_then(|i| self.queue.get(i))
    }

    pub fn screen_key(&self) -> (Mode, View, bool, u8) {
        (self.mode, self.view, self.lyrics_panel, self.layout)
    }

    pub fn panel_layout(&self) -> bool {
        self.layout == 2 && !self.mode.is_lyrics()
    }

    fn set_layout(&mut self, layout: Option<u8>) {
        let layout = layout.unwrap_or(if self.layout == 1 { 2 } else { 1 });
        self.layout = layout;
        self.info(format!("Layout {layout}"));
    }

    pub fn set_image_picker(&mut self, picker: Picker) {
        if cover::supports_protocol(picker.protocol_type()) {
            self.image_picker = Some(picker);
        }
    }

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

    fn key_normal(&mut self, key: KeyEvent) {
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

    fn run_action(&mut self, action: Action, n: Option<usize>) {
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

    /// The song under the cursor (no fallback to the playing song).
    fn selected_track(&self) -> Option<Track> {
        let sel = self.selected();
        match self.view {
            View::Results => self.results.get(sel).cloned(),
            View::Queue => self.queue.get(sel).cloned(),
            View::Playlists if self.in_playlist() => self
                .open
                .as_ref()
                .and_then(|n| self.store.playlists.get(n))
                .and_then(|t| t.get(sel))
                .cloned(),
            View::Playlists => None,
            View::RecentlyPlayed => self.history_tracks(false).get(sel).cloned(),
            View::MostPlayed => self.history_tracks(true).get(sel).cloned(),
        }
    }

    fn download_tracks(&self, target: DownloadTarget) -> Result<Vec<Track>, String> {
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

    fn download(&mut self, target: DownloadTarget) {
        match self.download_tracks(target) {
            Ok(tracks) => self.start_download(move || Ok(tracks)),
            Err(error) => self.error(error),
        }
    }

    fn start_download(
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

    /// `G`: open the context menu for whatever is highlighted.
    fn open_menu(&mut self) {
        let mut items: Vec<MenuItem> = Vec::new();
        if self.view == View::Playlists && !self.in_playlist() {
            let Some(name) = self.playlist_name(self.selected()) else {
                return self.error("No playlist selected");
            };
            let n = self.store.playlists.get(&name).map_or(0, Vec::len);
            items.push(menu_item('o', "Open", MenuAction::OpenPlaylist));
            items.push(menu_item('p', "Play", MenuAction::Play));
            items.push(menu_item('D', "Download playlist", MenuAction::DownloadAll));
            items.push(menu_item(
                'a',
                "Append to queue",
                MenuAction::AppendPlaylist,
            ));
            items.push(menu_item(
                'r',
                "Rename playlist",
                MenuAction::RenamePlaylist,
            ));
            items.push(menu_item(
                'x',
                "Delete playlist…",
                MenuAction::DeletePlaylist,
            ));
            self.menu_title = format!("{name} ({n})");
            self.menu_track = None;
        } else {
            let Some(track) = self.selected_track() else {
                return self.error("No song selected");
            };
            let in_queue = self.view == View::Queue;
            items.push(menu_item('p', "Play now", MenuAction::Play));
            if !in_queue {
                items.push(menu_item('n', "Play next", MenuAction::PlayNext));
                items.push(menu_item('a', "Add to queue", MenuAction::Queue));
            }
            items.push(menu_item('g', "Show artist", MenuAction::Artist));
            items.push(menu_item('s', "Similar songs", MenuAction::Similar));
            if track.album.is_some() {
                items.push(menu_item('b', "Show album", MenuAction::Album));
                items.push(menu_item(
                    'B',
                    "Save album to playlist",
                    MenuAction::SaveTrackAlbum,
                ));
            }
            items.push(menu_item('l', "Add to playlist…", MenuAction::PlaylistMenu));
            let like = if self.store.is_liked(&track.id) {
                "Unlike"
            } else {
                "Like"
            };
            items.push(menu_item('f', like, MenuAction::Like));
            if in_queue {
                items.push(menu_item('x', "Remove from queue", MenuAction::Remove));
            } else if self.in_playlist() {
                items.push(menu_item('x', "Remove from playlist", MenuAction::Remove));
            }
            items.push(menu_item('i', "Song info", MenuAction::Info));
            items.push(menu_item('d', "Download song", MenuAction::Download));
            let download_all = match self.view {
                View::Results if self.results_title.starts_with("Album: ") => "Download album",
                View::Results if self.results_title.starts_with("Playlist: ") => {
                    "Download playlist"
                }
                View::Results => "Download all loaded results",
                View::Queue => "Download queue",
                View::Playlists => "Download playlist",
                View::RecentlyPlayed | View::MostPlayed => "Download all songs",
            };
            items.push(menu_item('D', download_all, MenuAction::DownloadAll));
            if self.view == View::Results {
                items.push(menu_item('Q', "Queue all results", MenuAction::QueueAll));
                items.push(menu_item('P', "Play all results", MenuAction::PlayAll));
                if self.results_title.starts_with("Album: ") {
                    items.push(menu_item(
                        'S',
                        "Save album as playlist…",
                        MenuAction::SaveAlbum,
                    ));
                } else {
                    items.push(menu_item(
                        'S',
                        "Save results as playlist…",
                        MenuAction::SaveResults,
                    ));
                }
            }
            if in_queue {
                items.push(menu_item('c', "Clear queue", MenuAction::ClearQueue));
                items.push(menu_item(
                    'S',
                    "Save queue as playlist…",
                    MenuAction::SaveQueue,
                ));
            }
            self.menu_title = track.title.clone();
            self.menu_track = Some(track);
        }
        self.menu_items = items;
        self.menu_sel = 0;
        self.menu_sub = false;
        self.mode = Mode::Menu;
    }

    fn open_playlist_menu(&mut self) {
        let track = self.menu_track.clone();
        let mut items: Vec<MenuItem> = self
            .store
            .names()
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let list = &self.store.playlists[name];
                let has = track
                    .as_ref()
                    .is_some_and(|t| list.iter().any(|x| x.id == t.id));
                MenuItem {
                    key: if i < 9 {
                        char::from_digit(i as u32 + 1, 10).unwrap_or(NO_KEY)
                    } else {
                        NO_KEY
                    },
                    label: name.to_string(),
                    detail: if has {
                        "✓ already in it".to_string()
                    } else {
                        format!("{} songs", list.len())
                    },
                    action: MenuAction::PickPlaylist(name.to_string()),
                }
            })
            .collect();
        items.push(menu_item('+', "New playlist…", MenuAction::NewPlaylist));
        self.menu_items = items;
        self.menu_title = "Add to playlist".into();
        self.menu_sel = 0;
        self.menu_sub = true;
    }

    fn close_menu(&mut self) {
        self.mode = Mode::Normal;
        self.menu_items.clear();
        self.menu_sel = 0;
        self.menu_sub = false;
        self.menu_track = None;
    }

    fn key_menu(&mut self, key: KeyEvent) {
        let ctrl = is_ctrl(&key);
        let len = self.menu_items.len();
        if len == 0 {
            return self.close_menu();
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('G') | KeyCode::Menu => {
                if self.menu_sub {
                    self.open_menu();
                } else {
                    self.close_menu();
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.menu_sel = (self.menu_sel + 1) % len,
            KeyCode::Char('k') | KeyCode::Up => self.menu_sel = (self.menu_sel + len - 1) % len,
            KeyCode::Char('n') if ctrl => self.menu_sel = (self.menu_sel + 1) % len,
            KeyCode::Char('p') if ctrl => self.menu_sel = (self.menu_sel + len - 1) % len,
            KeyCode::Home => self.menu_sel = 0,
            KeyCode::End => self.menu_sel = len - 1,
            KeyCode::Enter => self.run_menu(self.menu_sel),
            KeyCode::Char(c) if !ctrl && c != NO_KEY => {
                if let Some(i) = self.menu_items.iter().position(|it| it.key == c) {
                    self.menu_sel = i;
                    self.run_menu(i);
                }
            }
            _ => {}
        }
    }

    fn run_menu(&mut self, i: usize) {
        let Some(item) = self.menu_items.get(i).cloned() else {
            return;
        };
        if item.action == MenuAction::PlaylistMenu {
            return self.open_playlist_menu();
        }
        let track = self.menu_track.clone();
        self.close_menu();
        match item.action {
            MenuAction::Play => self.activate(),
            MenuAction::PlayNext => {
                if let Some(t) = track {
                    self.play_next(t);
                }
            }
            MenuAction::Queue | MenuAction::AppendPlaylist => self.add_selected(),
            MenuAction::Artist => self.go_to_artist(),
            MenuAction::Similar => self.go_similar(),
            MenuAction::Album => self.go_album(),
            MenuAction::SaveTrackAlbum => {
                if let Some(t) = track {
                    let album_title = t.album.clone().unwrap_or_else(|| "Album".to_string());
                    self.save_album_background(t, album_title);
                }
            }
            MenuAction::SaveAlbum => {
                let default_name = self
                    .results_title
                    .strip_prefix("Album: ")
                    .unwrap_or("")
                    .trim();
                if !default_name.is_empty() {
                    self.prefill_command(&format!("savealbum \"{default_name}\""));
                } else {
                    self.prefill_command("savealbum ");
                }
            }
            MenuAction::SaveResults => self.prefill_command("saveresults "),
            MenuAction::PlaylistMenu => {}
            MenuAction::Like => self.set_like(track, None),
            MenuAction::PickPlaylist(name) => self.add_to_playlist(&name),
            MenuAction::NewPlaylist => self.prefill_command("addto "),
            MenuAction::Remove | MenuAction::DeletePlaylist => self.delete_selected(),
            MenuAction::RenamePlaylist => {
                let Some(name) = self.playlist_name(self.selected()) else {
                    return;
                };
                self.prefill_command(&format!("rename \"{name}\" "));
            }
            MenuAction::Info => {
                if let Some(t) = track {
                    self.info_track = Some(t);
                    self.mode = Mode::Info;
                }
            }
            MenuAction::QueueAll => self.add_all_results(),
            MenuAction::PlayAll => self.play_all_results(),
            MenuAction::Download => {
                if let Some(track) = track {
                    self.start_download(move || Ok(vec![track]));
                }
            }
            MenuAction::DownloadAll => self.download(DownloadTarget::All),
            MenuAction::ClearQueue => self.clear_queue(),
            MenuAction::SaveQueue => self.prefill_command("save "),
            MenuAction::OpenPlaylist => self.open_selected_playlist(),
        }
    }

    /// Open the `:` popup with some text already typed (e.g. `save `).
    fn prefill_command(&mut self, text: &str) {
        self.cmd_buf = text.to_string();
        self.cmd_search = false;
        self.enter_command_mode();
    }

    fn play_next(&mut self, t: Track) {
        let label = t.label();
        let len = self.queue.len();
        let at = self.current.map_or(0, |c| (c + 1).min(len));
        self.queue.insert(at, t);
        self.played = self
            .played
            .iter()
            .map(|&i| if i >= at { i + 1 } else { i })
            .collect();
        self.info(format!("Playing next: {label}"));
    }

    fn key_confirm_delete(&mut self, key: KeyEvent) {
        self.mode = Mode::Normal;
        let name = self.pending_delete.take();
        if let (KeyCode::Char('y'), Some(name)) = (key.code, name) {
            self.delete_playlist(&name);
        }
    }

    fn open_help(&mut self) {
        self.help_scroll = 0;
        self.help_page = 0;
        self.mode = Mode::Help;
    }

    fn key_info(&mut self, _key: KeyEvent) {
        self.mode = Mode::Normal;
        self.info_track = None;
    }

    fn open_lyrics(&mut self) {
        self.mode = Mode::Lyrics;
    }

    fn key_lyrics(&mut self, key: KeyEvent) {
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

    fn sync_lyrics(&mut self) {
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

    fn sync_cover(&mut self) {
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

    fn help_goto(&mut self, page: usize) {
        if page < crate::ui::help_page_count() {
            self.help_page = page;
            self.help_scroll = 0;
        }
    }

    fn help_turn(&mut self, step: isize) {
        let count = crate::ui::help_page_count() as isize;
        self.help_goto((self.help_page as isize + step).rem_euclid(count) as usize);
    }

    fn key_help(&mut self, key: KeyEvent) {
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

    fn enter_command_mode(&mut self) {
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

    fn search_history_entry(line: &str) -> Option<(SearchKind, &str)> {
        if let Some(q) = line.strip_prefix("search ") {
            Some((SearchKind::Songs, q))
        } else if let Some(q) = line.strip_prefix("album ") {
            Some((SearchKind::Albums, q))
        } else {
            line.strip_prefix("playlist ")
                .map(|q| (SearchKind::Playlists, q))
        }
    }

    fn cycle_search_kind(&mut self, delta: isize) {
        self.search_kind = self.search_kind.cycle(delta);
        self.hist_pos = None;
    }

    fn key_command(&mut self, key: KeyEvent) {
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

    fn history_step(&mut self, dir: isize) {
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
    fn complete(&mut self, dir: isize) {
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

    fn exec(&mut self, cmd: Command) {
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

    /// The highlighted song, or the playing one when nothing is highlighted.
    fn target_track(&self) -> Option<Track> {
        let sel = self.selected();
        let history_tracks = (self.view == View::RecentlyPlayed || self.view == View::MostPlayed)
            .then(|| self.history_tracks(self.view == View::MostPlayed));
        let highlighted = match self.view {
            View::Results => self.results.get(sel),
            View::Queue => self.queue.get(sel),
            View::Playlists if self.in_playlist() => self
                .open
                .as_ref()
                .and_then(|n| self.store.playlists.get(n))
                .and_then(|t| t.get(sel)),
            View::Playlists => None,
            View::RecentlyPlayed | View::MostPlayed => {
                history_tracks.as_deref().and_then(|t| t.get(sel))
            }
        };
        highlighted.or_else(|| self.now_track()).cloned()
    }

    fn go_to_artist(&mut self) {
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

    fn key_artist_pick(&mut self, key: KeyEvent) {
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

    fn close_artist_pick(&mut self) {
        self.mode = Mode::Normal;
        self.artist_opts.clear();
        self.artist_sel = 0;
    }

    fn confirm_artist(&mut self) {
        let name = self.artist_opts.get(self.artist_sel).cloned();
        self.close_artist_pick();
        if let Some(name) = name {
            self.search_artist(name);
        }
    }

    fn search_artist(&mut self, name: String) {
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

    fn go_album(&mut self) {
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

    fn save_album(&mut self, name: Option<String>) {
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

    fn save_album_background(&mut self, track: Track, target_name: String) {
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

    fn start_collection_search(&mut self, query: String, kind: Kind) {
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

    fn key_collection_pick(&mut self, key: KeyEvent) {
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

    fn close_collection_pick(&mut self) {
        self.mode = Mode::Normal;
        self.picks.clear();
        self.pick_sel = 0;
    }

    fn confirm_collection(&mut self) {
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

    fn download_picked_collection(&mut self) {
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

    fn save_picked_collection(&mut self) {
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

    fn on_media(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Play => match self.play_state {
                PlayState::Stopped => self.play_default(),
                _ => self.set_pause(false),
            },
            Cmd::Pause => {
                if self.play_state != PlayState::Stopped {
                    self.set_pause(true);
                }
            }
            Cmd::Toggle => self.toggle_pause(),
            Cmd::Stop => self.stop_playback(),
            Cmd::Next => self.next(),
            Cmd::Prev => self.prev(),
            Cmd::SeekBy(d) => self.seek(Amount::Delta(d)),
            Cmd::SeekTo(p) => self.seek(Amount::Abs(p)),
            Cmd::Quit => self.should_quit = true,
        }
    }

    fn sync_mpris(&mut self) {
        if let Some(mut m) = self.mpris.take() {
            m.update(self.now_track(), self.play_state, self.position);
            self.mpris = Some(m);
        }
    }

    fn sync_discord(&mut self) {
        if let Some(mut d) = self.discord.take() {
            d.update(self.now_track(), self.play_state, self.position);
            self.discord = Some(d);
        }
    }

    fn sync_scrobbler(&mut self) {
        if let Some(s) = self.scrobbler.as_mut() {
            s.tick(self.play_state, self.position, self.duration);
        }
    }

    fn go_similar(&mut self) {
        let Some(track) = self.target_track() else {
            return self.error("No song selected");
        };
        let busy = format!("Finding songs like \u{201c}{}\u{201d}", track.title);
        let title = format!("Similar to {}", track.title);
        let id = track.id;
        self.spawn_loader(title, busy, move || ytmusic::radio(&id).map(Page::from));
        self.similar_load = Some(self.search_id);
    }

    fn start_search(&mut self, query: String) {
        self.spawn_loader(
            format!("Search: {query}"),
            format!("Searching \u{201c}{query}\u{201d}"),
            move || ytmusic::search_page(&query),
        );
    }

    fn start_import(&mut self, url: String) {
        self.spawn_loader(
            "Imported playlist".into(),
            "Importing playlist".into(),
            move || ytmusic::import(&url).map(Page::from),
        );
    }

    fn spawn_loader<F>(&mut self, title: String, busy: String, work: F)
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

    fn reveal_buffered(&mut self) {
        let n = NEXT_PAGE.min(self.buffered.len());
        self.results.extend(self.buffered.drain(..n));
    }

    fn load_more(&mut self) {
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

    fn ensure_player(&mut self) -> Result<&mut Player> {
        if let Some(p) = self.player.as_mut() {
            if !p.is_alive() {
                self.player = None;
            }
        }
        if self.player.is_none() {
            self.player_gen += 1;
            let generation = self.player_gen;
            let tx = self.tx.clone();
            let p = Player::spawn(self.volume, move |ev| {
                let _ = tx.send(AppEvent::Player(generation, ev));
            })?;
            self.player = Some(p);
            if self.speed != 1.0 {
                let speed = self.speed;
                if let Some(p) = self.player.as_mut() {
                    let _ = p.set_speed(speed);
                }
            }
        }
        Ok(self.player.as_mut().expect("player was just created"))
    }

    fn with_player(&mut self, f: impl Fn(&mut Player) -> Result<()>) -> Result<()> {
        match self.ensure_player().and_then(&f) {
            Ok(()) => Ok(()),
            Err(_) => {
                self.player = None;
                self.ensure_player().and_then(f)
            }
        }
    }

    fn on_player(&mut self, ev: PlayerEvent) {
        // While resolving the next track, mpv can still report events for
        // the previous one. Those must not update or advance the new track.
        if (self.want.is_some() || self.play_state == PlayState::Stopped)
            && matches!(
                &ev,
                PlayerEvent::Position(_)
                    | PlayerEvent::Duration(_)
                    | PlayerEvent::FileLoaded
                    | PlayerEvent::EndOfFile
                    | PlayerEvent::LoadError(_)
            )
        {
            return;
        }
        match ev {
            PlayerEvent::Position(Some(p)) => self.position = p,
            PlayerEvent::Position(None) => {}
            PlayerEvent::Duration(Some(d)) => self.duration = d,
            PlayerEvent::Duration(None) => {}
            PlayerEvent::Paused(p) => match (self.play_state, p) {
                (PlayState::Playing, true) => self.play_state = PlayState::Paused,
                (PlayState::Paused, false) => self.play_state = PlayState::Playing,
                _ => {}
            },
            PlayerEvent::Volume(v) => self.volume = v.round().clamp(0.0, 130.0) as u8,
            PlayerEvent::FileLoaded => {
                self.play_state = PlayState::Playing;
                self.fail_streak = 0;
                self.record_play();
                self.fire_hook(Event::SongStart);
                self.prefetch_next();
                if let Some((id, pos)) = self.resume.take() {
                    let ok = self.now_track().is_some_and(|t| {
                        t.id == id && t.duration.is_none_or(|d| pos < f64::from(d) - 1.0)
                    });
                    if ok && pos > 1.0 {
                        let _ = self.with_player(|p| p.seek_absolute(pos));
                        self.position = pos;
                    }
                }
            }
            PlayerEvent::EndOfFile => {
                if self.play_state != PlayState::Stopped {
                    self.fire_hook(Event::SongEnd);
                    if self.sleep == Some(Sleep::AfterSong) {
                        self.stop_playback();
                        self.info("Sleep timer: playback stopped");
                    } else {
                        self.advance(true);
                    }
                }
            }
            PlayerEvent::LoadError(msg) => {
                let name = self.now_track().map(Track::label).unwrap_or_default();
                self.fail_streak += 1;
                if self.fail_streak >= 3 {
                    self.stop_playback();
                    self.error(format!("Playback failed 3 times in a row: {msg}"));
                } else {
                    self.error(format!(
                        "Can't play \u{201c}{name}\u{201d} ({msg}) — skipping"
                    ));
                    self.advance(true);
                }
            }
            PlayerEvent::Died => {
                self.player = None;
                if self.play_state != PlayState::Stopped && self.want.is_none() {
                    self.play_state = PlayState::Stopped;
                    self.error("mpv exited unexpectedly; it will restart on next play");
                }
            }
        }
    }

    fn record_play(&mut self) {
        let Some(track) = self.now_track().cloned() else {
            return;
        };
        self.history_data.record(&track);
        if let Err(e) = self.history_data.save() {
            self.error(format!("Could not save history: {e:#}"));
        }
        if let Some(s) = self.scrobbler.as_mut() {
            s.start(&track);
        }
    }

    fn fetch_audio(&mut self, id: &str) {
        if self.fetching.as_deref() == Some(id) {
            return;
        }
        self.fetching = Some(id.to_string());
        let tx = self.tx.clone();
        let id = id.to_string();
        let audio = self.audio.clone();
        std::thread::spawn(move || {
            let result = player::fetch_audio(&id, &audio);
            let _ = tx.send(AppEvent::Audio { id, result });
        });
    }

    fn load_track(&mut self, id: &str, duration: Option<u32>) {
        self.want = Some(id.to_string());
        /* boot mpv while the stream URL resolves */
        let _ = self.ensure_player();
        let on_disk = if self.local.prefer_local || local::is_local_id(id) {
            local::path_for(id)
        } else {
            None
        };
        match on_disk.or_else(|| player::cached_audio(id)) {
            Some(path) => self.on_audio(id.to_string(), Ok(path)),
            None if local::is_local_id(id) => self.on_audio(
                id.to_string(),
                Err("This file is gone from your music folder (try :scan)".into()),
            ),
            None if self.audio.should_download(duration) => self.fetch_audio(id),
            None => self.resolve_stream(id),
        }
    }

    /* Start playing from the network right away; no full download first. */
    fn resolve_stream(&mut self, id: &str) {
        if self.resolving.as_deref() == Some(id) {
            return;
        }
        self.resolving = Some(id.to_string());
        let tx = self.tx.clone();
        let id = id.to_string();
        let audio = self.audio.clone();
        std::thread::spawn(move || {
            let result = player::resolve_stream(&id, &audio);
            let _ = tx.send(AppEvent::Stream { id, result });
        });
    }

    fn on_stream(&mut self, id: String, result: Result<player::Stream, String>) {
        if self.resolving.as_deref() == Some(id.as_str()) {
            self.resolving = None;
        }
        if self.want.as_deref() != Some(id.as_str()) {
            return;
        }
        self.want = None;
        match result {
            Ok(stream) => {
                if let Err(e) =
                    self.with_player(|p| p.load_with_agent(&stream.url, stream.user_agent))
                {
                    self.play_state = PlayState::Stopped;
                    self.error(format!("Playback failed: {e:#}"));
                }
            }
            Err(msg) => self.on_player(PlayerEvent::LoadError(msg)),
        }
    }

    fn on_audio(&mut self, id: String, result: Result<std::path::PathBuf, String>) {
        if self.fetching.as_deref() == Some(id.as_str()) {
            self.fetching = None;
        }
        if self.want.as_deref() != Some(id.as_str()) {
            return;
        }
        self.want = None;
        match result {
            Ok(path) => {
                let path = path.to_string_lossy().into_owned();
                if let Err(e) = self.with_player(|p| p.load(&path)) {
                    self.play_state = PlayState::Stopped;
                    self.error(format!("Playback failed: {e:#}"));
                }
            }
            Err(msg) => self.on_player(PlayerEvent::LoadError(msg)),
        }
    }

    fn prefetch_next(&mut self) {
        if self.shuffle || self.on_radio || self.fetching.is_some() {
            return;
        }
        let Some(next) = self.current.and_then(|c| self.queue.get(c + 1)) else {
            return;
        };
        let id = next.id.clone();
        if local::is_local_id(&id) || (self.local.prefer_local && local::path_for(&id).is_some()) {
            return;
        }
        if !self.audio.should_download(next.duration) {
            let audio = self.audio.clone();
            std::thread::spawn(move || player::warm_stream(&id, &audio));
            return;
        }
        if player::cached_audio(&id).is_none() {
            self.fetch_audio(&id);
        }
    }

    fn play_index(&mut self, i: usize) {
        self.start_track(i, false);
    }

    fn start_track(&mut self, i: usize, keep_resume: bool) {
        let Some(track) = self.queue.get(i).cloned() else {
            return;
        };
        if !keep_resume {
            self.resume = None;
        }
        self.on_radio = false;
        self.current = Some(i);
        self.played.insert(i);
        self.play_state = PlayState::Loading;
        self.position = match &self.resume {
            Some((id, pos)) if *id == track.id => *pos,
            _ => 0.0,
        };
        self.duration = track.duration.map_or(0.0, f64::from);
        self.info(format!("♪ {}", track.label()));
        self.load_track(&track.id, track.duration);
    }

    fn play_default(&mut self) {
        match self.play_state {
            PlayState::Paused => return self.set_pause(false),
            PlayState::Playing | PlayState::Loading => {
                return self.info("Already playing (use :next, :pause, or :play N)");
            }
            PlayState::Stopped => {}
        }
        if self.queue.is_empty() {
            match self.view {
                View::Results if !self.results.is_empty() => {
                    let i = self.selected().min(self.results.len() - 1);
                    self.play_result(i);
                }
                View::Playlists if !self.store.playlists.is_empty() => {
                    let i = self.selected();
                    self.activate_at(View::Playlists, i);
                }
                View::RecentlyPlayed | View::MostPlayed if self.len_of(self.view) > 0 => {
                    self.activate_at(self.view, self.selected());
                }
                _ => self.error("Nothing to play — search first with :search \"query\""),
            }
            return;
        }
        let i = if self.view == View::Queue {
            self.selected()
        } else {
            self.current.unwrap_or(0)
        };
        self.resume_radio = false;
        self.start_track(i.min(self.queue.len() - 1), true);
    }

    fn activate(&mut self) {
        let (v, i) = (self.view, self.selected());
        self.activate_at(v, i);
    }

    fn activate_at(&mut self, view: View, i: usize) {
        match view {
            View::Results => {
                if i < self.results.len() {
                    self.play_result(i);
                }
            }
            View::Queue => {
                if i < self.queue.len() {
                    self.resume_radio = false;
                    self.play_index(i);
                }
            }
            View::Playlists => {
                if self.in_playlist() {
                    if let Some(name) = self.open.clone() {
                        self.play_playlist_from(&name, i);
                    }
                } else if let Some(name) = self.playlist_name(i) {
                    self.play_playlist_from(&name, 0);
                }
            }
            View::RecentlyPlayed | View::MostPlayed => {
                let tracks = self.history_tracks(view == View::MostPlayed);
                if let Some(track) = tracks.get(i).cloned() {
                    self.play_history_track(track, view == View::MostPlayed);
                }
            }
        }
    }

    fn play_history_track(&mut self, track: Track, most_played: bool) {
        self.radio = self.history_tracks(most_played);
        self.radio_played.clear();
        let index = self
            .radio
            .iter()
            .position(|candidate| candidate.id == track.id)
            .unwrap_or(0);
        self.play_radio(index);
    }

    fn play_result(&mut self, i: usize) {
        if i >= self.results.len() {
            return;
        }
        self.radio = self.results.clone();
        self.radio_played.clear();
        self.play_radio(i);
    }

    fn play_radio(&mut self, i: usize) {
        let Some(track) = self.radio.get(i).cloned() else {
            return;
        };
        if !self.on_radio && self.current.is_some() {
            /* leaving the queue for a list: what is queued now counts as done,
            only songs added from here on play after this one */
            self.current = self.queue.len().checked_sub(1);
            self.played = (0..self.queue.len()).collect();
        }
        self.on_radio = true;
        self.resume_radio = true;
        self.result_cursor = Some(i);
        self.radio_played.insert(i);
        self.resume = None;
        self.play_state = PlayState::Loading;
        self.position = 0.0;
        self.duration = track.duration.map_or(0.0, f64::from);
        self.info(format!("♪ {}", track.label()));
        self.load_track(&track.id, track.duration);
    }

    fn set_pause(&mut self, pause: bool) {
        match self.play_state {
            PlayState::Stopped => return self.error("Nothing is playing"),
            PlayState::Loading => return,
            _ => {}
        }
        match self.with_player(|p| p.set_pause(pause)) {
            Ok(()) => {
                self.play_state = if pause {
                    PlayState::Paused
                } else {
                    PlayState::Playing
                };
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    fn toggle_pause(&mut self) {
        match self.play_state {
            PlayState::Playing => self.set_pause(true),
            PlayState::Paused => self.set_pause(false),
            PlayState::Loading => {}
            PlayState::Stopped => self.play_default(),
        }
    }

    fn stop_playback(&mut self) {
        self.want = None;
        self.resume = None;
        self.sleep = None;
        if let Some(p) = self.player.as_mut() {
            let _ = p.stop();
        }
        self.play_state = PlayState::Stopped;
        self.position = 0.0;
    }

    fn set_sleep(&mut self, arg: SleepArg) {
        match arg {
            SleepArg::Show => match self.sleep {
                Some(Sleep::AfterSong) => self.info("Playback will stop after this song"),
                Some(Sleep::At(_)) => {
                    let label = self.sleep_label().unwrap_or_default();
                    self.info(format!("Sleep timer: {label} left"));
                }
                None => self.info("No sleep timer set"),
            },
            SleepArg::Minutes(m) => {
                self.sleep = Some(Sleep::At(Instant::now() + Duration::from_secs(m * 60)));
                self.info(format!("Playback will stop in {m} min"));
            }
            SleepArg::AfterSong => {
                if self.play_state == PlayState::Stopped {
                    return self.error("Nothing is playing");
                }
                self.sleep = Some(Sleep::AfterSong);
                self.info("Playback will stop after this song");
            }
            SleepArg::Off => {
                let message = if self.sleep.take().is_some() {
                    "Sleep timer cancelled"
                } else {
                    "No sleep timer set"
                };
                self.info(message);
            }
        }
    }

    fn check_sleep(&mut self) {
        let Some(Sleep::At(at)) = self.sleep else {
            return;
        };
        if Instant::now() < at {
            return;
        }
        let was_playing = self.play_state != PlayState::Stopped;
        self.stop_playback();
        if was_playing {
            self.info("Sleep timer: playback stopped");
        }
    }

    pub fn sleep_label(&self) -> Option<String> {
        match self.sleep? {
            Sleep::AfterSong => Some("song".into()),
            Sleep::At(at) => {
                let secs = at.saturating_duration_since(Instant::now()).as_secs();
                Some(format!("{}m", secs.div_ceil(60)))
            }
        }
    }

    fn next(&mut self) {
        if self.queue.is_empty() && self.result_cursor.is_none() {
            return self.error("Queue is empty");
        }
        self.advance(false);
    }

    fn prev(&mut self) {
        if let Some(cursor) = self.result_cursor.filter(|_| self.on_radio) {
            if self.position > 3.0 {
                return self.seek(Amount::Abs(0.0));
            }
            if cursor > 0 {
                self.play_radio(cursor - 1);
            } else {
                self.seek(Amount::Abs(0.0));
            }
            return;
        }
        let Some(c) = self.current else {
            return self.error("Nothing is playing");
        };
        if self.position > 3.0 {
            return self.seek(Amount::Abs(0.0));
        }
        if c > 0 {
            self.play_index(c - 1);
        } else if self.repeat == RepeatMode::All && !self.queue.is_empty() {
            self.play_index(self.queue.len() - 1);
        } else {
            self.seek(Amount::Abs(0.0));
        }
    }

    fn rand_below(&mut self, n: usize) -> usize {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n.max(1)
    }

    fn advance(&mut self, auto: bool) {
        if auto && self.repeat == RepeatMode::One {
            if self.on_radio {
                if let Some(c) = self.result_cursor {
                    return self.play_radio(c);
                }
            } else if let Some(c) = self.current {
                return self.play_index(c);
            }
        }

        let len = self.queue.len();
        let wrap = self.repeat == RepeatMode::All && !(self.on_radio || self.resume_radio);
        let next = if len == 0 {
            None
        } else if self.shuffle {
            let mut pool: Vec<usize> = (0..len).filter(|i| !self.played.contains(i)).collect();
            if pool.is_empty() && wrap {
                self.played.clear();
                pool = (0..len).filter(|i| Some(*i) != self.current).collect();
                if pool.is_empty() {
                    pool = vec![0];
                }
            }
            if pool.is_empty() {
                None
            } else {
                let k = self.rand_below(pool.len());
                Some(pool[k])
            }
        } else {
            match self.current {
                Some(c) if c + 1 < len => Some(c + 1),
                Some(_) if wrap => Some(0),
                Some(_) => None,
                None => Some(0),
            }
        };
        match next {
            Some(i) => self.play_index(i),
            None => self.advance_radio(auto),
        }
    }

    fn advance_radio(&mut self, auto: bool) {
        let cursor = self
            .result_cursor
            .filter(|_| self.on_radio || self.resume_radio || self.autoplay);
        match cursor.and_then(|c| self.next_in_radio(c)) {
            Some(i) => self.play_radio(i),
            None if auto => {
                self.stop_playback();
                self.info("Finished playing");
            }
            None => self.info("End of the list"),
        }
    }

    fn next_in_radio(&mut self, cursor: usize) -> Option<usize> {
        let len = self.radio.len();
        if !self.shuffle {
            return match cursor + 1 {
                n if n < len => Some(n),
                _ if self.repeat == RepeatMode::All && len > 0 => Some(0),
                _ => None,
            };
        }
        let mut pool: Vec<usize> = (0..len)
            .filter(|i| !self.radio_played.contains(i))
            .collect();
        if pool.is_empty() && self.repeat == RepeatMode::All {
            self.radio_played.clear();
            pool = (0..len).filter(|&i| i != cursor).collect();
            if pool.is_empty() {
                pool = vec![cursor];
            }
        }
        if pool.is_empty() {
            return None;
        }
        let k = self.rand_below(pool.len());
        Some(pool[k])
    }

    fn seek(&mut self, amount: Amount) {
        if !matches!(self.play_state, PlayState::Playing | PlayState::Paused) {
            return self.error("Nothing is playing");
        }
        let position = match amount {
            Amount::Delta(d) => (self.position + d).max(0.0),
            Amount::Abs(a) => a,
        };
        let value = match amount {
            Amount::Delta(d) => d,
            Amount::Abs(a) => a,
        };
        if !value.is_finite() || !position.is_finite() || position < 0.0 {
            return self.error("Seek position is out of range");
        }
        let r = match amount {
            Amount::Delta(d) => self.with_player(|p| p.seek_relative(d)),
            Amount::Abs(a) => self.with_player(|p| p.seek_absolute(a)),
        };
        match r {
            Ok(()) => {
                self.position = position;
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    fn set_volume(&mut self, amount: Amount) {
        let v = match amount {
            Amount::Abs(a) => a,
            Amount::Delta(d) => self.volume as f64 + d,
        }
        .round()
        .clamp(0.0, 100.0) as u8;
        self.volume = v;
        if let Some(p) = self.player.as_mut() {
            if let Err(e) = p.set_volume(v) {
                return self.error(format!("{e:#}"));
            }
        }
        self.info(format!("Volume: {v}%"));
    }

    fn set_speed(&mut self, amount: Amount) {
        let v = match amount {
            Amount::Abs(a) => a,
            Amount::Delta(d) => self.speed + d,
        };
        if !v.is_finite() {
            return self.error("Speed is out of range");
        }
        let v = ((v.clamp(0.25, 4.0)) * 100.0).round() / 100.0;
        self.speed = v;
        if let Some(p) = self.player.as_mut() {
            if let Err(e) = p.set_speed(v) {
                return self.error(format!("{e:#}"));
            }
        }
        self.info(format!("Speed: {v}x"));
    }

    fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.played.clear();
        if let Some(c) = self.current {
            self.played.insert(c);
        }
        self.radio_played.clear();
        if let Some(c) = self.result_cursor {
            self.radio_played.insert(c);
        }
        self.info(format!(
            "Shuffle: {}",
            if self.shuffle { "on" } else { "off" }
        ));
    }

    fn cycle_repeat(&mut self) {
        self.repeat = self.repeat.cycle();
        self.info(format!("Repeat: {}", self.repeat.label()));
    }

    fn enqueue(&mut self, t: Track) {
        let label = t.label();
        self.queue.push(t);
        self.info(format!("Queued: {label}"));
    }

    fn add_selected(&mut self) {
        let i = self.selected();
        match self.view {
            View::Results => match self.results.get(i).cloned() {
                Some(t) => self.enqueue(t),
                None => self.error("No result selected"),
            },
            View::Playlists if self.in_playlist() => {
                let track = self
                    .open
                    .as_ref()
                    .and_then(|n| self.store.playlists.get(n))
                    .and_then(|l| l.get(i))
                    .cloned();
                match track {
                    Some(t) => self.enqueue(t),
                    None => self.error("No track selected"),
                }
            }
            View::Playlists => match self.playlist_name(i) {
                Some(n) => self.load_playlist(&n, false),
                None => self.error("No playlist selected"),
            },
            View::RecentlyPlayed | View::MostPlayed => match self.selected_track() {
                Some(t) => self.enqueue(t),
                None => self.error("No history entry selected"),
            },
            View::Queue => self.info("Already in the queue"),
        }
    }

    fn add_all_results(&mut self) {
        if self.results.is_empty() {
            return self.error("No results to add");
        }
        let n = self.results.len();
        self.queue.extend(self.results.iter().cloned());
        self.info(format!("Queued {n} tracks"));
    }

    fn play_all_results(&mut self) {
        if self.results.is_empty() {
            return self.error("No results to play");
        }
        let start = if self.view == View::Results {
            self.selected()
        } else {
            0
        };
        self.play_result(start.min(self.results.len() - 1));
    }

    fn clear_queue(&mut self) {
        self.queue.clear();
        self.current = None;
        self.played.clear();
        if !self.on_radio {
            self.stop_playback();
        }
        self.states[View::Queue.idx()].select(None);
        self.info("Cleared queue");
    }

    fn remove_from_queue(&mut self, i: usize) {
        if i >= self.queue.len() {
            return self.error("No such queue entry");
        }
        let removed = self.queue.remove(i);
        // Keep shuffle history attached to the same songs after indices shift.
        self.played = self
            .played
            .iter()
            .filter_map(|&index| match index.cmp(&i) {
                std::cmp::Ordering::Less => Some(index),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(index - 1),
            })
            .collect();
        let active = self.play_state != PlayState::Stopped;
        match self.current {
            Some(c) if c == i && self.on_radio => self.current = i.checked_sub(1),
            Some(c) if c == i => {
                if self.queue.is_empty() {
                    self.current = None;
                    self.stop_playback();
                } else if active {
                    self.play_index(i.min(self.queue.len() - 1));
                } else {
                    self.current = Some(i.min(self.queue.len() - 1));
                }
            }
            Some(c) if c > i => self.current = Some(c - 1),
            _ => {}
        }
        let sel = self.states[View::Queue.idx()].selected().unwrap_or(0);
        let len = self.queue.len();
        self.states[View::Queue.idx()].select(if len == 0 {
            None
        } else {
            Some(sel.min(len - 1))
        });
        self.info(format!("Removed: {}", removed.label()));
    }

    fn move_queue_item(&mut self, dir: isize) {
        if self.view != View::Queue {
            return;
        }
        let i = self.selected();
        let j = i as isize + dir;
        if i >= self.queue.len() || j < 0 || j as usize >= self.queue.len() {
            return;
        }
        let j = j as usize;
        self.queue.swap(i, j);
        self.played = self
            .played
            .iter()
            .map(|&index| {
                if index == i {
                    j
                } else if index == j {
                    i
                } else {
                    index
                }
            })
            .collect();
        if self.current == Some(i) {
            self.current = Some(j);
        } else if self.current == Some(j) {
            self.current = Some(i);
        }
        self.set_selected(j);
    }

    fn delete_selected(&mut self) {
        let i = self.selected();
        match self.view {
            View::Queue => self.remove_from_queue(i),
            View::Playlists if self.in_playlist() => self.remove_playlist_track(i),
            View::Playlists => {
                if let Some(name) = self.playlist_name(i) {
                    self.pending_delete = Some(name);
                    self.mode = Mode::ConfirmDelete;
                }
            }
            View::Results => {
                self.info("Results can't be deleted — they are replaced by the next search")
            }
            View::RecentlyPlayed | View::MostPlayed => {
                self.info("History entries are kept for play counts and cannot be deleted")
            }
        }
    }

    /// Rebuild the local playlist from the music folder and keep the cursor valid.
    fn rescan_local(&mut self) -> Result<usize, String> {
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
    fn scan_command(&mut self) {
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
    fn is_read_only(&mut self, name: &str) -> bool {
        let local = self.store.is_local(name);
        if local {
            self.error(format!(
                "\u{201c}{name}\u{201d} mirrors your music folder and can't be changed here"
            ));
        }
        local
    }

    fn persist(&mut self) -> bool {
        match self.store.save() {
            Ok(()) => true,
            Err(e) => {
                self.error(format!("Could not save playlists: {e:#}"));
                false
            }
        }
    }

    fn save_playlist(&mut self, name: &str, force: bool) {
        if self.queue.is_empty() {
            return self.error("Queue is empty — nothing to save");
        }
        let key = self
            .store
            .resolve_exact(name)
            .unwrap_or_else(|| name.to_string());
        if self.is_read_only(&key) {
            return;
        }
        let exists = self
            .store
            .playlists
            .get(&key)
            .is_some_and(|l| !l.is_empty());
        if exists && !force {
            return self.error(format!(
                "Playlist \u{201c}{key}\u{201d} already exists. :save! {key} replaces it, :append {key} adds the queue to the end"
            ));
        }
        let n = self.queue.len();
        self.store.playlists.insert(key.clone(), self.queue.clone());
        if self.persist() {
            self.info(format!(
                "Saved {n} tracks to playlist \u{201c}{key}\u{201d}"
            ));
        }
    }

    fn save_results_as_playlist(&mut self, name: Option<String>) {
        if self.results.is_empty() {
            return self.error("No results to save — search or open an album first");
        }
        let target_name = match name {
            Some(n) if !n.trim().is_empty() => n.trim().to_string(),
            _ => {
                if let Some(rest) = self.results_title.strip_prefix("Album: ") {
                    rest.trim().to_string()
                } else if let Some(rest) = self.results_title.strip_prefix("Playlist: ") {
                    rest.trim().to_string()
                } else if let Some(album) = self.results.iter().find_map(|t| t.album.as_deref()) {
                    album.to_string()
                } else {
                    return self.error(
                        "No album name found; usage: :savealbum <name> or :saveresults <name>",
                    );
                }
            }
        };
        let n = self.results.len();
        let key = self
            .store
            .resolve_exact(&target_name)
            .unwrap_or(target_name);
        if self.is_read_only(&key) {
            return;
        }
        self.store
            .playlists
            .insert(key.clone(), self.results.clone());
        if self.persist() {
            self.info(format!(
                "Saved {n} tracks to playlist \u{201c}{key}\u{201d}"
            ));
            let sel = self.selected();
            self.set_selected(sel);
        }
    }

    /// Likes or unlikes `track`; `None` for `want` flips its current state.
    fn set_like(&mut self, track: Option<Track>, want: Option<bool>) {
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

    fn add_to_playlist(&mut self, name: &str) {
        let i = self.selected();
        let track = match self.view {
            View::Results => self.results.get(i).cloned(),
            View::Queue => self.queue.get(i).cloned(),
            View::Playlists => self
                .open
                .as_ref()
                .and_then(|n| self.store.playlists.get(n))
                .and_then(|l| l.get(i))
                .cloned(),
            View::RecentlyPlayed | View::MostPlayed => self.selected_track(),
        };
        let Some(track) = track else {
            return self.error("Select a track in Results or Queue first");
        };
        let key = self
            .store
            .resolve_exact(name)
            .unwrap_or_else(|| name.to_string());
        if self.is_read_only(&key) {
            return;
        }
        let list = self.store.playlists.entry(key.clone()).or_default();
        if list.iter().any(|t| t.id == track.id) {
            return self.info(format!("Already in \u{201c}{key}\u{201d}"));
        }
        let label = track.label();
        list.push(track);
        if self.persist() {
            self.info(format!("Added {label} to \u{201c}{key}\u{201d}"));
        }
    }

    fn load_playlist(&mut self, name: &str, replace: bool) {
        let Some(tracks) = self.store.playlists.get(name).cloned() else {
            return self.error(format!("no playlist named '{name}'"));
        };
        if tracks.is_empty() {
            return self.error(format!("Playlist \u{201c}{name}\u{201d} is empty"));
        }
        let n = tracks.len();
        if replace {
            self.queue = tracks;
            self.played.clear();
            self.current = None;
            self.result_cursor = None;
            self.resume_radio = false;
            self.states[View::Queue.idx()].select(Some(0));
            self.play_index(0);
            self.info(format!(
                "Playing playlist \u{201c}{name}\u{201d} ({n} tracks)"
            ));
        } else {
            self.queue.extend(tracks);
            self.info(format!(
                "Appended \u{201c}{name}\u{201d} ({n} tracks) to the queue"
            ));
        }
    }

    fn open_selected_playlist(&mut self) {
        let Some(name) = self.playlist_name(self.selected()) else {
            return;
        };
        let len = self.store.playlists.get(&name).map_or(0, |l| l.len());
        self.clear_filter();
        self.open = Some(name);
        self.pl_state.select(if len == 0 { None } else { Some(0) });
    }

    fn close_playlist(&mut self) {
        self.clear_filter();
        self.open = None;
    }

    fn play_playlist_from(&mut self, name: &str, i: usize) {
        let Some(tracks) = self.store.playlists.get(name).cloned() else {
            return self.error(format!("no playlist named '{name}'"));
        };
        if tracks.is_empty() {
            return self.error(format!("Playlist \u{201c}{name}\u{201d} is empty"));
        }
        let i = i.min(tracks.len() - 1);
        self.radio = tracks;
        self.radio_played.clear();
        self.play_radio(i);
    }

    fn remove_playlist_track(&mut self, i: usize) {
        let Some(name) = self.open.clone() else {
            return;
        };
        if self.is_read_only(&name) {
            return;
        }
        let removed = {
            let Some(list) = self.store.playlists.get_mut(&name) else {
                return;
            };
            if i >= list.len() {
                None
            } else {
                let t = list.remove(i);
                Some((t, list.len()))
            }
        };
        let Some((track, len)) = removed else {
            return self.error("No track selected");
        };
        self.pl_state
            .select(if len == 0 { None } else { Some(i.min(len - 1)) });
        if self.persist() {
            self.info(format!(
                "Removed from \u{201c}{name}\u{201d}: {}",
                track.label()
            ));
        }
    }

    fn move_item(&mut self, dir: isize) {
        if self.filter_active() {
            return self.info("Clear the filter before reordering");
        }
        if self.in_playlist() {
            return self.move_playlist_track(dir);
        }
        self.move_queue_item(dir);
    }

    fn move_playlist_track(&mut self, dir: isize) {
        let Some(name) = self.open.clone() else {
            return;
        };
        if self.is_read_only(&name) {
            return;
        }
        let i = self.selected();
        let j = i as isize + dir;
        let moved = match self.store.playlists.get_mut(&name) {
            Some(list) if j >= 0 && (j as usize) < list.len() && i < list.len() => {
                list.swap(i, j as usize);
                true
            }
            _ => false,
        };
        if moved {
            self.set_selected(j as usize);
            self.persist();
        }
    }

    fn delete_playlist(&mut self, name: &str) {
        if self.is_read_only(name) {
            return;
        }
        if self.store.playlists.remove(name).is_some() && self.persist() {
            if self.open.as_deref() == Some(name) {
                self.open = None;
            }
            self.info(format!("Deleted playlist \u{201c}{name}\u{201d}"));
            let sel = self.selected();
            self.set_selected(sel);
        }
    }

    fn rename_playlist(&mut self, name: &str, new_name: &str) {
        if name == LIKED_SONGS {
            return self.error("Liked Songs can't be renamed");
        }
        if self.is_read_only(name) {
            return;
        }
        if self
            .store
            .resolve_exact(new_name)
            .is_some_and(|n| n != name)
        {
            return self.error(format!(
                "Playlist \u{201c}{new_name}\u{201d} already exists"
            ));
        }
        let Some(tracks) = self.store.playlists.remove(name) else {
            return self.error(format!(
                "There is no playlist called \u{201c}{name}\u{201d}"
            ));
        };
        self.store.playlists.insert(new_name.to_string(), tracks);
        if self.view == View::Playlists && !self.in_playlist() {
            let idx = self.store.names().iter().position(|n| *n == new_name);
            if let Some(i) = idx {
                self.set_selected(i);
            }
        }
        if self.persist() {
            self.info(format!(
                "Renamed \u{201c}{name}\u{201d} to \u{201c}{new_name}\u{201d}"
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Keys;
    use std::sync::mpsc;

    fn track(id: &str, title: &str) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: "Artist".into(),
            artists: Vec::new(),
            album: None,
            duration: Some(100),
        }
    }

    fn press(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn check_downloads(app: &mut App) {
        let playing = track("playing0001", "Playing");
        let selected = track("selected001", "Selected");
        let buffered = track("buffered001", "Buffered");
        app.keymap = Keymap::default();
        app.pending.clear();
        app.mode = Mode::Normal;
        app.view = View::Results;
        app.on_radio = false;
        app.queue = vec![playing.clone()];
        app.current = Some(0);
        app.results = vec![selected.clone()];
        app.buffered = vec![buffered.clone()];
        app.set_selected(0);
        assert_eq!(
            app.download_tracks(DownloadTarget::Current)
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&playing)
        );
        assert_eq!(
            app.download_tracks(DownloadTarget::Selected)
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&selected)
        );
        assert_eq!(
            app.download_tracks(DownloadTarget::All).unwrap(),
            [selected.clone(), buffered]
        );

        app.view = View::Queue;
        assert_eq!(
            app.download_tracks(DownloadTarget::All).unwrap().as_slice(),
            std::slice::from_ref(&playing)
        );
        app.store.playlists.clear();
        app.store
            .playlists
            .insert("Downloads".into(), vec![selected.clone()]);
        app.view = View::Playlists;
        app.open = None;
        app.set_selected(0);
        assert!(app.download_tracks(DownloadTarget::Selected).is_err());
        assert_eq!(
            app.download_tracks(DownloadTarget::All).unwrap().as_slice(),
            std::slice::from_ref(&selected)
        );
        app.open_menu();
        assert!(app
            .menu_items
            .iter()
            .any(|item| item.action == MenuAction::DownloadAll));
        app.close_menu();
        app.open_selected_playlist();
        assert_eq!(
            app.download_tracks(DownloadTarget::Selected)
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&selected)
        );
        assert_eq!(
            app.download_tracks(DownloadTarget::All).unwrap(),
            [selected]
        );
        app.open_menu();
        assert!(app
            .menu_items
            .iter()
            .any(|item| item.action == MenuAction::Download));
        app.close_menu();

        app.audio.download_dir.clear();
        for mode in [
            Mode::Normal,
            Mode::Lyrics,
            Mode::LyricsArtwork,
            Mode::LyricsStage,
            Mode::LyricsCard,
        ] {
            app.mode = mode;
            app.status = None;
            press(app, KeyCode::Char('D'));
            assert!(app
                .status
                .as_ref()
                .is_some_and(|status| status.level == Level::Error));
            assert!(app.download_status.is_none());
        }
        app.mode = Mode::Normal;
        app.audio = Audio::default();
        app.download_status = Some("Downloading 1/2".into());
        app.start_download(|| panic!("must not start overlapping batches"));
        assert!(app
            .status
            .as_ref()
            .unwrap()
            .text
            .contains("already running"));

        app.busy = Some("Searching".into());
        app.on_event(AppEvent::DownloadProgress {
            completed: 1,
            total: 2,
        });
        assert_eq!(app.download_status.as_deref(), Some("Downloading 2/2"));
        app.on_event(AppEvent::DownloadFinished {
            directory: "downloads".into(),
            result: Ok(download::Summary {
                saved: 1,
                failed: 1,
                first_error: Some("unavailable".into()),
            }),
        });
        assert!(app.download_status.is_none());
        assert_eq!(app.busy.as_deref(), Some("Searching"));
        assert!(app.status.as_ref().unwrap().text.contains("failed 1"));
        assert_eq!(app.queue, [playing]);
        assert_eq!(app.current, Some(0));

        let (tx, rx) = mpsc::channel();
        let old_tx = std::mem::replace(&mut app.tx, tx);
        app.start_download(|| Err("offline".into()));
        assert!(app.download_status.is_some());
        app.on_event(rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
        assert!(app.download_status.is_none());
        assert_eq!(
            app.status.as_ref().unwrap().text,
            "Download failed: offline"
        );
        app.tx = old_tx;
        app.current = None;
        assert!(app.download_tracks(DownloadTarget::Current).is_err());
        app.view = View::Results;
        app.results.clear();
        app.buffered.clear();
        assert!(app.download_tracks(DownloadTarget::All).is_err());
    }

    fn check_artist_popup(app: &mut App) {
        let mut t = track("zzzzzzzzzzz", "Duet");
        t.artist = "A & B".into();
        app.results = vec![t];
        app.states[View::Results.idx()].select(Some(0));
        app.view = View::Results;

        app.go_to_artist();
        assert!(app.mode == Mode::ArtistPick);
        assert_eq!(app.artist_opts, ["A", "B", "A & B"]);
        press(app, KeyCode::Down);
        assert_eq!(app.artist_sel, 1);
        press(app, KeyCode::Esc);
        assert!(app.mode == Mode::Normal);
        assert!(app.artist_opts.is_empty());
    }

    fn check_paging(app: &mut App) {
        let tracks: Vec<Track> = (0..25)
            .map(|i| track(&format!("{i:011}"), &format!("Song {i}")))
            .collect();
        let page = Page {
            tracks,
            next: Some("token".into()),
        };
        app.search_id = 7;
        app.on_event(AppEvent::Results {
            id: 7,
            title: "Search: x".into(),
            result: Ok(page),
        });
        assert_eq!((app.results.len(), app.buffered.len()), (20, 5));

        app.on_tick();
        assert_eq!(app.results.len(), 20);
        app.states[View::Results.idx()].select(Some(18));
        app.load_more();
        assert_eq!((app.results.len(), app.buffered.len()), (25, 0));

        app.next_page = None;
        app.load_more();
        assert_eq!(app.results.len(), 25);

        app.on_event(AppEvent::More {
            generation: app.results_gen,
            result: Ok(Page {
                tracks: vec![
                    app.results[24].clone(),
                    track("99999999999", "New song"),
                    track("99999999999", "Duplicate in same page"),
                ],
                next: None,
            }),
        });
        assert_eq!(app.results.len() + app.buffered.len(), 26);
        assert_eq!(app.results.last().unwrap().title, "New song");

        app.next_page = Some("repeat".into());
        app.on_event(AppEvent::More {
            generation: app.results_gen,
            result: Ok(Page {
                tracks: vec![app.results[0].clone()],
                next: Some("repeat".into()),
            }),
        });
        assert!(app.next_page.is_none());
    }

    fn now_title(app: &App) -> Option<&str> {
        app.now_track().map(|t| t.title.as_str())
    }

    fn check_pending_playback_events(app: &mut App) {
        app.queue = vec![track("aaaaaaaaaaa", "A"), track("bbbbbbbbbbb", "B")];
        app.current = Some(0);
        app.on_radio = false;
        app.want = Some("aaaaaaaaaaa".into());
        app.play_state = PlayState::Loading;
        app.position = 0.0;
        app.duration = 100.0;
        app.fail_streak = 0;
        let recorded = app.history_data.entries.len();
        app.on_player(PlayerEvent::EndOfFile);
        app.on_player(PlayerEvent::Position(Some(90.0)));
        app.on_player(PlayerEvent::Duration(Some(500.0)));
        app.on_player(PlayerEvent::FileLoaded);
        app.on_player(PlayerEvent::LoadError("previous track failed".into()));
        assert_eq!(app.current, Some(0));
        assert!(app.play_state == PlayState::Loading);
        assert_eq!(
            (app.position, app.duration, app.fail_streak),
            (0.0, 100.0, 0)
        );
        assert_eq!(app.history_data.entries.len(), recorded);

        app.on_player(PlayerEvent::Died);
        assert!(app.play_state == PlayState::Loading);
        app.resume = Some(("aaaaaaaaaaa".into(), 25.0));
        app.stop_playback();
        app.on_player(PlayerEvent::FileLoaded);
        app.on_player(PlayerEvent::EndOfFile);
        assert!(app.play_state == PlayState::Stopped);
        assert!(app.want.is_none() && app.resume.is_none());
        assert_eq!(app.history_data.entries.len(), recorded);
    }

    fn check_sleep_timer(app: &mut App) {
        app.queue = vec![track("aaaaaaaaaaa", "A"), track("bbbbbbbbbbb", "B")];
        app.current = Some(0);
        app.on_radio = false;
        app.want = None;
        app.play_state = PlayState::Playing;

        app.run_command("sleep 30");
        assert!(matches!(app.sleep, Some(Sleep::At(_))));
        assert!(app.sleep_label().is_some_and(|l| l.ends_with('m')));
        app.run_command("sleep off");
        assert!(app.sleep.is_none());

        app.sleep = Some(Sleep::At(Instant::now()));
        app.check_sleep();
        assert!(app.play_state == PlayState::Stopped);
        assert!(app.sleep.is_none());

        app.run_command("sleep song");
        assert!(app.sleep.is_none());

        app.play_state = PlayState::Playing;
        app.run_command("sleep song");
        assert_eq!(app.sleep, Some(Sleep::AfterSong));
        app.on_player(PlayerEvent::EndOfFile);
        assert!(app.play_state == PlayState::Stopped);
        assert!(app.sleep.is_none());
    }

    fn check_playlist_playback(app: &mut App) {
        app.queue.clear();
        app.current = None;
        app.played.clear();
        app.store.playlists.insert(
            "run".into(),
            vec![
                track("rrrrrrrrrr1", "R1"),
                track("rrrrrrrrrr2", "R2"),
                track("rrrrrrrrrr3", "R3"),
            ],
        );

        app.set_view(View::Playlists);
        app.open = Some("run".into());
        app.pl_state.select(Some(0));
        press(app, KeyCode::Enter);
        assert!(app.queue.is_empty());
        assert_eq!(now_title(app), Some("R1"));

        app.enqueue(track("qqqqqqqqqq1", "Q1"));
        app.advance(true);
        assert_eq!(now_title(app), Some("Q1"));
        app.advance(true);
        assert_eq!(now_title(app), Some("R2"));
        app.advance(true);
        assert_eq!(now_title(app), Some("R3"));
        assert_eq!(app.queue.len(), 1);

        app.repeat = RepeatMode::All;
        app.advance(true);
        assert_eq!(now_title(app), Some("R1"));
        app.repeat = RepeatMode::Off;

        app.open = None;
        let i = app.store.playlists.keys().position(|k| k == "run").unwrap();
        app.activate_at(View::Playlists, i);
        assert_eq!(now_title(app), Some("R1"));
        assert_eq!(app.queue.len(), 1);

        app.shuffle = true;
        app.advance(true);
        let first = app.result_cursor.unwrap();
        app.advance(true);
        let second = app.result_cursor.unwrap();
        assert!(first != 0 && second != 0 && first != second);
        app.advance(true);
        assert_eq!(app.result_cursor, Some(second));
        app.shuffle = false;
    }

    fn check_custom_keys(app: &mut App) {
        let custom = [
            ("move_down", Keys::Many(vec!["e".into()])),
            ("go_top", Keys::One("zz".into())),
            ("quit", Keys::One("Q".into())),
        ];
        let custom = custom.into_iter().map(|(k, v)| (k.into(), v)).collect();
        app.keymap = Keymap::build(&custom).unwrap();

        app.results = (0..5).map(|i| track(&format!("{i:011}"), "T")).collect();
        app.view = View::Results;
        app.states[View::Results.idx()].select(Some(0));

        press(app, KeyCode::Char('j'));
        assert_eq!(app.selected(), 0);
        press(app, KeyCode::Char('e'));
        assert_eq!(app.selected(), 1);
        press(app, KeyCode::Char('2'));
        press(app, KeyCode::Char('e'));
        assert_eq!(app.selected(), 3);
        press(app, KeyCode::Char('z'));
        assert!(app.count.is_none() && !app.pending.is_empty());
        press(app, KeyCode::Char('z'));
        assert_eq!(app.selected(), 0);
        assert!(app.pending.is_empty());

        press(app, KeyCode::Char('q'));
        assert!(!app.should_quit);
        press(app, KeyCode::Char('Q'));
        assert!(app.should_quit);
        app.should_quit = false;
        app.keymap = Keymap::default();
    }

    fn check_likes(app: &mut App) {
        app.keymap = Keymap::default();
        app.pending.clear();
        app.count = None;
        app.mode = Mode::Normal;
        app.on_radio = false;
        app.store.playlists.clear();
        app.results = vec![track("aaaaaaaaaaa", "A"), track("bbbbbbbbbbb", "B")];
        app.set_view(View::Results);
        app.set_selected(0);

        // `f` likes the highlighted song and pressing it again unlikes it
        press(app, KeyCode::Char('f'));
        assert!(app.store.is_liked("aaaaaaaaaaa"));
        assert!(!app.store.is_liked("bbbbbbbbbbb"));
        press(app, KeyCode::Char('f'));
        assert!(!app.store.is_liked("aaaaaaaaaaa"));

        // the commands are not toggles
        app.run_command("like");
        app.run_command("like");
        assert_eq!(app.store.playlists[LIKED_SONGS].len(), 1);
        app.run_command("unlike");
        app.run_command("unlike");
        assert!(app.store.playlists[LIKED_SONGS].is_empty());

        app.run_command("like");

        // the song menu offers the opposite of the current state
        app.set_selected(1);
        press(app, KeyCode::Char('G'));
        assert!(app
            .menu_items
            .iter()
            .any(|i| i.action == MenuAction::Like && i.label == "Like"));
        press(app, KeyCode::Char('f'));
        assert!(app.mode == Mode::Normal && app.store.is_liked("bbbbbbbbbbb"));
        press(app, KeyCode::Char('G'));
        assert!(app
            .menu_items
            .iter()
            .any(|i| i.action == MenuAction::Like && i.label == "Unlike"));
        press(app, KeyCode::Esc);

        // Liked Songs is listed first, and unliking inside it drops the row
        app.store.playlists.insert("Ambient".into(), Vec::new());
        assert_eq!(app.playlist_name(0).as_deref(), Some(LIKED_SONGS));
        app.set_view(View::Playlists);
        app.open = Some(LIKED_SONGS.into());
        app.pl_state.select(Some(1));
        press(app, KeyCode::Char('f'));
        assert_eq!(app.store.playlists[LIKED_SONGS].len(), 1);
        assert_eq!(app.pl_state.selected(), Some(0));
        press(app, KeyCode::Char('f'));
        assert!(app.store.playlists[LIKED_SONGS].is_empty());
        assert_eq!(app.pl_state.selected(), None);

        // on the playlist list nothing is highlighted, so the playing song is used,
        // and so it is in the fullscreen lyrics view
        app.open = None;
        app.queue = vec![track("ccccccccccc", "C")];
        app.current = Some(0);
        app.run_command("like");
        assert!(app.store.is_liked("ccccccccccc"));
        app.mode = Mode::Lyrics;
        press(app, KeyCode::Char('f'));
        assert!(!app.store.is_liked("ccccccccccc"));
        app.mode = Mode::Normal;

        // the first like creates Liked Songs at the top, and the cursor stays on its playlist
        app.store.playlists.clear();
        app.store.playlists.insert("Ambient".into(), Vec::new());
        let names = app.store.names();
        let ambient = names.iter().position(|n| *n == "Ambient").unwrap();
        app.set_selected(ambient);
        app.run_command("like");
        assert_eq!(app.playlist_name(0).as_deref(), Some(LIKED_SONGS));
        assert_eq!(
            app.playlist_name(app.selected()).as_deref(),
            Some("Ambient")
        );

        app.queue.clear();
        app.current = None;
        app.run_command("like");
        assert_eq!(app.status.as_ref().unwrap().text, "No song selected");
    }

    #[test]
    fn playlist_drill_in() {
        let dir = std::env::temp_dir().join(format!("drift-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("DRIFT_CONFIG_DIR", &dir);
        std::env::set_var("DRIFT_STATE_DIR", &dir);

        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(tx);
        app.store.playlists.insert(
            "mix".into(),
            vec![
                track("aaaaaaaaaaa", "A"),
                track("bbbbbbbbbbb", "B"),
                track("ccccccccccc", "C"),
            ],
        );
        app.store
            .playlists
            .insert("other".into(), vec![track("ddddddddddd", "D")]);

        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.view, View::Playlists);
        assert!(!app.in_playlist());

        press(&mut app, KeyCode::Right);
        assert!(app.in_playlist());
        assert_eq!(app.open.as_deref(), Some("mix"));
        assert_eq!(app.selected(), 0);

        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.selected(), 2);
        press(&mut app, KeyCode::Down);
        assert_eq!(app.selected(), 2);

        press(&mut app, KeyCode::Char('K'));
        let ids: Vec<&str> = app.store.playlists["mix"]
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(ids, ["aaaaaaaaaaa", "ccccccccccc", "bbbbbbbbbbb"]);
        assert_eq!(app.selected(), 1);

        press(&mut app, KeyCode::Char('x'));
        let ids: Vec<&str> = app.store.playlists["mix"]
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(ids, ["aaaaaaaaaaa", "bbbbbbbbbbb"]);
        assert_eq!(app.selected(), 1);

        press(&mut app, KeyCode::Char('d'));
        press(&mut app, KeyCode::Char('d'));
        assert_eq!(app.store.playlists["mix"].len(), 1);
        assert_eq!(app.selected(), 0);

        assert_eq!(app.store.playlists.len(), 2);
        let saved = std::fs::read_to_string(dir.join("drift").join("playlists.json")).unwrap();
        assert!(saved.contains("aaaaaaaaaaa") && !saved.contains("bbbbbbbbbbb"));

        press(&mut app, KeyCode::Char('a'));
        assert_eq!(app.queue.len(), 1);
        press(&mut app, KeyCode::Left);
        assert!(!app.in_playlist());
        assert_eq!(app.open, None);
        assert_eq!(app.store.playlists.len(), 2);

        press(&mut app, KeyCode::Right);
        assert!(app.in_playlist());
        press(&mut app, KeyCode::Esc);
        assert!(!app.in_playlist());

        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.open, None);

        app.set_view(View::Playlists);
        press(&mut app, KeyCode::Char('x'));
        assert!(app.mode == Mode::ConfirmDelete);
        press(&mut app, KeyCode::Char('n'));
        assert!(app.mode == Mode::Normal);
        assert_eq!(app.store.playlists.len(), 2);
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('y'));
        assert_eq!(app.store.playlists.len(), 1);

        check_artist_popup(&mut app);
        check_paging(&mut app);
        check_custom_keys(&mut app);

        app.run_command("remove");
        assert_eq!(app.queue.len(), 1);

        check_pending_playback_events(&mut app);
        check_sleep_timer(&mut app);
        check_playlist_playback(&mut app);

        // Test savealbum and saveresults
        let mut t1 = track("song1111111", "Dreams");
        t1.album = Some("Rumours".into());
        let mut t2 = track("song2222222", "Go Your Own Way");
        t2.album = Some("Rumours".into());
        app.results = vec![t1.clone(), t2.clone()];
        app.results_title = "Album: Rumours".into();
        app.view = View::Results;

        // :savealbum with no args uses album name from results_title
        app.run_command("savealbum");
        assert_eq!(app.store.playlists.get("Rumours").map(Vec::len), Some(2));

        // :savealbum with custom name
        app.run_command(r#"savealbum "Fleetwood Mac - Rumours""#);
        assert_eq!(
            app.store
                .playlists
                .get("Fleetwood Mac - Rumours")
                .map(Vec::len),
            Some(2)
        );

        // :saveresults with custom name
        app.run_command(r#"saveresults "Classic Hits""#);
        assert_eq!(
            app.store.playlists.get("Classic Hits").map(Vec::len),
            Some(2)
        );

        // Test AppEvent::SavePlaylist background event
        app.on_event(AppEvent::SavePlaylist {
            name: "Background Album".into(),
            result: Ok(vec![track("bg111111111", "BG Track")]),
        });
        assert_eq!(
            app.store.playlists.get("Background Album").map(Vec::len),
            Some(1)
        );

        check_downloads(&mut app);

        app.view = View::Queue;
        app.open = None;
        app.on_radio = false;
        app.play_state = PlayState::Stopped;
        app.queue = vec![
            track("aaaaaaaaaaa", "A"),
            track("bbbbbbbbbbb", "B"),
            track("ccccccccccc", "C"),
        ];
        app.current = Some(1);
        app.played = HashSet::from([0, 1]);
        app.set_selected(1);
        app.move_queue_item(1);
        assert_eq!(app.current, Some(2));
        assert_eq!(app.played, HashSet::from([0, 2]));
        app.remove_from_queue(0);
        assert_eq!(app.current, Some(1));
        assert_eq!(app.played, HashSet::from([1]));

        app.play_state = PlayState::Playing;
        app.position = f64::MAX;
        app.seek(Amount::Delta(f64::MAX));
        assert_eq!(app.position, f64::MAX);
        assert_eq!(
            app.status.as_ref().unwrap().text,
            "Seek position is out of range"
        );
        app.play_state = PlayState::Stopped;

        check_likes(&mut app);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
