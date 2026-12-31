#!/usr/bin/env bash
# Build, install, update, or remove OmaRock for the current user.
set -euo pipefail

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
BIN_DIR=${OMAROCK_BIN_DIR:-"$HOME/.local/bin"}
DESKTOP_MODE=auto # auto | yes | no
BUILD=1
UNINSTALL=0
ASSUME_YES=0

usage() {
  cat <<'EOF'
Install OmaRock into your user account.

Usage: ./install.sh [options]

Options:
  --with-desktop     Also add the OmaRock icon to the app launcher
  --cli-only         Install for terminal use only (no app launcher icon)
  --bin-dir DIR      Install the binaries into DIR (default: ~/.local/bin)
  --no-build         Use the existing release binaries in target/release
  --uninstall        Remove OmaRock binaries, app launcher entry and icons
  -y, --yes          Do not ask; use --with-desktop/--cli-only (default: CLI only)
  -h, --help         Show this help

Works on any Linux distribution. Without --with-desktop or --cli-only, an
interactive install asks whether you want terminal-only use or an OmaRock icon
in the app launcher too (Omarchy, GNOME, KDE, XFCE, ...). State in
~/.local/state/omarock is always kept by --uninstall.
EOF
}

print_package_hints() {
  printf 'Install hints:\n'
  printf '  Debian/Ubuntu: sudo apt install mpv build-essential\n'
  printf '  Fedora:        sudo dnf install mpv gcc\n'
  printf '  Arch/Omarchy:  sudo pacman -S mpv base-devel\n'
  printf '  openSUSE:      sudo zypper install mpv gcc\n'
  printf 'Rust 1.85+ (only needed to build): https://rustup.rs or your package manager.\n'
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
  --no-build)
    BUILD=0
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

if ((BUILD)); then
  if ! command -v cargo >/dev/null 2>&1; then
    printf 'install.sh: cargo is required to build OmaRock from source.\n' >&2
    print_package_hints >&2
    exit 1
  fi
  if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1 && ! command -v clang >/dev/null 2>&1; then
    printf 'Note: no C linker found; building Rust usually needs gcc or clang.\n' >&2
    print_package_hints >&2
  fi
fi

if ! command -v mpv >/dev/null 2>&1; then
  printf 'Warning: mpv was not found on PATH; OmaRock needs mpv to play streams.\n' >&2
  print_package_hints >&2
fi

if ((BUILD)); then
  printf 'Building OmaRock (release)...\n'
  (cd "$SCRIPT_DIR" && cargo build --release --locked)
fi

TARGET_DIR=${CARGO_TARGET_DIR:-"$SCRIPT_DIR/target"}
if [[ $TARGET_DIR != /* ]]; then
  TARGET_DIR="$SCRIPT_DIR/$TARGET_DIR"
fi
OMAROCK_SRC="$TARGET_DIR/release/omarock"
OMAROCKD_SRC="$TARGET_DIR/release/omarockd"
for src in "$OMAROCK_SRC" "$OMAROCKD_SRC"; do
  if [[ ! -x $src ]]; then
    printf 'install.sh: missing release binary %s (build without --no-build)\n' "$src" >&2
    exit 1
  fi
done

mkdir -p "$BIN_DIR"
install -m 755 "$OMAROCK_SRC" "$BIN_DIR/omarock"
install -m 755 "$OMAROCKD_SRC" "$BIN_DIR/omarockd"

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

case ":${PATH:-}:" in
*":$BIN_DIR:"*) ;;
*)
  printf '\nNote: %s is not on your PATH. Add it to your shell profile, e.g.:\n' "$BIN_DIR"
  printf '  export PATH="%s:$PATH"\n' "$BIN_DIR"
  ;;
esac
