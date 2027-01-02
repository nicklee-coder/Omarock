# OmaRock

OmaRock is a terminal-first radio player for rock, metal, alternative and
progressive stations worldwide. It pairs a fast Ratatui interface with a small
Rust core (`omarockd`) that drives [mpv](https://mpv.io), speaks D-Bus and
exposes MPRIS while the player is open, so desktop media keys work during the
session. Closing the player window stops playback and shuts the core down.

The terminal app is the first interface on top of a reusable core: the same
D-Bus API and backend are ready for a future Qt/QML or Omarchy shell client.

![OmaRock promo](assets/promo.gif)

## Features

- **Curated + live catalogue.** About 40 hand-picked, currently reachable
  rock/metal/alternative/progressive stations load instantly, then Radio
  Browser fills the list with popular stations matching your enabled genres.
- **Only stations that work.** Candidates are probed concurrently with a
  short HTTP timeout; unreachable streams and HTML error pages are hidden.
  Results are cached for a while so navigating stays quick.
- **Genres you control.** Rock, Metal, Alternative and Progressive are enabled
  by default, with a catalogue of subgenres and other groups (electronic,
  jazz, folk, …) you can toggle on or off. Disabled genres disappear from the
  sidebar, search and default feeds.
- **Search, filter and browse.** Search by station name, filter by genre,
  browse and filter by country.
- **Real playback controls.** Play/pause, volume, favourites, recently played,
  and best-effort ICY/stream title metadata.
- **Clean session shutdown.** Closing the terminal window or pressing
  `q`/`Q`/`Ctrl+C` stops playback, shuts down `mpv`, and terminates the core,
  so nothing keeps playing in the background. While the player is open, media
  keys and MPRIS widgets see it as `org.mpris.MediaPlayer2.omarock`.
- **Sleep timer.** Off/15/30/45/60/90/120 minutes, owned by the core so it
  stops playback when it fires. Closing the player ends the session and
  cancels the timer.
- **Local state and import/export.** Favourites, recent stations, last station,
  volume, genres and sleep state persist in one versioned JSON file.
  Import/export favourites as plain JSON in the TUI (`i`/`e`).
- **Live Omarchy theme.** Colours are re-read from the active Omarchy theme
  while the TUI is open, including the pixel artwork.
- **8-bit radio identity.** The opening splash and the station-loading screen
  share the same Telecaster + Flying V + `OMA ROCK` lockup, filled left to
  right in the current theme's colours. The rest of the interface uses the
  same pixel language: an animated equalizer on the playing station, `[ ON AIR ]`
  style state badges, tuning static while searching, pixel empty-state art,
  a stepped `▮▯` volume meter, thick modal frames, a top-bar brand mark and
  sidebar glyph icons.

![OmaRock main screen](assets/screenshot.png)

## Requirements

OmaRock runs on Linux, on any modern distribution and desktop environment
(Pop!_OS, Ubuntu, Debian, Fedora, Arch, Omarchy, openSUSE, …). Omarchy is
optional: its theme is picked up automatically when present, and its app
launcher gets extra integration.

- `mpv` in `PATH` — the only runtime dependency outside the download
- A running D-Bus session bus (standard on Linux desktops)
- A terminal with 256-colour support; 80×24 is the minimum layout
- Rust 1.85+ and a C linker, **only** when building from source

Install `mpv` with your distribution's package manager:

| Distributions | Example command |
| --- | --- |
| Debian/Ubuntu/Pop!_OS | `sudo apt install mpv` |
| Fedora | `sudo dnf install mpv` |
| Arch/Omarchy | `sudo pacman -S mpv` |
| openSUSE | `sudo zypper install mpv` |

## Install

One command downloads the prebuilt static binaries (x86_64) from the latest
[release](https://github.com/nicklee-coder/omarock/releases) and installs
`omarock` and `omarockd` into `~/.local/bin` — no root, no Rust, no compiler:

```sh
curl -fsSL https://raw.githubusercontent.com/nicklee-coder/omarock/main/install.sh | bash
```

The binaries are statically linked (musl), so the same download runs on every
Linux distribution. The installer prints an `mpv` install hint if `mpv` is
missing, and after installing you can add an app launcher entry any time with
`omarock install-desktop`.

Prefer a desktop icon right away?

```sh
curl -fsSL https://raw.githubusercontent.com/nicklee-coder/omarock/main/install.sh | bash -s -- --with-desktop
```

### Pinned install with checksum verification

The one-liner always installs the newest release. To verify exactly what you
run, download a tagged release into a private temporary directory and unpack
it only after its SHA-256 verifies — a failed check stops the whole chain:

```sh
dir=$(mktemp -d)
curl -fsSL -o "$dir/omarock-x86_64-linux.tar.gz" https://github.com/nicklee-coder/omarock/releases/download/v0.1.1/omarock-x86_64-linux.tar.gz \
  && echo "8b0c3fdd90fb0c4f3337e98d0a028c291d4ad3c3f4768863ddc5a19abbf47f9c  $dir/omarock-x86_64-linux.tar.gz" | sha256sum -c \
  && tar -xzf "$dir/omarock-x86_64-linux.tar.gz" -C "$dir" \
  && install -m 755 -D "$dir/omarock" "$HOME/.local/bin/omarock" \
  && install -m 755 -D "$dir/omarockd" "$HOME/.local/bin/omarockd" \
  && rm -rf "$dir"
```

If the chain stops at the checksum, the downloaded file does not match the
release; remove it with `rm -rf "$dir"` and do not run it.

### Install from a checkout

From a clone of this repository the same installer works too:

```sh
git clone https://github.com/nicklee-coder/omarock.git
cd omarock
./install.sh            # downloads the prebuilt binaries (falls back to a local build)
./install.sh --build    # builds from source with cargo instead
```

### Installer options

```sh
--with-desktop     no prompt, also add the app launcher icon
--cli-only --yes   no prompt, terminal only
--bin-dir ~/bin    install binaries somewhere else
--build            build from source (needs Rust 1.85+, gcc/clang)
--no-build         reuse existing target/release binaries
--uninstall        remove binaries, launcher entry and icons
```

An interactive install asks how you want to launch OmaRock:

1. **Terminal only** — type `omarock` in any terminal.
2. **Terminal + app launcher icon** — the same binaries, plus an OmaRock entry
   in your desktop app launcher (Omarchy, GNOME, KDE, XFCE, …) that opens
   `omarock` in a terminal window.

Non-interactive installs (such as `curl | bash`) default to terminal-only.
`--uninstall` keeps your listening state (`~/.local/state/omarock`). Add
`~/.local/bin` to `PATH` if it is not already there.

### App launcher icon

<p align="center">
  <img src="assets/icons/omarock-256.png" width="128" alt="OmaRock app icon">
</p>

Choosing the app launcher option (or running `omarock install-desktop` at any
time) installs:

| Path | Purpose |
| --- | --- |
| `~/.local/share/applications/omarock.desktop` | Standard freedesktop app launcher entry (`Terminal=true`, same pattern as cliamp) |
| `~/.local/share/icons/hicolor/{128x128,256x256,512x512}/apps/omarock.png` | OmaRock pixel wordmark icon |

Clicking the icon opens `omarock` in your default terminal and connects it to
the core. It works with any compliant Linux app launcher; on Omarchy the app
library runs `Terminal=true` entries through its TUI launcher, so the icon also
claims its terminal window in the dock. Closing the window stops playback and
shuts down the core. `omarock remove-desktop` removes the entry and icons
without touching the binaries or your state.

## Splash, motion and theme controls

![OmaRock opening splash](assets/splash.gif)

The opening splash owns the terminal for about a second while the core
attaches in the background. It fills left to right, holds briefly and then
opens the player; any key skips it. These environment variables control the
startup experience:

| Variable | Effect |
| --- | --- |
| `OMAROCK_NO_SPLASH=1` | Skip the opening splash; the loading screen still animates |
| `OMAROCK_REDUCED_MOTION=1` | Skip the splash and keep the equalizer, tuning static and loading logo static |
| `OMAROCK_THEME_FILE=/path/to/colors.toml` | Read colours from a specific Omarchy-format theme file instead of the current theme |

All artwork derives its colours from the live Omarchy theme file
(`~/.local/state/omarchy/current/theme/colors.toml` by default). Nothing in
the logo uses a fixed RGB palette; if `accent` and `red` are very close, the
Flying V switches to another colour from the same theme so the two guitars
stay distinct. On systems without Omarchy (or with no theme file), OmaRock
falls back to its built-in dark palette; set `OMAROCK_THEME_FILE` to any
compatible `colors.toml` to use another palette.

## Build and run

```sh
cd omarock
cargo build --release
./target/release/omarock
```

`omarock` starts `omarockd` automatically on the session bus if it is not
already running. For a manual install, copy both binaries somewhere on your
`PATH`:

```sh
install -Dm755 target/release/omarock  ~/.local/bin/omarock
install -Dm755 target/release/omarockd ~/.local/bin/omarockd
omarock install-desktop   # optional: add the app launcher icon
```

## Using the player

| Key | Action |
| --- | --- |
| `↑`/`↓` or `k`/`j` | Move selection (also sidebar / modal lists) |
| `PgUp`/`PgDn`, `Home`/`End` | Jump in the station list |
| `Tab` / `Shift-Tab` | Switch focus between sidebar and stations |
| `Enter` | Play the selected station (or open the selected sidebar item) |
| `Space` | Play/pause |
| `/` | Search stations by name (search-as-you-type; `↑`/`↓` move the selection while you type) |
| `f` | Toggle favourite for the selected station |
| `+` / `-` | Volume up / down (5% steps) |
| `g` | Manage genres and subgenres |
| `c` | Browse countries |
| `s` | Sleep timer |
| `i` / `e` | Import / export favourites (JSON path prompt) |
| `r` | Refresh the current list |
| `?` | Help |
| `q` / `Q` / `Ctrl+C` | Stop playback, shut down the core and quit (closing the terminal window does the same) |

Inside modals, `Esc` closes, arrows or `j`/`k` navigate and `Enter` or `Space`
activates the highlighted item. Search and path prompts accept text normally
(`Ctrl-U` clears the line, `Enter` confirms, `Esc` cancels); in the search
prompt the arrow keys move the station selection without leaving the input.

### Command line

```
omarock                 Open the terminal player (starts the core if needed)
omarock status [--json] Show what the core is playing
omarock install-desktop Add an app launcher entry and icon (opens in a terminal)
omarock remove-desktop  Remove the app launcher entry and icons
omarock --help          Show help
omarock --version       Show the version
```

`omarock status` exits with a failure status when the core is not running.

### Import/export format

Export writes a small JSON object containing the full favourite station
records:

```json
{
  "schema_version": 1,
  "exported_by": "OmaRock",
  "favorites": [ { "id": "...", "name": "...", "url": "https://...", "tags": "..." } ]
}
```

Import accepts either that object or a bare JSON array of stations, validates
entries, skips malformed ones and merges without duplicates. The default path
offered in the UI is `~/omarock-favorites.json`.

## Architecture

```
┌─────────────┐   D-Bus org.omarock.Control1   ┌─────────────┐   JSON IPC   ┌─────┐
│  omarock    │ ─────────────────────────────► │  omarockd   │ ───────────► │ mpv │
│  (Ratatui)  │ ◄──── StateChanged signal ──── │  (core)     │ ◄─────────── │     │
└─────────────┘                                └─────────────┘              └─────┘
                                                      │
                                                      ├── org.mpris.MediaPlayer2.omarock
                                                      ├── Radio Browser HTTP API
                                                      └── ~/.local/state/omarock/state.json
```

- **`omarock`** (`src/main.rs`, `src/tui.rs`, `src/app.rs`, `src/ui.rs`,
  `src/art.rs`) is a thin client. State and key handling live in `app.rs` and
  return `Effect` values; `ui.rs` renders the layout and `art.rs` owns the
  theme-coloured pixel masks, wordmark and shared splash/loading artwork. On
  launch it shows the splash while connecting to the core and starting
  `omarockd` in the background if needed. When the TUI exits for any reason —
  `q`/`Q`/`Ctrl+C`, a window close, or a terminal hangup — it asks the core to
  stop playback and exit. On Linux the core also receives a parent-death
  signal if the TUI is killed unexpectedly, so it cannot become an orphan.
- **`omarock`/`omarockd` wire protocol** (`src/ipc.rs`): zbus service
  `org.omarock.Core` at `/org/omarock/Core`, interface `org.omarock.Control1`.
  Mutating calls return `{"snapshot": ..., "message": ...}`; the core emits a
  `StateChanged` signal with a serialized snapshot whenever state changes.
- **`omarockd`** (`src/bin/omarockd.rs`, `src/actor.rs`, `src/mpris.rs`) owns
  playback and persisted state through a single actor loop. It starts mpv on
  demand, keeps it alive while a station is loaded, and stops playback and
  exits when the TUI quits or closes (or when idle with no clients, stream, or
  sleep timer). It is spawned in its own session so terminal job-control
  signals do not race its cleanup.
- **Audio** (`src/mpv.rs`): one long-lived `mpv --idle=yes --no-video` process
  controlled over a Unix JSON IPC socket. `mpv` is started with
  `PR_SET_PDEATHSIG` so it never outlives the core. `OMAROCK_MPV_AO` can
  override the audio output (useful for tests, e.g. `null`).
- **Catalogue** (`src/directory.rs`, `src/curated.rs`, `src/genres.rs`):
  Radio Browser at `https://all.api.radio-browser.info`, curated seed list
  embedded from `assets/curated.json`, reachability probing and caching, and
  canonical genre classification from free-form station tags.

### Data and runtime files

| Path | Purpose |
| --- | --- |
| `~/.local/bin/omarock`, `~/.local/bin/omarockd` | Binaries installed by `./install.sh` |
| `~/.local/share/applications/omarock.desktop` | Optional app launcher entry |
| `~/.local/share/icons/hicolor/*/apps/omarock.png` | Optional app launcher icon |
| `~/.local/state/omarock/state.json` | Versioned persisted state (atomic writes) |
| `~/.local/state/omarock/daemon.log` | Core stdout/stderr when auto-started |
| `$XDG_RUNTIME_DIR/omarock/` | mpv IPC socket (dir mode 0700) |
| `~/.local/state/omarchy/current/theme/colors.toml` | Live theme colours |

If `state.json` is malformed, `omarockd` refuses to start rather than
overwriting it; fix or move the file and relaunch.

## Curated station list

`assets/curated.json` is generated by `scripts/build_curated.py`. The script
looks up hand-picked Radio Browser station UUIDs, probes each stream with the
same checks as OmaRock, falls back to a name search if a station moved, and
writes the verified list.

```sh
python3 scripts/build_curated.py          # probe and rewrite assets/curated.json
python3 scripts/build_curated.py --check  # probe only
```

The embedded list is compiled into `omarockd` via `include_str!`, so rebuild
after regenerating it.

## Tests

```sh
cargo test
```

Unit tests cover the state store, genre mapping, directory client (against a
mock Radio Browser server), probing, mpv event/metadata parsing, the actor
(including sleep timer and stale end-file events), MPRIS metadata, key handling
and Ratatui rendering at several terminal sizes. `cargo test` also verifies
the curated asset is present, has at least 30 unique stations and covers all
four default genres.

### Manual end-to-end check

To try the whole stack without touching your real state or making sound:

```sh
dbus-run-session -- bash -c '
  export HOME=/tmp/omarock-test/home XDG_STATE_HOME=/tmp/omarock-test/home/.local/state
  export XDG_RUNTIME_DIR=/tmp/omarock-test/run OMAROCK_MPV_AO=null
  mkdir -p "$HOME" "$XDG_RUNTIME_DIR"; chmod 700 "$XDG_RUNTIME_DIR"
  export PATH="$PWD/target/release:$PATH"
  omarock
'
```

## License

MIT — see [LICENSE](LICENSE).

## Roadmap

- **GUI** (planned): Qt Quick / QML app using the same `org.omarock.Core`
  D-Bus API, with station artwork/mood-coloured UI and a tray/panel widget.
  The tray is intentionally deferred to the GUI; in the terminal, closing
  `omarock` ends the listening session.
- Richer metadata and logos where the stream provides them.
- User-editable station lists and additional curated collections.
