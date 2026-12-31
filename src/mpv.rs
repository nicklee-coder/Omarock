use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

/// Events the audio backend forwards to the core actor.
#[derive(Debug, Clone)]
pub enum MpvEvent {
    Event(Value),
    Stderr(String),
}

/// Audio backend abstraction. The real implementation drives a headless mpv
/// process over its JSON IPC socket; tests use an in-memory fake.
#[async_trait]
pub trait PlayerBackend: Send {
    async fn ensure_started(&mut self) -> Result<(), String>;
    async fn load(&mut self, url: &str) -> Result<(), String>;
    async fn set_pause(&mut self, paused: bool) -> Result<(), String>;
    async fn stop(&mut self) -> Result<(), String>;
    async fn set_volume(&mut self, volume: u8) -> Result<(), String>;
    async fn shutdown(&mut self);
}

struct MpvProcess {
    child: Child,
    writer: tokio::net::unix::OwnedWriteHalf,
    socket_path: PathBuf,
}

pub struct MpvBackend {
    runtime_dir: PathBuf,
    event_tx: mpsc::UnboundedSender<MpvEvent>,
    process: Option<MpvProcess>,
    socket_counter: u64,
}

/// mpv's JSON IPC expects `{"command": [...]}` on one line, not a bare array.
fn command_line(command: Value) -> String {
    json!({ "command": command }).to_string()
}

impl MpvBackend {
    pub fn new(runtime_dir: PathBuf, event_tx: mpsc::UnboundedSender<MpvEvent>) -> Self {
        Self {
            runtime_dir,
            event_tx,
            process: None,
            socket_counter: 0,
        }
    }

    fn socket_path(&mut self) -> PathBuf {
        self.socket_counter = self.socket_counter.wrapping_add(1);
        self.runtime_dir.join(format!(
            "mpv-{}-{}.sock",
            std::process::id(),
            self.socket_counter
        ))
    }

    async fn write_command(&mut self, command: Value) -> Result<(), String> {
        let process = self
            .process
            .as_mut()
            .ok_or_else(|| "Audio backend is not running".to_string())?;
        let mut line = command_line(command);
        line.push('\n');
        process
            .writer
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("Could not send a command to mpv: {e}"))?;
        process
            .writer
            .flush()
            .await
            .map_err(|e| format!("Could not send a command to mpv: {e}"))
    }

    async fn observe_defaults(&mut self) -> Result<(), String> {
        for (id, name) in [
            (1, "pause"),
            (2, "metadata"),
            (3, "media-title"),
            (4, "core-idle"),
        ] {
            self.write_command(json!(["observe_property", id, name]))
                .await?;
        }
        Ok(())
    }
}

#[async_trait]
impl PlayerBackend for MpvBackend {
    async fn ensure_started(&mut self) -> Result<(), String> {
        if self.process.is_some() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.runtime_dir)
            .map_err(|e| format!("Could not create runtime directory: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(&self.runtime_dir, std::fs::Permissions::from_mode(0o700));
        }

        let socket_path = self.socket_path();
        let _ = std::fs::remove_file(&socket_path);

        let mut cmd = Command::new("mpv");
        cmd.arg("--no-video")
            .arg("--idle=yes")
            .arg(format!("--input-ipc-server={}", socket_path.display()))
            .arg("--network-timeout=8")
            .arg("--stream-lavf-o=reconnect=0")
            .arg("--ytdl=no")
            .arg("--audio-display=no")
            .arg("--msg-level=all=info")
            .arg("--no-input-terminal")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        // Optional override for automated tests or machines without an audio
        // device; normal use leaves mpv's audio output untouched.
        if let Ok(ao) = std::env::var("OMAROCK_MPV_AO") {
            let ao = ao.trim();
            if !ao.is_empty() {
                cmd.arg(format!("--ao={ao}"));
            }
        }

        #[cfg(target_os = "linux")]
        {
            // If the core is killed hard, take mpv with it instead of leaving
            // an orphaned radio stream playing.
            unsafe {
                cmd.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start mpv: {e}"))?;

        let stderr = child.stderr.take();
        let mut connected: Option<UnixStream> = None;
        let mut last_connect_error = String::new();
        for _ in 0..200 {
            match UnixStream::connect(&socket_path).await {
                Ok(stream) => {
                    connected = Some(stream);
                    break;
                }
                Err(err) => {
                    last_connect_error = err.to_string();
                    if let Ok(Some(status)) = child.try_wait() {
                        return Err(format!("mpv exited before it was ready ({status})"));
                    }
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            }
        }
        let stream = match connected {
            Some(stream) => stream,
            None => {
                let _ = child.start_kill();
                return Err(format!(
                    "Timed out waiting for mpv's control socket: {last_connect_error}"
                ));
            }
        };

        let (read_half, write_half) = stream.into_split();
        let tx = self.event_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(read_half).lines();
            loop {
                match reader.next_line().await {
                    Ok(Some(line)) => {
                        if let Ok(value) = serde_json::from_str::<Value>(&line)
                            && value.get("event").is_some()
                        {
                            let _ = tx.send(MpvEvent::Event(value));
                        }
                    }
                    _ => break,
                }
            }
        });

        if let Some(stderr) = stderr {
            let tx = self.event_tx.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if tx.send(MpvEvent::Stderr(line)).is_err() {
                        break;
                    }
                }
            });
        }

        self.process = Some(MpvProcess {
            child,
            writer: write_half,
            socket_path,
        });
        self.observe_defaults().await?;
        Ok(())
    }

    async fn load(&mut self, url: &str) -> Result<(), String> {
        self.ensure_started().await?;
        self.write_command(json!(["loadfile", url, "replace"]))
            .await
    }

    async fn set_pause(&mut self, paused: bool) -> Result<(), String> {
        self.write_command(json!(["set_property", "pause", paused]))
            .await
    }

    async fn stop(&mut self) -> Result<(), String> {
        if self.process.is_some() {
            self.write_command(json!(["stop"])).await?;
        }
        Ok(())
    }

    async fn set_volume(&mut self, volume: u8) -> Result<(), String> {
        self.write_command(json!(["set_property", "volume", volume as f64]))
            .await
    }

    async fn shutdown(&mut self) {
        if let Some(mut process) = self.process.take() {
            let _ = self
                .write_line_to(&mut process, json!(["quit"]).to_string().as_str())
                .await;
            match tokio::time::timeout(Duration::from_millis(800), process.child.wait()).await {
                Ok(_) => {}
                Err(_) => {
                    let _ = process.child.start_kill();
                    let _ = process.child.wait().await;
                }
            }
            let _ = std::fs::remove_file(&process.socket_path);
        }
    }
}

impl MpvBackend {
    async fn write_line_to(&self, process: &mut MpvProcess, line: &str) -> std::io::Result<()> {
        let mut data = line.to_string();
        data.push('\n');
        process.writer.write_all(data.as_bytes()).await?;
        process.writer.flush().await
    }
}

/// Keep the most useful-looking mpv stderr line for error messages.
pub fn is_interesting_stderr(line: &str) -> bool {
    let lower = line.to_lowercase();
    (lower.contains("error")
        || lower.contains("failed")
        || lower.contains("could not")
        || lower.contains("unable to"))
        && !lower.contains("exiting")
        && !lower.contains("ytdl_hook")
        && !line.trim().is_empty()
}

/// Extract the mpv event name.
pub fn event_name(event: &Value) -> Option<&str> {
    event.get("event").and_then(Value::as_str)
}

/// Playlist entry id carried by start-file, end-file and related events.
pub fn event_entry_id(event: &Value) -> Option<i64> {
    event.get("playlist_entry_id").and_then(Value::as_i64)
}

pub fn event_reason(event: &Value) -> Option<&str> {
    event.get("reason").and_then(Value::as_str)
}

/// Error text mpv attached to an end-file event.
pub fn end_file_error(event: &Value) -> Option<String> {
    event
        .get("file_error")
        .or_else(|| event.get("error"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Extract the ICY/stream title from a metadata property-change event.
pub fn metadata_title(event: &Value) -> Option<String> {
    let data = event.get("data")?.as_object()?;
    for key in ["icy-title", "streamtitle", "title"] {
        for (k, v) in data {
            if k.eq_ignore_ascii_case(key)
                && let Some(s) = v.as_str()
            {
                let s = s.trim();
                if !s.is_empty() {
                    return Some(s.to_string());
                }
            }
        }
    }
    None
}

/// For a property-change event, return the property name and its new value.
pub fn property_change(event: &Value) -> Option<(&str, Option<&Value>)> {
    if event_name(event)? != "property-change" {
        return None;
    }
    Some((event.get("name")?.as_str()?, event.get("data")))
}

/// Is this mpv stream a playlist/redirect rather than a failed load? mpv emits
/// end-file for replacement stops and redirects, which are not errors.
pub fn is_ignorable_end_reason(reason: &str) -> bool {
    matches!(reason, "stop" | "quit" | "redirect" | "replace")
}

/// Check whether an executable is present in PATH.
pub fn tool_available(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| Path::new(&dir).join(name).is_file()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mpv_events_and_metadata() {
        let start = json!({"event":"start-file","playlist_entry_id":7});
        assert_eq!(event_name(&start), Some("start-file"));
        assert_eq!(event_entry_id(&start), Some(7));

        let meta = json!({"event":"property-change","id":3,"name":"metadata","data":{
            "icy-br":"192",
            "icy-title":"  Matthew Sweet - Baby Jesus  ",
            "StreamTitle":"ignored"
        }});
        let event = json!({"event":"property-change","name":"metadata","data":{"icy-title":"  Matthew Sweet - Baby Jesus  "}});
        assert_eq!(
            metadata_title(&event).as_deref(),
            Some("Matthew Sweet - Baby Jesus")
        );
        assert_eq!(
            property_change(&meta).map(|(name, _)| name),
            Some("metadata")
        );

        let no_title = json!({"event":"property-change","name":"metadata","data":{"icy-br":"192"}});
        assert_eq!(metadata_title(&no_title), None);
    }

    #[test]
    fn metadata_prefers_icy_title_case_insensitively() {
        let event = json!({"event":"property-change","name":"metadata","data":{"ICY-TITLE":"Song","title":"Other"}});
        assert_eq!(metadata_title(&event).as_deref(), Some("Song"));
        let empty = json!({"event":"property-change","name":"metadata","data":{"icy-title":"   "}});
        assert_eq!(metadata_title(&empty), None);
    }

    #[test]
    fn end_file_reason_and_error_are_extracted() {
        let error = json!({"event":"end-file","reason":"error","playlist_entry_id":2,"file_error":"loading failed"});
        assert_eq!(event_reason(&error), Some("error"));
        assert_eq!(end_file_error(&error).as_deref(), Some("loading failed"));
        assert!(!is_ignorable_end_reason("error"));
        assert!(is_ignorable_end_reason("stop"));
        assert!(is_ignorable_end_reason("redirect"));
    }

    #[test]
    fn ipc_commands_are_wrapped_in_a_command_object() {
        let line = command_line(json!(["loadfile", "https://example.com/stream", "replace"]));
        assert_eq!(
            line,
            r#"{"command":["loadfile","https://example.com/stream","replace"]}"#
        );
        let parsed: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["command"][0], "loadfile");
        assert!(!line.contains(" "));
    }

    #[test]
    fn pause_property_change() {
        let pause = json!({"event":"property-change","name":"pause","data":true});
        let (name, data) = property_change(&pause).unwrap();
        assert_eq!(name, "pause");
        assert_eq!(data.and_then(Value::as_bool), Some(true));
        assert!(property_change(&json!({"event":"file-loaded"})).is_none());
    }
}
