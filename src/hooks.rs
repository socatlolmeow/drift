use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::str::FromStr;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::config::Hook;
use crate::model::Track;
use crate::sys;

const POLL_INTERVAL: Duration = Duration::from_millis(50);

type Vars = Vec<(&'static str, String)>;
type Report = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Start,
    Quit,
    SongStart,
    SongEnd,
    Pause,
    Resume,
    Stop,
    Like,
    Unlike,
    DownloadFinished,
}

impl Event {
    const ALL: [Event; 10] = [
        Event::Start,
        Event::Quit,
        Event::SongStart,
        Event::SongEnd,
        Event::Pause,
        Event::Resume,
        Event::Stop,
        Event::Like,
        Event::Unlike,
        Event::DownloadFinished,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Event::Start => "start",
            Event::Quit => "quit",
            Event::SongStart => "song_start",
            Event::SongEnd => "song_end",
            Event::Pause => "pause",
            Event::Resume => "resume",
            Event::Stop => "stop",
            Event::Like => "like",
            Event::Unlike => "unlike",
            Event::DownloadFinished => "download_finished",
        }
    }
}

impl FromStr for Event {
    type Err = String;

    fn from_str(s: &str) -> Result<Event, String> {
        let wanted = s.trim().to_ascii_lowercase().replace('-', "_");
        Event::ALL
            .into_iter()
            .find(|event| event.name() == wanted)
            .ok_or_else(|| {
                format!(
                    "unknown event \"{}\" (expected one of: {})",
                    s.trim(),
                    Event::ALL.map(Event::name).join(", ")
                )
            })
    }
}

#[derive(Debug, Default)]
pub struct Context {
    vars: Vars,
}

impl Context {
    pub fn var(mut self, name: &'static str, value: impl Into<String>) -> Context {
        self.vars.push((name, value.into().replace('\0', "")));
        self
    }

    pub fn track(self, track: Option<&Track>) -> Context {
        self.var("id", track.map_or("", |t| t.id.as_str()))
            .var("title", track.map_or("", |t| t.title.as_str()))
            .var("artist", track.map_or("", |t| t.artist.as_str()))
            .var(
                "album",
                track
                    .and_then(|t| t.album.as_deref())
                    .unwrap_or_default(),
            )
            .var("url", track.map(Track::url).unwrap_or_default())
            .var(
                "duration",
                track
                    .and_then(|t| t.duration)
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
            )
    }
}

#[derive(Debug, Clone)]
struct Entry {
    event: Event,
    command: String,
    args: Vec<String>,
    timeout: Option<Duration>,
}

pub struct Hooks {
    entries: Vec<Entry>,
    report: Report,
}

impl Hooks {
    pub fn new(
        configured: &[Hook],
        report: impl Fn(String) + Send + Sync + 'static,
    ) -> (Hooks, Option<String>) {
        let mut entries = Vec::new();
        let mut problems = Vec::new();
        for (index, hook) in configured.iter().enumerate() {
            let number = index + 1;
            let event = match hook.event.parse::<Event>() {
                Ok(event) => event,
                Err(e) => {
                    problems.push(format!("hook {number}: {e}"));
                    continue;
                }
            };
            let command = hook.command.trim();
            if command.is_empty() {
                problems.push(format!("hook {number}: command must not be empty"));
                continue;
            }
            entries.push(Entry {
                event,
                command: command.to_string(),
                args: hook.args.clone(),
                timeout: (hook.timeout > 0).then_some(Duration::from_secs(hook.timeout)),
            });
        }
        let warning = (!problems.is_empty())
            .then(|| format!("config.toml [[hooks]]: {}", problems.join("; ")));
        let hooks = Hooks {
            entries,
            report: Arc::new(report),
        };
        (hooks, warning)
    }

    pub fn fire(&self, event: Event, context: Context) {
        let _ = self.spawn(event, context);
    }

    pub fn fire_and_wait(&self, event: Event, context: Context) {
        for handle in self.spawn(event, context) {
            let _ = handle.join();
        }
    }

    fn spawn(&self, event: Event, context: Context) -> Vec<JoinHandle<()>> {
        let mut matching = self
            .entries
            .iter()
            .filter(|entry| entry.event == event)
            .peekable();
        if matching.peek().is_none() {
            return Vec::new();
        }
        let mut vars = context.vars;
        vars.push(("event", event.name().to_string()));
        let vars = Arc::new(vars);
        matching
            .map(|entry| {
                let entry = entry.clone();
                let vars = Arc::clone(&vars);
                let report = Arc::clone(&self.report);
                thread::spawn(move || run(&entry, &vars, &*report))
            })
            .collect()
    }
}

fn run(entry: &Entry, vars: &[(&'static str, String)], report: &dyn Fn(String)) {
    let name = entry.event.name();
    let mut command = Command::new(resolve_command(&entry.command));
    command
        .args(entry.args.iter().map(|arg| expand(arg, vars)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (key, value) in vars {
        command.env(format!("DRIFT_{}", key.to_ascii_uppercase()), value);
    }
    let mut child = match sys::no_window(&mut command).spawn() {
        Ok(child) => child,
        Err(e) => {
            return report(format!(
                "hook {name}: cant start {}: {e}",
                entry.command
            ))
        }
    };
    match wait(&mut child, entry.timeout) {
        Ok(Some(status)) if status.success() => {}
        Ok(Some(status)) => report(format!(
            "hook {name}: {} exited with {status}",
            entry.command
        )),
        Ok(None) => report(format!(
            "hook {name}: {} was stopped after running too long",
            entry.command
        )),
        Err(e) => report(format!("hook {name}: {}: {e}", entry.command)),
    }
}

fn wait(child: &mut Child, timeout: Option<Duration>) -> io::Result<Option<ExitStatus>> {
    let Some(limit) = timeout else {
        return child.wait().map(Some);
    };
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn resolve_command(command: &str) -> PathBuf {
    let home_relative = command
        .strip_prefix("~/")
        .or_else(|| command.strip_prefix("~\\"));
    match (home_relative, dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(command),
    }
}

fn expand(template: &str, vars: &[(&'static str, String)]) -> String {
    let mut out = String::with_capacity(template.len()); // Weird ass function
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        rest = &rest[open..];
        let found = rest.find('}').and_then(|close| {
            let name = &rest[1..close];
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (value, close))
        });
        match found {
            Some((value, close)) => {
                out.push_str(value);
                rest = &rest[close + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
} // ???

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Vars {
        vec![
            ("title", "Get Lucky".to_string()),
            ("artist", "Daft Punk".to_string()),
        ]
    }

    fn hook(event: &str, command: &str) -> Hook {
        Hook {
            event: event.into(),
            command: command.into(),
            ..Hook::default()
        }
    }

    #[test]
    fn expands_known_names_and_keeps_unknown_ones() {
        assert_eq!(
            expand("{artist} - {title} {nope} {", &vars()),
            "Daft Punk - Get Lucky {nope} {"
        );
    }

    #[test]
    fn subsituted_values_are_not_expand_again() {
        let vars = vec![
            ("title", "{artist}".to_string()),
            ("artist", "x".to_string()),
        ];
        assert_eq!(expand("{title}", &vars), "{artist}");
    }

    #[test]
    fn parses_event_names() {
        assert_eq!("song_start".parse::<Event>(), Ok(Event::SongStart));
        assert_eq!(" Song-Start ".parse::<Event>(), Ok(Event::SongStart));
        assert!("nope".parse::<Event>().is_err());
    }

    #[test]
    fn every_event_name_parses_back() {
        for event in Event::ALL {
            assert_eq!(event.name().parse::<Event>(), Ok(event));
        }
    }

    #[test]
    fn invalid_hooks_are_dropped_with_a_warning() {
        let configured = vec![
            hook("song_start", "true"),
            hook("bogus", "true"),
            hook("pause", "  "),
        ];
        let (hooks, warning) = Hooks::new(&configured, |_| {});
        assert_eq!(hooks.entries.len(), 1);
        let warning = warning.expect("a warning for the two bad hooks");
        assert!(warning.contains("hook 2") && warning.contains("hook 3"));
    }

    #[test]
    fn zero_timeout_mens_no_limit() {
        let mut unlimited = hook("stop", "true");
        unlimited.timeout = 0;
        let (hooks, _) = Hooks::new(&[unlimited, hook("stop", "true")], |_| {});
        assert_eq!(hooks.entries[0].timeout, None);
        assert_eq!(hooks.entries[1].timeout, Some(Duration::from_secs(30)));
    }

    #[test]
    fn context_strips_nul_bytes() {
        let context = Context::default().var("title", "a\0b");
        assert_eq!(context.vars, vec![("title", "ab".to_string())]);
    }

    #[cfg(unix)]
    #[test]
    fn passes_arguments_and_environment() {
        let out = std::env::temp_dir().join(format!("drift-hook-test-{}", std::process::id()));
        let configured = Hook {
            args: vec![
                "-c".into(),
                "printf '%s|%s' \"$DRIFT_EVENT\" \"$1\" > \"$2\"".into(),
                "sh".into(),
                "{title}".into(),
                out.display().to_string(),
            ],
            ..hook("song_start", "sh")
        };
        let (hooks, _) = Hooks::new(&[configured], |_| {});
        hooks.fire_and_wait(
            Event::SongStart,
            Context::default().var("title", "Get Lucky"),
        );
        let written = std::fs::read_to_string(&out);
        let _ = std::fs::remove_file(&out);
        assert_eq!(written.unwrap(), "song_start|Get Lucky");
    }
}
