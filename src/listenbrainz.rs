//! ListenBrainz scrobbling.

use std::time::Duration;

use serde_json::{json, Value};

use crate::config::Listenbrainz as ListenbrainzConfig;
use crate::scrobble::{build_agent, ApiError, Backend, Scrobble, TIMEOUT};

const SUBMIT_URL: &str = "https://api.listenbrainz.org/1/submit-listens";

/// The server takes up to 1000 listens per request. A smaller batch keeps
/// requests quick, and a batch it rejects is retried one listen at a time.
const BATCH_SIZE: usize = 100;

struct Client {
    agent: ureq::Agent,
    token: String,
}

impl Client {
    fn new(token: &str) -> Client {
        Client {
            agent: build_agent(TIMEOUT),
            token: token.to_string(),
        }
    }

    fn submit(&self, body: &Value) -> Result<(), ApiError> {
        let mut response = self
            .agent
            .post(SUBMIT_URL)
            .header("Authorization", format!("Token {}", self.token))
            .send_json(body)
            .map_err(|e| ApiError::Temporary(e.to_string()))?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        // Rejections come with {"code": 400, "error": "why"}
        let reason = response
            .body_mut()
            .read_json::<Value>()
            .ok()
            .and_then(|body| body.get("error")?.as_str().map(str::to_string));
        Err(classify(status.as_u16(), reason))
    }
}

fn classify(status: u16, reason: Option<String>) -> ApiError {
    let text = match reason {
        Some(reason) => format!("{reason} (HTTP {status})"),
        None => format!("HTTP {status}"),
    };
    match status {
        401 => ApiError::Auth(text),
        // 429 is the rate limit, which clears by itself
        429 | 500..=599 => ApiError::Temporary(text),
        _ => ApiError::Rejected(text),
    }
}

fn track_metadata(play: &Scrobble) -> Value {
    let mut info = json!({
        "submission_client": "drift",
        "submission_client_version": env!("CARGO_PKG_VERSION"),
    });
    if let Some(duration) = play.duration {
        info["duration"] = json!(duration);
    }
    let mut metadata = json!({
        "artist_name": play.artist,
        "track_name": play.track,
        "additional_info": info,
    });
    if let Some(album) = &play.album {
        metadata["release_name"] = json!(album);
    }
    metadata
}

fn now_playing_body(play: &Scrobble) -> Value {
    // A playing_now payload must not carry listened_at
    json!({
        "listen_type": "playing_now",
        "payload": [{ "track_metadata": track_metadata(play) }],
    })
}

fn listens_body(batch: &[Scrobble]) -> Value {
    let payload: Vec<Value> = batch
        .iter()
        .map(|play| {
            json!({
                "listened_at": play.timestamp,
                "track_metadata": track_metadata(play),
            })
        })
        .collect();
    // "single" takes exactly one listen, "import" any number
    let listen_type = if payload.len() == 1 {
        "single"
    } else {
        "import"
    };
    json!({ "listen_type": listen_type, "payload": payload })
}

impl Backend for Client {
    fn name(&self) -> &'static str {
        "ListenBrainz"
    }

    fn queue_file(&self) -> &'static str {
        "listenbrainz_queue.json"
    }

    fn auth_hint(&self) -> &'static str {
        "Check the token under [listenbrainz] in config.toml"
    }

    fn batch_size(&self) -> usize {
        BATCH_SIZE
    }

    // ListenBrainz accepts listens of any age, so queued ones are kept
    // until they are delivered (or pushed out by the queue limit)
    fn max_age_secs(&self) -> Option<u64> {
        None
    }

    fn set_timeout(&mut self, timeout: Duration) {
        self.agent = build_agent(timeout);
    }

    fn now_playing(&self, play: &Scrobble) -> Result<(), ApiError> {
        self.submit(&now_playing_body(play))
    }

    fn scrobble(&self, batch: &[Scrobble]) -> Result<(), ApiError> {
        self.submit(&listens_body(batch))
    }
}

/// Returns `None` when no token is configured
pub fn connect(config: &ListenbrainzConfig) -> Option<Box<dyn Backend>> {
    Some(Box::new(Client::new(config.token()?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrobble(timestamp: u64) -> Scrobble {
        Scrobble {
            artist: "Daft Punk".into(),
            track: "Around the World".into(),
            album: Some("Homework".into()),
            duration: Some(429),
            timestamp,
        }
    }

    #[test]
    fn single_listen_carries_metadata() {
        let body = listens_body(&[scrobble(1_700_000_000)]);
        assert_eq!(body["listen_type"], "single");
        let listen = &body["payload"][0];
        assert_eq!(listen["listened_at"], 1_700_000_000_u64);
        let metadata = &listen["track_metadata"];
        assert_eq!(metadata["artist_name"], "Daft Punk");
        assert_eq!(metadata["track_name"], "Around the World");
        assert_eq!(metadata["release_name"], "Homework");
        assert_eq!(metadata["additional_info"]["duration"], 429);
        assert_eq!(metadata["additional_info"]["submission_client"], "drift");
    }

    #[test]
    fn several_listens_are_an_import_in_order() {
        let body = listens_body(&[scrobble(10), scrobble(20)]);
        assert_eq!(body["listen_type"], "import");
        let times: Vec<u64> = body["payload"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["listened_at"].as_u64().unwrap())
            .collect();
        assert_eq!(times, [10, 20]);
    }

    #[test]
    fn optional_fields_are_left_out() {
        let mut play = scrobble(5);
        play.album = None;
        play.duration = None;
        let metadata = track_metadata(&play);
        assert!(metadata.get("release_name").is_none());
        assert!(metadata["additional_info"].get("duration").is_none());
    }

    #[test]
    fn now_playing_has_no_timestamp() {
        let body = now_playing_body(&scrobble(5));
        assert_eq!(body["listen_type"], "playing_now");
        assert!(body["payload"][0].get("listened_at").is_none());
    }

    #[test]
    fn status_classification() {
        let kind = |status| match classify(status, None) {
            ApiError::Temporary(_) => "temporary",
            ApiError::Auth(_) => "auth",
            ApiError::Rejected(_) => "rejected",
        };
        assert_eq!(kind(401), "auth");
        assert_eq!(kind(429), "temporary");
        assert_eq!(kind(503), "temporary");
        assert_eq!(kind(400), "rejected");
        assert_eq!(kind(413), "rejected");
    }

    #[test]
    fn rejection_text_includes_the_reason() {
        let err = classify(400, Some("Invalid JSON".into()));
        assert_eq!(err.to_string(), "Invalid JSON (HTTP 400)");
    }
}
