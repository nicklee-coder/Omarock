use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures::StreamExt;
use reqwest::header::{CONTENT_TYPE, HeaderMap, USER_AGENT};
use serde_json::Value;

use crate::genres::{classify_tags, genre_by_id, query_tags_for};
use crate::model::{CountryOption, FetchRequest, Station, is_web_url};

pub const DEFAULT_API_BASE: &str = "https://all.api.radio-browser.info";
const USER_AGENT_VALUE: &str = "OmaRock/0.1 (terminal radio player)";
const QUERY_CACHE_TTL: Duration = Duration::from_secs(600);
const PROBE_CACHE_TTL: Duration = Duration::from_secs(300);
const DEFAULT_PER_TAG_LIMIT: u32 = 60;
const DEFAULT_PROBE_LIMIT: usize = 80;
const API_CONCURRENCY: usize = 4;
const PROBE_CONCURRENCY: usize = 24;

#[derive(Clone, Debug)]
pub struct DirectoryConfig {
    pub api_base: String,
    pub query_ttl: Duration,
    pub probe_ttl: Duration,
    pub probe_timeout: Duration,
    pub per_tag_limit: u32,
    pub probe_limit: usize,
    pub probe_concurrency: usize,
    /// Seed stations merged in before directory results. `None` uses the
    /// embedded curated list; tests inject their own list (or an empty one).
    pub curated: Option<Vec<Station>>,
}

impl Default for DirectoryConfig {
    fn default() -> Self {
        Self {
            api_base: std::env::var("OMAROCK_RADIO_BROWSER_URL")
                .ok()
                .filter(|v| is_web_url(v))
                .unwrap_or_else(|| DEFAULT_API_BASE.to_string()),
            query_ttl: QUERY_CACHE_TTL,
            probe_ttl: PROBE_CACHE_TTL,
            probe_timeout: Duration::from_secs(4),
            per_tag_limit: DEFAULT_PER_TAG_LIMIT,
            probe_limit: DEFAULT_PROBE_LIMIT,
            probe_concurrency: PROBE_CONCURRENCY,
            curated: None,
        }
    }
}

struct CachedStations {
    at: Instant,
    stations: Vec<Station>,
}

struct CachedProbe {
    at: Instant,
    reachable: bool,
}

/// Client for the Radio Browser directory plus OmaRock's reachability checks
/// and curated seed list. Every network operation here is asynchronous and
/// bounded; nothing blocks the core's playback actor.
pub struct Directory {
    config: DirectoryConfig,
    api: reqwest::Client,
    probe_client: reqwest::Client,
    curated: Vec<Station>,
    query_cache: Mutex<HashMap<String, CachedStations>>,
    probe_cache: Mutex<HashMap<String, CachedProbe>>,
    countries_cache: Mutex<Option<(Instant, Vec<CountryOption>)>>,
}

impl Directory {
    pub fn new() -> Result<Self, String> {
        Self::with_config(DirectoryConfig::default())
    }

    pub fn with_config(config: DirectoryConfig) -> Result<Self, String> {
        let api = reqwest::Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| format!("Could not create directory HTTP client: {e}"))?;
        let probe_client = reqwest::Client::builder()
            .user_agent(USER_AGENT_VALUE)
            .connect_timeout(config.probe_timeout)
            .timeout(config.probe_timeout)
            .redirect(reqwest::redirect::Policy::limited(6))
            .build()
            .map_err(|e| format!("Could not create reachability HTTP client: {e}"))?;
        let curated = config
            .curated
            .clone()
            .unwrap_or_else(crate::curated::curated_stations);
        Ok(Self {
            config,
            api,
            probe_client,
            curated,
            query_cache: Mutex::new(HashMap::new()),
            probe_cache: Mutex::new(HashMap::new()),
            countries_cache: Mutex::new(None),
        })
    }

    /// Fetch stations for a view. `enabled_genres` is the user's current genre
    /// selection; an explicitly requested genre must be enabled to return
    /// results. Only stations that pass a fresh reachability probe are
    /// returned.
    pub async fn fetch_stations(
        &self,
        request: &FetchRequest,
        enabled_genres: &[String],
    ) -> Result<Vec<Station>, String> {
        let query = request.query.trim().to_lowercase();
        if query.chars().count() > 80 {
            return Err("Search text is too long".to_string());
        }
        let country = request
            .country_code
            .as_deref()
            .map(|c| c.trim().to_uppercase())
            .filter(|c| c.len() == 2);
        let genre = request
            .genre
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty());

        let active_ids: Vec<String> = if let Some(gid) = genre {
            if genre_by_id(gid).is_none() || !enabled_genres.iter().any(|e| e == gid) {
                return Ok(Vec::new());
            }
            vec![gid.to_string()]
        } else {
            enabled_genres.to_vec()
        };
        if active_ids.is_empty() {
            return Ok(Vec::new());
        }
        let tags = query_tags_for(&active_ids);

        // Curated seed stations participate in every relevant view.
        let mut candidates: Vec<Station> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut add = |station: Station| {
            if let Some(&i) = index.get(&station.id) {
                if station.curated {
                    candidates[i] = station;
                }
            } else {
                let i = candidates.len();
                index.insert(station.id.clone(), i);
                candidates.push(station);
            }
        };

        for station in &self.curated {
            if !matches_genre_filter(station, genre, enabled_genres) {
                continue;
            }
            if let Some(cc) = &country
                && station.countrycode.as_deref() != Some(cc.as_str())
            {
                continue;
            }
            if !query.is_empty() && !station.name.to_lowercase().contains(&query) {
                continue;
            }
            add(station.clone());
        }

        let country_filter = country.as_deref();
        let name_filter = (!query.is_empty()).then_some(query.as_str());
        let results: Vec<Result<Vec<Station>, String>> =
            futures::stream::iter(tags)
                .map(|tag: String| async move {
                    self.fetch_tag(&tag, country_filter, name_filter).await
                })
                .buffer_unordered(API_CONCURRENCY)
                .collect()
                .await;

        let mut successes = 0usize;
        let mut first_error: Option<String> = None;
        for result in results {
            match result {
                Ok(stations) => {
                    successes += 1;
                    for station in stations {
                        add(station);
                    }
                }
                Err(err) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }
        if successes == 0
            && let Some(err) = first_error
        {
            return Err(err);
        }

        // Reclassify and apply the final filters locally. Directory tags are
        // noisy, so never trust a remote hit without checking it ourselves.
        let mut filtered: Vec<Station> = Vec::new();
        for mut station in candidates {
            if !station.sanitize() {
                continue;
            }
            station.genres = classify_tags(&station.tags);
            if !matches_genre_filter(&station, genre, enabled_genres) {
                continue;
            }
            if let Some(cc) = &country
                && station.countrycode.as_deref() != Some(cc.as_str())
            {
                continue;
            }
            if !query.is_empty() && !station.name.to_lowercase().contains(&query) {
                continue;
            }
            filtered.push(station);
        }
        filtered.sort_by(|a, b| {
            b.curated
                .cmp(&a.curated)
                .then_with(|| b.clickcount.unwrap_or(0).cmp(&a.clickcount.unwrap_or(0)))
                .then_with(|| b.votes.unwrap_or(0).cmp(&a.votes.unwrap_or(0)))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        filtered.truncate(self.config.probe_limit);

        // Probe candidates in parallel but keep the sorted order.
        let probed: Vec<(Station, bool)> = futures::stream::iter(filtered)
            .map(|station| async move {
                let reachable = self.is_reachable_cached(&station.url).await;
                (station, reachable)
            })
            .buffered(self.config.probe_concurrency.max(1))
            .collect()
            .await;
        Ok(probed
            .into_iter()
            .filter_map(|(station, reachable)| reachable.then_some(station))
            .collect())
    }

    async fn fetch_tag(
        &self,
        tag: &str,
        country: Option<&str>,
        name: Option<&str>,
    ) -> Result<Vec<Station>, String> {
        let key = format!(
            "{}|{}|{}",
            tag,
            country.unwrap_or(""),
            name.unwrap_or("").to_lowercase()
        );
        if let Some(stations) = self.cached_query(&key) {
            return Ok(stations);
        }

        let mut params: Vec<(String, String)> = vec![
            ("hidebroken".into(), "true".into()),
            ("order".into(), "clickcount".into()),
            ("reverse".into(), "true".into()),
            ("limit".into(), self.config.per_tag_limit.to_string()),
            ("tag".into(), tag.to_string()),
        ];
        if let Some(cc) = country {
            params.push(("countrycode".into(), cc.to_string()));
        }
        if let Some(name) = name {
            params.push(("name".into(), name.to_string()));
        }

        let value = self.get_json("/json/stations/search", &params).await?;
        let array = value
            .as_array()
            .ok_or_else(|| "Radio Browser returned an unexpected station list".to_string())?;
        let stations = parse_station_array(array);
        self.store_query(key, stations.clone());
        Ok(stations)
    }

    fn cached_query(&self, key: &str) -> Option<Vec<Station>> {
        let cache = self.query_cache.lock().ok()?;
        let entry = cache.get(key)?;
        if entry.at.elapsed() <= self.config.query_ttl {
            Some(entry.stations.clone())
        } else {
            None
        }
    }

    fn store_query(&self, key: String, stations: Vec<Station>) {
        if let Ok(mut cache) = self.query_cache.lock() {
            // Avoid unbounded growth if the user browses for hours.
            if cache.len() > 250 {
                cache.clear();
            }
            cache.insert(
                key,
                CachedStations {
                    at: Instant::now(),
                    stations,
                },
            );
        }
    }

    async fn get_json(&self, path: &str, params: &[(String, String)]) -> Result<Value, String> {
        let url = format!("{}{}", self.config.api_base.trim_end_matches('/'), path);
        let mut last_error = String::new();
        for attempt in 0..2 {
            match self.api.get(&url).query(params).send().await {
                Ok(response) => {
                    let status = response.status();
                    if status.is_success() {
                        match response.json::<Value>().await {
                            Ok(value) => return Ok(value),
                            Err(err) => {
                                last_error = format!("Radio Browser returned invalid data: {err}")
                            }
                        }
                    } else {
                        last_error = format!("Radio Browser returned HTTP {status}");
                        if !status.is_server_error() {
                            return Err(last_error);
                        }
                    }
                }
                Err(err) => {
                    last_error = format!(
                        "Could not reach Radio Browser: {}",
                        friendly_reqwest_error(&err)
                    )
                }
            }
            if attempt == 0 {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        Err(last_error)
    }

    /// Reachability results are cached briefly so re-opening a view does not
    /// probe every station again.
    pub async fn is_reachable_cached(&self, url: &str) -> bool {
        if let Ok(cache) = self.probe_cache.lock()
            && let Some(entry) = cache.get(url)
            && entry.at.elapsed() <= self.config.probe_ttl
        {
            return entry.reachable;
        }
        let reachable = self.probe_url(url).await;
        if let Ok(mut cache) = self.probe_cache.lock() {
            if cache.len() > 2000 {
                cache.clear();
            }
            cache.insert(
                url.to_string(),
                CachedProbe {
                    at: Instant::now(),
                    reachable,
                },
            );
        }
        reachable
    }

    /// A lightweight "is something playable answering right now?" check.
    /// It proves the server answered with a non-HTML response; mpv may still
    /// find a codec or geo-blocking problem, which is reported at play time.
    async fn probe_url(&self, url: &str) -> bool {
        if !is_web_url(url) {
            return false;
        }
        let response = match self
            .probe_client
            .get(url)
            .header("Icy-MetaData", "1")
            .header(USER_AGENT, USER_AGENT_VALUE)
            .send()
            .await
        {
            Ok(response) => response,
            Err(_) => return false,
        };
        if !response.status().is_success() {
            return false;
        }

        let content_type = header_string(response.headers(), CONTENT_TYPE);
        if content_type.contains("html") || content_type.contains("xml") {
            return false;
        }
        let clearly_audio = content_type.starts_with("audio/")
            || content_type.contains("mpegurl")
            || content_type.starts_with("video/");
        if clearly_audio {
            return true;
        }

        // Missing or generic content type: peek at the first bytes and reject
        // HTML error pages. A stream that is slow to send audio still counts
        // as reachable because its headers were valid.
        let mut stream = response.bytes_stream();
        match tokio::time::timeout(Duration::from_millis(1200), stream.next()).await {
            Ok(Some(Ok(chunk))) => !looks_like_html(&chunk),
            _ => true,
        }
    }

    /// Country list for the country picker. Cached for the life of the core.
    pub async fn countries(&self) -> Result<Vec<CountryOption>, String> {
        if let Ok(cache) = self.countries_cache.lock()
            && let Some((at, list)) = cache.as_ref()
            && at.elapsed() <= Duration::from_secs(24 * 60 * 60)
        {
            return Ok(list.clone());
        }
        let value = self.get_json("/json/countries", &[]).await?;
        let array = value
            .as_array()
            .ok_or_else(|| "Radio Browser returned an unexpected country list".to_string())?;
        let mut countries: Vec<CountryOption> = Vec::new();
        let mut seen = HashSet::new();
        for item in array {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let name = value_str(obj.get("name"));
            let code = value_str(obj.get("iso_3166_1")).to_uppercase();
            let stationcount = value_u32(obj.get("stationcount")).unwrap_or(0);
            if name.is_empty() || code.chars().count() != 2 || stationcount == 0 {
                continue;
            }
            if seen.insert(code.clone()) {
                countries.push(CountryOption {
                    code,
                    name,
                    stationcount,
                });
            }
        }
        countries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        if let Ok(mut cache) = self.countries_cache.lock() {
            *cache = Some((Instant::now(), countries.clone()));
        }
        Ok(countries)
    }
}

fn matches_genre_filter(station: &Station, genre: Option<&str>, enabled: &[String]) -> bool {
    match genre {
        Some(gid) => station.genres.iter().any(|g| g == gid),
        None => station
            .genres
            .iter()
            .any(|g| enabled.iter().any(|e| e == g)),
    }
}

fn parse_station_array(array: &[Value]) -> Vec<Station> {
    let mut stations = Vec::new();
    for item in array {
        let Some(obj) = item.as_object() else {
            continue;
        };
        // Trust Radio Browser's own broken flag as a cheap first pass; the
        // live probe below is what actually decides.
        if obj.get("lastcheckok").and_then(Value::as_i64) == Some(0) {
            continue;
        }
        let name = value_str(obj.get("name"));
        let mut url = value_str(obj.get("url_resolved"));
        if url.is_empty() {
            url = value_str(obj.get("url"));
        }
        let tags = value_str(obj.get("tags"));
        if name.is_empty() || !is_web_url(&url) || tags.is_empty() {
            continue;
        }
        let id = {
            let uuid = value_str(obj.get("stationuuid"));
            if uuid.is_empty() {
                fallback_station_id(&url)
            } else {
                uuid
            }
        };
        let mut station = Station {
            id,
            name,
            url,
            homepage: nonempty(value_str(obj.get("homepage"))),
            favicon: nonempty(value_str(obj.get("favicon"))),
            tags,
            country: nonempty(value_str(obj.get("country"))),
            countrycode: nonempty(value_str(obj.get("countrycode"))),
            language: nonempty(value_str(obj.get("language"))),
            codec: nonempty(value_str(obj.get("codec"))),
            bitrate: value_u32(obj.get("bitrate")).filter(|b| *b > 0),
            votes: value_u32(obj.get("votes")),
            clickcount: value_u32(obj.get("clickcount")),
            curated: false,
            genres: Vec::new(),
        };
        if station.sanitize() {
            station.genres = classify_tags(&station.tags);
            stations.push(station);
        }
    }
    stations
}

fn fallback_station_id(url: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in url.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("local-{hash:016x}")
}

fn value_str(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => crate::model::clean_text(s, 600),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn value_u32(value: Option<&Value>) -> Option<u32> {
    match value {
        Some(Value::Number(n)) => n.as_u64().map(|v| v.min(u32::MAX as u64) as u32),
        Some(Value::String(s)) => s.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn nonempty(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

fn header_string(headers: &HeaderMap, name: reqwest::header::HeaderName) -> String {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase()
}

fn looks_like_html(chunk: &[u8]) -> bool {
    let text = String::from_utf8_lossy(&chunk[..chunk.len().min(256)]);
    let text = text.trim_start().to_lowercase();
    text.starts_with("<!doctype html") || text.starts_with("<html") || text.starts_with("<?xml")
}

fn friendly_reqwest_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "request timed out".to_string()
    } else if err.is_connect() {
        "connection failed".to_string()
    } else {
        err.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[derive(Clone)]
    struct Mock {
        base: String,
        search_hits: Arc<AtomicUsize>,
    }

    async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 1024];
        loop {
            let n = stream.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
            if buf.len() > 32_768 {
                break;
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    async fn respond(
        stream: &mut tokio::net::TcpStream,
        status: &str,
        content_type: &str,
        body: &[u8],
    ) {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body).await;
        let _ = stream.shutdown().await;
    }

    async fn start_mock() -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_task = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let hits = hits_task.clone();
                tokio::spawn(async move {
                    let req = read_request(&mut stream).await;
                    let first = req.lines().next().unwrap_or("");
                    let target = first.split_whitespace().nth(1).unwrap_or("/");
                    let url = reqwest::Url::parse(&format!("http://mock{target}")).unwrap();
                    let path = url.path();
                    if path == "/json/stations/search" {
                        hits.fetch_add(1, Ordering::SeqCst);
                        let tag = url
                            .query_pairs()
                            .find(|(k, _)| k == "tag")
                            .map(|(_, v)| v.to_string())
                            .unwrap_or_default();
                        let country = url
                            .query_pairs()
                            .find(|(k, _)| k == "countrycode")
                            .map(|(_, v)| v.to_string());
                        let base = format!("http://{}", addr);
                        let mut list = Vec::new();
                        match tag.as_str() {
                            "rock" | "classic rock" => {
                                list.push(serde_json::json!({"stationuuid":"rock-good","name":"Good Rock","url_resolved":format!("{base}/stream/good"),"tags":"rock","country":"Germany","countrycode":"DE","codec":"MP3","bitrate":192,"clickcount":100,"lastcheckok":1}));
                                list.push(serde_json::json!({"stationuuid":"rock-dead","name":"Dead Rock","url_resolved":format!("{base}/stream/dead"),"tags":"rock","country":"Germany","countrycode":"DE","lastcheckok":1}));
                                list.push(serde_json::json!({"stationuuid":"rock-html","name":"HTML Rock","url_resolved":format!("{base}/stream/html"),"tags":"rock","country":"France","countrycode":"FR","lastcheckok":1}));
                                list.push(serde_json::json!({"stationuuid":"rock-hidden","name":"Hidden HTML Rock","url_resolved":format!("{base}/stream/hidden"),"tags":"rock","country":"France","countrycode":"FR","lastcheckok":1}));
                                list.push(serde_json::json!({"stationuuid":"rock-unchecked","name":"Unchecked Rock","url_resolved":format!("{base}/stream/good"),"tags":"rock","lastcheckok":0}));
                                list.push(serde_json::json!({"stationuuid":"classic-only","name":"Classic Only","url_resolved":format!("{base}/stream/good?classic=1"),"tags":"classic rock","country":"Germany","countrycode":"DE","clickcount":50,"lastcheckok":1}));
                                list.push(serde_json::json!({"stationuuid":"no-tags","name":"No Tags","url_resolved":format!("{base}/stream/good?notags=1"),"tags":"","lastcheckok":1}));
                            }
                            "metal" => {
                                list.push(serde_json::json!({"stationuuid":"metal-good","name":"Good Metal","url_resolved":format!("{base}/stream/good?metal=1"),"tags":"metal,progressive metal","country":"Sweden","countrycode":"SE","codec":"AAC","bitrate":128,"clickcount":80,"lastcheckok":1}));
                            }
                            _ => {}
                        }
                        if let Some(cc) = country {
                            list.retain(|item| {
                                item.get("countrycode").and_then(Value::as_str) == Some(cc.as_str())
                            });
                        }
                        let body = serde_json::to_vec(&list).unwrap();
                        respond(&mut stream, "200 OK", "application/json", &body).await;
                    } else if path == "/stream/good" {
                        respond(&mut stream, "200 OK", "audio/mpeg", b"ID3fake audio").await;
                    } else if path == "/stream/dead" {
                        respond(
                            &mut stream,
                            "503 Service Unavailable",
                            "text/plain",
                            b"down",
                        )
                        .await;
                    } else if path == "/stream/html" {
                        respond(&mut stream, "200 OK", "text/html", b"<html>error</html>").await;
                    } else if path == "/stream/hidden" {
                        respond(
                            &mut stream,
                            "200 OK",
                            "application/octet-stream",
                            b"<!DOCTYPE html><html>error</html>",
                        )
                        .await;
                    } else if path == "/json/countries" {
                        let body = br#"[
                            {"name":"Germany","iso_3166_1":"DE","stationcount":10},
                            {"name":"Empty","iso_3166_1":"XX","stationcount":0},
                            {"name":"sweden","iso_3166_1":"SE","stationcount":3},
                            {"name":"Germany duplicate","iso_3166_1":"de","stationcount":99}
                        ]"#;
                        respond(&mut stream, "200 OK", "application/json", body).await;
                    } else {
                        respond(&mut stream, "404 Not Found", "text/plain", b"not found").await;
                    }
                });
            }
        });
        Mock {
            base: format!("http://{}", addr),
            search_hits: hits,
        }
    }

    fn config(base: &str) -> DirectoryConfig {
        DirectoryConfig {
            api_base: base.to_string(),
            query_ttl: Duration::from_secs(60),
            probe_ttl: Duration::from_secs(60),
            probe_timeout: Duration::from_secs(2),
            per_tag_limit: 20,
            probe_limit: 30,
            probe_concurrency: 4,
            curated: Some(Vec::new()),
        }
    }

    #[tokio::test]
    async fn fetch_returns_only_reachable_classified_stations() {
        let mock = start_mock().await;
        let dir = Directory::with_config(config(&mock.base)).unwrap();
        let enabled = vec!["rock".to_string()];
        let stations = dir
            .fetch_stations(&FetchRequest::default(), &enabled)
            .await
            .unwrap();
        let ids: Vec<&str> = stations.iter().map(|s| s.id.as_str()).collect();
        assert!(ids.contains(&"rock-good"));
        assert!(ids.contains(&"classic-only"));
        assert!(ids.contains(&"metal-html-placeholder") == false);
        assert!(!ids.contains(&"rock-dead"));
        assert!(!ids.contains(&"rock-html"));
        assert!(!ids.contains(&"rock-hidden"));
        assert!(!ids.contains(&"rock-unchecked"));
        assert!(
            !ids.contains(&"metal-good"),
            "metal should not appear while only rock is enabled"
        );
        let classic = stations.iter().find(|s| s.id == "classic-only").unwrap();
        assert_eq!(classic.genres, vec!["rock", "classic-rock"]);
    }

    #[tokio::test]
    async fn curated_stations_lead_the_list_and_are_probed() {
        let mock = start_mock().await;
        let mut test_config = config(&mock.base);
        let mut reachable = Station {
            id: "curated-good".into(),
            name: "Curated Good Rock".into(),
            url: format!("{}/stream/good?curated=1", mock.base),
            tags: "classic rock".into(),
            country: Some("Germany".into()),
            countrycode: Some("DE".into()),
            curated: true,
            ..Default::default()
        };
        reachable.genres = classify_tags(&reachable.tags);
        let mut dead = Station {
            id: "curated-dead".into(),
            name: "Curated Dead Rock".into(),
            url: format!("{}/stream/dead?curated=1", mock.base),
            tags: "rock".into(),
            curated: true,
            ..Default::default()
        };
        dead.genres = classify_tags(&dead.tags);
        test_config.curated = Some(vec![dead, reachable]);
        let dir = Directory::with_config(test_config).unwrap();
        let stations = dir
            .fetch_stations(&FetchRequest::default(), &["rock".to_string()])
            .await
            .unwrap();
        assert_eq!(stations[0].id, "curated-good");
        assert!(stations[0].curated);
        assert!(stations.iter().all(|s| s.id != "curated-dead"));
        // The curated entry is classified locally before reaching the client.
        assert_eq!(stations[0].genres, vec!["rock", "classic-rock"]);
        assert!(!stations.iter().any(|s| s.id == "rock-good" && s.curated));
    }

    #[tokio::test]
    async fn genre_filter_and_specific_genre_work() {
        let mock = start_mock().await;
        let dir = Directory::with_config(config(&mock.base)).unwrap();
        let stations = dir
            .fetch_stations(
                &FetchRequest {
                    genre: Some("classic-rock".into()),
                    ..Default::default()
                },
                &["rock".to_string(), "classic-rock".to_string()],
            )
            .await
            .unwrap();
        assert_eq!(stations.len(), 1);
        assert_eq!(stations[0].id, "classic-only");

        let disabled = dir
            .fetch_stations(
                &FetchRequest {
                    genre: Some("classic-rock".into()),
                    ..Default::default()
                },
                &["rock".to_string()],
            )
            .await
            .unwrap();
        assert!(disabled.is_empty());
    }

    #[tokio::test]
    async fn country_and_name_filters_apply_to_curated_and_directory() {
        let mock = start_mock().await;
        let dir = Directory::with_config(config(&mock.base)).unwrap();
        let enabled = vec!["rock".to_string(), "metal".to_string()];
        let stations = dir
            .fetch_stations(
                &FetchRequest {
                    query: "good".into(),
                    country_code: Some("de".into()),
                    ..Default::default()
                },
                &enabled,
            )
            .await
            .unwrap();
        let ids: Vec<&str> = stations.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["rock-good"]);

        let metal = dir
            .fetch_stations(&FetchRequest::default(), &enabled)
            .await
            .unwrap();
        let metal_station = metal.iter().find(|s| s.id == "metal-good").unwrap();
        assert_eq!(
            metal_station.genres,
            vec!["metal", "progressive", "progressive-metal"]
        );
        assert_eq!(metal_station.countrycode.as_deref(), Some("SE"));
    }

    #[tokio::test]
    async fn no_enabled_genres_returns_empty_without_network() {
        let dir = Directory::with_config(config("http://127.0.0.1:9")).unwrap();
        let stations = dir
            .fetch_stations(&FetchRequest::default(), &[])
            .await
            .unwrap();
        assert!(stations.is_empty());
    }

    #[tokio::test]
    async fn query_results_are_cached() {
        let mock = start_mock().await;
        let dir = Directory::with_config(config(&mock.base)).unwrap();
        let enabled = vec!["metal".to_string()];
        let first = dir
            .fetch_stations(&FetchRequest::default(), &enabled)
            .await
            .unwrap();
        assert_eq!(first.len(), 1);
        let hits_after_first = mock.search_hits.load(Ordering::SeqCst);
        let second = dir
            .fetch_stations(&FetchRequest::default(), &enabled)
            .await
            .unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(mock.search_hits.load(Ordering::SeqCst), hits_after_first);
    }

    #[tokio::test]
    async fn countries_are_sorted_filtered_and_deduplicated() {
        let mock = start_mock().await;
        let dir = Directory::with_config(config(&mock.base)).unwrap();
        let countries = dir.countries().await.unwrap();
        let codes: Vec<&str> = countries.iter().map(|c| c.code.as_str()).collect();
        assert_eq!(codes, vec!["DE", "SE"]);
        assert_eq!(countries[0].name, "Germany");
    }

    #[tokio::test]
    async fn api_failure_is_reported() {
        let dir = Directory::with_config(config("http://127.0.0.1:9")).unwrap();
        let err = dir
            .fetch_stations(&FetchRequest::default(), &["rock".to_string()])
            .await
            .unwrap_err();
        assert!(err.contains("Radio Browser") || err.contains("reach"));
    }

    #[test]
    fn html_detection() {
        assert!(looks_like_html(b"  <!DOCTYPE html><html>"));
        assert!(looks_like_html(b"<html><body>"));
        assert!(!looks_like_html(b"ID3\x04audio"));
        assert!(!looks_like_html(b"#EXTM3U"));
    }
}
