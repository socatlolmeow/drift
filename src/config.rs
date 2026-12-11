use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::Result;
use ratatui::style::Color;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer};

use crate::keys::{Keymap, Keys};
use crate::model::{RepeatMode, Track};
use crate::session::Session;
use crate::store::{write_atomic, Store};

fn deserialize_color<'de, D>(deserializer: D) -> Result<Color, D::Error>
where
    D: Deserializer<'de>,
{
    struct ColorVisitor;
    impl<'de> Visitor<'de> for ColorVisitor {
        type Value = Color;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(
                f,
                "a color name (e.g. \"cyan\") or hex value (e.g. \"#FF8800\")"
            )
        }
        fn visit_str<E: de::Error>(self, v: &str) -> Result<Color, E> {
            Color::from_str(v).map_err(de::Error::custom)
        }
    }
    deserializer.deserialize_str(ColorVisitor)
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default)]
pub struct Playback {
    pub volume: u8,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub autoplay: bool,
    pub restore_session: bool,
    pub seek_step: f64,
    pub volume_step: f64,
}

impl Default for Playback {
    fn default() -> Self {
        Playback {
            volume: 80,
            shuffle: false,
            repeat: RepeatMode::Off,
            autoplay: false,
            restore_session: true,
            seek_step: 5.0,
            volume_step: 5.0,
        }
    }
}

impl Playback {
    fn sanitize(&mut self) {
        self.volume = self.volume.min(100);
        let ok = |v: f64| v.is_finite() && v > 0.0;
        if !ok(self.seek_step) {
            self.seek_step = 5.0;
        }
        if !ok(self.volume_step) {
            self.volume_step = 5.0;
        }
        self.volume_step = self.volume_step.min(100.0);
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub struct Artist {
    pub popular_first: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Discord {
    pub client_id: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Lastfm {
    pub api_key: String,
    pub api_secret: String,
}

impl Lastfm {
    /// The API key and shared secret, if both are filled
    pub fn credentials(&self) -> Option<(&str, &str)> {
        let key = self.api_key.trim();
        let secret = self.api_secret.trim();
        (!key.is_empty() && !secret.is_empty()).then_some((key, secret))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Listenbrainz {
    pub token: String,
}

impl Listenbrainz {
    /// The user token, if filled
    pub fn token(&self) -> Option<&str> {
        let token = self.token.trim();
        (!token.is_empty()).then_some(token)
    }
}

const DEFAULT_HOOK_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Hook {
    pub event: String,
    pub command: String,
    pub args: Vec<String>,
    pub timeout: u64,
}

impl Default for Hook {
    fn default() -> Self {
        Hook {
            event: String::new(),
            command: String::new(),
            args: Vec::new(),
            timeout: DEFAULT_HOOK_TIMEOUT_SECS,
        }
    }
}

/// Expand `~` and make a configured directory absolute. `key` names the
/// setting in error messages.
fn resolve_dir(dir: &str, key: &str) -> Result<PathBuf, String> {
    if dir.trim().is_empty() {
        return Err(format!("{key} must not be empty"));
    }
    let path = if dir == "~" {
        dirs::home_dir().ok_or("cannot determine home directory")?
    } else if let Some(rest) = dir.strip_prefix("~/") {
        dirs::home_dir()
            .ok_or("cannot determine home directory")?
            .join(rest.trim_start_matches('/'))
    } else if dir.starts_with('~') {
        return Err(format!("{key} supports only ~ or ~/ for home expansion"));
    } else {
        PathBuf::from(dir)
    };
    if path.is_absolute() {
        Ok(path)
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|e| format!("cannot resolve {key}: {e}"))
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Audio {
    pub download: bool,
    pub download_max_minutes: u32,
    pub download_dir: String,
    pub cookies_from_browser: String,
    pub stream_client: String,
}

impl Default for Audio {
    fn default() -> Self {
        Audio {
            download: false,
            download_max_minutes: 15,
            download_dir: "~/Music/drift".into(),
            cookies_from_browser: String::new(),
            stream_client: String::new(),
        }
    }
}

impl Audio {
    pub fn download_directory(&self) -> Result<PathBuf, String> {
        resolve_dir(&self.download_dir, "audio.download_dir")
    }

    /// Browser name for yt-dlp's --cookies-from-browser, if one is set.
    pub fn cookies(&self) -> Option<&str> {
        let c = self.cookies_from_browser.trim();
        (!c.is_empty()).then_some(c)
    }

    /// YouTube player client for yt-dlp when streaming, if one is set.
    pub fn stream_client(&self) -> Option<&str> {
        let c = self.stream_client.trim();
        (!c.is_empty()).then_some(c)
    }

    /// Whether a track should be downloaded to the cache before playing,
    /// as opposed to streamed. Unknown lengths are streamed when a limit is set.
    pub fn should_download(&self, duration: Option<u32>) -> bool {
        if !self.download {
            return false;
        }
        match (self.download_max_minutes, duration) {
            (0, _) => true,
            (max, Some(d)) => d <= max.saturating_mul(60),
            (_, None) => false,
        }
    }
}

/// Playing songs that are already on disk, see `local.rs`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Local {
    /// Scan the music folder and show it as a playlist.
    pub enabled: bool,
    /// The music folder. Empty means `audio.download_dir`.
    pub dir: String,
    /// Name of the playlist that lists the folder.
    pub playlist: String,
    /// Also look inside subfolders.
    pub recursive: bool,
    /// Play a song from disk when it is there, even if it came from a search.
    pub prefer_local: bool,
    /// File extensions that count as music (case-insensitive).
    pub extensions: Vec<String>,
}

impl Default for Local {
    fn default() -> Self {
        Local {
            enabled: true,
            dir: String::new(),
            playlist: "Local Files".into(),
            recursive: true,
            prefer_local: true,
            extensions: [
                "opus", "webm", "m4a", "mp3", "flac", "ogg", "wav", "aac", "mka",
            ]
            .map(String::from)
            .into(),
        }
    }
}

impl Local {
    /// The folder to scan: `dir`, or the download directory when `dir` is empty.
    pub fn directory(&self, audio: &Audio) -> Result<PathBuf, String> {
        if self.dir.trim().is_empty() {
            audio.download_directory()
        } else {
            resolve_dir(&self.dir, "local.dir")
        }
    }

    pub fn playlist_name(&self) -> &str {
        let name = self.playlist.trim();
        if name.is_empty() {
            "Local Files"
        } else {
            name
        }
    }

    pub fn extension_set(&self) -> std::collections::HashSet<String> {
        self.extensions
            .iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect()
    }
}

fn default_accent() -> Color {
    Color::Cyan
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default)]
pub struct Ui {
    #[serde(deserialize_with = "deserialize_color")]
    pub accent: Color,
    pub layout: u8,
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            accent: default_accent(),
            layout: 1,
        }
    }
}

impl Ui {
    pub const LAYOUTS: [u8; 2] = [1, 2];

    fn sanitize(&mut self) -> Option<String> {
        if Self::LAYOUTS.contains(&self.layout) {
            return None;
        }
        let bad = self.layout;
        self.layout = Ui::default().layout;
        Some(format!(
            "config.toml [ui]: layout must be 1 or 2, got {bad}; using layout 1"
        ))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Config {
    pub playback: Playback,
    pub artist: Artist,
    pub ui: Ui,
    pub discord: Discord,
    pub lastfm: Lastfm,
    pub listenbrainz: Listenbrainz,
    pub audio: Audio,
    pub local: Local,
    pub hooks: Vec<Hook>,
    pub keys: HashMap<String, Keys>,
    #[serde(skip)]
    pub keymap: Keymap,
}

impl Config {
    fn path() -> Result<PathBuf> {
        Ok(Store::dir()?.join("config.toml"))
    }

    pub fn render(p: &Playback, a: &Artist, u: &Ui, d: &Discord, l: &Lastfm, au: &Audio) -> String {
        let accent = match u.accent {
            Color::Reset => "reset",
            Color::Black => "black",
            Color::Red => "red",
            Color::Green => "green",
            Color::Yellow => "yellow",
            Color::Blue => "blue",
            Color::Magenta => "magenta",
            Color::Cyan => "cyan",
            Color::Gray => "gray",
            Color::DarkGray => "dark-gray",
            Color::LightRed => "light-red",
            Color::LightGreen => "light-green",
            Color::LightYellow => "light-yellow",
            Color::LightBlue => "light-blue",
            Color::LightMagenta => "light-magenta",
            Color::LightCyan => "light-cyan",
            Color::White => "white",
            _ => "cyan",
        };
        format!(
            "\
# Drift settings. Drift only reads this file and never rewrites it, so your
# comments are safe. Restart drift after editing.

[playback]
volume = {volume}
shuffle = {shuffle}
repeat = \"{repeat}\"
autoplay = {autoplay}
restore_session = {restore}
seek_step = {seek:?}
volume_step = {vstep:?}

[artist]
# :artist and ga list the artist's most popular songs first, then more of their songs below
popular_first = {popular}

[ui]
# Accent color used throughout the UI.
# Named colors: black, red, green, yellow, blue, magenta, cyan, gray, dark-gray,
#               light-red, light-green, light-yellow, light-blue, light-magenta,
#               light-cyan, white
# Or use a hex value: \"#FF8800\"
accent = \"{accent}\"
# Screen layout. 1 is the classic list with a player bar at the bottom.
# 2 is a panel grid: player on top, queue table, lyrics and cover on the right,
# visualizer and status bar below. Switch while running with :layout 1 or :layout 2.
layout = {layout}

[discord]
# Show the current song in your Discord status. Create an application at
# https://discord.com/developers/applications (its name is shown after
# \"Listening to\") and paste its Application ID here. Empty means off.
client_id = \"{client_id}\"

[lastfm]
# Scrobble what you play to Last.fm. Create an API account at
# https://www.last.fm/api/account/create, paste its API key and shared secret
# here, then run `drift --lastfm-login` once. Empty means its off.
api_key = {lastfm_key}
api_secret = {lastfm_secret}

[listenbrainz]
# Scrobble what you play to ListenBrainz. Copy your user token from
# https://listenbrainz.org/settings/ and paste it here. Empty means it's off.
token = \"\"

[audio]
# false: stream songs straight from YouTube (starts playing right away).
# true:  download songs to the cache first, then play (and prefetch the next one).
download = {download}
# With download = true, songs longer than this many minutes are still streamed
# instead of downloaded. 0 means download everything, however long.
download_max_minutes = {dl_max}
download_dir = {download_dir}
# Use your browser's cookies with yt-dlp when YouTube refuses to play something
# (\"Sign in to confirm you're not a bot\", age-restricted songs, ...).
# Examples: \"firefox\", \"chrome\", \"chromium\", \"brave\", \"edge\",
# \"firefox:my-profile\". Empty means off. Close the browser if reading fails.
cookies_from_browser = \"{cookies}\"
# The streaming client yt-dlp uses to fetch audio URLS.
stream_client = \"{stream_client}\"

[local]
# Play songs that are already on disk, without touching the network, and list
# them in an extra playlist (right after Liked Songs). Drift scans the folder
# at startup and after downloads; `:scan` scans it again.
enabled = true
# The music folder. Empty means the audio download_dir above.
dir = \"\"
# Name of the playlist that lists the folder.
playlist = \"Local Files\"
# Also look inside subfolders.
recursive = true
# true:  songs found in the folder play from disk even when they come from a
#        search, the queue or a playlist (offline, instant).
# false: only the local playlist plays from disk; everything else streams.
prefer_local = true
# File extensions that count as music (case-insensitive).
extensions = [\"opus\", \"webm\", \"m4a\", \"mp3\", \"flac\", \"ogg\", \"wav\", \"aac\", \"mka\"]

# Run a program when something happens, for example a desktop notification when
# a new song starts. Add one [[hooks]] block per program. {{name}} in args is
# replaced by that value and is also passed to the program as DRIFT_NAME.
# Events and values are listed in docs/hooks.md.
# [[hooks]]
# event = \"song_start\"
# command = \"notify-send\"
# args = [\"{{title}}\", \"{{artist}}\"]

[keys]
# Remap keys here. Each line sets an action to one key or a list of keys and
# replaces that action's default keys. Everything you leave out keeps its vim
# default. See README for the list of actions.
# Write keys as a character (\"x\", \"G\"), a name (space, enter, esc, tab, backtab,
# backspace, delete, home, end, pageup, pagedown, up, down, left, right, f1-f12),
# ctrl+key (\"ctrl+d\") or a sequence (\"gg\", \"ctrl+x g\"). An empty list unbinds.
# quit = \"Q\"
# toggle_queue_sidebar = \"Q\"
# move_down = [\"j\", \"down\"]
# go_top = [\"gg\", \"home\"]
",
            volume = p.volume,
            shuffle = p.shuffle,
            repeat = p.repeat.label(),
            autoplay = p.autoplay,
            restore = p.restore_session,
            seek = p.seek_step,
            vstep = p.volume_step,
            popular = a.popular_first,
            accent = accent,
            layout = u.layout,
            client_id = d.client_id,
            lastfm_key = toml::Value::String(l.api_key.clone()),
            lastfm_secret = toml::Value::String(l.api_secret.clone()),
            download = au.download,
            dl_max = au.download_max_minutes,
            download_dir = toml::Value::String(au.download_dir.clone()),
            cookies = au.cookies_from_browser.replace(['\\', '"'], ""),
            stream_client = au.stream_client.replace(['\\', '"'], ""),
        )
    }

    fn write(text: &str) -> Result<()> {
        write_atomic(&Self::path()?, text)
    }

    pub fn load() -> (Config, Option<String>) {
        match Self::path() {
            Ok(path) => Self::load_from(&path),
            Err(_) => (Config::default(), None),
        }
    }

    fn load_from(path: &Path) -> (Config, Option<String>) {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            // Doesn't create a config at first, runs the setup :3
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return (Config::default(), None);
            }
            Err(e) => {
                return (
                    Config::default(),
                    Some(format!("cannot read {}: {e}", path.display())),
                )
            }
        };
        match toml::from_str::<Config>(&text) {
            Ok(mut c) => {
                c.playback.sanitize();
                let layout_warning = c.ui.sanitize();
                let keys_warning = match Keymap::build(&c.keys) {
                    Ok(keymap) => {
                        c.keymap = keymap;
                        None
                    }
                    Err(e) => Some(format!("config.toml [keys]: {e}; using default keys")),
                };
                let warning = keys_warning.or(layout_warning);
                (c, warning)
            }
            Err(e) => {
                let bak = path.with_extension("toml.bak");
                let _ = fs::rename(path, &bak);
                (
                    Config::default(),
                    Some(format!(
                        "config.toml was invalid ({}); moved to {}",
                        e.message(),
                        bak.display()
                    )),
                )
            }
        }
    }
}

pub fn migrate_legacy() {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Legacy {
        volume: Option<u8>,
        shuffle: Option<bool>,
        repeat: Option<RepeatMode>,
        autoplay: Option<bool>,
        current: Option<usize>,
        position: f64,
        queue: Vec<Track>,
    }

    let Ok(path) = Config::path() else { return };
    let Ok(text) = fs::read_to_string(&path) else {
        return;
    };
    let Ok(table) = text.parse::<toml::Table>() else {
        return;
    };
    if table.contains_key("playback")
        || !(table.contains_key("queue") || table.contains_key("position"))
    {
        return;
    }
    let Ok(old) = toml::from_str::<Legacy>(&text) else {
        return;
    };

    let d = Playback::default();
    let mut p = Playback {
        volume: old.volume.unwrap_or(d.volume),
        shuffle: old.shuffle.unwrap_or(d.shuffle),
        repeat: old.repeat.unwrap_or(d.repeat),
        autoplay: old.autoplay.unwrap_or(d.autoplay),
        ..d
    };
    p.sanitize();
    let session = Session {
        queue: old.queue,
        current: old.current,
        position: old.position,
    };
    if let Ok(s) = session.render() {
        if !Session::exists() {
            let _ = Session::write(&s);
        }
    }
    let _ = Config::write(&Config::render(
        &p,
        &Artist::default(),
        &Ui::default(),
        &Discord::default(),
        &Lastfm::default(),
        &Audio::default(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_parses_back() {
        let text = Config::render(
            &Playback::default(),
            &Artist::default(),
            &Ui::default(),
            &Discord::default(),
            &Lastfm::default(),
            &Audio::default(),
        );
        let c: Config = toml::from_str(&text).unwrap();
        let d = Playback::default();
        assert_eq!(c.playback.volume, d.volume);
        assert_eq!(c.playback.repeat, d.repeat);
        assert_eq!(c.playback.seek_step, 5.0);
        assert!(c.playback.restore_session);
        assert!(!c.artist.popular_first);
    }

    #[test]
    fn loading_a_missing_file_does_not_create_it() {
        let dir = std::env::temp_dir().join(format!("drift-config-missing-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = fs::remove_dir_all(&dir);

        let (_, warning) = Config::load_from(&path);

        assert!(warning.is_none());
        assert!(
            !path.exists(),
            "first-run setup relies on the file being absent"
        );
    }

    #[test]
    fn artist_section() {
        let c: Config = toml::from_str("[artist]\npopular_first = true").unwrap();
        assert!(c.artist.popular_first);
        let c: Config = toml::from_str("[playback]\nvolume = 10").unwrap();
        assert!(!c.artist.popular_first);
    }

    #[test]
    fn partial_and_empty_files() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.playback.volume, 80);
        let c: Config =
            toml::from_str("[playback]\nvolume = 10\nrepeat = \"one\"\nseek_step = 10").unwrap();
        assert_eq!(
            (c.playback.volume, c.playback.repeat),
            (10, RepeatMode::One)
        );
        assert_eq!(c.playback.seek_step, 10.0);
        assert!(toml::from_str::<Config>("[playback]\nrepeat = \"sometimes\"").is_err());
    }

    #[test]
    fn sanitize_bad_values() {
        let mut p = Playback {
            volume: 250,
            seek_step: -3.0,
            volume_step: 900.0,
            ..Playback::default()
        };
        p.sanitize();
        assert_eq!((p.volume, p.seek_step, p.volume_step), (100, 5.0, 100.0));
    }

    #[test]
    fn accent_color_parsing() {
        // Default is cyan
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.ui.accent, Color::Cyan);

        // Named colors
        let c: Config = toml::from_str("[ui]\naccent = \"red\"").unwrap();
        assert_eq!(c.ui.accent, Color::Red);
        let c: Config = toml::from_str("[ui]\naccent = \"green\"").unwrap();
        assert_eq!(c.ui.accent, Color::Green);
        let c: Config = toml::from_str("[ui]\naccent = \"magenta\"").unwrap();
        assert_eq!(c.ui.accent, Color::Magenta);

        // Hex value
        let c: Config = toml::from_str("[ui]\naccent = \"#FF8800\"").unwrap();
        assert_eq!(c.ui.accent, Color::Rgb(255, 136, 0));

        // Invalid color is an error
        assert!(toml::from_str::<Config>("[ui]\naccent = \"notacolor\"").is_err());

        // Roundtrip: render then parse
        let u = Ui {
            accent: Color::Blue,
            ..Ui::default()
        };
        let text = Config::render(
            &Playback::default(),
            &Artist::default(),
            &u,
            &Discord::default(),
            &Lastfm::default(),
            &Audio::default(),
        );
        let c: Config = toml::from_str(&text).unwrap();
        assert_eq!(c.ui.accent, Color::Blue);
    }

    #[test]
    fn layout_setting() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.ui.layout, 1);
        let c: Config = toml::from_str("[ui]\nlayout = 2").unwrap();
        assert_eq!(c.ui.layout, 2);

        let mut ui = Ui {
            layout: 7,
            ..Ui::default()
        };
        assert!(ui.sanitize().is_some());
        assert_eq!(ui.layout, 1);
        assert!(ui.sanitize().is_none());

        let ui = Ui {
            layout: 2,
            ..Ui::default()
        };
        let text = Config::render(
            &Playback::default(),
            &Artist::default(),
            &ui,
            &Discord::default(),
            &Lastfm::default(),
            &Audio::default(),
        );
        let c: Config = toml::from_str(&text).unwrap();
        assert_eq!(c.ui.layout, 2);
    }

    #[test]
    fn keys_section() {
        let c: Config = toml::from_str("").unwrap();
        assert!(c.keys.is_empty());
        let c: Config =
            toml::from_str("[keys]\nquit = \"Q\"\nmove_down = [\"e\", \"down\"]").unwrap();
        assert!(Keymap::build(&c.keys).is_ok());
        assert_eq!(c.keys.len(), 2);

        let c: Config = toml::from_str("[keys]\ntoggle_queue_sidebar = \"ctrl+q\"").unwrap();
        assert!(Keymap::build(&c.keys).is_ok());
        assert!(c.keys.contains_key("toggle_queue_sidebar"));
    }

    #[test]
    fn lastfm_section() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.lastfm.credentials(), None);
        let c: Config = toml::from_str("[lastfm]\napi_key = \"key\"").unwrap();
        assert_eq!(c.lastfm.credentials(), None, "the secret is required too");
        let c: Config =
            toml::from_str("[lastfm]\napi_key = \" key \"\napi_secret = \" secret \"").unwrap();
        assert_eq!(c.lastfm.credentials(), Some(("key", "secret")));
    }

    #[test]
    fn listenbrainz_section() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.listenbrainz.token(), None);
        let c: Config = toml::from_str("[listenbrainz]\ntoken = \"  \"").unwrap();
        assert_eq!(c.listenbrainz.token(), None, "a blank token means off");
        let c: Config = toml::from_str("[listenbrainz]\ntoken = \" abc \"").unwrap();
        assert_eq!(c.listenbrainz.token(), Some("abc"));
    }

    #[test]
    fn lastfm_roundtrip() {
        let l = Lastfm {
            api_key: "abc123".into(),
            api_secret: "se\"cr\\et".into(),
        };
        let text = Config::render(
            &Playback::default(),
            &Artist::default(),
            &Ui::default(),
            &Discord::default(),
            &l,
            &Audio::default(),
        );
        let c: Config = toml::from_str(&text).unwrap();
        assert_eq!(c.lastfm.api_key, "abc123");
        assert_eq!(c.lastfm.api_secret, "se\"cr\\et");
    }

    #[test]
    fn audio_section() {
        let c: Config = toml::from_str("").unwrap();
        assert!(!c.audio.download);
        assert_eq!(c.audio.cookies(), None);
        assert_eq!(c.audio.stream_client(), None);
        let c: Config = toml::from_str(
            "[audio]\ndownload = true\ndownload_max_minutes = 10\ncookies_from_browser = \" firefox \"\nstream_client = \" android_vr \"",
        )
        .unwrap();
        assert_eq!(c.audio.cookies(), Some("firefox"));
        assert_eq!(c.audio.stream_client(), Some("android_vr"));
        assert!(c.audio.should_download(Some(600)));
        assert!(!c.audio.should_download(Some(601)));
        assert!(!c.audio.should_download(None));
        let mut a = c.audio.clone();
        a.download_max_minutes = 0;
        assert!(a.should_download(Some(10_000)));
        a.download = false;
        assert!(!a.should_download(Some(1)));
    }

    #[test]
    fn download_directory_paths() {
        let mut audio = Audio::default();
        assert_eq!(audio.download_dir, "~/Music/drift");
        let home = dirs::home_dir().unwrap();
        assert_eq!(
            audio.download_directory().unwrap(),
            home.join("Music/drift")
        );
        audio.download_dir = "~".into();
        assert_eq!(audio.download_directory().unwrap(), home);
        audio.download_dir = "~//Music/drift".into();
        assert_eq!(
            audio.download_directory().unwrap(),
            home.join("Music/drift")
        );
        audio.download_dir = "music/downloads".into();
        assert_eq!(
            audio.download_directory().unwrap(),
            std::env::current_dir().unwrap().join("music/downloads")
        );
        let absolute = std::env::temp_dir().join("drift music");
        audio.download_dir = absolute.to_str().unwrap().into();
        assert_eq!(audio.download_directory().unwrap(), absolute);
        for invalid in ["", " \t\n", "~user", "~user/music"] {
            audio.download_dir = invalid.into();
            assert!(audio.download_directory().is_err(), "{invalid:?}");
        }
        let c: Config = toml::from_str("[audio]\ndownload = true").unwrap();
        assert_eq!(c.audio.download_dir, "~/Music/drift");
    }

    #[test]
    fn download_directory_roundtrip() {
        for dir in [
            "~/Music/drift",
            "relative music/日本語",
            "C:\\Users\\Music\\drift",
            "music/\"quoted\"/back\\slash\twith\nnewline\rand\0null",
            "'''triple single quotes''' and \"\"\"double quotes\"\"\"",
        ] {
            let audio = Audio {
                download_dir: dir.into(),
                ..Audio::default()
            };
            let text = Config::render(
                &Playback::default(),
                &Artist::default(),
                &Ui::default(),
                &Discord::default(),
                &Lastfm::default(),
                &audio,
            );
            let c: Config = toml::from_str(&text).unwrap();
            assert_eq!(c.audio.download_dir, dir);
        }
    }

    #[test]
    fn audio_roundtrip() {
        let a = Audio {
            download: true,
            download_max_minutes: 30,
            cookies_from_browser: "chrome".into(),
            stream_client: "android_vr".into(),
            ..Audio::default()
        };
        let text = Config::render(
            &Playback::default(),
            &Artist::default(),
            &Ui::default(),
            &Discord::default(),
            &Lastfm::default(),
            &a,
        );
        let c: Config = toml::from_str(&text).unwrap();
        assert!(c.audio.download);
        assert_eq!(c.audio.download_max_minutes, 30);
        assert_eq!(c.audio.cookies(), Some("chrome"));
        assert_eq!(c.audio.stream_client(), Some("android_vr"));
    }
}
