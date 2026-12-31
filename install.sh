#!/usr/bin/env bash
# Universal OmaRock installer for any Linux distribution.
#
# One command, no Rust toolchain, no root:
#   curl -fsSL https://raw.githubusercontent.com/nicklee-coder/omarock/main/install.sh | bash
#
# By default it downloads the prebuilt static binaries from the latest GitHub
# release. Inside a checkout, pass --build to compile from source instead; if
# the download is impossible the script falls back to a local build
# automatically. Closing the player stops playback and shuts the core down.
set -euo pipefail

REPO="nicklee-coder/omarock"
BASE_URL="https://github.com/${REPO}/releases/latest/download"

# When piped (curl | bash) BASH_SOURCE is empty; fall back to $0 or $PWD.
SELF=${BASH_SOURCE:-${0:-install.sh}}
SCRIPT_DIR=$(cd -- "$(dirname -- "$SELF")" 2>/dev/null && pwd || printf '%s\n' "$PWD")
IN_CHECKOUT=0
if [[ -f "$SCRIPT_DIR/Cargo.toml" && -d "$SCRIPT_DIR/src" ]]; then
  IN_CHECKOUT=1
fi

DOWNLOAD_DIR=""
trap 'if [[ -n $DOWNLOAD_DIR ]]; then rm -rf -- "$DOWNLOAD_DIR"; fi' EXIT

BIN_DIR=${OMAROCK_BIN_DIR:-"$HOME/.local/bin"}
DESKTOP_MODE=auto # auto | yes | no
SOURCE=auto # auto (download, fall back to build) | build | local
UNINSTALL=0
ASSUME_YES=0

usage() {
  cat <<'EOF'
Install OmaRock into your user account (no root needed).

Usage:
  ./install.sh [options]        from a repository checkout
  curl -fsSL https://raw.githubusercontent.com/nicklee-coder/omarock/main/install.sh | bash
                                one-line install from anywhere

By default the prebuilt static binaries are downloaded from the latest
GitHub release, so no Rust toolchain or compiler is needed.

Options:
  --with-desktop     Also add the OmaRock icon to the app launcher
  --cli-only         Install for terminal use only (no app launcher icon)
  --bin-dir DIR      Install the binaries into DIR (default: ~/.local/bin)
  --build            Build from source with cargo (needs Rust 1.85+)
  --no-build         Use existing release binaries in target/release
  --uninstall        Remove OmaRock binaries, app launcher entry and icons
  -y, --yes          Do not ask; use --with-desktop/--cli-only (default: CLI only)
  -h, --help         Show this help

Works on any Linux distribution and any desktop (Omarchy, GNOME, KDE, XFCE,
...). Without --with-desktop or --cli-only, an interactive install asks
whether you want terminal-only use or an OmaRock icon in the app launcher too.
Non-interactive installs (such as curl | bash) default to terminal-only; re-run
with --with-desktop to add the icon. State in ~/.local/state/omarock is always
kept by --uninstall. OmaRock needs mpv on PATH to play streams.
EOF
}

print_package_hints() {
  printf 'Install mpv with your distribution'\''s package manager:\n'
  printf '  Debian/Ubuntu/Pop!_OS: sudo apt install mpv\n'
  printf '  Fedora:                sudo dnf install mpv\n'
  printf '  Arch/Omarchy:          sudo pacman -S mpv\n'
  printf '  openSUSE:              sudo zypper install mpv\n'
}

print_build_hints() {
  printf 'To build from source instead:\n'
  printf '  git clone https://github.com/%s.git\n' "$REPO"
  printf '  cd omarock && ./install.sh --build\n'
  printf 'Rust 1.85+ is required to build: https://rustup.rs\n'
}

while (($# > 0)); do
  case "$1" in
  --with-desktop)
    DESKTOP_MODE=yes
    shift
    ;;
  --cli-only | --no-desktop)
    DESKTOP_MODE=no
    shift
    ;;
  --bin-dir)
    [[ $# -ge 2 ]] || {
      printf 'install.sh: --bin-dir needs a directory\n' >&2
      exit 2
    }
    BIN_DIR=$2
    shift 2
    ;;
  --bin-dir=*)
    BIN_DIR=${1#*=}
    shift
    ;;
  --build | --from-source)
    SOURCE=build
    shift
    ;;
  --no-build | --use-local-build)
    SOURCE=local
    shift
    ;;
  --uninstall)
    UNINSTALL=1
    shift
    ;;
  -y | --yes)
    ASSUME_YES=1
    shift
    ;;
  -h | --help)
    usage
    exit 0
    ;;
  *)
    printf 'install.sh: unknown option: %s\n' "$1" >&2
    usage >&2
    exit 2
    ;;
  esac
done

case "$BIN_DIR" in
"~") BIN_DIR=$HOME ;;
"~/"*) BIN_DIR="$HOME/${BIN_DIR#\~/}" ;;
esac
if [[ -z $BIN_DIR ]]; then
  printf 'install.sh: --bin-dir cannot be empty\n' >&2
  exit 2
fi
if [[ $BIN_DIR != /* ]]; then
  BIN_DIR="$PWD/$BIN_DIR"
fi

DATA_HOME=${XDG_DATA_HOME:-"$HOME/.local/share"}
case "$DATA_HOME" in
/*) ;;
*) DATA_HOME="$HOME/.local/share" ;;
esac
APPLICATIONS_DIR="$DATA_HOME/applications"
ICONS_DIR="$DATA_HOME/icons/hicolor"
DESKTOP_FILE="$APPLICATIONS_DIR/omarock.desktop"
ICON_SIZES=(128x128 256x256 512x512)
STATE_HOME=${XDG_STATE_HOME:-"$HOME/.local/state"}

refresh_caches() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPLICATIONS_DIR" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache "$ICONS_DIR" >/dev/null 2>&1 || true
  fi
  if command -v kbuildsycoca6 >/dev/null 2>&1; then
    kbuildsycoca6 --noincremental >/dev/null 2>&1 || true
  elif command -v kbuildsycoca5 >/dev/null 2>&1; then
    kbuildsycoca5 --noincremental >/dev/null 2>&1 || true
  fi
}

if ((UNINSTALL)); then
  removed_any=0

  for name in omarock omarockd; do
    target="$BIN_DIR/$name"
    if [[ -e $target || -L $target ]]; then
      rm -f -- "$target"
      printf 'Removed %s\n' "$target"
      removed_any=1
    fi
  done

  if [[ -f $DESKTOP_FILE ]]; then
    rm -f -- "$DESKTOP_FILE"
    printf 'Removed %s\n' "$DESKTOP_FILE"
    removed_any=1
  fi
  for size in "${ICON_SIZES[@]}"; do
    icon="$ICONS_DIR/$size/apps/omarock.png"
    if [[ -f $icon ]]; then
      rm -f -- "$icon"
      printf 'Removed %s\n' "$icon"
      removed_any=1
    fi
  done
  if ((removed_any)); then
    refresh_caches
  fi

  printf '\n'
  if ((removed_any)); then
    printf 'OmaRock binaries and app launcher files are removed.\n'
  else
    printf 'Nothing to remove.\n'
  fi
  printf 'Your listening state is untouched in %s/omarock.\n' "$STATE_HOME"
  exit 0
fi

if ! command -v mpv >/dev/null 2>&1; then
  printf 'Warning: mpv was not found on PATH; OmaRock needs mpv to play streams.\n' >&2
  print_package_hints >&2
  printf '\n'
fi

download() {
  local url=$1 dest=$2
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$url" -o "$dest"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$dest" "$url"
  else
    printf 'install.sh: need curl or wget to download the prebuilt binaries.\n' >&2
    return 1
  fi
}

# Install the prebuilt static binaries from the latest GitHub release.
install_prebuilt() {
  local arch tarball url tmpdir version
  case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  *)
    printf 'install.sh: no prebuilt binaries for %s yet.\n' "$(uname -m)" >&2
    return 1
    ;;
  esac
  tarball="omarock-${arch}-linux.tar.gz"
  url="${BASE_URL}/${tarball}"

  DOWNLOAD_DIR=$(mktemp -d "${TMPDIR:-/tmp}/omarock-install-XXXXXX") || return 1
  tmpdir=$DOWNLOAD_DIR

  printf 'Downloading OmaRock (%s)...\n' "$tarball"
  download "$url" "$tmpdir/$tarball" || return 1
  tar -xzf "$tmpdir/$tarball" -C "$tmpdir" || return 1
  for bin in omarock omarockd; do
    if [[ ! -x "$tmpdir/$bin" ]]; then
      printf 'install.sh: %s is missing from the downloaded archive.\n' "$bin" >&2
      return 1
    fi
  done
  # Run the downloaded binary once so a broken download or an incompatible
  # build never replaces a working installation.
  version=$("$tmpdir/omarock" --version 2>/dev/null) || {
    printf 'install.sh: the downloaded binary does not run on this machine.\n' >&2
    return 1
  }
  printf '%s\n' "$version"

  mkdir -p "$BIN_DIR"
  install -m 755 "$tmpdir/omarock" "$BIN_DIR/omarock"
  install -m 755 "$tmpdir/omarockd" "$BIN_DIR/omarockd"
  DOWNLOAD_DIR=""
}

# Build from source (inside a repository checkout).
install_from_build() {
  local target_dir
  if ! command -v cargo >/dev/null 2>&1; then
    printf 'install.sh: cargo is required to build OmaRock from source.\n' >&2
    printf 'Install Rust 1.85+ from https://rustup.rs, then re-run ./install.sh --build\n' >&2
    return 1
  fi
  if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1 && ! command -v clang >/dev/null 2>&1; then
    printf 'Note: no C linker found; building Rust usually needs gcc or clang.\n' >&2
    printf '  Debian/Ubuntu/Pop!_OS: sudo apt install build-essential\n' >&2
    printf '  Fedora:                sudo dnf install gcc\n' >&2
    printf '  Arch/Omarchy:          sudo pacman -S base-devel\n' >&2
    printf '  openSUSE:              sudo zypper install gcc\n' >&2
  fi
  printf 'Building OmaRock from source (release)...\n'
  (cd "$SCRIPT_DIR" && cargo build --release --locked) || return 1
  target_dir=${CARGO_TARGET_DIR:-target}
  [[ $target_dir = /* ]] || target_dir="$SCRIPT_DIR/$target_dir"
  for bin in omarock omarockd; do
    if [[ ! -x "$target_dir/release/$bin" ]]; then
      printf 'install.sh: missing build output %s\n' "$target_dir/release/$bin" >&2
      return 1
    fi
  done
  mkdir -p "$BIN_DIR"
  install -m 755 "$target_dir/release/omarock" "$BIN_DIR/omarock"
  install -m 755 "$target_dir/release/omarockd" "$BIN_DIR/omarockd"
}

# Reuse binaries already built in target/release (no download, no rebuild).
install_from_local() {
  local target_dir
  target_dir=${CARGO_TARGET_DIR:-target}
  [[ $target_dir = /* ]] || target_dir="$SCRIPT_DIR/$target_dir"
  for bin in omarock omarockd; do
    if [[ ! -x "$target_dir/release/$bin" ]]; then
      printf 'install.sh: %s not found; build first (./install.sh --build) or drop --no-build\n' "$target_dir/release/$bin" >&2
      return 1
    fi
  done
  mkdir -p "$BIN_DIR"
  install -m 755 "$target_dir/release/omarock" "$BIN_DIR/omarock"
  install -m 755 "$target_dir/release/omarockd" "$BIN_DIR/omarockd"
}

if [[ $SOURCE == build ]]; then
  install_from_build || exit 1
elif [[ $SOURCE == local ]]; then
  install_from_local || exit 1
elif install_prebuilt; then
  :
elif [[ $SOURCE == auto ]] && ((IN_CHECKOUT)) && command -v cargo >/dev/null 2>&1; then
  printf 'Could not use the prebuilt binaries; building from source instead.\n' >&2
  install_from_build || exit 1
else
  printf '\n' >&2
  print_build_hints >&2
  exit 1
fi

if [[ $DESKTOP_MODE == auto ]]; then
  if ((ASSUME_YES)) || [[ ! -t 0 ]]; then
    DESKTOP_MODE=no
    if ((!ASSUME_YES)); then
      printf '\nNon-interactive install: installing for terminal use only.\n'
      printf 'Re-run with --with-desktop to add the app launcher icon.\n'
    fi
  else
    printf '\nHow would you like to use OmaRock?\n'
    printf '  1) Terminal only — type `omarock` in any terminal\n'
    printf '  2) Terminal + app launcher icon — also open it from your app menu\n'
    while true; do
      printf 'Choose [1/2] (default 1): '
      IFS= read -r choice || choice=""
      case "${choice:-1}" in
      1 | cli | terminal)
        DESKTOP_MODE=no
        break
        ;;
      2 | desktop | app | icon)
        DESKTOP_MODE=yes
        break
        ;;
      *) printf 'Please enter 1 or 2.\n' ;;
      esac
    done
  fi
fi

OMAROCK_BIN="$BIN_DIR/omarock"
if [[ $DESKTOP_MODE == yes ]]; then
  "$OMAROCK_BIN" install-desktop
else
  printf '\nOmaRock is installed for terminal use:\n'
  printf '  %s\n' "$OMAROCK_BIN"
  if [[ -f $DESKTOP_FILE ]]; then
    printf 'An existing app launcher entry was left in place; remove it with:\n'
    printf '  %s remove-desktop\n' "$OMAROCK_BIN"
  fi
fi

printf '\nInstalled binaries:\n'
printf '  %s/omarock\n' "$BIN_DIR"
printf '  %s/omarockd\n' "$BIN_DIR"
printf '\nStart it by typing `omarock` in any terminal.\n'

case ":${PATH:-}:" in
*":$BIN_DIR:"*) ;;
*)
  printf '\nNote: %s is not on your PATH. Add it to your shell profile, e.g.:\n' "$BIN_DIR"
  printf '  export PATH="%s:$PATH"\n' "$BIN_DIR"
  ;;
esac
