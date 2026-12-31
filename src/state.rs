use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::genres::{default_enabled, reclassify_station, validate_enabled};
use crate::model::{Station, is_stream_url};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_RECENT: usize = 30;
pub const MAX_IMPORT_BYTES: u64 = 2 * 1024 * 1024;

/// Data saved locally between runs. Missing fields fall back to defaults;
/// `enabled_genres` is an Option so an explicit empty selection is preserved.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedState {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub enabled_genres: Option<Vec<String>>,
    #[serde(default = "default_volume")]
    pub volume: u8,
    #[serde(default)]
    pub favorites: Vec<Station>,
    #[serde(default)]
    pub recent: Vec<Station>,
    #[serde(default)]
    pub last_station: Option<Station>,
}

fn default_schema() -> u32 {
    SCHEMA_VERSION
}

fn default_volume() -> u8 {
    75
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            enabled_genres: Some(default_enabled()),
            volume: default_volume(),
            favorites: Vec::new(),
            recent: Vec::new(),
            last_station: None,
        }
    }
}

impl PersistedState {
    /// Load state from disk. A missing file is a fresh install; an unreadable
    /// or malformed file is an error so we never overwrite the user's data.
    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read(path) {
            Ok(bytes) => {
                let mut state: Self = serde_json::from_slice(&bytes)
                    .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
                state.normalize();
                Ok(state)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(format!("Could not open {}: {err}", path.display())),
        }
    }

    pub fn normalize(&mut self) {
        self.schema_version = SCHEMA_VERSION;
        self.volume = self.volume.min(100);
        self.enabled_genres = Some(match self.enabled_genres.take() {
            Some(ids) => validate_enabled(ids),
            None => default_enabled(),
        });
        self.favorites = clean_stations(std::mem::take(&mut self.favorites), None);
        self.recent = clean_stations(std::mem::take(&mut self.recent), Some(MAX_RECENT));
        self.last_station = self.last_station.take().and_then(clean_station);
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &json).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|e| format!("Could not replace {}: {e}", path.display()))?;
        Ok(())
    }
}

pub fn clean_station(mut station: Station) -> Option<Station> {
    if station.sanitize() {
        reclassify_station(&mut station);
        Some(station)
    } else {
        None
    }
}

fn clean_stations(stations: Vec<Station>, limit: Option<usize>) -> Vec<Station> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for station in stations {
        if let Some(station) = clean_station(station)
            && seen.insert(station.id.clone())
        {
            out.push(station);
            if limit.is_some_and(|max| out.len() >= max) {
                break;
            }
        }
    }
    out
}

/// Export format for favourites. The full station snapshot is included so the
/// receiving machine does not need the directory entry to still exist.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FavoritesExport {
    pub schema_version: u32,
    pub exported_by: String,
    pub favorites: Vec<Station>,
}

pub fn export_favorites(path: &Path, favorites: &[Station]) -> Result<usize, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let cleaned = clean_stations(favorites.to_vec(), None);
    let export = FavoritesExport {
        schema_version: SCHEMA_VERSION,
        exported_by: "OmaRock".to_string(),
        favorites: cleaned.clone(),
    };
    let json = serde_json::to_vec_pretty(&export).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &json).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("Could not replace {}: {e}", path.display()))?;
    Ok(cleaned.len())
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ImportShape {
    Wrapped(FavoritesExport),
    Bare(Vec<Station>),
}

/// Read favourites from an exported file. Accepts both OmaRock's wrapper and a
/// bare array of station objects, rejects oversized files, and ignores invalid
/// entries instead of trusting them. Returns the valid stations in file order.
pub fn read_favorites_import(path: &Path) -> Result<Vec<Station>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(format!(
            "{} is too large to be a favourites file (limit {} KiB)",
            path.display(),
            MAX_IMPORT_BYTES / 1024
        ));
    }
    let bytes = fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let shape: ImportShape = serde_json::from_slice(&bytes).map_err(|e| {
        format!(
            "{} is not a valid OmaRock favourites file: {e}",
            path.display()
        )
    })?;
    let raw = match shape {
        ImportShape::Wrapped(w) => w.favorites,
        ImportShape::Bare(list) => list,
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for station in raw {
        if let Some(station) = clean_station(station)
            && seen.insert(station.id.clone())
        {
            out.push(station);
        }
    }
    if out.is_empty() {
        return Err(format!("No valid stations found in {}", path.display()));
    }
    Ok(out)
}

/// Merge imported favourites into the current list, preserving existing order.
/// Returns the number of newly added stations.
pub fn merge_favorites(existing: &mut Vec<Station>, imported: Vec<Station>) -> usize {
    let mut known: HashSet<String> = existing.iter().map(|s| s.id.clone()).collect();
    let mut added = 0;
    for station in imported {
        if is_stream_url(&station.url) && known.insert(station.id.clone()) {
            existing.push(station);
            added += 1;
        }
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::genres::reclassify_station;
    use tempfile::tempdir;

    fn station(id: &str, name: &str, tags: &str) -> Station {
        let mut s = Station {
            id: id.into(),
            name: name.into(),
            url: format!("https://example.com/{id}.mp3"),
            tags: tags.into(),
            ..Default::default()
        };
        s.sanitize();
        reclassify_station(&mut s);
        s
    }

    #[test]
    fn fresh_state_has_default_genres_and_volume() {
        let state = PersistedState::default();
        assert_eq!(state.enabled_genres.as_ref().unwrap().len(), 4);
        assert_eq!(state.volume, 75);
    }

    #[test]
    fn missing_file_is_fresh_state_but_bad_file_is_an_error() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("state.json");
        assert!(PersistedState::load(&missing).is_ok());

        fs::write(&missing, b"{not json").unwrap();
        assert!(PersistedState::load(&missing).is_err());
    }

    #[test]
    fn state_roundtrips_and_preserves_empty_genre_selection() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("nested").join("state.json");
        let state = PersistedState {
            enabled_genres: Some(Vec::new()),
            volume: 42,
            favorites: vec![station("a", "A", "rock")],
            recent: vec![station("b", "B", "metal")],
            last_station: Some(station("c", "C", "classic rock")),
            ..Default::default()
        };
        state.save(&path).unwrap();
        let loaded = PersistedState::load(&path).unwrap();
        assert_eq!(loaded.enabled_genres, Some(Vec::new()));
        assert_eq!(loaded.volume, 42);
        assert_eq!(loaded.favorites.len(), 1);
        assert_eq!(
            loaded.last_station.unwrap().genres,
            vec!["rock", "classic-rock"]
        );
    }

    #[test]
    fn normalize_drops_invalid_stations_and_duplicates() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("state.json");
        let valid = serde_json::to_string(&station("ok", "Okay", "rock")).unwrap();
        let json = format!(
            r#"{{"enabled_genres":["rock","nope","rock"],"volume":255,"favorites":[{valid},{{"id":"bad","name":"Bad","url":"file:///etc/passwd"}},{valid}]}}"#
        );
        fs::write(&path, json).unwrap();
        let state = PersistedState::load(&path).unwrap();
        assert_eq!(state.volume, 100);
        assert_eq!(state.enabled_genres, Some(vec!["rock".into()]));
        assert_eq!(state.favorites.len(), 1);
    }

    #[test]
    fn export_and_import_roundtrip_merges_without_duplicates() {
        let dir = tempdir().unwrap();
        let export = dir.path().join("favourites.json");
        let favorites = vec![station("a", "A", "rock"), station("b", "B", "metal")];
        assert_eq!(export_favorites(&export, &favorites).unwrap(), 2);
        let imported = read_favorites_import(&export).unwrap();
        assert_eq!(imported.len(), 2);

        let mut existing = vec![station("a", "A", "rock")];
        assert_eq!(merge_favorites(&mut existing, imported), 1);
        assert_eq!(existing.len(), 2);
        assert_eq!(existing[1].id, "b");
    }

    #[test]
    fn import_accepts_bare_array_and_skips_invalid_entries() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("bare.json");
        let valid = serde_json::to_string(&station("ok", "Okay", "metal")).unwrap();
        fs::write(
            &path,
            format!(r#"[{{"id":"bad","name":"Bad","url":"ftp://x"}}, {valid}]"#),
        )
        .unwrap();
        let imported = read_favorites_import(&path).unwrap();
        assert_eq!(imported.len(), 1);
    }

    #[test]
    fn import_rejects_garbage_and_oversized_files() {
        let dir = tempdir().unwrap();
        let bad = dir.path().join("bad.json");
        fs::write(&bad, b"hello").unwrap();
        assert!(read_favorites_import(&bad).is_err());

        let empty = dir.path().join("empty.json");
        fs::write(&empty, b"[]").unwrap();
        assert!(read_favorites_import(&empty).is_err());

        let huge = dir.path().join("huge.json");
        fs::write(&huge, vec![b' '; (MAX_IMPORT_BYTES + 1) as usize]).unwrap();
        assert!(read_favorites_import(&huge).is_err());
    }
}
