<div align="center">

# Drift

### A YouTube Music player for your terminal, with Vim keybinds.

Search, queue and play music with no account, no login and no browser.

[![Stars](https://img.shields.io/github/stars/socatlolmeow/drift?style=flat-square&logo=github&labelColor=191724&color=ebbcba)](https://github.com/socatlolmeow/drift/stargazers)
[![Forks](https://img.shields.io/github/forks/socatlolmeow/drift?style=flat-square&logo=github&labelColor=191724&color=c4a7e7)](https://github.com/socatlolmeow/drift/network/members)
[![Issues](https://img.shields.io/github/issues/socatlolmeow/drift?style=flat-square&logo=github&labelColor=191724&color=eb6f92)](https://github.com/socatlolmeow/drift/issues)
[![Last commit](https://img.shields.io/github/last-commit/socatlolmeow/drift?style=flat-square&logo=git&logoColor=white&labelColor=191724&color=9ccfd8)](https://github.com/socatlolmeow/drift/commits/main)
[![License](https://img.shields.io/github/license/socatlolmeow/drift?style=flat-square&labelColor=191724&color=f6c177)](LICENSE)

[![Build](https://img.shields.io/github/actions/workflow/status/socatlolmeow/drift/rust.yml?branch=main&style=flat-square&label=build&logo=githubactions&logoColor=white&labelColor=191724)](https://github.com/socatlolmeow/drift/actions/workflows/rust.yml)
[![Rust](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square&logo=rust&labelColor=191724)](https://www.rust-lang.org)
[![AUR](https://img.shields.io/aur/version/driftmusic-git?style=flat-square&logo=archlinux&logoColor=white&label=AUR&labelColor=191724&color=1793d1)](https://aur.archlinux.org/packages/driftmusic-git)

</div>

> [!NOTE]
> Development will slow down because of mental health and other personal concerns. Thanks for understanding :3c

<div align="center">
  <img src="https://github.com/socatlolmeow/drift/blob/main/examples/showcase.gif?raw=true" alt="Drift showcase" />
</div>

---

**Quick start:** [install Drift](#installation), then run:

```bash
drift "daft punk"
```

Press `Enter` to play, `a` to queue, `f` to like a song and `?` for every keybind.

## Table of contents

- [Features](#features)
- [Platform support](#platform-support)
- [Installation](#installation)
  - [Prebuilt binaries](#prebuilt-binaries)
  - [Arch Linux (AUR)](#arch-linux-aur)
  - [Install script](#install-script)
  - [From source](#from-source)
  - [Nix](#nix)
  - [Installing mpv and yt-dlp manually](#installing-mpv-and-yt-dlp-manually)
- [First run](#first-run)
- [Usage](#usage)
  - [Shell completions](#shell-completions)
- [Views and searching](#views-and-searching)
- [Keybinds](#keybinds)
- [Commands](#commands)
- [Sleep timer](#sleep-timer)
- [Liked songs](#liked-songs)
- [Layouts](#layouts)
- [Lyrics and cover art](#lyrics-and-cover-art)
- [Media keys and system controls](#media-keys-and-system-controls)
- [Configuration](#configuration)
  - [Streaming or downloading](#streaming-or-downloading)
  - [Saving songs permanently](#saving-songs-permanently)
  - [Local files](#local-files)
  - [Discord rich presence](#discord-rich-presence)
  - [Last.fm scrobbling](#lastfm-scrobbling)
  - [ListenBrainz scrobbling](#listenbrainz-scrobbling)
  - [Event hooks](#event-hooks)
  - [Custom keys](#custom-keys)
  - [Environment variables](#environment-variables)
- [Where Drift keeps its files](#where-drift-keeps-its-files)
- [Troubleshooting](#troubleshooting)
- [Contributing](#contributing)
- [License](#license)

---

## Features

**Play and browse**

- **Vim-style keybinds:** `j`/`k`, `gg`/`ge`, counts like `5j`, `Ctrl-d`/`Ctrl-u` for half pages, and `:` for a command line with Tab completion and history
- **No account needed:** search YouTube Music for songs, albums and playlists, and play them straight away
- **Fast starts:** stream URLs are cached for 4 hours and the next queued track is resolved while the current one plays
- **Discovery:** `ga` for an artist's songs, `gs` for similar songs, `gb` for the album, and `:album` / `:playlist` to search for albums and playlists
- **Song menu:** `G` opens per-song actions such as play next, queue, add to a playlist, like, download and track info
- **Playback tools:** shuffle, repeat, playback speed from 0.25x to 4x, and a [sleep timer](#sleep-timer)

**Your library**

- **Queue and playlists:** build a queue, save, rename and reorder playlists, or import any YouTube / YouTube Music playlist by URL
- **Liked Songs:** press `f` to heart a song. Liked songs get a ♥ everywhere and are collected in their own playlist
- **Listening history:** Recently Played and Most Played views, with persistent play counts
- **Session restore:** your queue and position come back the next time you start Drift

**Lyrics and artwork**

- **Synced lyrics** from LRCLIB in a side panel or fullscreen, with the current line filled in as it's sung
- **Four fullscreen layouts:** lyrics, cover art and lyrics, a centered stage view and a wide card view
- **Real cover art** in terminals that support the Kitty, iTerm2 or Sixel graphics protocols, with a colored half-block preview everywhere else

**Offline and downloads**

- **Downloads:** save songs, albums or playlists as audio files in their original format, no ffmpeg needed
- **Local files:** your music folder shows up as its own playlist and plays from disk, offline. Songs you downloaded also play from disk wherever they appear

**Integrations**

- **Media keys and system controls** on Linux (MPRIS, works with `playerctl` and Waybar), macOS (Now Playing) and Windows (System Media Transport Controls)
- **Discord rich presence** with cover art, a progress bar and a "Listen Along" button
- **Last.fm and ListenBrainz scrobbling**, with "now playing" updates and an on-disk retry queue for scrobbles that couldn't be delivered
- **Event hooks:** run any program when a song starts or ends, playback pauses or stops, a song is liked, a download finishes and more, on Linux, macOS and Windows

**Setup and customization**

- **First-run setup:** a short full-screen wizard writes your `config.toml` for you
- **One TOML file** for volume, seek step, shuffle/repeat defaults, accent color, custom keybinds, audio options, local files and all integrations
- **Remappable keys:** every main-view action can be rebound or unbound
- **Shell completions** for bash, zsh, fish, elvish and PowerShell
- **Built-in help:** a tabbed help screen (`?`) and `:help` for the commands

## Platform support

| Platform | How to get Drift | Media keys and system controls |
| --- | --- | --- |
| Linux (x86_64, ARM) | prebuilt binary, AUR, install script, Nix or source | MPRIS |
| macOS (Intel, Apple Silicon) | prebuilt binary or source | Now Playing |
| Windows | build from source (no prebuilt binary) | System Media Transport Controls |

Drift needs [mpv](https://mpv.io/) and [yt-dlp](https://github.com/yt-dlp/yt-dlp) on every platform.

## Installation

Drift needs [mpv](https://mpv.io/) for playback and [yt-dlp](https://github.com/yt-dlp/yt-dlp) to get the audio streams. Run `drift --check` at any time to see if both are installed.

### Prebuilt binaries

Download the archive for your system (Linux or macOS, x86_64 or ARM) from the [latest release](https://github.com/socatlolmeow/drift/releases/latest), then extract it and put `drift` somewhere on your `$PATH`:

```bash
tar xzf drift-*.tar.gz
sudo mv drift-*/drift /usr/local/bin/
```

You still need `mpv` and `yt-dlp`, see below. Each archive has a `.sha256` file next to it if you want to verify the download.

### Arch Linux (AUR)

```bash
yay -S driftmusic-git
```

Any AUR helper works. You can also build it by hand:

```bash
git clone https://aur.archlinux.org/driftmusic-git.git
cd driftmusic-git
makepkg -si
```

`mpv` and `yt-dlp` are pulled in automatically.

### Install script

Works on Arch, Debian/Ubuntu, Fedora, openSUSE, Void, Alpine and Gentoo. It installs the dependencies and builds Drift with cargo.

```bash
git clone https://github.com/socatlolmeow/drift.git
cd drift
./install.sh
```

### From source

Install the dependencies and [Rust](https://rustup.rs/) 1.88 or newer, then:

```bash
git clone https://github.com/socatlolmeow/drift.git
cd drift
cargo install --path .
```

This puts `drift` in `~/.cargo/bin/`, which is on your `$PATH` if you installed Rust with rustup. This is also the way to get Drift on Windows.

### Nix

The repo has a flake that puts `mpv` and `yt-dlp` on Drift's `PATH` for you:

```bash
nix run github:socatlolmeow/drift
```

### Installing mpv and yt-dlp manually

| Platform | Command |
| --- | --- |
| Debian / Ubuntu | `sudo apt install mpv` and `pipx install yt-dlp` |
| macOS | `brew install mpv yt-dlp` |
| Arch | `sudo pacman -S mpv yt-dlp` |
| Windows | `winget install mpv.net yt-dlp.yt-dlp` or `scoop install mpv yt-dlp` |

## First run

The first time you start Drift in a terminal without a `config.toml`, a short full-screen setup opens. It checks that `mpv` and `yt-dlp` are installed and then asks for:

- the accent color and the starting volume
- whether to restore your queue and position between sessions
- streaming or downloading, and the download folder
- browser cookies for yt-dlp, in case YouTube asks you to sign in
- Last.fm, including the sign-in
- Discord rich presence

Every question has a default, and a review screen comes last. The setup writes `config.toml` and starts the player. Press `Esc` on the first screen to skip it. Drift then runs with the defaults and doesn't create a config file. Skipped parts, like ListenBrainz, can always be added by hand later, see [Configuration](#configuration).

## Usage

```bash
drift                    # start the player
drift "daft punk"        # start with a search
drift --check            # check that mpv and yt-dlp are installed
drift --completions zsh  # print a shell completion script
drift --lastfm-login     # sign in to Last.fm
drift --lastfm-logout    # sign out of Last.fm
drift --help
drift --version
```

Press `/` to search, `Enter` to play, `a` to add a song to the queue and `?` for the full list of keybinds. Inside the player, `:help` lists the commands.

### Shell completions

`drift --completions <shell>` prints a completion script for `bash`, `zsh`, `fish`, `elvish` or `powershell`. For example:

```bash
drift --completions bash > ~/.local/share/bash-completion/completions/drift
drift --completions zsh > ~/.zfunc/_drift
drift --completions fish > ~/.config/fish/completions/drift.fish
```

For zsh, `~/.zfunc` must be in your `fpath` before `compinit` runs. Restart your shell afterwards.

## Views and searching

Drift has five views. `Tab` and `Shift-Tab` cycle through them, or jump straight to one:

| View | Jump | What it shows |
| --- | --- | --- |
| Results | `gr` / `:results` | search results, or the songs of an artist, album or playlist you opened |
| Queue | `gq` / `:queue` | what plays next. `Q` toggles a queue sidebar next to the other views |
| Playlists | `gp` / `:playlists` | Liked Songs, Local Files and your saved playlists |
| Recently Played | `gh` / `:recent` | songs you played lately |
| Most Played | `gm` / `:mostplayed` | your songs ranked by play count |

**Searching.** `/` opens the search box. Press `↑` / `↓` in it to switch between searching **songs**, **albums** and **playlists**. The box lists your recent searches, and `Ctrl-↑` / `Ctrl-↓` step through them. Picking an album or playlist opens its songs.

**The command line.** `:` opens it. `Tab` and `Shift-Tab` (or `Ctrl-n` / `Ctrl-p`) complete commands, `↑` / `↓` browse earlier commands, `Ctrl-u` clears the line and `Ctrl-w` deletes the last word.

**Help.** `?` opens a tabbed help screen with six pages: Start, Navigate, Playback, Library, Menus and Commands. Switch pages with `←` / `→`, `h` / `l`, `Tab` or `1` to `6`, and scroll with `j` / `k`.

## Keybinds

These are the defaults. You can change them, see [Custom keys](#custom-keys).

**Moving around**

| Key | Action |
| --- | --- |
| `j` `k` / `↓` `↑` | move (counts work: `5j`) |
| `Ctrl-d` `Ctrl-u` | half page down / up |
| `Ctrl-f` `Ctrl-b` / `PgDn` `PgUp` | page down / up |
| `gg` `ge` / `Home` `End` | jump to top / bottom (`5gg` goes to row 5) |
| `Tab` `Shift-Tab` | cycle through the views |
| `gr` `gq` `gp` `gh` `gm` | jump to Results / Queue / Playlists / Recently Played / Most Played |
| `Q` | toggle the queue sidebar |
| `/` `:` | search (filter on Queue and Playlists) / command line |
| `?` | help |
| `q` | quit |

**Playback**

| Key | Action |
| --- | --- |
| `Enter` | play the selected song |
| `Space` | pause / resume |
| `n` `N` | next / previous track |
| `h` `l` / `←` `→` | seek back / forward (counts: `6l`) |
| `+` `-` | volume up / down |
| `s` `r` | toggle shuffle / cycle repeat |

**Queue and playlists**

| Key | Action |
| --- | --- |
| `a` `A` `P` | queue the song / queue all results / play all results |
| `dd` `x` | remove from queue or playlist |
| `J` `K` | move a queue or playlist item down / up |
| `f` | like / unlike the highlighted song (or the playing one) |
| `G` | song menu |

**Discovery**

| Key | Action |
| --- | --- |
| `ga` | go to the artist |
| `gs` | see similar songs |
| `gb` | go to the album |
| `gB` | save the album as a playlist |

**Downloads**

| Key | Action |
| --- | --- |
| `D` | download the current song |
| `gd` | download the highlighted song |
| `gD` | download the whole album, playlist, queue or loaded results |

**Lyrics and fullscreen**

| Key | Action |
| --- | --- |
| `L` | toggle the lyrics panel |
| `F` | cycle fullscreen lyrics → cover art and lyrics → stage view → card view → player |

## Commands

Press `:` to open the command line. Most commands have short aliases (`:vol`, `:sa`, `:ar` and so on).

| Command | Action |
| --- | --- |
| `:search "query"` | search YouTube Music |
| `:play [N]` | play or resume, or play row `N` |
| `:pause` `:resume` `:toggle` `:stop` | control playback |
| `:next` `:prev` | next / previous track |
| `:seek 90` `1:30` `+10` | absolute or relative seek |
| `:vol 50` `+5` | set or change the volume |
| `:speed 1.25` `+0.25` `reset` | playback speed from 0.25x to 4x (alias `:spd`) |
| `:sleep 30` `song` `off` | stop playback after 30 minutes or after the current song; `off` cancels |
| `:shuffle` `:repeat [off\|all\|one]` | playback modes |
| `:add [N]` `:addall` `:playall` | queue results |
| `:remove [N]` `:clear` | remove from the queue / clear it |
| `:save name` `:load name` `:append name` | work with playlists |
| `:save! name` | save and overwrite an existing playlist |
| `:savealbum [name]` `:saveresults [name]` | save an album or the results directly as a playlist |
| `:addto name` `:delpl name` | add a song to / delete a playlist |
| `:rename "old" "new"` | rename a playlist |
| `:like` `:unlike` | add the selected song to / remove it from Liked Songs |
| `:import URL` | import a YouTube / YouTube Music playlist |
| `:album [query]` | open the selected song's album, or search albums |
| `:playlist query` | search YouTube Music playlists |
| `:similar` | songs similar to the selected one (also `:radio`) |
| `:artist` | songs by the selected song's artist |
| `:download [current\|selected\|all]` | download audio files (defaults to the current song; alias `:dl`) |
| `:scan` | rescan the music folder for local songs |
| `:results` `:queue` `:playlists` `:recent` `:mostplayed` | switch view |
| `:lyrics` | toggle the lyrics panel |
| `:layout [1\|2]` | switch the screen layout, or toggle without an argument (also `Ctrl-L`) |
| `:help` | open the help |
| `:quit` | quit |

`:save` refuses to overwrite an existing playlist. Use `:save!` to replace it or `:append` to add to the end of it.

## Sleep timer

`:sleep 30` stops playback after 30 minutes (1 to 1440). `:sleep song` stops it when the current song ends, even with repeat-one on. `:sleep off` cancels the timer, and `:sleep` on its own shows what is set.

The time left shows in the player bar. Stopping playback by hand also ends the timer, and the timer isn't saved between sessions. It stops playback the same way `:stop` does, so your queue stays as it was.

## Liked songs

Press `f` on a song to like it. Press `f` again to unlike it. You can also use `:like` and `:unlike`, or pick Like / Unlike in the song menu (`G`).

- **Which song:** the highlighted one, or the playing song when nothing is highlighted (for example on the playlist list). In fullscreen lyrics and the cover view, `f` always acts on the playing song.
- **The heart:** liked songs show a red ♥ in the Results, Queue, playlist and history lists, next to the artist in the player bar, and in the cover view (♡ when the song isn't liked).
- **The playlist:** liked songs are saved in a playlist called Liked Songs, which is always first in the Playlists tab. It works like any other playlist: open it, play it with `:load Liked Songs`, download it with `gD`, reorder it with `J`/`K`. New likes go to the end, and removing a song from it unlikes it.
- **Commands are not toggles:** `:like` on a liked song and `:unlike` on a song that isn't liked do nothing, so they are safe in scripts and key sequences.

Likes are stored with your other playlists, in `playlists.json`. Deleting the Liked Songs playlist removes all your likes. If you already have a playlist named exactly `Liked Songs`, Drift uses it as your likes list.

## Layouts

Drift has two screen layouts. Switch with `:layout 1`, `:layout 2` or `Ctrl-L` (which toggles), or pick the one you start with using `layout = 2` under `[ui]` in `config.toml`. A switch made while running lasts until you quit.

**Layout 1** is the classic one: tabs on top, a list in the middle and the player bar at the bottom.

**Layout 2** is a grid of thin-bordered panels that fills the window:

- a player panel on top with the play state and elapsed time on the left, the song and artist in the middle and the volume slider on the right. Its bottom border is the progress bar
- the tabs, centered under it
- the list as an `Artist | Title | Album | Time` table on the left (about 70% of the width)
- synced lyrics and the cover art stacked on the right (about 30%)
- a spectrum visualizer under the list
- a status bar with the mode, a small indicator (busy spinner, pending keys or play state), status messages, and the song count and total length of the list you are looking at

> [!NOTE]
> This layout is highly inspired by [`rmpc`](https://github.com/mierak/rmpc).

The right column needs a window at least 90 columns wide and the visualizer at least 18 rows tall; narrower or shorter windows drop them. The visualizer is an animation that follows the play state, not an analysis of the audio. The fullscreen lyrics views (`F`) look the same in both layouts, and `Q` and `L` only apply to layout 1.

## Lyrics and cover art

Press `L` for a side panel (needs a terminal at least 70 columns wide). Press `F` to cycle through the fullscreen views and back to the player. `Esc`, `q` or `L` also closes any fullscreen view.

| View | What you get |
| --- | --- |
| Lyrics panel (`L`) | lyrics in a side panel next to the song list |
| Fullscreen lyrics | lyrics only |
| Cover art and lyrics | square artwork, title, artist, album and a progress bar with elapsed and remaining time on the left, lyrics on the right |
| Stage view | a centered "now playing poster": the cover on top, then the title (with its heart), artist, album and progress bar, and a small window of lyrics underneath. On short windows the cover is dropped first, then the lyric window shrinks |
| Card view | the wide version: the cover on the left and, next to it, the playback state (playing, paused or loading), the title (with its heart on the right), artist, album, a small window of lyrics and the progress bar. It falls back to the stage view when the window is too small (roughly under 65 columns or 15 rows) |

All the fullscreen views hide the bottom player bar to give the artwork and lyrics more room.

The current line gets bold, white text on a dark neutral band with extra breathing room, while nearby lines fade with distance, and it fills in as it's sung. Songs without synced lyrics show plain text that you can scroll with `j`/`k`.

All the fullscreen views keep playback controls available: `Space` to pause or resume, `h`/`l` or the arrow keys to seek, `n`/`N` to skip tracks, `+`/`-` for volume, `s` for shuffle, `r` to cycle repeat and `f` to like the song.

Lyrics come from [LRCLIB](https://lrclib.net) and are only fetched while the panel or fullscreen view is open.

Artwork comes from YouTube thumbnails and is only fetched when a cover view is open. Drift trims black bars and crops and resizes the image to 1000 × 1000 pixels. Terminals that support the Kitty, iTerm2 or Sixel graphics protocols show the image directly; other terminals use colored half blocks for a rough preview. The cover is hidden in very short windows to leave room for track details.

## Media keys and system controls

Drift shows up in your system's media controls, so the current song appears there and your media keys work:

- **Linux:** Drift registers as an [MPRIS](https://specifications.freedesktop.org/mpris-spec/latest/) player. Waybar, your desktop's media widgets, `playerctl` and anything else that speaks MPRIS can see and control it.
- **macOS:** Drift appears in the Now Playing center.
- **Windows:** Drift uses the System Media Transport Controls.

Nothing needs to be enabled in `config.toml`. On Linux, a step-by-step guide covers setup for Waybar and other status bars, media key bindings and troubleshooting.

[![Read the MPRIS guide](https://img.shields.io/badge/Read%20the%20guide-MPRIS%20%26%20Waybar-blue?style=for-the-badge&logo=readthedocs&logoColor=white)](docs/mpris.md)

## Configuration

Settings live in `config.toml` inside Drift's config directory (`~/.config/drift/` on Linux). Drift never rewrites an existing `config.toml`, so your comments are safe. The only thing that writes it is the [first-run setup](#first-run), and only when there is no file yet. Restart Drift after editing.

```toml
[playback]
volume = 80
shuffle = false
repeat = "off"        # off, all or one
autoplay = false
restore_session = true
seek_step = 5.0
volume_step = 5.0

[artist]
popular_first = false # list an artist's most popular songs first, then more below

[ui]
accent = "cyan"       # a color name or a hex value like "#FF8800"
layout = 1            # 1 or 2, see Layouts

[discord]
client_id = ""        # set this to enable Discord rich presence

[lastfm]
api_key = ""          # set both to enable Last.fm scrobbling, then run `drift --lastfm-login`
api_secret = ""

[listenbrainz]
token = ""            # set this to enable ListenBrainz scrobbling

[local]
enabled = true                 # scan the music folder and list it as a playlist
dir = ""                       # empty: use audio.download_dir
playlist = "Local Files"       # name of that playlist
recursive = true               # also look inside subfolders
prefer_local = true            # play songs found on disk from disk, even from search results
extensions = ["opus", "webm", "m4a", "mp3", "flac", "ogg", "wav", "aac", "mka"]

[audio]
download = false               # false: stream songs; true: download to the cache first
download_max_minutes = 15      # with download = true, longer songs are still streamed (0 = no limit)
download_dir = "~/Music/drift" # the directory where songs are saved
cookies_from_browser = ""      # e.g. "firefox" or "chrome"; passed to yt-dlp when YouTube blocks playback
stream_client = ""             # e.g. "android_vr", the YouTube client yt-dlp uses to stream songs
```

Accent color names are `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `gray`, `dark-gray`, `light-red`, `light-green`, `light-yellow`, `light-blue`, `light-magenta`, `light-cyan` and `white`.

Keybinds go in a `[keys]` section, see [Custom keys](#custom-keys). If you already have a `config.toml` from an older version, add the `[audio]`, `[local]`, `[lastfm]` and `[listenbrainz]` sections by hand (a missing section just uses the defaults), since Drift never rewrites the file.

### Streaming or downloading

By default Drift streams songs, so playback starts right away, even for hour-long tracks. It resolves streams with yt-dlp's `visionos` client, which is fast and needs no extra setup, caches the resolved URLs for 4 hours and resolves the next queued track while the current one plays. Set `stream_client` under `[audio]` to use a different client.

With `download = true` songs are cached on disk first, and the next song in the queue is fetched in the background while the current one plays. Songs longer than `download_max_minutes` are still streamed.

### Saving songs permanently

Set `download_dir` under `[audio]` in `config.toml` (default: `~/Music/drift`). The directory is created when needed. `~` expands to your home directory; relative paths resolve from the directory where you start Drift. Restart Drift after changing it.

- Press `D` to download the current song, including from fullscreen lyrics or cover art.
- Press `gd` to download the highlighted song without changing playback.
- Press `gD` to download all songs in the open album, playlist or queue. On the playlist list, it downloads the highlighted playlist. For search results and history, it downloads all currently loaded songs.
- In an album/playlist search picker, press `d` to download the entire collection. To download one song instead, press `Enter`, highlight the song, then press `gd`.
- The `G` context menu also offers `d` for one song and `D` for the whole list.
- Commands: `:download` (current song), `:download selected`, and `:download all`. `:dl` is an alias.

Downloads run in the background, one batch at a time, with progress and a completion summary. Duplicate songs within a batch are downloaded once, existing files are kept, and a failed song does not stop the rest. Keep Drift open until the batch finishes.

Files use the best available audio-only format in its original container, such as `.webm` or `.m4a`; no MP3 conversion or ffmpeg is required. Permanent downloads are separate from the playback cache: they work regardless of `audio.download` or `download_max_minutes`, use `cookies_from_browser` when configured, and are never automatically pruned.

### Local files

Drift can play the audio files in your music folder without the network. By default that is the directory your downloads go to (`audio.download_dir`, the one chosen during setup), so everything you download is playable offline right away. Set `dir` under `[local]` to use a different folder, for example `dir = "~/Music"`.

- **The playlist:** the folder shows up in the Playlists tab as `Local Files` (change the name with `playlist`), right after Liked Songs. It appears once the folder has at least one song. It works like any other playlist for playing, shuffling and queueing, but you can't rename, delete or edit it, because it always mirrors the folder.
- **When it updates:** the folder is scanned when Drift starts and after every download batch. Run `:scan` after adding or removing files by hand.
- **Downloaded songs** (`Artist - Title [id].ext`, the names Drift's own downloads use) keep their YouTube id. With `prefer_local = true` they play from disk wherever they appear (search results, the queue, other playlists, history), and Drift doesn't fetch them again. Set `prefer_local = false` to stream those and only play from disk through the local playlist.
- **Your own files** work too. Names like `Artist - Title.mp3` are split into artist and title; anything else uses the file name as the title and `Unknown` as the artist. They have no cover art, no Discord presence and nothing to download, but lyrics, scrobbling, likes, history and session restore work.
- **Which files count:** `extensions` (case-insensitive). Hidden files and folders are skipped, and `recursive = false` ignores subfolders.

### Discord rich presence

This is off by default.

1. Create an application at https://discord.com/developers/applications. Its name is what Discord shows after "Listening to".
2. Copy the Application ID into `client_id` under `[discord]` in `config.toml`.
3. Restart Drift.

Your status then shows the current song with cover art, album, a progress bar and a "Listen Along" button. If Discord isn't running, Drift keeps retrying quietly in the background.

### Last.fm scrobbling

This is off by default. Last.fm gives every application its own API key, so you create one for Drift:

1. Create an API account at https://www.last.fm/api/account/create (any name works, the callback URL can stay empty).
2. Copy its API key and shared secret into `api_key` and `api_secret` under `[lastfm]` in `config.toml`.
3. Run `drift --lastfm-login`, open the link it prints, allow access and press Enter. Your password is never seen by Drift.
4. Start Drift. `drift --lastfm-logout` signs out again.

Drift follows Last.fm's rules: the current song is sent as "now playing" when it starts, and a play is scrobbled once the song is longer than 30 seconds and you have listened to half of it or four minutes, whichever comes first. Seeking, pausing and playback speed are accounted for, and repeat-one scrobbles every round. The primary artist of a song is submitted, not the joined credit.

Requests run in the background and never slow the player down. Scrobbles that cannot be delivered (offline, Last.fm down) are kept in `lastfm_queue.json` in the state directory and retried with backoff, also after a restart, for up to 14 days, which is as far back as Last.fm accepts. The session key is stored in `lastfm.json` next to `config.toml`, readable only by you; the shared secret lives in `config.toml`, so keep that file private. If Last.fm rejects your credentials, Drift shows a message and stops scrobbling until you log in again.

### ListenBrainz scrobbling

This is off by default, and it can run next to Last.fm. ListenBrainz has no application keys and no sign-in step, you only need your user token:

1. Sign in at https://listenbrainz.org and copy your user token from https://listenbrainz.org/settings/.
2. Paste it into `token` under `[listenbrainz]` in `config.toml`.
3. Start Drift.

Plays are judged by the same rules as for Last.fm (see above) and the current song is sent as "now playing" when it starts. The song's duration is included when it is known.

Requests run in the background. Scrobbles that cannot be delivered are kept in `listenbrainz_queue.json` in the state directory and retried with backoff, also after a restart. ListenBrainz accepts listens of any age, so they are kept until delivered. The token gives access to your listens, so keep `config.toml` private. If ListenBrainz rejects the token, Drift shows a message and stops sending until you restart it with a working token.

### Event hooks

Drift can run a program whenever something happens, such as a desktop notification when a new song starts. Add one `[[hooks]]` block to `config.toml` for each program:

```toml
[[hooks]]
event = "song_start"
command = "notify-send"
args = ["{title}", "{artist}"]
```

[![Read the hooks guide](https://img.shields.io/badge/Read%20the%20guide-Event%20hooks-blue?style=for-the-badge&logo=readthedocs&logoColor=white)](docs/hooks.md)

### Custom keys

To change keys, add a `[keys]` section to `config.toml`. Each line sets an action to one key or a list of keys and replaces that action's default keys. Everything you leave out keeps its default.

```toml
[keys]
quit = "ctrl+q"
move_down = ["j", "down", "ctrl+n"]
move_up = ["k", "up", "ctrl+p"]
go_top = ["gg", "home"]
shuffle = []                  # an empty list unbinds the action
```

A key is a character (`"x"`, `"G"`, `"/"`), a name (`space`, `enter`, `esc`, `tab`, `backtab`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `menu`, `f1` to `f12`), `ctrl+` plus a key, or a sequence like `"gg"` or `"ctrl+x g"`. Counts (`5j`) keep working on any binding. If you bind a key that is a default of another action, the other action loses it. A mistake in `[keys]` shows a message at startup and falls back to the default keys.

| Action | Default keys |
| --- | --- |
| `move_down` `move_up` | `j` `down` / `k` `up` |
| `half_page_down` `half_page_up` | `ctrl+d` / `ctrl+u` |
| `page_down` `page_up` | `ctrl+f` `pagedown` / `ctrl+b` `pageup` |
| `go_top` `go_bottom` | `gg` `home` / `ge` `end` |
| `next_view` `prev_view` | `tab` / `backtab` |
| `view_results` `view_queue` `view_playlists` | `gr` / `gq` / `gp` |
| `view_recent` `view_most_played` | `gh` / `gm` |
| `toggle_queue_sidebar` | `Q` |
| `activate` | `enter` |
| `pause` | `space` |
| `next` `prev` | `n` `>` / `N` `<` |
| `seek_back` `seek_forward` | `h` `left` / `l` `right` |
| `volume_up` `volume_down` | `+` `=` / `-` `_` |
| `add` `add_all` `play_all` | `a` / `A` / `P` |
| `delete` | `x` `delete` `dd` |
| `move_item_down` `move_item_up` | `J` / `K` |
| `shuffle` `repeat` | `s` / `r` |
| `like` | `f` |
| `menu` | `G` `menu` |
| `go_artist` `go_similar` `go_album` `save_album` | `ga` / `gs` / `gb` / `gB` |
| `download` `download_selected` `download_all` | `D` / `gd` / `gD` |
| `lyrics_panel` `lyrics` | `L` / `F` |
| `search` `command` | `/` / `:` |
| `help` | `?` |
| `quit` | `q` |
| `back` | `backspace` `esc` |

In the Playlists tab `seek_forward` opens the selected playlist, and `seek_back` or `back` leaves it. Only the main view is remappable. Popups, the command line and fullscreen lyrics keep their own keys, and the in-app help (`?`) still lists the defaults.

### Environment variables

| Variable | What it does |
| --- | --- |
| `DRIFT_CONFIG_DIR` | where Drift keeps `config.toml`, your playlists and the Last.fm session |
| `DRIFT_STATE_DIR` | where Drift keeps the saved session, history and scrobble queues |
| `DRIFT_MPV_ARGS` | extra arguments passed to mpv |

## Where Drift keeps its files

On Linux the directories below are the defaults. On macOS and Windows Drift uses the platform's own config, cache and local data folders instead. Settings from the older `ytm-tui` folder are moved over automatically.

| What | File | Directory |
| --- | --- | --- |
| Settings | `config.toml` | config (`~/.config/drift/`) |
| Playlists and likes | `playlists.json` | config |
| Last.fm session | `lastfm.json` | config |
| Saved session | `session.json` | state (`~/.local/state/drift/`) |
| Listening history | `history.json` | state |
| Undelivered scrobbles | `lastfm_queue.json`, `listenbrainz_queue.json` | state |
| Playback cache | `audio/` | cache (`~/.cache/drift/`) |
| Downloads | your songs | `audio.download_dir` (`~/Music/drift`) |

Back up `playlists.json` and `history.json` if you want to keep your library and play counts. Everything else can be recreated.

## Troubleshooting

**Drift says mpv or yt-dlp is missing.** Run `drift --check` to see which one, and install it with the table in [Installing mpv and yt-dlp manually](#installing-mpv-and-yt-dlp-manually).

**Playback fails with "Sign in to confirm you're not a bot".** YouTube wants a login. Set `cookies_from_browser` under `[audio]` to a browser you're logged into YouTube with (for example `"firefox"`), then restart Drift. Updating yt-dlp also helps, since YouTube changes things often.

**Songs are slow to start or fail to load.** Update yt-dlp first, since YouTube changes often. If it keeps happening, try setting `stream_client` under `[audio]` (for example `"android_vr"`) and restart Drift.

**The lyrics panel doesn't show up.** It needs a terminal at least 70 columns wide. Make the window wider or use `F` for fullscreen lyrics.

**Cover art looks blocky or is missing.** Press `F` twice from the player to open the cover view. A blocky preview means Drift couldn't detect Kitty, iTerm2 or Sixel graphics support in your terminal. If you see "Cover art unavailable", the YouTube thumbnail couldn't be fetched or decoded. In very short windows, make the terminal taller to show the cover.

**Plays don't show up on Last.fm.** Check that Drift didn't show a Last.fm message in the status line, that `api_key` and `api_secret` are both set, and that `drift --lastfm-login` succeeded. Songs shorter than 30 seconds are never scrobbled, and Last.fm can take a minute to show new plays.

**Plays don't show up on ListenBrainz.** Check that Drift didn't show a ListenBrainz message in the status line and that the `token` under `[listenbrainz]` is your current user token. Songs shorter than 30 seconds are never scrobbled, and new listens can take a minute to appear.

**Media keys or Waybar don't see Drift.** On Linux, check that a D-Bus session bus is running and follow the [MPRIS guide](docs/mpris.md).

**`drift: command not found`.** Make sure `~/.cargo/bin` is in your `$PATH`.

**`gb` opens the wrong album.** Drift looks albums up by album and artist name, so it can guess wrong, and the song needs album info to begin with. `:album <query>` lets you search for it yourself.

**The first-run setup didn't open.** It only runs in an interactive terminal and only when there is no `config.toml`. Delete or move your config file to see it again.

You can run several Drift windows at once. Only the first one restores and saves the session, and playlists saved from different windows are merged instead of overwritten.

## Contributing

Bug reports, ideas and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [LLM policy](LLM_POLICY.md) before you start. To build and run the tests:

```bash
cargo build
cargo test
```

Recent changes are listed in [CHANGELOG.md](CHANGELOG.md), and everyone who helped is in [CONTRIBUTORS.md](CONTRIBUTORS.md).

## License

[Drift](https://github.com/socatlolmeow/drift) is free software, released under the [GNU General Public License version 3 or later](https://www.gnu.org/licenses/gpl-3.0.html).

Drift is not affiliated with YouTube, YouTube Music or Google.
