use std::process::ExitCode;
use std::sync::{Arc, RwLock};

use omarock::actor::{Actor, ActorInit, ActorMsg};
use omarock::directory::Directory;
use omarock::ipc::{BUS_NAME, Control, OBJECT_PATH, Request};
use omarock::model::Snapshot;
use omarock::mpris::MprisServer;
use omarock::mpv::{MpvBackend, MpvEvent};
use omarock::paths::Paths;
use omarock::state::PersistedState;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> ExitCode {
    let paths = Paths::from_env();
    if let Err(err) = paths.ensure_state_dir() {
        eprintln!(
            "omarockd: could not create {}: {err}",
            paths.state_dir.display()
        );
        return ExitCode::FAILURE;
    }
    if let Err(err) = paths.ensure_runtime_dir() {
        eprintln!(
            "omarockd: could not create {}: {err}",
            paths.runtime_dir.display()
        );
        return ExitCode::FAILURE;
    }

    let state = match PersistedState::load(&paths.state_file) {
        Ok(state) => state,
        Err(err) => {
            eprintln!("omarockd: {err}");
            eprintln!(
                "omarockd: refusing to start so the existing file is not overwritten. Fix or move it and try again."
            );
            return ExitCode::FAILURE;
        }
    };

    let (actor_tx, actor_rx) = mpsc::unbounded_channel::<ActorMsg>();
    let (mpv_tx, mut mpv_rx) = mpsc::unbounded_channel::<MpvEvent>();
    let (request_tx, mut request_rx) = mpsc::unbounded_channel::<Request>();

    // Forward player events and D-Bus/MPRIS commands into the actor queue.
    {
        let actor_tx = actor_tx.clone();
        tokio::spawn(async move {
            while let Some(event) = mpv_rx.recv().await {
                if actor_tx.send(ActorMsg::Mpv(event)).is_err() {
                    break;
                }
            }
        });
    }
    {
        let actor_tx = actor_tx.clone();
        tokio::spawn(async move {
            while let Some(request) = request_rx.recv().await {
                if actor_tx.send(ActorMsg::Request(request)).is_err() {
                    break;
                }
            }
        });
    }

    let directory = match Directory::new() {
        Ok(directory) => Arc::new(directory),
        Err(err) => {
            eprintln!("omarockd: {err}");
            return ExitCode::FAILURE;
        }
    };
    let shared = Arc::new(RwLock::new(Snapshot::default()));

    let control = Control {
        tx: request_tx.clone(),
        directory,
        shared: shared.clone(),
    };
    let builder = zbus::connection::Builder::session()
        .name(BUS_NAME)
        .serve_at(OBJECT_PATH, control);
    let connection = match builder.build().await {
        Ok(connection) => connection,
        Err(err) => {
            eprintln!("omarockd: could not register {BUS_NAME} on the session bus: {err}");
            return ExitCode::FAILURE;
        }
    };
    let emitter = match connection
        .object_server()
        .interface::<_, Control>(OBJECT_PATH)
        .await
    {
        Ok(interface) => interface.signal_emitter().to_owned(),
        Err(err) => {
            eprintln!("omarockd: could not obtain control interface emitter: {err}");
            return ExitCode::FAILURE;
        }
    };

    let mpris = match MprisServer::start(shared.clone(), request_tx.clone()).await {
        Ok(server) => Some(Arc::new(server)),
        Err(err) => {
            // Playback and D-Bus control still work without MPRIS.
            eprintln!("omarockd: {err}");
            None
        }
    };

    let backend = MpvBackend::new(paths.runtime_dir.clone(), mpv_tx);
    let actor = Actor::new(ActorInit {
        state,
        backend: Box::new(backend),
        state_path: paths.state_file.clone(),
        shared,
        emitter: Some(emitter),
        mpris,
        tx: actor_tx.clone(),
    });

    // Terminating the daemon politely asks the actor to shut down mpv and save
    // state before exiting.
    {
        let actor_tx = actor_tx.clone();
        tokio::spawn(async move {
            let mut sigterm =
                match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                    Ok(signal) => signal,
                    Err(_) => return,
                };
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = sigterm.recv() => {}
            }
            let _ = actor_tx.send(ActorMsg::ExitNow { force: true });
        });
    }

    eprintln!("omarockd: started (state: {})", paths.state_file.display());
    actor.run(actor_rx).await;
    let _ = connection.release_name(BUS_NAME).await;
    eprintln!("omarockd: stopped");
    ExitCode::SUCCESS
}
