use std::sync::{Arc, RwLock};

use mpris_server::{
    LoopStatus, Metadata, PlaybackRate, PlaybackStatus, PlayerInterface, Property, RootInterface,
    Server, Time, TrackId, Volume, zbus::fdo,
};
use tokio::sync::{mpsc, oneshot};

use crate::ipc::{Command, Request};
use crate::model::{PlaybackState, Snapshot};

/// Convert OmaRock's playback state to the MPRIS playback status.
pub fn playback_status(state: PlaybackState) -> PlaybackStatus {
    match state {
        PlaybackState::Playing => PlaybackStatus::Playing,
        PlaybackState::Paused => PlaybackStatus::Paused,
        PlaybackState::Stopped | PlaybackState::Loading | PlaybackState::Error => {
            PlaybackStatus::Stopped
        }
    }
}

/// Build the MPRIS metadata for the current station/track. Lock-screen and
/// media-key widgets show this, so station and current song both matter.
pub fn metadata_for(snapshot: &Snapshot) -> Metadata {
    let Some(station) = &snapshot.current else {
        return Metadata::new();
    };
    let mut builder = Metadata::builder()
        .trackid(TrackId::try_from("/org/omarock/Core/track").unwrap_or(TrackId::NO_TRACK))
        .title(match &snapshot.now_playing {
            Some(title) => format!("{} — {}", station.name, title),
            None => station.name.clone(),
        })
        .artist([station.name.clone()])
        .url(station.url.clone());
    if let Some(favicon) = &station.favicon {
        builder = builder.art_url(favicon.clone());
    }
    if let Some(country) = &station.country {
        builder = builder.album(country.clone());
    }
    if !station.genres.is_empty() {
        builder = builder.genre(station.genres.clone());
    }
    builder.build()
}

/// MPRIS properties to announce after a snapshot change. Volume is reported on
/// a 0.0–1.0 scale as the MPRIS spec requires.
pub fn properties_for(snapshot: &Snapshot) -> Vec<Property> {
    vec![
        Property::PlaybackStatus(playback_status(snapshot.playback)),
        Property::Metadata(metadata_for(snapshot)),
        Property::Volume(snapshot.volume as f64 / 100.0),
        Property::CanPlay(snapshot.current.is_some()),
        Property::CanPause(snapshot.current.is_some()),
        Property::CanGoNext(false),
        Property::CanGoPrevious(false),
        Property::CanSeek(false),
    ]
}

struct MprisPlayer {
    shared: Arc<RwLock<Snapshot>>,
    tx: mpsc::UnboundedSender<Request>,
}

impl MprisPlayer {
    fn snapshot(&self) -> Snapshot {
        self.shared.read().map(|s| s.clone()).unwrap_or_default()
    }

    /// Fire an actor command without blocking the MPRIS method call.
    fn send(&self, cmd: Command) {
        let (reply_tx, _reply_rx) = oneshot::channel();
        let _ = self.tx.send(Request::new(cmd, reply_tx));
    }
}

impl RootInterface for MprisPlayer {
    async fn raise(&self) -> fdo::Result<()> {
        Ok(())
    }

    async fn quit(&self) -> fdo::Result<()> {
        self.send(Command::Quit);
        Ok(())
    }

    async fn can_quit(&self) -> fdo::Result<bool> {
        Ok(true)
    }

    async fn fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn set_fullscreen(&self, _fullscreen: bool) -> mpris_server::zbus::Result<()> {
        Ok(())
    }

    async fn can_set_fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn can_raise(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn has_track_list(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn identity(&self) -> fdo::Result<String> {
        Ok("OmaRock".to_string())
    }

    async fn desktop_entry(&self) -> fdo::Result<String> {
        Ok("omarock".to_string())
    }

    async fn supported_uri_schemes(&self) -> fdo::Result<Vec<String>> {
        Ok(vec![])
    }

    async fn supported_mime_types(&self) -> fdo::Result<Vec<String>> {
        Ok(vec![
            "audio/mpeg".to_string(),
            "audio/aac".to_string(),
            "audio/ogg".to_string(),
        ])
    }
}

impl PlayerInterface for MprisPlayer {
    async fn next(&self) -> fdo::Result<()> {
        Ok(())
    }

    async fn previous(&self) -> fdo::Result<()> {
        Ok(())
    }

    async fn pause(&self) -> fdo::Result<()> {
        self.send(Command::Pause);
        Ok(())
    }

    async fn play_pause(&self) -> fdo::Result<()> {
        self.send(Command::PlayPause);
        Ok(())
    }

    async fn stop(&self) -> fdo::Result<()> {
        self.send(Command::Stop);
        Ok(())
    }

    async fn play(&self) -> fdo::Result<()> {
        self.send(Command::Play);
        Ok(())
    }

    async fn seek(&self, _offset: Time) -> fdo::Result<()> {
        Ok(())
    }

    async fn set_position(&self, _track_id: TrackId, _position: Time) -> fdo::Result<()> {
        Ok(())
    }

    async fn open_uri(&self, _uri: String) -> fdo::Result<()> {
        Ok(())
    }

    async fn playback_status(&self) -> fdo::Result<PlaybackStatus> {
        Ok(playback_status(self.snapshot().playback))
    }

    async fn loop_status(&self) -> fdo::Result<LoopStatus> {
        Ok(LoopStatus::None)
    }

    async fn set_loop_status(&self, _loop_status: LoopStatus) -> mpris_server::zbus::Result<()> {
        Ok(())
    }

    async fn rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(PlaybackRate::default())
    }

    async fn set_rate(&self, _rate: PlaybackRate) -> mpris_server::zbus::Result<()> {
        Ok(())
    }

    async fn shuffle(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn set_shuffle(&self, _shuffle: bool) -> mpris_server::zbus::Result<()> {
        Ok(())
    }

    async fn metadata(&self) -> fdo::Result<Metadata> {
        Ok(metadata_for(&self.snapshot()))
    }

    async fn volume(&self) -> fdo::Result<Volume> {
        Ok(self.snapshot().volume as f64 / 100.0)
    }

    async fn set_volume(&self, volume: Volume) -> mpris_server::zbus::Result<()> {
        let clamped = volume.clamp(0.0, 1.0);
        self.send(Command::SetVolume((clamped * 100.0).round() as u8));
        Ok(())
    }

    async fn position(&self) -> fdo::Result<Time> {
        // Live radio has no meaningful position or length.
        Ok(Time::ZERO)
    }

    async fn minimum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(PlaybackRate::default())
    }

    async fn maximum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(PlaybackRate::default())
    }

    async fn can_go_next(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn can_go_previous(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn can_play(&self) -> fdo::Result<bool> {
        Ok(self.snapshot().current.is_some())
    }

    async fn can_pause(&self) -> fdo::Result<bool> {
        Ok(self.snapshot().current.is_some())
    }

    async fn can_seek(&self) -> fdo::Result<bool> {
        Ok(false)
    }

    async fn can_control(&self) -> fdo::Result<bool> {
        Ok(true)
    }
}

/// Owns the MPRIS server for the lifetime of the core.
pub struct MprisServer {
    inner: Server<MprisPlayer>,
}

impl MprisServer {
    pub async fn start(
        shared: Arc<RwLock<Snapshot>>,
        tx: mpsc::UnboundedSender<Request>,
    ) -> Result<Self, String> {
        let player = MprisPlayer { shared, tx };
        let inner = Server::new("omarock", player)
            .await
            .map_err(|e| format!("Could not start MPRIS server: {e}"))?;
        Ok(Self { inner })
    }

    pub async fn properties_changed(&self, props: Vec<Property>) -> Result<(), String> {
        self.inner
            .properties_changed(props)
            .await
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Station;

    fn snapshot() -> Snapshot {
        Snapshot {
            playback: PlaybackState::Playing,
            current: Some(Station {
                id: "a".into(),
                name: "Rock FM".into(),
                url: "https://example.com/a.mp3".into(),
                favicon: Some("https://example.com/a.png".into()),
                genres: vec!["rock".into()],
                ..Default::default()
            }),
            now_playing: Some("Band - Song".into()),
            volume: 60,
            ..Default::default()
        }
    }

    #[test]
    fn status_mapping_matches_mpris_states() {
        assert_eq!(
            playback_status(PlaybackState::Playing),
            PlaybackStatus::Playing
        );
        assert_eq!(
            playback_status(PlaybackState::Paused),
            PlaybackStatus::Paused
        );
        assert_eq!(
            playback_status(PlaybackState::Stopped),
            PlaybackStatus::Stopped
        );
        assert_eq!(
            playback_status(PlaybackState::Loading),
            PlaybackStatus::Stopped
        );
        assert_eq!(
            playback_status(PlaybackState::Error),
            PlaybackStatus::Stopped
        );
    }

    #[test]
    fn metadata_includes_station_and_track() {
        let meta = metadata_for(&snapshot());
        assert_eq!(meta.title().as_deref(), Some("Rock FM — Band - Song"));
        assert_eq!(meta.artist(), Some(vec!["Rock FM".to_string()]));
        assert_eq!(meta.url().as_deref(), Some("https://example.com/a.mp3"));
        assert_eq!(meta.art_url().as_deref(), Some("https://example.com/a.png"));
        assert_eq!(meta.genre(), Some(vec!["rock".to_string()]));
    }

    #[test]
    fn empty_snapshot_has_empty_metadata() {
        let meta = metadata_for(&Snapshot::default());
        assert!(meta.title().is_none());
    }

    #[test]
    fn properties_report_volume_on_unit_scale() {
        let props = properties_for(&snapshot());
        assert!(props.contains(&Property::PlaybackStatus(PlaybackStatus::Playing)));
        assert!(props.contains(&Property::Volume(0.6)));
        assert!(props.contains(&Property::CanPlay(true)));
        assert!(props.contains(&Property::CanSeek(false)));
    }
}
