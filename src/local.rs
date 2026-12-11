//! Songs that are already on disk.
//!
//! The music folder (`[local] dir`, or `audio.download_dir` when that is left
//! empty) is scanned at startup and on `:scan`. Files saved by Drift's own
//! downloads (`Artist - Title [id].ext`) keep their YouTube id, so they play
//! from disk anywhere they show up: search results, the queue, playlists.
//! Other audio files get a stable id made from their path and are only
//! reachable through the local playlist.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use crate::config::{Audio, Local};
use crate::model::{is_valid_id, Track};
use crate::store::Store;

/// Ids of files without a YouTube id start with this.
const LOCAL_PREFIX: &str = "_L";
const MAX_DEPTH: usize = 8;
const ID_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

type Index = RwLock<HashMap<String, PathBuf>>;

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(Default::default)
}

/// True for the ids made up for files that have no YouTube id.
pub fn is_local_id(id: &str) -> bool {
    id.starts_with(LOCAL_PREFIX) && is_valid_id(id)
}

/// Where `id` lives on disk, if it is in the scanned folder and still there.
pub fn path_for(id: &str) -> Option<PathBuf> {
    let path = index().read().ok()?.get(id)?.clone();
    path.is_file().then_some(path)
}

/// Rebuild the local playlist in `store` from the music folder. Returns how
/// many songs it holds; the playlist is only added once there is one. An error
/// is something worth showing the user.
pub fn refresh(store: &mut Store, cfg: &Local, audio: &Audio) -> Result<usize, String> {
    store.clear_local();
    if let Ok(mut map) = index().write() {
        map.clear();
    }
    if !cfg.enabled {
        return Ok(0);
    }
    let dir = cfg.directory(audio)?;
    let found = scan(&dir, cfg);
    let count = found.len();
    if count == 0 {
        return Ok(0);
    }
    if let Ok(mut map) = index().write() {
        map.extend(found.iter().map(|(t, p)| (t.id.clone(), p.clone())));
    }
    let tracks: Vec<Track> = found.into_iter().map(|(t, _)| t).collect();
    let name = cfg.playlist_name();
    if store.set_local(name, tracks) {
        Ok(count)
    } else {
        Err(format!(
            "Local playlist hidden: a playlist called \u{201c}{name}\u{201d} already exists (change [local] playlist)"
        ))
    }
}

/// Every song in `dir`, sorted by artist, then title.
fn scan(dir: &Path, cfg: &Local) -> Vec<(Track, PathBuf)> {
    let mut files = Vec::new();
    walk(dir, cfg.recursive, &cfg.extension_set(), 0, &mut files);

    let mut seen = HashSet::new();
    let mut found: Vec<(Track, PathBuf)> = Vec::new();
    for path in files {
        let rel = path.strip_prefix(dir).unwrap_or(&path);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (id, artist, title) = parse_name(&stem);
        let id = id.unwrap_or_else(|| synthetic_id(&rel.to_string_lossy()));
        if !seen.insert(id.clone()) {
            continue;
        }
        let track = Track {
            id,
            title,
            artist,
            artists: Vec::new(),
            album: None,
            duration: None,
        };
        found.push((track, path));
    }
    found.sort_by_cached_key(|(t, _)| (t.artist.to_lowercase(), t.title.to_lowercase()));
    found
}

fn walk(dir: &Path, recursive: bool, exts: &HashSet<String>, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let hidden = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if hidden {
            continue;
        }
        if path.is_dir() {
            if recursive && depth < MAX_DEPTH {
                walk(&path, recursive, exts, depth + 1, out);
            }
        } else if path.is_file() && has_extension(&path, exts) {
            out.push(path);
        }
    }
}

fn has_extension(path: &Path, exts: &HashSet<String>) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.contains(&e.to_ascii_lowercase()))
}

/// Split `Artist - Title [id]` (what Drift's downloads are called) into its
/// parts. Without a trailing `[id]` the id is `None`; without a ` - ` the
/// whole name is the title.
fn parse_name(stem: &str) -> (Option<String>, String, String) {
    let mut name = stem.trim();
    let mut id = None;
    if let Some(open) = name.rfind(" [") {
        if let Some(candidate) = name[open + 2..].strip_suffix(']') {
            if is_valid_id(candidate) {
                id = Some(candidate.to_string());
                name = name[..open].trim_end();
            }
        }
    }
    match name.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => {
            (id, artist.trim().to_string(), title.trim().to_string())
        }
        _ => (id, "Unknown".to_string(), name.to_string()),
    }
}

/// An 11 character id (so it passes `is_valid_id`) that depends only on the
/// path inside the music folder, so it survives restarts and moving the folder.
fn synthetic_id(rel_path: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in rel_path.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let mut id = String::from(LOCAL_PREFIX);
    for _ in 0..9 {
        id.push(ID_ALPHABET[(hash & 63) as usize] as char);
        hash >>= 6;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_drift_download_names() {
        assert_eq!(
            parse_name("Daft Punk - One More Time [FGBhQbmiM4U]"),
            (
                Some("FGBhQbmiM4U".into()),
                "Daft Punk".into(),
                "One More Time".into()
            )
        );
    }

    #[test]
    fn parses_plain_names() {
        assert_eq!(
            parse_name("Artist - Song"),
            (None, "Artist".into(), "Song".into())
        );
        assert_eq!(
            parse_name("Just a title"),
            (None, "Unknown".into(), "Just a title".into())
        );
        // a bracket that is not a valid id stays part of the title
        assert_eq!(
            parse_name("Artist - Song [live]"),
            (None, "Artist".into(), "Song [live]".into())
        );
    }

    #[test]
    fn synthetic_ids_are_stable_valid_and_marked() {
        let a = synthetic_id("album/01 song.mp3");
        assert_eq!(a, synthetic_id("album/01 song.mp3"));
        assert_ne!(a, synthetic_id("album/02 song.mp3"));
        assert_eq!(a.len(), 11);
        assert!(is_valid_id(&a));
        assert!(is_local_id(&a));
        assert!(!is_local_id("dQw4w9WgXcQ"));
    }

    #[test]
    fn scans_a_folder() {
        let dir = std::env::temp_dir().join(format!("drift-local-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("B - Two [aaaaaaaaaaa].webm"), b"").unwrap();
        fs::write(dir.join("sub").join("A - One.MP3"), b"").unwrap();
        fs::write(dir.join("notes.txt"), b"").unwrap();
        fs::write(dir.join(".hidden - song.mp3"), b"").unwrap();

        let cfg = Local::default();
        let found = scan(&dir, &cfg);
        let labels: Vec<String> = found.iter().map(|(t, _)| t.label()).collect();
        assert_eq!(labels, ["One — A", "Two — B"]);
        assert_eq!(found[1].0.id, "aaaaaaaaaaa");
        assert!(found[1].1.ends_with("B - Two [aaaaaaaaaaa].webm"));
        assert!(is_local_id(&found[0].0.id));

        let flat = Local {
            recursive: false,
            ..Local::default()
        };
        assert_eq!(scan(&dir, &flat).len(), 1);

        fs::remove_dir_all(dir).unwrap();
    }
}
