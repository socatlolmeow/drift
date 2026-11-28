//! Last.fm scrobbling.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::Lastfm as LastfmConfig;
use crate::scrobble::{build_agent, ApiError, Backend, Scrobble, TIMEOUT};
use crate::store::Store;

const API_URL: &str = "https://ws.audioscrobbler.com/2.0/";
const AUTH_URL: &str = "https://www.last.fm/api/auth/";
const SIGNUP_URL: &str = "https://www.last.fm/api/account/create";

const BATCH_SIZE: usize = 50;
/// Last.fm refuses scrobbles older than 14 days, so there is no point in
/// keeping them around
const MAX_AGE_SECS: u64 = 14 * 24 * 60 * 60;

const MD5_SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
]; // Fucking cancer shit bro
fn md5_hex(data: &[u8]) -> String {
    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];

    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&(data.len() as u64).wrapping_mul(8).to_le_bytes());

    let (blocks, remainder) = msg.as_chunks::<64>();
    debug_assert!(remainder.is_empty());

    for block in blocks {
        let mut words = [0u32; 16];
        let (word_bytes, _) = block.as_chunks::<4>();
        for (word, bytes) in words.iter_mut().zip(word_bytes) {
            *word = u32::from_le_bytes(*bytes);
        }

        let [mut a, mut b, mut c, mut d] = state;
        for (i, (&k, &shift)) in MD5_K.iter().zip(MD5_SHIFTS.iter()).enumerate() {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k).wrapping_add(words[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(shift));
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }

    state
        .iter()
        .map(|w| format!("{:08x}", w.swap_bytes()))
        .collect()
}

fn sign(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut payload = String::new();
    for (name, value) in params {
        if name == "format" || name == "callback" {
            continue;
        }
        payload.push_str(name);
        payload.push_str(value);
    }
    payload.push_str(secret);
    md5_hex(payload.as_bytes())
}

impl ApiError {
    fn from_code(code: i64, message: &str) -> ApiError {
        let text = format!("{message} (error {code})");
        match code {
            8 | 11 | 16 | 29 => ApiError::Temporary(text),
            4 | 9 | 10 | 13 | 14 | 15 | 26 => ApiError::Auth(text),
            _ => ApiError::Rejected(text),
        }
    }

    fn from_body(body: &Value) -> Option<ApiError> {
        let code = body.get("error")?.as_i64()?;
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        Some(ApiError::from_code(code, message))
    }
}

struct Client {
    agent: ureq::Agent,
    api_key: String,
    api_secret: String,
    session_key: Option<String>,
}

impl Client {
    fn new(api_key: &str, api_secret: &str, session_key: Option<String>) -> Client {
        Client {
            agent: build_agent(TIMEOUT),
            api_key: api_key.to_string(),
            api_secret: api_secret.to_string(),
            session_key,
        }
    }

    fn call(&self, method: &str, mut params: BTreeMap<String, String>) -> Result<Value, ApiError> {
        params.insert("method".into(), method.into());
        params.insert("api_key".into(), self.api_key.clone());
        if let Some(sk) = &self.session_key {
            params.insert("sk".into(), sk.clone());
        }
        let signature = sign(&params, &self.api_secret);
        params.insert("api_sig".into(), signature);
        params.insert("format".into(), "json".into());

        let form: Vec<(&str, &str)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let mut response = self
            .agent
            .post(API_URL)
            .send_form(form)
            .map_err(|e| ApiError::Temporary(e.to_string()))?;
        let status = response.status();
        let body = response.body_mut().read_json::<Value>();
        if status.is_success() {
            let body = body.map_err(|e| ApiError::Temporary(format!("bad response: {e}")))?;
            return match ApiError::from_body(&body) {
                Some(err) => Err(err),
                None => Ok(body),
            };
        }
        if let Some(err) = body.ok().and_then(|body| ApiError::from_body(&body)) {
            return Err(err);
        }
        let text = format!("HTTP {}", status.as_u16());
        Err(if status.is_server_error() {
            ApiError::Temporary(text)
        } else {
            ApiError::Rejected(text)
        })
    }
}

impl Scrobble {
    fn insert_fields(&self, params: &mut BTreeMap<String, String>, suffix: &str) {
        params.insert(format!("artist{suffix}"), self.artist.clone());
        params.insert(format!("track{suffix}"), self.track.clone());
        if let Some(album) = &self.album {
            params.insert(format!("album{suffix}"), album.clone());
        }
        if let Some(duration) = self.duration {
            params.insert(format!("duration{suffix}"), duration.to_string());
        }
    }
}

impl Backend for Client {
    fn name(&self) -> &'static str {
        "Last.fm"
    }

    fn queue_file(&self) -> &'static str {
        "lastfm_queue.json"
    }

    fn auth_hint(&self) -> &'static str {
        "Check [lastfm] in config.toml or run 'drift --lastfm-login'"
    }

    fn batch_size(&self) -> usize {
        BATCH_SIZE
    }

    fn max_age_secs(&self) -> Option<u64> {
        Some(MAX_AGE_SECS)
    }

    fn set_timeout(&mut self, timeout: Duration) {
        self.agent = build_agent(timeout);
    }

    fn now_playing(&self, play: &Scrobble) -> Result<(), ApiError> {
        let mut params = BTreeMap::new();
        play.insert_fields(&mut params, "");
        self.call("track.updateNowPlaying", params).map(|_| ())
    }

    fn scrobble(&self, batch: &[Scrobble]) -> Result<(), ApiError> {
        let mut params = BTreeMap::new();
        for (i, play) in batch.iter().enumerate() {
            let suffix = format!("[{i}]");
            play.insert_fields(&mut params, &suffix);
            params.insert(format!("timestamp{suffix}"), play.timestamp.to_string());
        }
        self.call("track.scrobble", params).map(|_| ())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Account {
    username: String,
    session_key: String,
}

impl Account {
    fn path() -> Result<PathBuf> {
        Ok(Store::dir()?.join("lastfm.json"))
    }

    fn load() -> Result<Option<Account>> {
        let path = Self::path()?;
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map(Some).with_context(|| {
                format!(
                    "{} is invalid; run 'drift --lastfm-login' again",
                    path.display()
                )
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let tmp = path.with_extension("tmp");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp)
            .with_context(|| format!("writing {}", tmp.display()))?;
        file.write_all(serde_json::to_string_pretty(self)?.as_bytes())
            .with_context(|| format!("writing {}", tmp.display()))?;
        drop(file);
        fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))
    }
}

/// Returns `None` when Last.fm is not configured or not signed in
pub fn connect(config: &LastfmConfig, notify: &impl Fn(String)) -> Option<Box<dyn Backend>> {
    let (api_key, api_secret) = config.credentials()?;
    let account = match Account::load() {
        Ok(Some(account)) => account,
        Ok(None) => {
            notify("Last.fm: not signed in, run `drift --lastfm-login`".into());
            return None;
        }
        Err(e) => {
            notify(format!("Last.fm: {e:#}"));
            return None;
        }
    };
    Some(Box::new(Client::new(
        api_key,
        api_secret,
        Some(account.session_key),
    )))
}

pub struct LoginTicket {
    token: String,
    url: String,
}

impl LoginTicket {
    pub fn url(&self) -> &str {
        &self.url
    }
}

fn credentials(config: &LastfmConfig) -> Result<(&str, &str)> {
    let Some(pair) = config.credentials() else {
        bail!(
            "set api_key and api_secret under [lastfm] in config.toml first \
             (create them at {SIGNUP_URL})"
        );
    };
    Ok(pair)
}

pub fn begin_login(config: &LastfmConfig) -> Result<LoginTicket> {
    let (api_key, api_secret) = credentials(config)?;
    let client = Client::new(api_key, api_secret, None);

    let body = client
        .call("auth.getToken", BTreeMap::new())
        .context("requesting a login token")?;
    let token = body["token"]
        .as_str()
        .ok_or_else(|| anyhow!("Last.fm sent no token"))?
        .to_string();
    let url = format!("{AUTH_URL}?api_key={api_key}&token={token}");
    Ok(LoginTicket { token, url })
}

pub fn finish_login(config: &LastfmConfig, ticket: &LoginTicket) -> Result<String> {
    let (api_key, api_secret) = credentials(config)?;
    let client = Client::new(api_key, api_secret, None);

    let mut params = BTreeMap::new();
    params.insert("token".to_string(), ticket.token.clone());
    let body = client
        .call("auth.getSession", params)
        .context("Finishing the login (did you allow Access?)")?;
    let session = &body["session"];
    let (Some(username), Some(session_key)) = (session["name"].as_str(), session["key"].as_str())
    else {
        bail!("Last.fm sent no session");
    };
    Account {
        username: username.to_string(),
        session_key: session_key.to_string(),
    }
    .save()?;
    Ok(username.to_string())
}

pub fn login(config: &LastfmConfig) -> Result<()> {
    let ticket = begin_login(config)?;

    println!("Open this link, sign in and allow drift access:\n");
    println!("  {}\n", ticket.url());
    print!("Press Enter here once you have allowed it.... ");
    io::stdout().flush()?;
    io::stdin().lock().read_line(&mut String::new())?;

    let username = finish_login(config, &ticket)?;
    println!("Sucessfully signed in to Last.fm as {username}. ");
    Ok(())
}

pub fn logout() -> Result<()> {
    let path = Account::path()?;
    match fs::remove_file(&path) {
        Ok(()) => println!("Signed out of Last.fm."),
        Err(e) if e.kind() == io::ErrorKind::NotFound => println!("Not signed in to Last.fm."),
        Err(e) => return Err(e).with_context(|| format!("removing {}", path.display())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scrobble(duration: Option<u32>) -> Scrobble {
        Scrobble {
            artist: "A".into(),
            track: "T".into(),
            album: None,
            duration,
            timestamp: 1_700_000_000,
        }
    }

    #[test]
    fn md5_known_vectors() {
        let cases = [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            (
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                "57edf4a22be3c955ac49da2e2107b67a",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(md5_hex(input.as_bytes()), expected, "{input:?}");
        }
    }

    #[test]
    fn md5_padding_boundaries() {
        assert_eq!(md5_hex(&[b'a'; 55]), "ef1772b6dff9a122358552954ad0df65");
        assert_eq!(md5_hex(&[b'a'; 56]), "3b0c8ac703f828b04c6c197006d17218");
        assert_eq!(md5_hex(&[b'a'; 64]), "014842d480b571495a4a0363793f7367");
    }

    #[test]
    fn signature_of_a_batch() {
        let mut params = BTreeMap::new();
        params.insert("method".to_string(), "track.scrobble".to_string());
        params.insert(
            "api_key".to_string(),
            "0123456789abcdef0123456789abcdef".to_string(),
        );
        params.insert("sk".to_string(), "sessionkey".to_string());
        let entries = [
            ("Daft Punk", "Around the World", "1700000000"),
            ("Sigur Rós", "Hoppípolla", "1700000300"),
        ];
        for (i, (artist, title, ts)) in entries.iter().enumerate() {
            params.insert(format!("artist[{i}]"), artist.to_string());
            params.insert(format!("track[{i}]"), title.to_string());
            params.insert(format!("timestamp[{i}]"), ts.to_string());
        }
        assert_eq!(sign(&params, "secret"), "759802ec79f8bad7c85da5ff432c9c65");
        params.insert("format".to_string(), "json".to_string());
        params.insert("callback".to_string(), "cb".to_string());
        assert_eq!(sign(&params, "secret"), "759802ec79f8bad7c85da5ff432c9c65");
    }

    #[test]
    fn error_classification() {
        let kind = |body: Value| match ApiError::from_body(&body).unwrap() {
            ApiError::Temporary(_) => "temporary",
            ApiError::Auth(_) => "auth",
            ApiError::Rejected(_) => "rejected",
        };
        assert_eq!(
            kind(json!({"error": 16, "message": "try later"})),
            "temporary"
        );
        assert_eq!(kind(json!({"error": 29, "message": "rate"})), "temporary");
        assert_eq!(
            kind(json!({"error": 9, "message": "Invalid session key"})),
            "auth"
        );
        assert_eq!(
            kind(json!({"error": 13, "message": "Invalid signature"})),
            "auth"
        );
        assert_eq!(
            kind(json!({"error": 6, "message": "Invalid parameters"})),
            "rejected"
        );
        assert!(ApiError::from_body(&json!({"scrobbles": {}})).is_none());
    }

    #[test]
    fn batch_fields_are_indexed() {
        let mut params = BTreeMap::new();
        let mut s = scrobble(Some(180));
        s.album = Some("Alb".into());
        s.insert_fields(&mut params, "[3]");
        let keys: Vec<&str> = params.keys().map(String::as_str).collect();
        assert_eq!(keys, ["album[3]", "artist[3]", "duration[3]", "track[3]"]);
        assert_eq!(params["duration[3]"], "180");
    }
}
