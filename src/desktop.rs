use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const APP_NAME: &str = "OmaRock";
pub const DESKTOP_FILE_NAME: &str = "omarock.desktop";
pub const ICON_NAME: &str = "omarock";

struct IconAsset {
    size_dir: &'static str,
    bytes: &'static [u8],
}

const ICONS: &[IconAsset] = &[
    IconAsset {
        size_dir: "128x128",
        bytes: include_bytes!("../assets/icons/omarock-128.png"),
    },
    IconAsset {
        size_dir: "256x256",
        bytes: include_bytes!("../assets/icons/omarock-256.png"),
    },
    IconAsset {
        size_dir: "512x512",
        bytes: include_bytes!("../assets/icons/omarock-512.png"),
    },
];

/// User-level XDG locations for the desktop launcher entry and its icons.
#[derive(Clone, Debug)]
pub struct DesktopPaths {
    pub applications_dir: PathBuf,
    pub icons_dir: PathBuf,
    pub desktop_file: PathBuf,
}

impl DesktopPaths {
    pub fn from_env() -> Self {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let data_home = env::var_os("XDG_DATA_HOME");
        Self::from_data_home(resolve_data_home(&home, data_home.as_deref()))
    }

    pub fn from_data_home(data_home: PathBuf) -> Self {
        let applications_dir = data_home.join("applications");
        let icons_dir = data_home.join("icons").join("hicolor");
        let desktop_file = applications_dir.join(DESKTOP_FILE_NAME);
        Self {
            applications_dir,
            icons_dir,
            desktop_file,
        }
    }

    pub fn icon_path(&self, size_dir: &str) -> PathBuf {
        self.icons_dir
            .join(size_dir)
            .join("apps")
            .join(format!("{ICON_NAME}.png"))
    }
}

fn resolve_data_home(home: &Path, xdg_data_home: Option<&OsStr>) -> PathBuf {
    match xdg_data_home.map(PathBuf::from) {
        Some(path) if path.is_absolute() => path,
        _ => home.join(".local").join("share"),
    }
}

/// Build the freedesktop desktop entry for OmaRock.
///
/// `Terminal=true` is the same approach cliamp uses. Standard freedesktop
/// launchers open it in the user's default terminal; on Omarchy the app
/// library also routes it through its TUI launcher and claims the window.
pub fn desktop_entry(exec: &Path) -> String {
    let exec = exec_argument(&exec.to_string_lossy());
    format!(
        "[Desktop Entry]
Version=1.0
Type=Application
Name={APP_NAME}
GenericName=Radio Player
Comment=Keyboard-first rock, metal, alternative and progressive radio
Exec={exec}
Icon={ICON_NAME}
Terminal=true
Categories=Audio;Music;Player;AudioVideo;ConsoleOnly;
Keywords=radio;music;rock;metal;alternative;progressive;stream;terminal;tui;
StartupNotify=false
"
    )
}

/// Escape a desktop-entry string value (backslash, newline, tab and CR).
fn desktop_string_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

/// Quote one Exec argument according to the Desktop Entry specification and
/// escape the result as a desktop-entry string value.
fn exec_argument(arg: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`',
    ];

    let expanded = arg.replace('%', "%%");
    if !expanded.contains(RESERVED) {
        return desktop_string_escape(&expanded);
    }

    let mut quoted = String::with_capacity(expanded.len() + 2);
    quoted.push('"');
    for ch in expanded.chars() {
        if matches!(ch, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    desktop_string_escape(&quoted)
}

#[derive(Debug)]
pub struct InstallReport {
    pub desktop_file: PathBuf,
    pub icons: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct RemoveReport {
    pub removed: Vec<PathBuf>,
}

pub fn install(exec: &Path, paths: &DesktopPaths) -> Result<InstallReport, String> {
    fs::create_dir_all(&paths.applications_dir).map_err(|err| {
        format!(
            "could not create {}: {err}",
            paths.applications_dir.display()
        )
    })?;
    fs::write(&paths.desktop_file, desktop_entry(exec))
        .map_err(|err| format!("could not write {}: {err}", paths.desktop_file.display()))?;

    let mut icons = Vec::with_capacity(ICONS.len());
    for icon in ICONS {
        let path = paths.icon_path(icon.size_dir);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
        }
        fs::write(&path, icon.bytes)
            .map_err(|err| format!("could not write {}: {err}", path.display()))?;
        icons.push(path);
    }

    refresh_caches(paths);
    Ok(InstallReport {
        desktop_file: paths.desktop_file.clone(),
        icons,
    })
}

pub fn remove(paths: &DesktopPaths) -> Result<RemoveReport, String> {
    let mut candidates = Vec::with_capacity(ICONS.len() + 1);
    candidates.push(paths.desktop_file.clone());
    for icon in ICONS {
        candidates.push(paths.icon_path(icon.size_dir));
    }

    let mut removed = Vec::new();
    for path in candidates {
        match fs::remove_file(&path) {
            Ok(()) => removed.push(path),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("could not remove {}: {err}", path.display())),
        }
    }

    if !removed.is_empty() {
        refresh_caches(paths);
    }
    Ok(RemoveReport { removed })
}

fn refresh_caches(paths: &DesktopPaths) {
    let _ = run_quiet(
        "update-desktop-database",
        &[paths.applications_dir.as_os_str()],
    );
    let _ = run_quiet("gtk-update-icon-cache", &[paths.icons_dir.as_os_str()]);
    let noincremental = OsStr::new("--noincremental");
    if run_quiet("kbuildsycoca6", &[noincremental]) != Some(true) {
        run_quiet("kbuildsycoca5", &[noincremental]);
    }
}

fn run_quiet(program: &str, args: &[&OsStr]) -> Option<bool> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .map(|status| status.success())
}

pub fn install_current() -> Result<(), String> {
    let exec = env::current_exe()
        .map_err(|err| format!("could not locate the omarock executable: {err}"))?;
    let paths = DesktopPaths::from_env();
    let report = install(&exec, &paths)?;

    println!("Installed OmaRock app launcher (opens `omarock` in a terminal):");
    println!("  {}", report.desktop_file.display());
    for icon in &report.icons {
        println!("  {}", icon.display());
    }
    println!();
    println!("Find OmaRock in your app launcher (e.g. Super + Space on Omarchy).");
    println!("Remove the launcher at any time with `omarock remove-desktop`.");
    Ok(())
}

pub fn remove_current() -> Result<(), String> {
    let paths = DesktopPaths::from_env();
    let report = remove(&paths)?;

    if report.removed.is_empty() {
        println!("No OmaRock app launcher was installed.");
    } else {
        println!("Removed OmaRock app launcher:");
        for path in &report.removed {
            println!("  {}", path.display());
        }
        println!();
        println!("`omarock` still works in any terminal.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn entry_has_the_fields_launchers_need() {
        let entry = desktop_entry(Path::new("/home/tester/.local/bin/omarock"));
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("Type=Application\n"));
        assert!(entry.contains("Name=OmaRock\n"));
        assert!(entry.contains("Exec=/home/tester/.local/bin/omarock\n"));
        assert!(entry.contains("Icon=omarock\n"));
        assert!(entry.contains("Terminal=true\n"));
        assert!(entry.contains("Categories=Audio;Music;Player;AudioVideo;ConsoleOnly;\n"));
    }

    #[test]
    fn exec_argument_quotes_and_escapes_paths() {
        assert_eq!(
            exec_argument("/home/tester/.local/bin/omarock"),
            "/home/tester/.local/bin/omarock"
        );
        assert_eq!(
            exec_argument("/home/tester/My Apps/omarock"),
            "\"/home/tester/My Apps/omarock\""
        );
        assert_eq!(exec_argument("/tmp/100%/omarock"), "/tmp/100%%/omarock");
        assert_eq!(
            exec_argument("/tmp/a$b/omarock"),
            "\"/tmp/a\\\\$b/omarock\""
        );
    }

    #[test]
    fn relative_xdg_data_home_falls_back_to_home() {
        let home = Path::new("/home/tester");
        assert_eq!(
            resolve_data_home(home, Some(OsStr::new("relative/share"))),
            PathBuf::from("/home/tester/.local/share")
        );
        assert_eq!(
            resolve_data_home(home, Some(OsStr::new("/var/data"))),
            PathBuf::from("/var/data")
        );
        assert_eq!(
            resolve_data_home(home, None),
            PathBuf::from("/home/tester/.local/share")
        );
    }

    #[test]
    fn install_and_remove_manage_launcher_and_icons() {
        let tmp = TempDir::new().unwrap();
        let paths = DesktopPaths::from_data_home(tmp.path().join("share"));
        let exec = Path::new("/tmp/My Radio/omarock");

        let installed = install(exec, &paths).unwrap();
        let entry = fs::read_to_string(&installed.desktop_file).unwrap();
        assert!(entry.contains("Exec=\"/tmp/My Radio/omarock\"\n"));
        assert_eq!(installed.icons.len(), ICONS.len());

        for icon in ICONS {
            let path = paths.icon_path(icon.size_dir);
            let bytes = fs::read(&path).unwrap();
            assert_eq!(bytes, icon.bytes);
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        }

        let removed = remove(&paths).unwrap();
        assert_eq!(removed.removed.len(), ICONS.len() + 1);
        assert!(!paths.desktop_file.exists());
        for icon in ICONS {
            assert!(!paths.icon_path(icon.size_dir).exists());
        }

        let again = remove(&paths).unwrap();
        assert!(again.removed.is_empty());
    }
}
