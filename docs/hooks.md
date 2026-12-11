## Event hooks

Event hooks let Drift run a program of your choice when something happens: a new song starts, playback pauses, you like a song, a download finishes, and so on. Use them for desktop notifications, status bar updates, logging, or anything else a command can do.

Hooks work on Linux, macOS and Windows. They are set up in `config.toml`, and Drift must be restarted after you edit it.

### A first hook

Show a notification every time a new song starts. On Linux this needs `notify-send` (part of `libnotify`):

```toml
[[hooks]]
event = "song_start"
command = "notify-send"
args = ["{title}", "{artist}"]
```

Each `[[hooks]]` block is one hook. Add as many as you like, including several for the same event. Hooks for one event all start at the same time, in no particular order.

### Settings

| Key | Meaning | Default |
| --- | --- | --- |
| `event` | When to run, see [Events](#events). | required |
| `command` | The program to run. A leading `~/` means your home folder. | required |
| `args` | A list of arguments, see [Placeholders](#placeholders-and-environment-variables). | `[]` |
| `timeout` | Seconds after which a hook that is still running is stopped. `0` means no limit. | `30` |

Drift runs `command` directly and does not use a shell. That keeps hooks identical on every platform and means a song title can never be interpreted as a command. If you want shell features such as pipes or redirects, start a shell yourself, see [Using a shell](#using-a-shell).

Event names are not case-sensitive, and `song-start` works as well as `song_start`.

### Events

| Event | Runs when |
| --- | --- |
| `start` | Drift has started. |
| `quit` | Drift is exiting. Drift waits for these hooks to finish (or time out) before it closes. |
| `song_start` | A song begins playing. This includes songs that repeat and the song restored from your last session. |
| `song_end` | A song played all the way to its end. Skipping to another song does not count. |
| `pause` | Playback was paused, from Drift, a media key or any other MPRIS / system control. |
| `resume` | Paused playback continued. |
| `stop` | Playback stopped: the queue ran out, you used `:stop`, the sleep timer fired, or playback failed repeatedly. |
| `like` | A song was added to Liked Songs. |
| `unlike` | A song was removed from Liked Songs. |
| `download_finished` | A download job finished, whether or not every song was saved. |

### Placeholders and environment variables

Every value is available in two ways. Write `{name}` in `args` and Drift replaces it, or read the environment variable `DRIFT_NAME` (the name in capitals) from inside the program.

| Name | Value | Available |
| --- | --- | --- |
| `event` | The event name, such as `song_start`. | always |
| `volume` | Volume from 0 to 130. | always |
| `position` | Playback position in whole seconds. | always |
| `id` | The YouTube video ID. | always, empty when no song is involved |
| `title` | Song title. | always, empty when no song is involved |
| `artist` | Artist or credit line. | always, empty when no song is involved |
| `album` | Album name. | always, empty when unknown |
| `url` | The song's YouTube Music link. | always, empty when no song is involved |
| `duration` | Length in seconds. | always, empty when unknown |
| `directory` | The folder songs were saved to. | `download_finished` |
| `saved` | How many songs were saved. | `download_finished` |
| `failed` | How many songs failed. | `download_finished` |
| `error` | The error message. | `download_finished`, only if the whole job failed |

The `start` event has no song, so the song values are empty. `quit`, `stop`, `pause`, `resume` and `song_end` carry the song that was current at that moment.

A `{name}` Drift does not know is left exactly as written. Values are inserted as they are and are never expanded a second time, so a song called `{artist}` shows up literally.

Prefer the environment variables when a program needs a value that might contain unusual characters, or when you are using a shell script: `"$DRIFT_TITLE"` is always safe inside quotes.

### Examples

#### Notifications

Linux:

```toml
[[hooks]]
event = "song_start"
command = "notify-send"
args = ["--app-name=Drift", "{title}", "{artist}"]
```

macOS (uses the built-in `osascript`):

```toml
[[hooks]]
event = "song_start"
command = "osascript"
args = [
  "-e", "on run argv",
  "-e", "display notification (item 2 of argv) with title (item 1 of argv)",
  "-e", "end run",
  "{title}", "{artist}",
]
```

Windows (needs the [BurntToast](https://github.com/Windos/BurntToast) PowerShell module, install it once with `Install-Module BurntToast`):

```toml
[[hooks]]
event = "song_start"
command = "powershell"
args = ["-NoProfile", "-Command", "New-BurntToastNotification -Text $env:DRIFT_TITLE, $env:DRIFT_ARTIST"]
```

#### Write the current song to a file

Handy for status bars and streaming overlays. See [Using a shell](#using-a-shell) for why `sh` is used here.

```toml
[[hooks]]
event = "song_start"
command = "sh"
args = ["-c", "printf '%s - %s\\n' \"$DRIFT_ARTIST\" \"$DRIFT_TITLE\" > \"$HOME/.cache/drift-now-playing\""]

[[hooks]]
event = "stop"
command = "sh"
args = ["-c", ": > \"$HOME/.cache/drift-now-playing\""]
```

#### Run your own script

```toml
[[hooks]]
event = "song_end"
command = "~/.config/drift/on-song-end.sh"
```

The script gets all values as `DRIFT_*` environment variables, so it needs no arguments. Make it executable (`chmod +x`) and give it a shebang line.

#### Pause other things while music plays

```toml
[[hooks]]
event = "song_start"
command = "~/bin/dim-lights"
args = ["on"]

[[hooks]]
event = "stop"
command = "~/bin/dim-lights"
args = ["off"]
```

### Using a shell

A shell is just another program, so start the one you want and hand it a script:

| Platform | `command` | `args` starts with |
| --- | --- | --- |
| Linux, macOS | `sh` or `bash` | `["-c", "your script"]` |
| Windows (PowerShell) | `powershell` | `["-NoProfile", "-Command", "your script"]` |
| Windows (cmd) | `cmd` | `["/C", "your script"]` |

Read song values from the environment (`$DRIFT_TITLE` in `sh`, `$env:DRIFT_TITLE` in PowerShell, `%DRIFT_TITLE%` in `cmd`) instead of putting `{title}` inside the script text. That way a quote in a song title can't break your script.

On Windows give script files their full name with the extension, for example `command = "C:\\Users\\me\\hook.bat"`. In a TOML string a backslash must be written twice, or use single quotes: `'C:\Users\me\hook.bat'`.

### How hooks run

- Hooks run in the background and never slow the player down. Drift does not wait for them, except for `quit`.
- The program gets no input, and its output is discarded. Write to a file or use a notifier if you want to see something.
- On Windows no console window is opened.
- A hook that exits with an error, cannot be started (for example the program is not installed) or runs past its `timeout` is reported in Drift's status line, such as `hook song_start: cannot start notify-send: No such file or directory`.
- A `[[hooks]]` block with an unknown event or an empty `command` is skipped, and Drift shows a warning at startup. The other hooks still work.
- Hooks only run in the Drift instance that triggered them. If you run two instances, each one fires its own events.
- Stopping a hook for taking too long only ends the program Drift started. If that program started others, for example a shell script that launched a long-running tool, those keep running.

### Troubleshooting

**Nothing happens.** Check the status line right after the event for a `hook ...` message. If there is none, make sure the block is in `config.toml` (not commented out), the event name is spelled right, and you restarted Drift.

**`cannot start ...`** The program is not on your `PATH`. Use its full path, or install it.

**Seeing what a hook receives.** Log everything it gets:

```toml
[[hooks]]
event = "song_start"
command = "sh"
args = ["-c", "env | grep '^DRIFT_' >> /tmp/drift-hook.log"]
```

**The notification is empty or shows `{title}`.** Placeholders only exist inside `args`. The `command` itself is not expanded. For a `start` event there is no song, so song values are empty.
