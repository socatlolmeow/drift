use std::collections::HashSet;
use std::time::Instant;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, AppEvent, Level, MenuAction, Mode, PlayState, Sleep, View};
use crate::command::{Amount, DownloadTarget};
use crate::config::Audio;
use crate::download;
use crate::keys::Keymap;
use crate::model::{RepeatMode, Track};
use crate::player::PlayerEvent;
use crate::store::LIKED_SONGS;
use crate::ytmusic::Page;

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
