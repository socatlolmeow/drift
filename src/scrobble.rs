//! Scrobbling shared by all services: deciding when a play counts, keeping
//! undelivered plays on disk and sending them from background threads. A
//! service only has to implement [`Backend`].

use std::collections::VecDeque;
use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::app::PlayState;
use crate::config::Config;
use crate::model::Track;
use crate::store::{state_base, write_atomic};
use crate::{lastfm, listenbrainz};

const UA: &str = concat!("drift/", env!("CARGO_PKG_VERSION"));
pub const TIMEOUT: Duration = Duration::from_secs(10);

const EXIT_TIMEOUT: Duration = Duration::from_secs(4);
const IDLE: Duration = Duration::from_secs(3600);
const BACKOFF_START: Duration = Duration::from_secs(30);
const BACKOFF_MAX: Duration = Duration::from_secs(15 * 60);

const MIN_TRACK_SECS: f64 = 30.0;
const MAX_LISTEN_SECS: f64 = 240.0;
const MAX_STEP_SECS: f64 = 2.0;

const MAX_QUEUE: usize = 2000;

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn build_agent(timeout: Duration) -> ureq::Agent {
    // Both services explain rejections in the body of non-2xx responses, so
    // statuses must come back as responses instead of `Error::StatusCode`.
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .user_agent(UA)
            .http_status_as_error(false)
            .build(),
    )
}

#[derive(Debug)]
pub enum ApiError {
    /// Network trouble or the service having a bad moment, we will retry
    Temporary(String),
    /// Credentials invalid or something
    Auth(String),
    /// The service refused this particular request.
    Rejected(String),
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Temporary(m) | ApiError::Auth(m) | ApiError::Rejected(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ApiError {}

/// A scrobbling service. Each one gets its own worker thread and its own
/// on-disk queue, so an outage or a rejection on one never holds back another.
pub trait Backend: Send {
    /// Name used in messages shown to the user
    fn name(&self) -> &'static str;
    /// File in the state directory that keeps scrobbles waiting to be sent
    fn queue_file(&self) -> &'static str;
    /// What the user can do when the service refuses the credentials
    fn auth_hint(&self) -> &'static str;
    fn batch_size(&self) -> usize;
    /// Queued scrobbles older than this are dropped, `None` keeps them
    fn max_age_secs(&self) -> Option<u64>;
    fn set_timeout(&mut self, timeout: Duration);
    fn now_playing(&self, play: &Scrobble) -> Result<(), ApiError>;
    fn scrobble(&self, batch: &[Scrobble]) -> Result<(), ApiError>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scrobble {
    pub artist: String,
    pub track: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration: Option<u32>,
    /// When the track started playing (Unix seconds / UTC)
    pub timestamp: u64,
}

impl Scrobble {
    fn from_track(track: &Track, timestamp: u64) -> Option<Scrobble> {
        let artist = track
            .artist_names()
            .into_iter()
            .next()
            .unwrap_or_else(|| track.artist.clone());
        let artist = artist.trim();
        let title = track.title.trim();
        if artist.is_empty() || title.is_empty() {
            return None;
        }
        Some(Scrobble {
            artist: artist.to_string(),
            track: title.to_string(),
            album: track
                .album
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty())
                .map(str::to_string),
            duration: track.duration.filter(|&d| d > 0),
            timestamp,
        })
    }
}

/// These are the Last.fm rules, which ListenBrainz users expect too: it checks if song is longer than 30s and
/// listened to more than half of the song / 4 mins
fn qualifies(length: Option<f64>, listened: f64) -> bool {
    match length {
        Some(len) if len <= MIN_TRACK_SECS => false,
        Some(len) => listened >= (len / 2.0).min(MAX_LISTEN_SECS),
        None => listened >= MAX_LISTEN_SECS,
    }
}

struct Play {
    scrobble: Scrobble,
    listened: f64,
    last_position: Option<f64>,
    submitted: bool,
}

/// Decides when the current play has been listened to for long enough
#[derive(Default)]
struct Tracker {
    current: Option<Play>,
}

impl Tracker {
    fn start(&mut self, scrobble: Scrobble) {
        self.current = Some(Play {
            scrobble,
            listened: 0.0,
            last_position: None,
            submitted: false,
        });
    }

    fn clear(&mut self) {
        self.current = None;
    }

    fn tick(&mut self, state: PlayState, position: f64, duration: f64) -> Option<Scrobble> {
        let play = self.current.as_mut()?;
        if state != PlayState::Playing || !position.is_finite() {
            // Forget the baseline so time spent paused or loading is not
            // counted when playback continues
            play.last_position = None;
            return None;
        }
        // Measuring the position instead of wallclock time keeps playback
        // speed right, and lets seeks be told apart from listening
        if let Some(previous) = play.last_position.replace(position) {
            let step = position - previous;
            if (0.0..=MAX_STEP_SECS).contains(&step) {
                play.listened += step;
            }
        }
        if play.submitted {
            return None;
        }
        let length = play.scrobble.duration.map(f64::from).or_else(|| {
            let known = duration.is_finite() && duration > 0.0;
            known.then_some(duration)
        });
        if !qualifies(length, play.listened) {
            return None;
        }
        play.submitted = true;
        Some(play.scrobble.clone())
    }
}

/// Scrobbles that are waiting to be sent
struct Queue {
    items: VecDeque<Scrobble>,
    path: Option<PathBuf>,
    dirty: bool,
}

fn queue_path(file: &str) -> Option<PathBuf> {
    Some(state_base()?.join("drift").join(file))
}

impl Queue {
    fn load(path: Option<PathBuf>) -> Queue {
        let items = path
            .as_deref()
            .and_then(|p| {
                let text = fs::read_to_string(p).ok()?;
                match serde_json::from_str::<VecDeque<Scrobble>>(&text) {
                    Ok(items) => Some(items),
                    Err(_) => {
                        let _ = fs::rename(p, p.with_extension("json.bak"));
                        None
                    }
                }
            })
            .unwrap_or_default();
        Queue {
            items,
            path,
            dirty: false,
        }
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn push(&mut self, scrobble: Scrobble) {
        self.items.push_back(scrobble);
        while self.items.len() > MAX_QUEUE {
            self.items.pop_front();
        }
        self.dirty = true;
    }

    fn drop_stale(&mut self, now: u64, max_age: Option<u64>) {
        let Some(max_age) = max_age else {
            return;
        };
        let before = self.items.len();
        self.items
            .retain(|s| now.saturating_sub(s.timestamp) <= max_age);
        self.dirty |= self.items.len() != before;
    }

    fn front(&self, count: usize) -> Vec<Scrobble> {
        self.items.iter().take(count).cloned().collect()
    }

    fn remove_front(&mut self, count: usize) {
        let count = count.min(self.items.len());
        self.items.drain(..count);
        self.dirty |= count > 0;
    }

    fn persist(&mut self) -> Result<()> {
        let Some(path) = self.path.as_deref().filter(|_| self.dirty) else {
            return Ok(());
        };
        write_atomic(path, &serde_json::to_string(&self.items)?)?;
        self.dirty = false;
        Ok(())
    }
}

#[derive(Clone)]
enum Job {
    NowPlaying(Scrobble),
    Scrobble(Scrobble),
}

struct Worker {
    backend: Box<dyn Backend>,
    queue: Queue,
    notify: Box<dyn Fn(String) + Send>,
    retry_at: Option<Instant>,
    backoff: Duration,
    disabled: bool,
    isolate: bool,
    outage_reported: bool,
    save_failed: bool,
}

impl Worker {
    fn in_backoff(&self) -> bool {
        self.retry_at.is_some_and(|at| Instant::now() < at)
    }

    fn wait(&self) -> Duration {
        match self.retry_at {
            Some(at) if !self.disabled && !self.queue.is_empty() => {
                at.saturating_duration_since(Instant::now())
            }
            _ => IDLE,
        }
    }

    fn run(mut self, rx: Receiver<Job>) {
        self.flush();
        loop {
            match rx.recv_timeout(self.wait()) {
                Ok(Job::NowPlaying(play)) => self.now_playing(&play),
                Ok(Job::Scrobble(play)) => {
                    self.queue.push(play);
                    self.persist();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.flush();
        }
        self.backend.set_timeout(EXIT_TIMEOUT);
        self.flush();
    }

    fn now_playing(&mut self, play: &Scrobble) {
        if self.disabled || self.in_backoff() {
            return;
        }
        if let Err(ApiError::Auth(msg)) = self.backend.now_playing(play) {
            self.disable(&msg);
        }
    }

    fn flush(&mut self) {
        if self.disabled || self.in_backoff() {
            return;
        }
        self.queue
            .drop_stale(unix_now(), self.backend.max_age_secs());
        while !self.queue.is_empty() {
            let size = if self.isolate {
                1
            } else {
                self.backend.batch_size()
            };
            let batch = self.queue.front(size);
            match self.backend.scrobble(&batch) {
                Ok(()) => {
                    self.queue.remove_front(batch.len());
                    self.retry_at = None;
                    self.backoff = BACKOFF_START;
                    self.outage_reported = false;
                }
                Err(ApiError::Temporary(msg)) => {
                    self.back_off(&msg);
                    break;
                }
                Err(ApiError::Auth(msg)) => {
                    self.disable(&msg);
                    break;
                }
                Err(ApiError::Rejected(_)) if batch.len() > 1 => self.isolate = true,
                Err(ApiError::Rejected(msg)) => {
                    self.queue.remove_front(1);
                    (self.notify)(format!(
                        "{} rejected a scrobble: {msg}",
                        self.backend.name()
                    ));
                }
            }
        }
        if self.queue.is_empty() {
            self.isolate = false;
        }
        self.persist();
    }

    fn back_off(&mut self, msg: &str) {
        self.retry_at = Some(Instant::now() + self.backoff);
        self.backoff = (self.backoff * 2).min(BACKOFF_MAX);
        if !self.outage_reported {
            self.outage_reported = true;
            (self.notify)(format!(
                "{} unreachable ({msg}); scrobbles are kept and retried",
                self.backend.name()
            ));
        }
    }

    fn disable(&mut self, msg: &str) {
        self.disabled = true;
        (self.notify)(format!(
            "{} scrobbling stopped: {msg}. {}",
            self.backend.name(),
            self.backend.auth_hint()
        ));
    }

    fn persist(&mut self) {
        match self.queue.persist() {
            Ok(()) => self.save_failed = false,
            Err(e) if !self.save_failed => {
                self.save_failed = true;
                (self.notify)(format!(
                    "Could not save the {} queue: {e:#}",
                    self.backend.name()
                ));
            }
            Err(_) => {}
        }
    }
}

/// Sends plays to every service that is configured and signed in. Plays are
/// judged once, so all services see the same scrobbles.
pub struct Scrobbler {
    senders: Vec<Sender<Job>>,
    workers: Vec<JoinHandle<()>>,
    tracker: Tracker,
}

impl Scrobbler {
    /// Returns `None` when no service is configured and signed in.
    /// `owns_state` says whether this drift may keep the on-disk queues, so
    /// extra windows queue in memory only and cannot clobber each other.
    /// `notify` receives messages worth showing to the user, from any thread
    pub fn new(
        config: &Config,
        owns_state: bool,
        notify: impl Fn(String) + Clone + Send + 'static,
    ) -> Option<Scrobbler> {
        let backends = [
            lastfm::connect(&config.lastfm, &notify),
            listenbrainz::connect(&config.listenbrainz),
        ];
        let mut senders = Vec::new();
        let mut workers = Vec::new();
        for backend in backends.into_iter().flatten() {
            let path = if owns_state {
                queue_path(backend.queue_file())
            } else {
                None
            };
            let thread_name = format!("scrobble-{}", backend.queue_file());
            let worker = Worker {
                backend,
                queue: Queue::load(path),
                notify: Box::new(notify.clone()),
                retry_at: None,
                backoff: BACKOFF_START,
                disabled: false,
                isolate: false,
                outage_reported: false,
                save_failed: false,
            };
            let (tx, rx) = mpsc::channel();
            let Ok(handle) = thread::Builder::new()
                .name(thread_name)
                .spawn(move || worker.run(rx))
            else {
                continue;
            };
            senders.push(tx);
            workers.push(handle);
        }
        if workers.is_empty() {
            return None;
        }
        Some(Scrobbler {
            senders,
            workers,
            tracker: Tracker::default(),
        })
    }

    /// A track began playing
    pub fn start(&mut self, track: &Track) {
        let Some(scrobble) = Scrobble::from_track(track, unix_now()) else {
            self.tracker.clear();
            return;
        };
        self.send(&Job::NowPlaying(scrobble.clone()));
        self.tracker.start(scrobble);
    }

    /// Call regularly with the player's state and args
    pub fn tick(&mut self, state: PlayState, position: f64, duration: f64) {
        if let Some(scrobble) = self.tracker.tick(state, position, duration) {
            self.send(&Job::Scrobble(scrobble));
        }
    }

    fn send(&self, job: &Job) {
        for tx in &self.senders {
            let _ = tx.send(job.clone());
        }
    }
}

impl Drop for Scrobbler {
    fn drop(&mut self) {
        // Closing every channel first lets the workers do their final flush
        // at the same time instead of one after the other
        self.senders.clear();
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_AGE: u64 = 14 * 24 * 60 * 60;

    fn track(artist: &str, title: &str) -> Track {
        Track {
            id: "dQw4w9WgXcQ".into(),
            title: title.into(),
            artist: artist.into(),
            artists: Vec::new(),
            album: None,
            duration: Some(200),
        }
    }

    fn scrobble(duration: Option<u32>) -> Scrobble {
        Scrobble {
            artist: "A".into(),
            track: "T".into(),
            album: None,
            duration,
            timestamp: 1_700_000_000,
        }
    }

    fn listen(tracker: &mut Tracker, from: f64, seconds: f64) -> usize {
        let mut due = 0;
        let steps = (seconds * 10.0) as usize;
        for i in 1..=steps {
            let position = from + i as f64 / 10.0;
            if tracker.tick(PlayState::Playing, position, 0.0).is_some() {
                due += 1;
            }
        }
        due
    }

    #[test]
    fn scrobble_uses_primary_artist_and_trims() {
        let mut t = track("Daft Punk & Pharrell", "  Get Lucky ");
        t.album = Some("  ".into());
        let s = Scrobble::from_track(&t, 5).unwrap();
        assert_eq!(
            (s.artist.as_str(), s.track.as_str()),
            ("Daft Punk", "Get Lucky")
        );
        assert_eq!(s.album, None);
        assert_eq!(s.timestamp, 5);

        t.artists = vec!["Hall & Oates".into(), "X".into()];
        t.album = Some("Album".into());
        let s = Scrobble::from_track(&t, 5).unwrap();
        assert_eq!(s.artist, "Hall & Oates");
        assert_eq!(s.album.as_deref(), Some("Album"));

        assert!(Scrobble::from_track(&track("", "Song"), 5).is_none());
        assert!(Scrobble::from_track(&track("Artist", "  "), 5).is_none());
    }

    #[test]
    fn listening_threshold() {
        assert!(!qualifies(Some(30.0), 30.0), "30s tracks do not count");
        assert!(!qualifies(Some(20.0), 20.0));
        assert!(!qualifies(Some(100.0), 49.9));
        assert!(qualifies(Some(100.0), 50.0));
        assert!(!qualifies(Some(1200.0), 239.0));
        assert!(qualifies(Some(1200.0), 240.0));
        assert!(!qualifies(None, 239.0));
        assert!(qualifies(None, 240.0));
    }

    #[test]
    fn scrobbles_once_at_half_the_track() {
        let mut tracker = Tracker::default();
        tracker.start(scrobble(Some(100)));
        assert_eq!(listen(&mut tracker, 0.0, 49.0), 0);
        assert_eq!(listen(&mut tracker, 49.0, 60.0), 1);
    }

    #[test]
    fn seeking_is_not_listening() {
        let mut tracker = Tracker::default();
        tracker.start(scrobble(Some(100)));
        assert_eq!(listen(&mut tracker, 0.0, 20.0), 0);
        assert_eq!(listen(&mut tracker, 80.0, 20.0), 0);
        assert_eq!(listen(&mut tracker, 10.0, 15.0), 1);
    }

    #[test]
    fn pause_and_loading_are_not_counted() {
        let mut tracker = Tracker::default();
        tracker.start(scrobble(Some(100)));
        assert_eq!(listen(&mut tracker, 0.0, 40.0), 0);
        for _ in 0..100 {
            assert!(tracker.tick(PlayState::Paused, 40.0, 0.0).is_none());
            assert!(tracker.tick(PlayState::Loading, 40.0, 0.0).is_none());
        }
        assert_eq!(listen(&mut tracker, 40.0, 9.0), 0);
        assert_eq!(listen(&mut tracker, 49.0, 2.0), 1);
    }

    #[test]
    fn restart_allows_another_scrobble() {
        let mut tracker = Tracker::default();
        let first = scrobble(Some(60));
        tracker.start(first.clone());
        assert_eq!(listen(&mut tracker, 0.0, 40.0), 1);
        tracker.start(first);
        assert_eq!(listen(&mut tracker, 0.0, 40.0), 1);
    }

    #[test]
    fn short_tracks_never_scrobble() {
        let mut tracker = Tracker::default();
        tracker.start(scrobble(Some(25)));
        assert_eq!(listen(&mut tracker, 0.0, 25.0), 0);
    }

    #[test]
    fn falls_back_to_player_duration() {
        let mut tracker = Tracker::default();
        tracker.start(scrobble(None));
        let mut due = 0;
        for i in 1..=700 {
            if tracker
                .tick(PlayState::Playing, f64::from(i) / 10.0, 100.0)
                .is_some()
            {
                due += 1;
            }
        }
        assert_eq!(due, 1);
    }

    #[test]
    fn idle_tracker_does_nothing() {
        let mut tracker = Tracker::default();
        assert_eq!(listen(&mut tracker, 0.0, 300.0), 0);
        tracker.start(scrobble(Some(100)));
        tracker.clear();
        assert_eq!(listen(&mut tracker, 0.0, 300.0), 0);
    }

    #[test]
    fn queue_limits_and_staleness() {
        let mut queue = Queue {
            items: VecDeque::new(),
            path: None,
            dirty: false,
        };
        for i in 0..(MAX_QUEUE as u64 + 5) {
            let mut s = scrobble(Some(100));
            s.timestamp = 1_000_000 + i;
            queue.push(s);
        }
        assert_eq!(queue.items.len(), MAX_QUEUE);
        assert_eq!(queue.items[0].timestamp, 1_000_005);

        let newest = queue.items.back().unwrap().timestamp;
        queue.drop_stale(newest + MAX_AGE - 100, Some(MAX_AGE));
        assert_eq!(queue.items.len(), 101);
        assert_eq!(queue.front(3).len(), 3);
        queue.remove_front(1000);
        assert!(queue.is_empty());
    }

    #[test]
    fn queue_without_a_max_age_keeps_everything() {
        let mut queue = Queue {
            items: VecDeque::new(),
            path: None,
            dirty: false,
        };
        queue.push(scrobble(Some(100)));
        queue.drop_stale(u64::MAX, None);
        assert_eq!(queue.items.len(), 1);
    }

    #[test]
    fn queue_survives_a_restart() {
        let dir =
            std::env::temp_dir().join(format!("drift-scrobble-test-{}", std::process::id()));
        let path = dir.join("queue.json");
        let mut queue = Queue::load(Some(path.clone()));
        assert!(queue.is_empty());
        queue.push(scrobble(Some(100)));
        queue.persist().unwrap();

        let reloaded = Queue::load(Some(path.clone()));
        assert_eq!(reloaded.items, queue.items);

        fs::write(&path, "not json").unwrap();
        assert!(Queue::load(Some(path)).is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
