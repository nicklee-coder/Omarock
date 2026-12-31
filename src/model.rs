use serde::{Deserialize, Serialize};

/// A station snapshot. Everything needed to play a station and show it in the
/// interface is stored here, so favourites and history survive directory
/// changes and can be moved between machines.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub favicon: Option<String>,
    /// Raw, comma-separated tags as supplied by the directory or seed list.
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub countrycode: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default)]
    pub bitrate: Option<u32>,
    #[serde(default)]
    pub votes: Option<u32>,
    #[serde(default)]
    pub clickcount: Option<u32>,
    #[serde(default)]
    pub curated: bool,
    /// Canonical genre ids assigned from the raw tags.
    #[serde(default)]
    pub genres: Vec<String>,
}

impl Station {
    /// Keep imported or directory data within bounds and reject anything that
    /// is not an HTTP(S) stream.
    pub fn sanitize(&mut self) -> bool {
        self.id = clean_text(&self.id, 120);
        self.name = clean_text(&self.name, 160);
        self.url = self.url.trim().to_string();
        self.homepage = clean_optional_url(self.homepage.take());
        self.favicon = clean_optional_url(self.favicon.take());
        self.tags = clean_text(&self.tags, 600);
        self.country = clean_optional_text(self.country.take(), 80);
        self.countrycode =
            clean_optional_text(self.countrycode.take(), 2).map(|c| c.to_uppercase());
        self.language = clean_optional_text(self.language.take(), 120);
        self.codec = clean_optional_text(self.codec.take(), 32);
        if self.bitrate == Some(0) {
            self.bitrate = None;
        }

        let valid_url = is_stream_url(&self.url);
        if self.id.is_empty() || self.name.is_empty() || !valid_url {
            return false;
        }
        self.tags = self.tags.to_lowercase();
        true
    }
}

pub fn clean_text(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

fn clean_optional_text(value: Option<String>, max_chars: usize) -> Option<String> {
    value
        .map(|v| clean_text(&v, max_chars))
        .filter(|v| !v.is_empty())
}

fn clean_optional_url(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| is_web_url(v))
}

pub fn is_web_url(value: &str) -> bool {
    let value = value.trim();
    (value.starts_with("http://") || value.starts_with("https://")) && value.len() > 8
}

pub fn is_stream_url(value: &str) -> bool {
    is_web_url(value) && !value.chars().any(char::is_whitespace)
}

/// One page of stations requested from the core.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchRequest {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub country_code: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchResponse {
    pub stations: Vec<Station>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountryOption {
    pub code: String,
    pub name: String,
    pub stationcount: u32,
}

/// Everything the TUI (or a later GUI) needs to draw the current state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    pub playback: PlaybackState,
    #[serde(default)]
    pub current: Option<Station>,
    #[serde(default)]
    pub now_playing: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub volume: u8,
    #[serde(default)]
    pub favorites: Vec<Station>,
    #[serde(default)]
    pub recent: Vec<Station>,
    #[serde(default)]
    pub enabled_genres: Vec<String>,
    #[serde(default)]
    pub sleep_until_ms: Option<u64>,
    #[serde(default)]
    pub sleep_remaining_secs: Option<u64>,
    #[serde(default)]
    pub storage_error: Option<String>,
    #[serde(default)]
    pub clients: u32,
}

impl Snapshot {
    pub fn compute_sleep_remaining(&mut self, now_ms: u64) {
        self.sleep_remaining_secs = self.sleep_until_ms.map(|until| {
            if until > now_ms {
                (until - now_ms).div_ceil(1000)
            } else {
                0
            }
        });
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|s| s.id == id)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackState {
    #[default]
    Stopped,
    Loading,
    Playing,
    Paused,
    Error,
}

impl PlaybackState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stopped => "Stopped",
            Self::Loading => "Tuning in",
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Error => "Stream error",
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_rejects_non_http_streams() {
        let mut station = Station {
            id: "x".into(),
            name: "Bad".into(),
            url: "file:///etc/passwd".into(),
            ..Default::default()
        };
        assert!(!station.sanitize());

        let mut station = Station {
            id: "x".into(),
            name: "Good".into(),
            url: "https://example.com/live.mp3".into(),
            ..Default::default()
        };
        assert!(station.sanitize());
    }

    #[test]
    fn sanitize_strips_control_characters_and_bounds_fields() {
        let mut station = Station {
            id: "id\n".into(),
            name: format!("Station\u{0007}{}", "x".repeat(400)),
            url: "  https://example.com/live  ".into(),
            country: Some("Germany".into()),
            countrycode: Some("de".into()),
            bitrate: Some(0),
            ..Default::default()
        };
        assert!(station.sanitize());
        assert_eq!(station.id, "id");
        assert_eq!(station.name.chars().count(), 160);
        assert_eq!(station.url, "https://example.com/live");
        assert_eq!(station.countrycode.as_deref(), Some("DE"));
        assert_eq!(station.bitrate, None);
    }

    #[test]
    fn sleep_remaining_rounds_up() {
        let mut snapshot = Snapshot {
            sleep_until_ms: Some(10_500),
            ..Default::default()
        };
        snapshot.compute_sleep_remaining(1_000);
        assert_eq!(snapshot.sleep_remaining_secs, Some(10));
        snapshot.compute_sleep_remaining(11_000);
        assert_eq!(snapshot.sleep_remaining_secs, Some(0));
    }
}
