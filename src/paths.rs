use std::env;
use std::path::PathBuf;

/// Locations OmaRock uses. Environment overrides keep tests away from real
/// user data and make the core easy to run in an isolated session.
#[derive(Clone, Debug)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub state_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub theme_file: PathBuf,
    pub state_file: PathBuf,
    pub log_file: PathBuf,
}

impl Paths {
    pub fn from_env() -> Self {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let config_root = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let state_root = env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local").join("state"));
        let runtime_root = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                env::temp_dir().join(format!("omarock-{}", env::var("USER").unwrap_or_default()))
            });

        let config_dir = config_root.join("omarock");
        let state_dir = state_root.join("omarock");
        let runtime_dir = runtime_root.join("omarock");
        let theme_file = env::var_os("OMAROCK_THEME_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                state_root
                    .join("omarchy")
                    .join("current")
                    .join("theme")
                    .join("colors.toml")
            });

        Self {
            state_file: state_dir.join("state.json"),
            log_file: state_dir.join("daemon.log"),
            config_dir,
            state_dir,
            runtime_dir,
            theme_file,
        }
    }

    pub fn ensure_runtime_dir(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.runtime_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(&self.runtime_dir, std::fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }

    pub fn ensure_state_dir(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.state_dir)
    }
}

/// Expand a leading `~` in paths typed by the user.
pub fn expand_tilde(input: &str, home: Option<PathBuf>) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" {
        return home.unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Some(home) = home
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_leading_tilde_only() {
        let home = PathBuf::from("/home/tester");
        assert_eq!(
            expand_tilde("~/music.json", Some(home.clone())),
            PathBuf::from("/home/tester/music.json")
        );
        assert_eq!(expand_tilde("~", Some(home.clone())), home);
        assert_eq!(
            expand_tilde("/tmp/file.json", Some(home)),
            PathBuf::from("/tmp/file.json")
        );
        assert_eq!(
            expand_tilde("/tmp/~/file.json", Some(PathBuf::from("/home/x"))),
            PathBuf::from("/tmp/~/file.json")
        );
    }
}
