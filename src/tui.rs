use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Stdio};
use std::time::{Duration, Instant};

use crossterm::cursor::Show;
use crossterm::event::{Event, EventStream, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use futures::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;

use crate::app::{App, Effect};
use crate::art;
use crate::ipc::{RpcClient, RpcReply, spawn_state_listener};
use crate::model::{CountryOption, FetchRequest, Snapshot, Station};
use crate::paths::Paths;
use crate::theme::Theme;
use crate::ui;

const POLL_INTERVAL: Duration = Duration::from_secs(3);
const THEME_CHECK_INTERVAL: Duration = Duration::from_secs(1);
const START_TIMEOUT: Duration = Duration::from_secs(6);

enum AsyncMsg {
    Fetch {
        seq: u64,
        result: Result<Vec<Station>, String>,
    },
    Rpc {
        effect: Effect,
        result: Result<RpcReply, String>,
    },
    Countries(Result<Vec<CountryOption>, String>),
    Signal(Snapshot),
    Poll(Result<RpcReply, String>),
}

type PendingFetch = Option<(Instant, u64, FetchRequest)>;

/// Run the interactive terminal client. Connects to the core, starting it in
/// the background if needed, and stops playback and the core when the TUI
/// exits or its terminal window closes.
pub async fn run(paths: Paths) -> Result<(), String> {
    let client = RpcClient::connect().await?;

    enable_raw_mode().map_err(|e| format!("Could not configure the terminal: {e}"))?;
    let mut stdout = io::stdout();
    if let Err(err) = execute!(stdout, EnterAlternateScreen) {
        let _ = disable_raw_mode();
        return Err(format!("Could not enter full-screen mode: {err}"));
    }
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = match Terminal::new(backend) {
        Ok(terminal) => terminal,
        Err(err) => {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
            return Err(format!("Could not initialize the terminal: {err}"));
        }
    };
    let _ = terminal.clear();

    let mut signals = ShutdownSignals::new();
    let snapshot = match attach_with_splash(&mut terminal, &client, &paths, &mut signals).await {
        Ok(Some(snapshot)) => snapshot,
        Ok(None) => {
            restore_terminal(&mut terminal);
            stop_core(&client).await;
            print_stopped();
            return Ok(());
        }
        Err(err) => {
            restore_terminal(&mut terminal);
            stop_core(&client).await;
            return Err(err);
        }
    };
    let mut app = App::new(snapshot);

    let result = event_loop(
        &mut terminal,
        &client,
        &mut app,
        &paths.theme_file,
        &mut signals,
    )
    .await;

    // Closing the window, pressing q/Q/Ctrl+C, or any exit path all end the
    // listening session instead of leaving an orphaned player in the
    // background.
    stop_core(&client).await;
    restore_terminal(&mut terminal);
    match result {
        Ok(()) => print_stopped(),
        Err(err) => return Err(err),
    }
    Ok(())
}

fn print_stopped() {
    use std::io::Write;
    let _ = writeln!(
        io::stdout(),
        "OmaRock stopped. Run `omarock` any time to tune in again."
    );
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) {
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen, Show);
    let _ = terminal.show_cursor();
}

/// Ask the core to stop playback and exit, then wait briefly for it to leave
/// the bus so closing the window never leaves music playing in the background.
async fn stop_core(client: &RpcClient) {
    let _ = tokio::time::timeout(Duration::from_secs(1), client.quit()).await;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if !client.ping().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Terminal-close and logout signals, plus Ctrl+C delivered by the terminal.
#[cfg(unix)]
struct ShutdownSignals {
    hangup: Option<tokio::signal::unix::Signal>,
    terminate: Option<tokio::signal::unix::Signal>,
    interrupt: Option<tokio::signal::unix::Signal>,
}

#[cfg(unix)]
impl ShutdownSignals {
    fn new() -> Self {
        use tokio::signal::unix::{SignalKind, signal};
        Self {
            hangup: signal(SignalKind::hangup()).ok(),
            terminate: signal(SignalKind::terminate()).ok(),
            interrupt: signal(SignalKind::interrupt()).ok(),
        }
    }

    async fn recv(&mut self) {
        tokio::select! {
            _ = recv_signal(&mut self.hangup) => {}
            _ = recv_signal(&mut self.terminate) => {}
            _ = recv_signal(&mut self.interrupt) => {}
        }
    }
}

#[cfg(unix)]
async fn recv_signal(signal: &mut Option<tokio::signal::unix::Signal>) {
    match signal {
        Some(signal) => {
            signal.recv().await;
        }
        None => std::future::pending::<()>().await,
    }
}

#[cfg(not(unix))]
struct ShutdownSignals;

#[cfg(not(unix))]
impl ShutdownSignals {
    fn new() -> Self {
        Self
    }

    async fn recv(&mut self) {
        std::future::pending::<()>().await;
    }
}

/// Start the core in the background while the splash plays. Any key skips
/// the splash; the core attach is never cancelled by skipping it. Returns
/// `None` if a shutdown signal or terminal hangup arrives first.
async fn attach_with_splash(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    client: &RpcClient,
    paths: &Paths,
    signals: &mut ShutdownSignals,
) -> Result<Option<Snapshot>, String> {
    let attach_client = client.clone();
    let attach_paths = paths.clone();
    let mut attach =
        tokio::spawn(async move { attach_or_start(&attach_client, &attach_paths).await });

    if !art::splash_disabled() {
        let theme = Theme::load(&paths.theme_file);
        match run_splash(terminal, &theme, signals).await {
            Ok(true) => {}
            Ok(false) => {
                attach.abort();
                return Ok(None);
            }
            Err(err) => {
                attach.abort();
                return Err(err);
            }
        }
    }

    let result = tokio::select! {
        joined = &mut attach => match joined {
            Ok(result) => result,
            Err(err) => Err(format!("Could not start the OmaRock core: {err}")),
        },
        _ = signals.recv() => {
            attach.abort();
            return Ok(None);
        }
    };
    result.map(Some)
}

async fn run_splash(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    theme: &Theme,
    signals: &mut ShutdownSignals,
) -> Result<bool, String> {
    const FILL_TIME: Duration = Duration::from_millis(650);
    const TOTAL_TIME: Duration = Duration::from_millis(1100);
    const STEP: Duration = Duration::from_millis(30);

    let start = Instant::now();
    let mut events = EventStream::new();
    let mut shown = -1.0_f32;
    loop {
        let elapsed = start.elapsed();
        let progress = if art::reduced_motion() {
            1.0
        } else {
            (elapsed.as_secs_f32() / FILL_TIME.as_secs_f32()).clamp(0.0, 1.0)
        };
        if (progress - shown).abs() > f32::EPSILON {
            terminal
                .draw(|frame| ui::draw_splash(frame, theme, progress))
                .map_err(|e| format!("Could not draw the interface: {e}"))?;
            shown = progress;
        }
        if elapsed >= TOTAL_TIME {
            break;
        }
        let wait = STEP.min(TOTAL_TIME.saturating_sub(elapsed));
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            maybe = events.next() => {
                match maybe {
                    Some(Ok(Event::Key(key))) if key.kind != KeyEventKind::Release => break,
                    Some(Err(_)) | None => return Ok(false),
                    _ => {}
                }
            }
            _ = signals.recv() => return Ok(false),
        }
    }
    // If a key skipped the sweep early, leave the complete logo on screen
    // while the core finishes attaching.
    terminal
        .draw(|frame| ui::draw_splash(frame, theme, 1.0))
        .map_err(|e| format!("Could not draw the interface: {e}"))?;
    Ok(true)
}

/// Attach to an existing core, spawning `omarockd` when none is running.
async fn attach_or_start(client: &RpcClient, paths: &Paths) -> Result<Snapshot, String> {
    if !client.ping().await {
        spawn_daemon(paths)?;
        let deadline = Instant::now() + START_TIMEOUT;
        let mut ready = false;
        while Instant::now() < deadline {
            if client.ping().await {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if !ready {
            return Err(format!(
                "OmaRock core did not start within {} seconds. See {}.",
                START_TIMEOUT.as_secs(),
                paths.log_file.display()
            ));
        }
    }
    let reply = client.attach().await?;
    Ok(reply.snapshot)
}

fn daemon_binary() -> PathBuf {
    if let Some(bin) = std::env::var_os("OMAROCKD_BIN") {
        let bin = PathBuf::from(bin);
        if !bin.as_os_str().is_empty() {
            return bin;
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("omarockd");
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from("omarockd")
}

fn spawn_daemon(paths: &Paths) -> Result<(), String> {
    paths
        .ensure_state_dir()
        .map_err(|e| format!("Could not create {}: {e}", paths.state_dir.display()))?;
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&paths.log_file)
        .map_err(|e| format!("Could not open {}: {e}", paths.log_file.display()))?;
    let log_clone = log
        .try_clone()
        .map_err(|e| format!("Could not open {}: {e}", paths.log_file.display()))?;

    let bin = daemon_binary();
    let mut cmd = StdCommand::new(&bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_clone));

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A new session keeps the core away from the TUI's terminal job
        // control and SIGHUP. The TUI explicitly asks the core to stop and
        // exit when its window closes. On Linux the kernel also sends SIGTERM
        // if the TUI disappears unexpectedly (crash, SIGKILL), so the core
        // and mpv cannot outlive the player window.
        let parent_pid = std::process::id() as libc::pid_t;
        unsafe {
            cmd.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                #[cfg(target_os = "linux")]
                {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                    // The parent may have died between fork and prctl.
                    if libc::getppid() != parent_pid {
                        return Err(io::Error::other("parent exited before the core started"));
                    }
                }
                #[cfg(not(target_os = "linux"))]
                let _ = parent_pid;
                Ok(())
            });
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start OmaRock core ({}): {e}", bin.display()))?;
    // Reap the daemon if it exits while this TUI is still open.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

async fn call_effect(client: &RpcClient, effect: &Effect) -> Result<RpcReply, String> {
    match effect {
        Effect::PlayStation(station) => client.play_station(station).await,
        Effect::Play => client.play().await,
        Effect::Pause => client.pause().await,
        Effect::PlayPause => client.play_pause().await,
        Effect::Stop => client.stop().await,
        Effect::SetVolume(volume) => client.set_volume(*volume).await,
        Effect::ToggleFavorite(station) => client.toggle_favorite(station).await,
        Effect::SetGenreEnabled { id, enabled } => client.set_genre_enabled(id, *enabled).await,
        Effect::SetSleepTimer(minutes) => client.set_sleep_timer(*minutes).await,
        Effect::ImportFile(path) => client.import_file(path).await,
        Effect::ExportFile(path) => client.export_file(path).await,
        Effect::Quit => client.quit().await,
        Effect::Fetch { .. } | Effect::LoadCountries => {
            Err("internal error: local effect sent to RPC worker".to_string())
        }
    }
}

fn spawn_fetch(
    client: &RpcClient,
    async_tx: &mpsc::UnboundedSender<AsyncMsg>,
    seq: u64,
    request: FetchRequest,
) {
    let client = client.clone();
    let tx = async_tx.clone();
    tokio::spawn(async move {
        let result = client.fetch_stations(&request).await;
        let _ = tx.send(AsyncMsg::Fetch { seq, result });
    });
}

fn dispatch_effects(
    effects: Vec<Effect>,
    client: &RpcClient,
    async_tx: &mpsc::UnboundedSender<AsyncMsg>,
    effect_tx: &mpsc::UnboundedSender<Effect>,
    pending_fetch: &mut PendingFetch,
) {
    for effect in effects {
        match effect {
            Effect::Fetch {
                seq,
                request,
                delay_ms,
            } => {
                if delay_ms == 0 {
                    *pending_fetch = None;
                    spawn_fetch(client, async_tx, seq, request);
                } else {
                    *pending_fetch = Some((
                        Instant::now() + Duration::from_millis(delay_ms),
                        seq,
                        request,
                    ));
                }
            }
            Effect::LoadCountries => {
                let client = client.clone();
                let tx = async_tx.clone();
                tokio::spawn(async move {
                    let result = client.countries().await;
                    let _ = tx.send(AsyncMsg::Countries(result));
                });
            }
            other => {
                let _ = effect_tx.send(other);
            }
        }
    }
}

async fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    client: &RpcClient,
    app: &mut App,
    theme_path: &Path,
    signals: &mut ShutdownSignals,
) -> Result<(), String> {
    let (async_tx, mut async_rx) = mpsc::unbounded_channel::<AsyncMsg>();
    let (effect_tx, mut effect_rx) = mpsc::unbounded_channel::<Effect>();

    // RPC worker: processes mutations in the order the user requested them.
    {
        let client = client.clone();
        let async_tx = async_tx.clone();
        tokio::spawn(async move {
            while let Some(effect) = effect_rx.recv().await {
                let result = call_effect(&client, &effect).await;
                if async_tx.send(AsyncMsg::Rpc { effect, result }).is_err() {
                    break;
                }
            }
        });
    }

    // Signal listener pushes snapshots whenever the core changes state. If it
    // cannot start, the periodic snapshot poll below is the fallback.
    {
        let (signal_tx, mut signal_rx) = mpsc::unbounded_channel::<Snapshot>();
        tokio::spawn(async move {
            let _ = spawn_state_listener(signal_tx).await;
        });
        let tx = async_tx.clone();
        tokio::spawn(async move {
            while let Some(snapshot) = signal_rx.recv().await {
                if tx.send(AsyncMsg::Signal(snapshot)).is_err() {
                    break;
                }
            }
        });
    }

    let mut events = EventStream::new();
    let mut ticker = tokio::time::interval(Duration::from_millis(100));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut pending_fetch: PendingFetch = None;

    let mut theme = Theme::load(theme_path);
    let mut theme_mtime = std::fs::metadata(theme_path)
        .and_then(|m| m.modified())
        .ok();
    let mut last_theme_check = Instant::now();
    let mut last_poll = Instant::now();

    let initial = app.refresh(0);
    dispatch_effects(initial, client, &async_tx, &effect_tx, &mut pending_fetch);

    loop {
        tokio::select! {
            _ = signals.recv() => break,
            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(Event::Key(key))) if key.kind != KeyEventKind::Release => {
                        let effects = app.handle_key(key);
                        dispatch_effects(effects, client, &async_tx, &effect_tx, &mut pending_fetch);
                    }
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => break,
                }
            }
            _ = ticker.tick() => {
                app.on_tick();
                if let Some((due, seq, request)) = pending_fetch.clone()
                    && Instant::now() >= due
                {
                    pending_fetch = None;
                    spawn_fetch(client, &async_tx, seq, request);
                }
                if last_theme_check.elapsed() >= THEME_CHECK_INTERVAL {
                    last_theme_check = Instant::now();
                    let mtime = std::fs::metadata(theme_path).and_then(|m| m.modified()).ok();
                    if mtime != theme_mtime {
                        theme_mtime = mtime;
                        theme = Theme::load(theme_path);
                    }
                }
                if last_poll.elapsed() >= POLL_INTERVAL {
                    last_poll = Instant::now();
                    let client = client.clone();
                    let tx = async_tx.clone();
                    tokio::spawn(async move {
                        let result = client.snapshot().await;
                        let _ = tx.send(AsyncMsg::Poll(result));
                    });
                }
            }
            incoming = async_rx.recv() => {
                let Some(message) = incoming else { break };
                let mut exit = false;
                match message {
                    AsyncMsg::Fetch { seq, result } => app.apply_fetch(seq, result),
                    AsyncMsg::Countries(result) => app.apply_countries(result),
                    AsyncMsg::Signal(snapshot) => {
                        let effects = app.apply_snapshot(snapshot);
                        dispatch_effects(effects, client, &async_tx, &effect_tx, &mut pending_fetch);
                    }
                    AsyncMsg::Poll(Ok(reply)) => {
                        let effects = app.apply_snapshot(reply.snapshot);
                        dispatch_effects(effects, client, &async_tx, &effect_tx, &mut pending_fetch);
                    }
                    AsyncMsg::Poll(Err(_)) => {}
                    AsyncMsg::Rpc { effect, result } => {
                        let closing = matches!(effect, Effect::Quit);
                        match result {
                            Ok(reply) => {
                                let message = reply.message.clone();
                                let effects = app.apply_snapshot(reply.snapshot);
                                dispatch_effects(effects, client, &async_tx, &effect_tx, &mut pending_fetch);
                                if closing {
                                    exit = true;
                                } else if let Some(message) = message {
                                    app.set_status(message, false);
                                }
                            }
                            Err(err) => {
                                if closing {
                                    exit = true;
                                } else {
                                    app.show_error(err);
                                }
                            }
                        }
                    }
                }
                if exit {
                    break;
                }
            }
        }

        let spinner = app.spinner;
        let frame_theme = theme.clone();
        terminal
            .draw(|frame| ui::draw(frame, app, &frame_theme, spinner))
            .map_err(|e| format!("Could not draw the interface: {e}"))?;
    }
    Ok(())
}
