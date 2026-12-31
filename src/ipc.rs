use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};
use zbus::fdo;
use zbus::proxy::CacheProperties;

use crate::directory::Directory;
use crate::model::{CountryOption, FetchRequest, FetchResponse, Snapshot, Station};

pub const BUS_NAME: &str = "org.omarock.Core";
pub const OBJECT_PATH: &str = "/org/omarock/Core";

/// Result of a state-changing RPC. Every mutation returns the new snapshot so
/// a front end can redraw immediately and a plain shell client can inspect it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RpcReply {
    pub snapshot: Snapshot,
    #[serde(default)]
    pub message: Option<String>,
}

impl RpcReply {
    pub fn new(snapshot: Snapshot) -> Self {
        Self {
            snapshot,
            message: None,
        }
    }

    pub fn with_message(snapshot: Snapshot, message: impl Into<String>) -> Self {
        Self {
            snapshot,
            message: Some(message.into()),
        }
    }
}

/// Commands processed sequentially by the core actor.
#[derive(Debug)]
pub enum Command {
    Snapshot,
    Attach,
    Detach,
    PlayStation(Station),
    Play,
    Pause,
    PlayPause,
    Stop,
    SetVolume(u8),
    ToggleFavorite(Station),
    SetGenreEnabled { id: String, enabled: bool },
    SetSleepTimer(Option<u32>),
    ImportFile(String),
    ExportFile(String),
    Quit,
}

#[derive(Debug)]
pub struct Request {
    pub cmd: Command,
    pub reply: oneshot::Sender<Result<RpcReply, String>>,
}

impl Request {
    pub fn new(cmd: Command, reply: oneshot::Sender<Result<RpcReply, String>>) -> Self {
        Self { cmd, reply }
    }
}

/// The D-Bus control interface. Front ends call these methods; the generated
/// proxy (available to Rust clients) is `ControlProxy`.
pub struct Control {
    pub tx: mpsc::UnboundedSender<Request>,
    pub directory: Arc<Directory>,
    pub shared: Arc<RwLock<Snapshot>>,
}

#[zbus::interface(
    name = "org.omarock.Control1",
    proxy(assume_defaults = true, visibility = "pub")
)]
impl Control {
    async fn snapshot(&self) -> fdo::Result<String> {
        self.rpc(Command::Snapshot).await
    }

    async fn attach(&self) -> fdo::Result<String> {
        self.rpc(Command::Attach).await
    }

    async fn detach(&self) -> fdo::Result<String> {
        self.rpc(Command::Detach).await
    }

    async fn play_station(&self, station_json: String) -> fdo::Result<String> {
        let station: Station = serde_json::from_str(&station_json)
            .map_err(|e| fdo::Error::Failed(format!("Invalid station: {e}")))?;
        self.rpc(Command::PlayStation(station)).await
    }

    async fn play(&self) -> fdo::Result<String> {
        self.rpc(Command::Play).await
    }

    async fn pause(&self) -> fdo::Result<String> {
        self.rpc(Command::Pause).await
    }

    async fn play_pause(&self) -> fdo::Result<String> {
        self.rpc(Command::PlayPause).await
    }

    async fn stop(&self) -> fdo::Result<String> {
        self.rpc(Command::Stop).await
    }

    async fn set_volume(&self, volume: u8) -> fdo::Result<String> {
        self.rpc(Command::SetVolume(volume)).await
    }

    async fn toggle_favorite(&self, station_json: String) -> fdo::Result<String> {
        let station: Station = serde_json::from_str(&station_json)
            .map_err(|e| fdo::Error::Failed(format!("Invalid station: {e}")))?;
        self.rpc(Command::ToggleFavorite(station)).await
    }

    async fn set_genre_enabled(&self, id: String, enabled: bool) -> fdo::Result<String> {
        self.rpc(Command::SetGenreEnabled { id, enabled }).await
    }

    /// `minutes == 0` cancels the sleep timer.
    async fn set_sleep_timer(&self, minutes: u32) -> fdo::Result<String> {
        let value = if minutes == 0 {
            None
        } else {
            Some(minutes.min(1440))
        };
        self.rpc(Command::SetSleepTimer(value)).await
    }

    async fn import_file(&self, path: String) -> fdo::Result<String> {
        self.rpc(Command::ImportFile(path)).await
    }

    async fn export_file(&self, path: String) -> fdo::Result<String> {
        self.rpc(Command::ExportFile(path)).await
    }

    async fn quit(&self) -> fdo::Result<String> {
        self.rpc(Command::Quit).await
    }

    async fn fetch_stations(&self, request_json: String) -> fdo::Result<String> {
        let request: FetchRequest = serde_json::from_str(&request_json)
            .map_err(|e| fdo::Error::Failed(format!("Invalid fetch request: {e}")))?;
        let enabled = self
            .shared
            .read()
            .map(|s| s.enabled_genres.clone())
            .unwrap_or_default();
        let stations = self
            .directory
            .fetch_stations(&request, &enabled)
            .await
            .map_err(fdo::Error::Failed)?;
        serde_json::to_string(&FetchResponse { stations })
            .map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    async fn countries(&self) -> fdo::Result<String> {
        let countries = self
            .directory
            .countries()
            .await
            .map_err(fdo::Error::Failed)?;
        serde_json::to_string(&countries).map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    /// Emitted after every state change with the same JSON snapshot the RPC
    /// returns. Front ends may subscribe instead of polling.
    #[zbus(signal)]
    async fn state_changed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        snapshot: String,
    ) -> zbus::Result<()>;
}

impl Control {
    /// Public helper for the actor (outside this module) to emit the signal.
    pub async fn emit_state_changed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        snapshot: String,
    ) -> zbus::Result<()> {
        Self::state_changed(emitter, snapshot).await
    }

    async fn rpc(&self, cmd: Command) -> fdo::Result<String> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Request::new(cmd, tx))
            .map_err(|_| fdo::Error::Failed("OmaRock core is not running".to_string()))?;
        let reply = rx
            .await
            .map_err(|_| fdo::Error::Failed("OmaRock core stopped before replying".to_string()))?
            .map_err(fdo::Error::Failed)?;
        serde_json::to_string(&reply).map_err(|e| fdo::Error::Failed(e.to_string()))
    }
}

/// Listen for `StateChanged` signals from the core. Runs until the stream is
/// closed or the sender is dropped. Uses the raw message stream so a front end
/// learns about playback changes (including sleep-timer expiry) immediately.
pub async fn spawn_state_listener(sender: mpsc::UnboundedSender<Snapshot>) -> Result<(), String> {
    use futures::StreamExt;
    use std::num::NonZeroUsize;

    let conn = zbus::Connection::session()
        .await
        .map_err(|e| format!("signal bus connection failed: {e}"))?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.omarock.Control1")
        .member("StateChanged")
        .path(OBJECT_PATH)
        .build()
        .map_err(|e| e.to_string())?;
    let mut stream = zbus::MessageStream::for_match_rule(
        rule,
        &conn,
        Some(NonZeroUsize::new(32).expect("non-zero queue size")),
    )
    .await
    .map_err(|e| format!("signal subscription failed: {e}"))?;
    while let Some(item) = stream.next().await {
        let Ok(message) = item else { continue };
        let Ok(body) = message.body().deserialize::<String>() else {
            continue;
        };
        if let Ok(snapshot) = serde_json::from_str::<Snapshot>(&body)
            && sender.send(snapshot).is_err()
        {
            break;
        }
    }
    Ok(())
}

/// Synchronous-looking client wrapper used by the TUI and CLI. Every call
/// builds a short-lived proxy on the shared session-bus connection.
#[derive(Clone)]
pub struct RpcClient {
    conn: zbus::Connection,
}

impl RpcClient {
    pub async fn connect() -> Result<Self, String> {
        let conn = zbus::Connection::session()
            .await
            .map_err(|e| format!("Could not connect to the session bus: {e}"))?;
        Ok(Self { conn })
    }

    async fn proxy(&self) -> Result<ControlProxy<'static>, String> {
        ControlProxy::builder(&self.conn)
            .destination(BUS_NAME)
            .path(OBJECT_PATH)
            .cache_properties(CacheProperties::No)
            .build()
            .await
            .map_err(|e| format!("Could not reach OmaRock core: {e}"))
    }

    fn parse_reply(raw: String) -> Result<RpcReply, String> {
        serde_json::from_str(&raw).map_err(|e| format!("Core sent an invalid reply: {e}"))
    }

    pub async fn snapshot(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.snapshot().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn attach(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.attach().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn detach(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.detach().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn play_station(&self, station: &Station) -> Result<RpcReply, String> {
        let json = serde_json::to_string(station).map_err(|e| e.to_string())?;
        let proxy = self.proxy().await?;
        let raw = proxy.play_station(json).await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn play(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.play().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn pause(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.pause().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn play_pause(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.play_pause().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn stop(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.stop().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn set_volume(&self, volume: u8) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.set_volume(volume).await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn toggle_favorite(&self, station: &Station) -> Result<RpcReply, String> {
        let json = serde_json::to_string(station).map_err(|e| e.to_string())?;
        let proxy = self.proxy().await?;
        let raw = proxy
            .toggle_favorite(json)
            .await
            .map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn set_genre_enabled(&self, id: &str, enabled: bool) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy
            .set_genre_enabled(id.to_string(), enabled)
            .await
            .map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn set_sleep_timer(&self, minutes: Option<u32>) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy
            .set_sleep_timer(minutes.unwrap_or(0))
            .await
            .map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn import_file(&self, path: &str) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy
            .import_file(path.to_string())
            .await
            .map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn export_file(&self, path: &str) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy
            .export_file(path.to_string())
            .await
            .map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn quit(&self) -> Result<RpcReply, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.quit().await.map_err(format_dbus_error)?;
        Self::parse_reply(raw)
    }

    pub async fn fetch_stations(&self, request: &FetchRequest) -> Result<Vec<Station>, String> {
        let json = serde_json::to_string(request).map_err(|e| e.to_string())?;
        let proxy = self.proxy().await?;
        let raw = proxy
            .fetch_stations(json)
            .await
            .map_err(format_dbus_error)?;
        let response: FetchResponse = serde_json::from_str(&raw)
            .map_err(|e| format!("Core sent invalid station data: {e}"))?;
        Ok(response.stations)
    }

    pub async fn countries(&self) -> Result<Vec<CountryOption>, String> {
        let proxy = self.proxy().await?;
        let raw = proxy.countries().await.map_err(format_dbus_error)?;
        serde_json::from_str(&raw).map_err(|e| format!("Core sent invalid country data: {e}"))
    }

    /// Used to test whether an already-running core is responding.
    pub async fn ping(&self) -> bool {
        self.snapshot().await.is_ok()
    }
}

fn format_dbus_error(err: zbus::fdo::Error) -> String {
    use zbus::fdo::Error as Fdo;
    match err {
        Fdo::ZBus(inner) => match inner {
            zbus::Error::MethodError(name, detail, _) => {
                let name = name.as_str().rsplit('.').next().unwrap_or(name.as_str());
                match detail {
                    Some(detail) if !detail.is_empty() => format!("{name}: {detail}"),
                    _ => name.to_string(),
                }
            }
            zbus::Error::InterfaceNotFound => {
                "OmaRock core is not running (D-Bus interface not found)".to_string()
            }
            other => format!("OmaRock core request failed: {other}"),
        },
        Fdo::Failed(msg) => format!("OmaRock core: {msg}"),
        Fdo::ServiceUnknown(_) | Fdo::NameHasNoOwner(_) => {
            "OmaRock core is not running".to_string()
        }
        other => format!("OmaRock core request failed: {other}"),
    }
}
