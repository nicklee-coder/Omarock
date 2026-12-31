use std::process::ExitCode;

use omarock::desktop;
use omarock::genres::genre_name;
use omarock::ipc::RpcClient;
use omarock::model::{PlaybackState, Snapshot, now_ms};
use omarock::paths::Paths;
use omarock::tui;

const HELP: &str = "\
OmaRock — keyboard-first rock, metal, alternative and progressive radio

Usage:
  omarock                 Open the terminal player (starts the core if needed)
  omarock status [--json] Show what the core is playing
  omarock install-desktop Add an app launcher entry and icon (opens in a terminal)
  omarock remove-desktop  Remove the app launcher entry and icons
  omarock --help          Show this help
  omarock --version       Show the version

Keys inside the player:
  Enter play station    Space play/pause    / search    f favourite
  + - volume            g genres            c country   s sleep timer
  i e import/export     r refresh           Tab pane    ? help
  q / Q / Ctrl+C stop playback and quit

Closing the player window stops playback and shuts down the core, just like
pressing q. While the player is open, desktop media keys and MPRIS widgets see
it as org.mpris.MediaPlayer2.omarock. State is stored in
~/.local/state/omarock/state.json.

Environment:
  OMAROCK_NO_SPLASH=1       Skip the opening splash
  OMAROCK_REDUCED_MOTION=1  Skip the splash and keep visual animations static
  OMAROCK_THEME_FILE=path   Use a specific Omarchy colors.toml
";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help") | Some("-h") | Some("help") => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        Some("--version") | Some("-V") => {
            println!("omarock {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("status") => {
            let json = args.iter().skip(1).any(|arg| arg == "--json");
            if args.iter().skip(1).any(|arg| arg != "--json") {
                eprintln!("omarock: unknown option for `status`: {:?}", &args[1..]);
                return ExitCode::from(2);
            }
            match status(json).await {
                Ok(code) => code,
                Err(err) => {
                    eprintln!("omarock: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("install-desktop") => {
            if args.len() > 1 {
                eprintln!("omarock: `install-desktop` takes no arguments");
                return ExitCode::from(2);
            }
            match desktop::install_current() {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("omarock: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("remove-desktop") => {
            if args.len() > 1 {
                eprintln!("omarock: `remove-desktop` takes no arguments");
                return ExitCode::from(2);
            }
            match desktop::remove_current() {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("omarock: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(other) => {
            eprintln!("omarock: unknown command `{other}`. Try `omarock --help`.");
            ExitCode::from(2)
        }
        None => {
            let paths = Paths::from_env();
            match tui::run(paths).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("omarock: {err}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

async fn status(json: bool) -> Result<ExitCode, String> {
    let paths = Paths::from_env();
    let client = RpcClient::connect().await?;
    if !client.ping().await {
        if json {
            println!("{{\"running\":false}}");
        } else {
            println!("OmaRock core is not running.");
        }
        return Ok(ExitCode::FAILURE);
    }
    let reply = client.snapshot().await?;
    let snapshot = reply.snapshot;
    if json {
        let mut value = serde_json::to_value(&snapshot).map_err(|e| e.to_string())?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("running".into(), serde_json::Value::Bool(true));
            obj.insert(
                "state_file".into(),
                serde_json::Value::String(paths.state_file.display().to_string()),
            );
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?
        );
    } else {
        print_status(&snapshot);
    }
    Ok(ExitCode::SUCCESS)
}

fn print_status(snapshot: &Snapshot) {
    let state = match snapshot.playback {
        PlaybackState::Stopped => "Stopped".to_string(),
        PlaybackState::Loading => "Tuning in".to_string(),
        PlaybackState::Playing => "Playing".to_string(),
        PlaybackState::Paused => "Paused".to_string(),
        PlaybackState::Error => "Stream error".to_string(),
    };
    println!("OmaRock core is running");
    println!("State:        {state}");
    match &snapshot.current {
        Some(station) => {
            println!("Station:      {}", station.name);
            if let Some(title) = &snapshot.now_playing {
                println!("Now playing:  {title}");
            }
            let mut details = Vec::new();
            if let Some(country) = &station.country {
                details.push(country.clone());
            }
            if let Some(bitrate) = station.bitrate {
                details.push(format!("{bitrate} kbps"));
            }
            if let Some(codec) = &station.codec {
                details.push(codec.to_uppercase());
            }
            if !station.genres.is_empty() {
                details.push(
                    station
                        .genres
                        .iter()
                        .map(|g| genre_name(g))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
            }
            if !details.is_empty() {
                println!("Stream:       {}", details.join(" · "));
            }
            println!("URL:          {}", station.url);
        }
        None => println!("Station:      —"),
    }
    if let Some(err) = &snapshot.error {
        println!("Error:        {err}");
    }
    println!("Volume:       {}%", snapshot.volume);
    match snapshot.sleep_until_ms {
        Some(until) => {
            let remaining = until.saturating_sub(now_ms()).div_ceil(1000);
            println!(
                "Sleep timer:  {:02}:{:02} remaining",
                remaining / 60,
                remaining % 60
            );
        }
        None => println!("Sleep timer:  off"),
    }
    println!(
        "Genres:       {}",
        snapshot
            .enabled_genres
            .iter()
            .map(|g| genre_name(g))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("Favourites:   {}", snapshot.favorites.len());
    println!("Recent:       {}", snapshot.recent.len());
    println!("Attached:     {}", snapshot.clients);
    if let Some(err) = &snapshot.storage_error {
        println!("Storage:      {err}");
    }
}
