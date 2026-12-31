use std::collections::HashSet;

use crate::genres::{classify_tags, normalize_tag};
use crate::model::Station;

/// The hand-picked seed list is compiled into the binary so it is available
/// offline and cannot drift from the crawl of the day.
const CURATED_JSON: &str = include_str!("../assets/curated.json");

pub fn curated_stations() -> Vec<Station> {
    parse_curated(CURATED_JSON)
}

pub fn parse_curated(json: &str) -> Vec<Station> {
    let raw: Vec<Station> = serde_json::from_str(json).unwrap_or_default();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for mut station in raw {
        if !station.sanitize() {
            continue;
        }
        station.curated = true;
        station.genres = classify_tags(&station.tags);
        // A seed station with no canonical genre cannot be discovered through
        // the genre menus, so don't ship it.
        if station.genres.is_empty() {
            continue;
        }
        if seen.insert(station.id.clone()) {
            out.push(station);
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// True if any of the station's raw tags match a genre alias. Used by the
/// curation script when choosing seeds.
pub fn has_known_genre(tags: &str) -> bool {
    !classify_tags(tags).is_empty()
}

/// Loose search used by the curation script to avoid obviously unrelated
/// stations and to find likely rock stations.
pub fn tag_contains(tags: &str, needle: &str) -> bool {
    let needle = normalize_tag(needle);
    tags.split(',').map(normalize_tag).any(|t| t == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_asset_parses_and_every_entry_has_a_genre() {
        let stations = curated_stations();
        assert!(
            stations.len() >= 30,
            "curated seed list is too small ({}); run scripts/build_curated.py",
            stations.len()
        );
        assert!(
            stations.len() <= 45,
            "curated seed list should stay focused"
        );
        let mut seen_urls = HashSet::new();
        for station in &stations {
            assert!(station.curated);
            assert!(!station.genres.is_empty(), "{} has no genre", station.name);
            assert!(
                station.url.starts_with("http"),
                "{} has a bad URL",
                station.name
            );
            assert!(
                seen_urls.insert(station.url.clone()),
                "duplicate URL {}",
                station.url
            );
        }
        for group in ["rock", "metal", "alternative", "progressive"] {
            assert!(
                stations.iter().any(|s| s.genres.iter().any(|g| g == group)),
                "curated list has no {group} station"
            );
        }
    }

    #[test]
    fn parser_drops_unknown_genres_and_duplicates() {
        let json = r#"[
            {"id":"a","name":"A","url":"https://example.com/a","tags":"rock"},
            {"id":"a","name":"A again","url":"https://example.com/a2","tags":"rock"},
            {"id":"b","name":"B","url":"https://example.com/b","tags":"polka"}
        ]"#;
        let stations = parse_curated(json);
        assert_eq!(stations.len(), 1);
        assert_eq!(stations[0].name, "A");
    }
}
