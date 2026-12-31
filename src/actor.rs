use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use tokio::sync::mpsc;
use zbus::object_server::SignalEmitter;

use crate::genres::{classify_tags, validate_enabled};
use crate::ipc::{Command, Control, Request, RpcReply};
use crate::model::{PlaybackState, Snapshot, Station, now_ms};
use crate::mpris::{MprisServer, properties_for};
use crate::mpv::{
    MpvEvent, PlayerBackend, end_file_error, event_entry_id, event_name, event_reason,
    is_ignorable_end_reason, is_interesting_stderr, metadata_title, property_change,
};
use crate::paths::expand_tilde;
use crate::state::{
    MAX_RECENT, PersistedState, export_favorites, merge_favorites, read_favorites_import,
};

/// Every input to the core actor is a message in this one queue, so playback
/// state changes are serialized and never race each other.
#[derive(Debug)]
pub enum ActorMsg {
    Request(Request),
    Mpv(MpvEvent),
    SleepFired(u64),
    ExitNow { force: bool },
}

pub struct ActorInit {
    pub state: PersistedState,
    pub backend: Box<dyn PlayerBackend>,
    pub state_path: PathBuf,
    pub shared: Arc<RwLock<Snapshot>>,
    pub emitter: Option<SignalEmitter<'static>>,
    pub mpris: Option<Arc<MprisServer>>,
    pub tx: mpsc::UnboundedSender<ActorMsg>,
}

pub struct Actor {
    backend: Box<dyn PlayerBackend>,
    backend_started: bool,
    state_path: PathBuf,
    shared: Arc<RwLock<Snapshot>>,
    emitter: Option<SignalEmitter<'static>>,
    mpris: Option<Arc<MprisServer>>,
    tx: mpsc::UnboundedSender<ActorMsg>,

    volume: u8,
    favorites: Vec<Station>,
    recent: Vec<Station>,
    enabled_genres: Vec<String>,
    current: Option<Station>,
    playback: PlaybackState,
    now_playing: Option<String>,
    error: Option<String>,
    storage_error: Option<String>,

    sleep_until_ms: Option<u64>,
    sleep_generation: u64,
    clients: u32,

    /// True from the moment a stream is requested until it errors/stops.
    active_stream: bool,
    /// True once mpv has reported file-loaded/playback-restart.
    file_loaded: bool,
    active_entry_id: Option<i64>,
    pause_prop: bool,
    last_error_line: Option<String>,
}

impl Actor {
    pub fn new(init: ActorInit) -> Self {
        let PersistedState {
            enabled_genres,
            volume,
            favorites,
            recent,
            last_station,
            ..
        } = init.state;
        let enabled_genres = enabled_genres.unwrap_or_else(crate::genres::default_enabled);
        let playback = if last_station.is_some() {
            PlaybackState::Paused
        } else {
            PlaybackState::Stopped
        };
        let actor = Self {
            backend: init.backend,
            backend_started: false,
            state_path: init.state_path,
            shared: init.shared,
            emitter: init.emitter,
            mpris: init.mpris,
            tx: init.tx,
            volume: volume.min(100),
            favorites,
            recent,
            enabled_genres,
            current: last_station,
            playback,
            now_playing: None,
            error: None,
            storage_error: None,
            sleep_until_ms: None,
            sleep_generation: 0,
            clients: 0,
            active_stream: false,
            file_loaded: false,
            active_entry_id: None,
            pause_prop: false,
            last_error_line: None,
        };
        let snapshot = actor.current_snapshot();
        if let Ok(mut shared) = actor.shared.write() {
            *shared = snapshot;
        }
        actor
    }

    pub async fn run(mut self, mut rx: mpsc::UnboundedReceiver<ActorMsg>) {
        while let Some(msg) = rx.recv().await {
            match msg {
                ActorMsg::Request(request) => {
                    let Request { cmd, reply } = request;
                    match cmd {
                        Command::Snapshot => {
                            let snapshot = self.publish(None).await;
                            let _ = reply.send(Ok(snapshot));
                        }
                        Command::Attach => {
                            self.clients = self.clients.saturating_add(1);
                            let snapshot = self.publish(None).await;
                            let _ = reply.send(Ok(snapshot));
                        }
                        Command::Detach => {
                            self.clients = self.clients.saturating_sub(1);
                            let snapshot = self.publish(None).await;
                            let _ = reply.send(Ok(snapshot));
                            self.schedule_exit_if_idle(350);
                        }
                        Command::Quit => {
                            self.stop_playback_internal().await;
                            self.sleep_until_ms = None;
                            self.sleep_generation = self.sleep_generation.wrapping_add(1);
                            let snapshot = self.publish(Some("Stopped OmaRock".into())).await;
                            let _ = reply.send(Ok(snapshot));
                            self.spawn_exit(true, 180);
                        }
                        other => {
                            let result = self.handle_command(other).await;
                            let _ = reply.send(result);
                        }
                    }
                }
                ActorMsg::Mpv(event) => self.handle_mpv(event).await,
                ActorMsg::SleepFired(generation) => {
                    if generation == self.sleep_generation && self.sleep_until_ms.is_some() {
                        self.sleep_until_ms = None;
                        self.stop_playback_internal().await;
                        self.publish(Some("Sleep timer finished; playback stopped.".into()))
                            .await;
                        self.schedule_exit_if_idle(350);
                    }
                }
                ActorMsg::ExitNow { force } => {
                    if force || !self.should_stay_alive() {
                        break;
                    }
                }
            }
        }
        self.backend.shutdown().await;
        self.persist();
    }

    async fn handle_command(&mut self, cmd: Command) -> Result<RpcReply, String> {
        match cmd {
            Command::Snapshot | Command::Attach | Command::Detach | Command::Quit => {
                Ok(self.publish(None).await)
            }
            Command::PlayStation(station) => {
                let station = self.prepare_station(station)?;
                let message = if self.current.as_ref().is_some_and(|c| c.id == station.id)
                    && self.active_stream
                {
                    match self.playback {
                        PlaybackState::Paused => {
                            self.resume_stream().await;
                            None
                        }
                        _ => None,
                    }
                } else {
                    self.start_station(station, true).await;
                    None
                };
                Ok(self.publish(message).await)
            }
            Command::Play => {
                match self.playback {
                    PlaybackState::Playing | PlaybackState::Loading => {}
                    PlaybackState::Paused if self.active_stream => self.resume_stream().await,
                    _ => {
                        if let Some(station) = self.current.clone() {
                            self.start_station(station, false).await;
                        }
                    }
                }
                Ok(self.publish(None).await)
            }
            Command::Pause => {
                if matches!(
                    self.playback,
                    PlaybackState::Playing | PlaybackState::Loading
                ) && self.active_stream
                {
                    self.pause_stream().await;
                }
                Ok(self.publish(None).await)
            }
            Command::PlayPause => {
                match self.playback {
                    PlaybackState::Playing | PlaybackState::Loading if self.active_stream => {
                        self.pause_stream().await;
                    }
                    PlaybackState::Paused if self.active_stream => self.resume_stream().await,
                    _ => {
                        if let Some(station) = self.current.clone() {
                            self.start_station(station, false).await;
                        }
                    }
                }
                Ok(self.publish(None).await)
            }
            Command::Stop => {
                self.stop_playback_internal().await;
                let snapshot = self.publish(None).await;
                self.schedule_exit_if_idle(350);
                Ok(snapshot)
            }
            Command::SetVolume(volume) => {
                self.volume = volume.min(100);
                if self.backend_started
                    && let Err(err) = self.backend.set_volume(self.volume).await
                {
                    eprintln!("omarockd: could not set volume: {err}");
                }
                self.persist();
                Ok(self.publish(None).await)
            }
            Command::ToggleFavorite(station) => {
                let station = self.prepare_station(station)?;
                let message =
                    if let Some(index) = self.favorites.iter().position(|s| s.id == station.id) {
                        self.favorites.remove(index);
                        "Removed from favourites".to_string()
                    } else {
                        self.favorites.insert(0, station);
                        "Added to favourites".to_string()
                    };
                self.persist();
                Ok(self.publish(Some(message)).await)
            }
            Command::SetGenreEnabled { id, enabled } => {
                if crate::genres::genre_by_id(&id).is_none() {
                    return Err(format!("Unknown genre: {id}"));
                }
                let mut ids = self.enabled_genres.clone();
                if enabled {
                    ids.push(id);
                } else {
                    ids.retain(|g| g != &id);
                }
                self.enabled_genres = validate_enabled(ids);
                self.persist();
                Ok(self.publish(None).await)
            }
            Command::SetSleepTimer(minutes) => {
                let message = match minutes {
                    None => {
                        self.sleep_until_ms = None;
                        self.sleep_generation = self.sleep_generation.wrapping_add(1);
                        "Sleep timer off".to_string()
                    }
                    Some(minutes) => {
                        let minutes = minutes.clamp(1, 1440);
                        self.sleep_until_ms = Some(now_ms() + u64::from(minutes) * 60_000);
                        self.sleep_generation = self.sleep_generation.wrapping_add(1);
                        let generation = self.sleep_generation;
                        let tx = self.tx.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(u64::from(minutes) * 60)).await;
                            let _ = tx.send(ActorMsg::SleepFired(generation));
                        });
                        format!("Sleep timer set for {minutes} min")
                    }
                };
                Ok(self.publish(Some(message)).await)
            }
            Command::ImportFile(path) => {
                let path = self.resolve_path(&path)?;
                let imported = read_favorites_import(&path)?;
                let total = imported.len();
                let added = merge_favorites(&mut self.favorites, imported);
                self.persist();
                let message = if added == total {
                    format!("Imported {added} favourites from {}", path.display())
                } else {
                    format!(
                        "Imported {added} new favourites from {} ({total} in file, {} already saved)",
                        path.display(),
                        total - added
                    )
                };
                Ok(self.publish(Some(message)).await)
            }
            Command::ExportFile(path) => {
                let path = self.resolve_path(&path)?;
                let count = export_favorites(&path, &self.favorites)?;
                let message = format!("Exported {count} favourites to {}", path.display());
                Ok(self.publish(Some(message)).await)
            }
        }
    }

    fn prepare_station(&self, mut station: Station) -> Result<Station, String> {
        if !station.sanitize() {
            return Err(
                "That station is missing a name or a valid HTTP(S) stream address".to_string(),
            );
        }
        station.genres = classify_tags(&station.tags);
        Ok(station)
    }

    fn resolve_path(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("Enter a file path first".to_string());
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        Ok(expand_tilde(raw, home))
    }

    /// Start (or reload) the given station. Any backend failure becomes a
    /// visible playback error rather than an RPC failure.
    async fn start_station(&mut self, station: Station, add_recent: bool) {
        self.current = Some(station.clone());
        self.now_playing = None;
        self.error = None;
        self.last_error_line = None;
        self.playback = PlaybackState::Loading;
        self.active_stream = true;
        self.file_loaded = false;
        self.active_entry_id = None;
        self.pause_prop = false;

        if add_recent {
            self.recent.retain(|s| s.id != station.id);
            self.recent.insert(0, station.clone());
            self.recent.truncate(MAX_RECENT);
        }

        let url = station.url.clone();
        let result: Result<(), String> = async {
            self.backend.ensure_started().await?;
            self.backend_started = true;
            self.backend.set_volume(self.volume).await?;
            self.backend.load(&url).await?;
            // mpv remembers pause across loadfile; a newly selected station
            // always starts playing.
            self.backend.set_pause(false).await?;
            Ok(())
        }
        .await;

        if let Err(err) = result {
            self.fail_playback(format!("Could not start playback: {err}"));
        }
        self.persist();
    }

    async fn pause_stream(&mut self) {
        self.pause_prop = true;
        self.playback = PlaybackState::Paused;
        if let Err(err) = self.backend.set_pause(true).await {
            self.fail_playback(format!("Could not pause playback: {err}"));
        }
    }

    async fn resume_stream(&mut self) {
        self.pause_prop = false;
        self.error = None;
        self.playback = PlaybackState::Playing;
        if let Err(err) = self.backend.set_pause(false).await {
            self.fail_playback(format!("Could not resume playback: {err}"));
        }
    }

    async fn stop_playback_internal(&mut self) {
        if self.backend_started {
            let _ = self.backend.stop().await;
        }
        self.active_stream = false;
        self.file_loaded = false;
        self.active_entry_id = None;
        self.pause_prop = false;
        self.now_playing = None;
        self.error = None;
        self.last_error_line = None;
        self.playback = PlaybackState::Stopped;
    }

    fn fail_playback(&mut self, message: String) {
        self.active_stream = false;
        self.file_loaded = false;
        self.active_entry_id = None;
        self.now_playing = None;
        self.playback = PlaybackState::Error;
        self.error = Some(message);
    }

    async fn handle_mpv(&mut self, event: MpvEvent) {
        match event {
            MpvEvent::Stderr(line) => {
                if is_interesting_stderr(&line) {
                    self.last_error_line = Some(line.trim().to_string());
                }
            }
            MpvEvent::Event(value) => match event_name(&value).unwrap_or("") {
                "start-file" => {
                    if self.active_stream {
                        self.active_entry_id = event_entry_id(&value);
                    }
                }
                "file-loaded" | "playback-restart" => {
                    if self.active_stream {
                        self.file_loaded = true;
                        let new_state = if self.pause_prop {
                            PlaybackState::Paused
                        } else {
                            PlaybackState::Playing
                        };
                        if self.playback != new_state {
                            self.playback = new_state;
                            self.error = None;
                            self.publish(None).await;
                        }
                    }
                }
                "property-change" => {
                    let Some((name, data)) = property_change(&value) else {
                        return;
                    };
                    match name {
                        "pause" => {
                            let Some(paused) = data.and_then(|d| d.as_bool()) else {
                                return;
                            };
                            if !self.active_stream {
                                return;
                            }
                            self.pause_prop = paused;
                            if self.file_loaded && self.playback != PlaybackState::Error {
                                let new_state = if paused {
                                    PlaybackState::Paused
                                } else {
                                    PlaybackState::Playing
                                };
                                if self.playback != new_state {
                                    self.playback = new_state;
                                    self.publish(None).await;
                                }
                            }
                        }
                        "metadata" => {
                            if !self.active_stream {
                                return;
                            }
                            if let Some(title) = metadata_title(&value) {
                                let title = crate::model::clean_text(&title, 200);
                                let station_name = self
                                    .current
                                    .as_ref()
                                    .map(|s| s.name.clone())
                                    .unwrap_or_default();
                                let new_title = if title.is_empty()
                                    || title.eq_ignore_ascii_case(&station_name)
                                {
                                    None
                                } else {
                                    Some(title)
                                };
                                if new_title != self.now_playing {
                                    self.now_playing = new_title;
                                    self.publish(None).await;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                "end-file" => {
                    let entry_id = event_entry_id(&value);
                    let current_entry = self.active_entry_id;
                    // Events for a previous entry (for example the old stream
                    // being replaced) must never mark the new station failed.
                    if current_entry.is_none() || entry_id != current_entry {
                        return;
                    }
                    let reason = event_reason(&value).unwrap_or("error").to_string();
                    if is_ignorable_end_reason(&reason) {
                        return;
                    }
                    if !self.active_stream {
                        return;
                    }
                    let detail = end_file_error(&value)
                        .or_else(|| self.last_error_line.clone())
                        .unwrap_or_else(|| "stream unavailable".to_string());
                    let message = if reason == "eof" {
                        "The stream ended unexpectedly".to_string()
                    } else {
                        format!("Stream error: {detail}")
                    };
                    self.fail_playback(message);
                    self.publish(None).await;
                    self.schedule_exit_if_idle(500);
                }
                _ => {}
            },
        }
    }

    fn current_snapshot(&self) -> Snapshot {
        let mut snapshot = Snapshot {
            playback: self.playback,
            current: self.current.clone(),
            now_playing: self.now_playing.clone(),
            error: self.error.clone(),
            volume: self.volume,
            favorites: self.favorites.clone(),
            recent: self.recent.clone(),
            enabled_genres: self.enabled_genres.clone(),
            sleep_until_ms: self.sleep_until_ms,
            sleep_remaining_secs: None,
            storage_error: self.storage_error.clone(),
            clients: self.clients,
        };
        snapshot.compute_sleep_remaining(now_ms());
        snapshot
    }

    /// Rebuild the snapshot, update the shared copy, notify D-Bus clients and
    /// MPRIS, and return the RPC reply.
    async fn publish(&mut self, message: Option<String>) -> RpcReply {
        let snapshot = self.current_snapshot();
        if let Ok(mut shared) = self.shared.write() {
            *shared = snapshot.clone();
        }
        if let Some(emitter) = &self.emitter
            && let Ok(json) = serde_json::to_string(&snapshot)
            && let Err(err) = Control::emit_state_changed(emitter, json).await
        {
            eprintln!("omarockd: could not emit state signal: {err}");
        }
        if let Some(server) = &self.mpris
            && let Err(err) = server.properties_changed(properties_for(&snapshot)).await
        {
            eprintln!("omarockd: could not update MPRIS properties: {err}");
        }
        RpcReply { snapshot, message }
    }

    fn persist(&mut self) {
        let state = PersistedState {
            schema_version: crate::state::SCHEMA_VERSION,
            enabled_genres: Some(self.enabled_genres.clone()),
            volume: self.volume,
            favorites: self.favorites.clone(),
            recent: self.recent.clone(),
            last_station: self.current.clone(),
        };
        match state.save(&self.state_path) {
            Ok(()) => self.storage_error = None,
            Err(err) => self.storage_error = Some(format!("Could not save state: {err}")),
        }
    }

    fn should_stay_alive(&self) -> bool {
        self.clients > 0 || self.active_stream || self.sleep_until_ms.is_some()
    }

    fn schedule_exit_if_idle(&self, delay_ms: u64) {
        if self.should_stay_alive() {
            return;
        }
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let _ = tx.send(ActorMsg::ExitNow { force: false });
        });
    }

    fn spawn_exit(&self, force: bool, delay_ms: u64) {
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let _ = tx.send(ActorMsg::ExitNow { force });
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;
    use tempfile::tempdir;
    use tokio::sync::oneshot;

    #[derive(Default)]
    pub struct FakeBackend {
        pub log: Arc<Mutex<Vec<String>>>,
        pub fail_load: bool,
    }

    impl FakeBackend {
        pub fn shared_log(&self) -> Arc<Mutex<Vec<String>>> {
            self.log.clone()
        }
    }

    #[async_trait]
    impl PlayerBackend for FakeBackend {
        async fn ensure_started(&mut self) -> Result<(), String> {
            self.log.lock().unwrap().push("ensure".into());
            Ok(())
        }
        async fn load(&mut self, url: &str) -> Result<(), String> {
            self.log.lock().unwrap().push(format!("load:{url}"));
            if self.fail_load {
                Err("no backend".into())
            } else {
                Ok(())
            }
        }
        async fn set_pause(&mut self, paused: bool) -> Result<(), String> {
            self.log.lock().unwrap().push(format!("pause:{paused}"));
            Ok(())
        }
        async fn stop(&mut self) -> Result<(), String> {
            self.log.lock().unwrap().push("stop".into());
            Ok(())
        }
        async fn set_volume(&mut self, volume: u8) -> Result<(), String> {
            self.log.lock().unwrap().push(format!("volume:{volume}"));
            Ok(())
        }
        async fn shutdown(&mut self) {
            self.log.lock().unwrap().push("shutdown".into());
        }
    }

    fn test_station(id: &str, name: &str, tags: &str) -> Station {
        Station {
            id: id.into(),
            name: name.into(),
            url: format!("https://example.com/{id}.mp3"),
            tags: tags.into(),
            country: Some("Germany".into()),
            countrycode: Some("DE".into()),
            ..Default::default()
        }
    }

    struct Harness {
        tx: mpsc::UnboundedSender<ActorMsg>,
        log: Arc<Mutex<Vec<String>>>,
        _dir: tempfile::TempDir,
        state_path: PathBuf,
        handle: Option<tokio::task::JoinHandle<()>>,
    }

    impl Harness {
        fn new(initial: PersistedState) -> Self {
            Self::with_backend(initial, false)
        }

        fn with_backend(initial: PersistedState, fail_load: bool) -> Self {
            let dir = tempdir().unwrap();
            let state_path = dir.path().join("state.json");
            let (tx, rx) = mpsc::unbounded_channel();
            let backend = FakeBackend {
                fail_load,
                ..Default::default()
            };
            let log = backend.shared_log();
            let shared = Arc::new(RwLock::new(Snapshot::default()));
            let actor = Actor::new(ActorInit {
                state: initial,
                backend: Box::new(backend),
                state_path: state_path.clone(),
                shared,
                emitter: None,
                mpris: None,
                tx: tx.clone(),
            });
            let handle = tokio::spawn(async move { actor.run(rx).await });
            Self {
                tx,
                log,
                _dir: dir,
                state_path,
                handle: Some(handle),
            }
        }

        async fn request(&self, cmd: Command) -> Result<RpcReply, String> {
            let (tx, rx) = oneshot::channel();
            self.tx
                .send(ActorMsg::Request(Request::new(cmd, tx)))
                .map_err(|_| "actor stopped".to_string())?;
            rx.await.map_err(|_| "actor dropped reply".to_string())?
        }

        fn mpv_event(&self, event: serde_json::Value) {
            let _ = self.tx.send(ActorMsg::Mpv(MpvEvent::Event(event)));
        }

        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }

        async fn shutdown(&mut self) {
            let _ = self.request(Command::Quit).await;
            if let Some(handle) = self.handle.take() {
                let _ = tokio::time::timeout(Duration::from_secs(2), handle).await;
            }
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            if let Some(handle) = self.handle.take() {
                handle.abort();
            }
        }
    }

    async fn fake_loaded(h: &Harness, entry: i64) {
        h.mpv_event(serde_json::json!({"event":"start-file","playlist_entry_id":entry}));
        h.mpv_event(serde_json::json!({"event":"file-loaded"}));
        h.request(Command::Snapshot).await.unwrap();
    }

    #[tokio::test]
    async fn playback_flow_updates_state_metadata_and_stops_cleanly() {
        let mut h = Harness::new(PersistedState::default());

        let reply = h
            .request(Command::PlayStation(test_station("a", "Rock FM", "rock")))
            .await
            .unwrap();
        assert_eq!(reply.snapshot.playback, PlaybackState::Loading);
        assert_eq!(reply.snapshot.current.as_ref().unwrap().name, "Rock FM");
        assert_eq!(reply.snapshot.recent.len(), 1);
        let log = h.log();
        assert!(log.iter().any(|l| l == "load:https://example.com/a.mp3"));
        assert!(log.iter().any(|l| l == "pause:false"));

        fake_loaded(&h, 1).await;
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Playing);

        h.mpv_event(serde_json::json!({"event":"property-change","name":"metadata","data":{"icy-title":"Band - Song"}}));
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.now_playing.as_deref(), Some("Band - Song"));

        let snap = h.request(Command::Pause).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Paused);
        // Playback metadata is kept while paused: many streams send nothing on
        // resume, so keeping the last title is friendlier than blanking it.
        assert_eq!(snap.now_playing.as_deref(), Some("Band - Song"));
        h.mpv_event(serde_json::json!({"event":"property-change","name":"pause","data":true}));
        let snap = h.request(Command::PlayPause).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Playing);

        let snap = h.request(Command::Stop).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Stopped);
        assert_eq!(snap.current.as_ref().unwrap().id, "a");
        assert!(snap.now_playing.is_none());

        h.shutdown().await;
        assert!(h.log().contains(&"shutdown".to_string()));
        // The persisted file can be read back as a normal user can.
        let saved = PersistedState::load(&h.state_path).unwrap();
        assert_eq!(saved.last_station.unwrap().id, "a");
    }

    #[tokio::test]
    async fn stale_end_file_from_replaced_stream_is_ignored() {
        let mut h = Harness::new(PersistedState::default());
        h.request(Command::PlayStation(test_station("a", "A", "rock")))
            .await
            .unwrap();
        fake_loaded(&h, 1).await;
        h.request(Command::PlayStation(test_station("b", "B", "metal")))
            .await
            .unwrap();
        // The old entry's error event arrives late.
        h.mpv_event(serde_json::json!({"event":"end-file","reason":"error","playlist_entry_id":1,"file_error":"old"}));
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Loading);
        assert_eq!(snap.current.unwrap().id, "b");
        fake_loaded(&h, 2).await;
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Playing);
        h.shutdown().await;
    }

    #[tokio::test]
    async fn stream_error_sets_error_state_and_play_retries() {
        let mut h = Harness::new(PersistedState::default());
        h.request(Command::PlayStation(test_station("a", "A", "rock")))
            .await
            .unwrap();
        fake_loaded(&h, 3).await;
        h.tx.send(ActorMsg::Mpv(MpvEvent::Stderr(
            "[curl] error: Could not connect to server".into(),
        )))
        .unwrap();
        h.mpv_event(serde_json::json!({"event":"end-file","reason":"error","playlist_entry_id":3,"file_error":"loading failed"}));
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Error);
        assert!(snap.error.as_deref().unwrap().contains("Stream error"));
        assert_eq!(snap.current.unwrap().id, "a");
        // Play retries the remembered station.
        let snap = h.request(Command::Play).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Loading);
        h.shutdown().await;
    }

    #[tokio::test]
    async fn readable_end_file_without_error_is_ignored() {
        let mut h = Harness::new(PersistedState::default());
        h.request(Command::PlayStation(test_station("a", "A", "rock")))
            .await
            .unwrap();
        fake_loaded(&h, 4).await;
        h.mpv_event(
            serde_json::json!({"event":"end-file","reason":"redirect","playlist_entry_id":4}),
        );
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Playing);
        h.shutdown().await;
    }

    #[tokio::test]
    async fn backend_failure_is_reported_in_state_not_as_rpc_error() {
        let mut h = Harness::with_backend(PersistedState::default(), true);
        let reply = h
            .request(Command::PlayStation(test_station("a", "A", "rock")))
            .await
            .unwrap();
        assert_eq!(reply.snapshot.playback, PlaybackState::Error);
        assert!(
            reply
                .snapshot
                .error
                .as_deref()
                .unwrap()
                .contains("Could not start playback")
        );
        assert!(
            h.log()
                .iter()
                .any(|l| l == "load:https://example.com/a.mp3")
        );
        h.shutdown().await;
    }

    #[tokio::test]
    async fn favorites_toggle_and_persist() {
        let mut h = Harness::new(PersistedState::default());
        let station = test_station("a", "A", "classic rock");
        let reply = h
            .request(Command::ToggleFavorite(station.clone()))
            .await
            .unwrap();
        assert_eq!(reply.snapshot.favorites.len(), 1);
        assert_eq!(
            reply.snapshot.favorites[0].genres,
            vec!["rock", "classic-rock"]
        );
        assert_eq!(reply.message.as_deref(), Some("Added to favourites"));
        let saved = PersistedState::load(&h.state_path).unwrap();
        assert_eq!(saved.favorites.len(), 1);

        let reply = h.request(Command::ToggleFavorite(station)).await.unwrap();
        assert!(reply.snapshot.favorites.is_empty());
        assert_eq!(reply.message.as_deref(), Some("Removed from favourites"));
        h.shutdown().await;
    }

    #[tokio::test]
    async fn genre_toggles_include_off_switches_and_reject_unknown_ids() {
        let mut h = Harness::new(PersistedState::default());
        let snap = h
            .request(Command::SetGenreEnabled {
                id: "metal".into(),
                enabled: false,
            })
            .await
            .unwrap()
            .snapshot;
        assert!(!snap.enabled_genres.contains(&"metal".into()));
        let snap = h
            .request(Command::SetGenreEnabled {
                id: "classic-rock".into(),
                enabled: true,
            })
            .await
            .unwrap()
            .snapshot;
        assert!(snap.enabled_genres.contains(&"classic-rock".into()));
        let err = h
            .request(Command::SetGenreEnabled {
                id: "polka".into(),
                enabled: true,
            })
            .await
            .unwrap_err();
        assert!(err.contains("Unknown genre"));
        let saved = PersistedState::load(&h.state_path).unwrap();
        let enabled = saved.enabled_genres.unwrap();
        assert!(!enabled.contains(&"metal".into()));
        assert!(enabled.contains(&"classic-rock".into()));
        h.shutdown().await;
    }

    #[tokio::test]
    async fn volume_clamps_and_import_export_roundtrip() {
        let mut h = Harness::new(PersistedState::default());
        let snap = h.request(Command::SetVolume(250)).await.unwrap().snapshot;
        assert_eq!(snap.volume, 100);
        h.request(Command::ToggleFavorite(test_station("a", "A", "rock")))
            .await
            .unwrap();

        let dir = tempdir().unwrap();
        let export = dir.path().join("favs.json");
        let reply = h
            .request(Command::ExportFile(export.to_string_lossy().into()))
            .await
            .unwrap();
        assert!(reply.message.unwrap().contains("Exported 1 favourites"));

        // Remove it, then import it back.
        h.request(Command::ToggleFavorite(test_station("a", "A", "rock")))
            .await
            .unwrap();
        let reply = h
            .request(Command::ImportFile(export.to_string_lossy().into()))
            .await
            .unwrap();
        assert_eq!(reply.snapshot.favorites.len(), 1);
        assert!(reply.message.unwrap().contains("Imported 1"));

        let err = h
            .request(Command::ImportFile(
                dir.path().join("missing.json").to_string_lossy().into(),
            ))
            .await
            .unwrap_err();
        assert!(err.contains("Could not open"));
        h.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn sleep_timer_can_be_cancelled_and_stops_playback_when_it_fires() {
        let mut h = Harness::new(PersistedState::default());
        h.request(Command::PlayStation(test_station("a", "A", "rock")))
            .await
            .unwrap();
        fake_loaded(&h, 1).await;

        // Set a 30-minute timer, then cancel it; advancing past the deadline
        // must not touch playback because the old timer is stale.
        let reply = h.request(Command::SetSleepTimer(Some(30))).await.unwrap();
        assert!(reply.snapshot.sleep_until_ms.is_some());
        assert!(reply.snapshot.sleep_remaining_secs.unwrap() <= 30 * 60);
        let reply = h.request(Command::SetSleepTimer(None)).await.unwrap();
        assert!(reply.snapshot.sleep_until_ms.is_none());
        tokio::time::advance(Duration::from_secs(31 * 60)).await;
        tokio::task::yield_now().await;
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Playing);

        // Now let a real one-minute timer fire.
        let reply = h.request(Command::SetSleepTimer(Some(1))).await.unwrap();
        assert!(reply.snapshot.sleep_remaining_secs.unwrap() <= 60);
        tokio::time::advance(Duration::from_secs(61)).await;
        tokio::task::yield_now().await;
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Stopped);
        assert!(snap.sleep_until_ms.is_none());
        assert!(snap.sleep_remaining_secs.is_none());
        h.shutdown().await;
    }

    #[tokio::test]
    async fn resume_last_station_starts_paused_until_play() {
        let mut last = test_station("old", "Old Station", "rock");
        last.sanitize();
        let initial = PersistedState {
            last_station: Some(last),
            ..Default::default()
        };
        let mut h = Harness::new(initial);
        let snap = h.request(Command::Snapshot).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Paused);
        assert_eq!(snap.current.as_ref().unwrap().id, "old");
        assert!(
            h.log().is_empty(),
            "nothing should reach the backend before Play"
        );
        let snap = h.request(Command::Play).await.unwrap().snapshot;
        assert_eq!(snap.playback, PlaybackState::Loading);
        assert!(
            h.log()
                .iter()
                .any(|l| l == "load:https://example.com/old.mp3")
        );
        h.shutdown().await;
    }

    #[test]
    fn detached_core_exit_policy_keeps_playing_and_timer() {
        let dir = tempdir().unwrap();
        let (tx, _rx) = mpsc::unbounded_channel();
        let shared = Arc::new(RwLock::new(Snapshot::default()));
        let mut actor = Actor::new(ActorInit {
            state: PersistedState::default(),
            backend: Box::new(FakeBackend::default()),
            state_path: dir.path().join("state.json"),
            shared,
            emitter: None,
            mpris: None,
            tx,
        });
        assert!(!actor.should_stay_alive());
        actor.active_stream = true;
        assert!(actor.should_stay_alive(), "playing stream keeps core alive");
        actor.active_stream = false;
        actor.sleep_until_ms = Some(now_ms() + 1000);
        assert!(actor.should_stay_alive(), "sleep timer keeps core alive");
        actor.sleep_until_ms = None;
        actor.clients = 1;
        assert!(actor.should_stay_alive(), "attached TUI keeps core alive");
    }
}
