use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use anyhow::Result;

use crate::download;
use crate::lyrics::Lyrics;
use crate::model::{Collection, Track};
use crate::mpris::Cmd;
use crate::player::{self, PlayerEvent};
use crate::ytmusic::Page;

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
    pub(super) fn from_idx(i: usize) -> View {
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

    pub(super) fn cycle(self, delta: isize) -> Self {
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

pub struct Status {
    pub text: String,
    pub level: Level,
    pub at: Instant,
}
