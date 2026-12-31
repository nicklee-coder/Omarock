use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::genres::{GENRES, genre_by_id};
use crate::model::{CountryOption, FetchRequest, Snapshot, Station};

pub const STATUS_TTL: Duration = Duration::from_secs(6);
pub const SEARCH_DEBOUNCE_MS: u64 = 260;
pub const MAX_SEARCH_CHARS: usize = 80;
pub const DEFAULT_EXPORT_PATH: &str = "~/omarock-favorites.json";

/// Preset sleep timer durations. `None` is Off.
pub const SLEEP_OPTIONS: &[(Option<u32>, &str)] = &[
    (None, "Off"),
    (Some(15), "15 minutes"),
    (Some(30), "30 minutes"),
    (Some(45), "45 minutes"),
    (Some(60), "1 hour"),
    (Some(90), "1 hour 30 minutes"),
    (Some(120), "2 hours"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Favorites,
    Recent,
    All,
    Genre(String),
}

impl View {
    pub fn title(&self) -> String {
        match self {
            View::Favorites => "Favourites".to_string(),
            View::Recent => "Recently played".to_string(),
            View::All => "All enabled genres".to_string(),
            View::Genre(id) => genre_by_id(id)
                .map(|g| g.name.to_string())
                .unwrap_or_else(|| id.clone()),
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, View::Favorites | View::Recent)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarEntry {
    Favorites,
    Recent,
    All,
    Genre(String),
    ManageGenres,
    Countries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Stations,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    Import,
    Export,
}

#[derive(Clone, Debug)]
pub enum Modal {
    Help,
    Genres {
        index: usize,
    },
    Countries {
        index: usize,
        loading: bool,
        error: Option<String>,
        filter: String,
    },
    Sleep {
        index: usize,
    },
    PathInput {
        kind: PathKind,
        input: String,
    },
    Message {
        title: String,
        body: String,
    },
}

/// Effects requested by a key press. The TUI executes them asynchronously
/// against the core; keeping them as data makes key handling testable.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Fetch {
        seq: u64,
        request: FetchRequest,
        delay_ms: u64,
    },
    PlayStation(Station),
    Play,
    Pause,
    PlayPause,
    Stop,
    SetVolume(u8),
    ToggleFavorite(Station),
    SetGenreEnabled {
        id: String,
        enabled: bool,
    },
    SetSleepTimer(Option<u32>),
    ImportFile(String),
    ExportFile(String),
    LoadCountries,
    Quit,
}

#[derive(Clone, Debug)]
pub struct StatusMessage {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    pub snapshot: Snapshot,
    pub view: View,
    pub focus: Focus,
    pub sidebar_index: usize,
    pub stations: Vec<Station>,
    pub selected: usize,
    pub offset: usize,
    /// Number of station rows visible; set by the renderer before scrolling.
    pub visible_rows: usize,
    pub search_query: String,
    pub search_editing: bool,
    pub country: Option<CountryOption>,
    pub countries: Vec<CountryOption>,
    pub modal: Option<Modal>,
    pub status: Option<StatusMessage>,
    pub loading: bool,
    pub fetch_error: Option<String>,
    pub fetch_seq: u64,
    pub spinner: usize,
    enabled_seen: Vec<String>,
}

impl App {
    pub fn new(snapshot: Snapshot) -> Self {
        let enabled_seen = snapshot.enabled_genres.clone();
        let mut app = Self {
            snapshot,
            view: View::All,
            focus: Focus::Stations,
            sidebar_index: 0,
            stations: Vec::new(),
            selected: 0,
            offset: 0,
            visible_rows: 10,
            search_query: String::new(),
            search_editing: false,
            country: None,
            countries: Vec::new(),
            modal: None,
            status: None,
            loading: false,
            fetch_error: None,
            fetch_seq: 0,
            spinner: 0,
            enabled_seen,
        };
        app.sidebar_index = app.sidebar_index_for(&View::All);
        app
    }

    // ── Sidebar ──────────────────────────────────────────────────────────

    pub fn sidebar_entries(&self) -> Vec<SidebarEntry> {
        let mut entries = vec![
            SidebarEntry::Favorites,
            SidebarEntry::Recent,
            SidebarEntry::All,
        ];
        for def in GENRES {
            if self.snapshot.enabled_genres.iter().any(|g| g == def.id) {
                entries.push(SidebarEntry::Genre(def.id.to_string()));
            }
        }
        entries.push(SidebarEntry::ManageGenres);
        entries.push(SidebarEntry::Countries);
        entries
    }

    fn sidebar_index_for(&self, view: &View) -> usize {
        let entries = self.sidebar_entries();
        entries
            .iter()
            .position(|entry| match (entry, view) {
                (SidebarEntry::Favorites, View::Favorites) => true,
                (SidebarEntry::Recent, View::Recent) => true,
                (SidebarEntry::All, View::All) => true,
                (SidebarEntry::Genre(a), View::Genre(b)) => a == b,
                _ => false,
            })
            .unwrap_or(2)
    }

    fn clamp_sidebar(&mut self) {
        let len = self.sidebar_entries().len();
        self.sidebar_index = self.sidebar_index.min(len.saturating_sub(1));
    }

    pub fn is_sidebar_view_active(&self, entry: &SidebarEntry) -> bool {
        match (entry, &self.view) {
            (SidebarEntry::Favorites, View::Favorites) => true,
            (SidebarEntry::Recent, View::Recent) => true,
            (SidebarEntry::All, View::All) => true,
            (SidebarEntry::Genre(a), View::Genre(b)) => a == b,
            _ => false,
        }
    }

    fn activate_sidebar(&mut self) -> Vec<Effect> {
        let entries = self.sidebar_entries();
        let Some(entry) = entries.get(self.sidebar_index).cloned() else {
            return Vec::new();
        };
        match entry {
            SidebarEntry::Favorites => {
                self.focus = Focus::Stations;
                self.switch_view(View::Favorites)
            }
            SidebarEntry::Recent => {
                self.focus = Focus::Stations;
                self.switch_view(View::Recent)
            }
            SidebarEntry::All => {
                self.focus = Focus::Stations;
                self.switch_view(View::All)
            }
            SidebarEntry::Genre(id) => {
                self.focus = Focus::Stations;
                self.switch_view(View::Genre(id))
            }
            SidebarEntry::ManageGenres => self.open_genres_modal(),
            SidebarEntry::Countries => self.open_countries_modal(),
        }
    }

    fn switch_view(&mut self, view: View) -> Vec<Effect> {
        self.view = view;
        self.sidebar_index = self.sidebar_index_for(&self.view);
        // Drop the previous view's list so the loading state shows instead of
        // stale results under a new title.
        self.stations.clear();
        self.fetch_error = None;
        self.selected = 0;
        self.offset = 0;
        self.refresh(0)
    }

    // ── Data / snapshots ─────────────────────────────────────────────────

    pub fn selected_station(&self) -> Option<&Station> {
        self.stations.get(self.selected)
    }

    pub fn is_selected_favorite(&self) -> bool {
        self.selected_station()
            .is_some_and(|s| self.snapshot.is_favorite(&s.id))
    }

    fn clamp_selection(&mut self) {
        if self.stations.is_empty() {
            self.selected = 0;
            self.offset = 0;
            return;
        }
        self.selected = self.selected.min(self.stations.len() - 1);
        self.offset = self.offset.min(self.selected);
        if self.visible_rows > 0 {
            if self.selected >= self.offset + self.visible_rows {
                self.offset = self.selected + 1 - self.visible_rows;
            }
            self.offset = self
                .offset
                .min(self.stations.len().saturating_sub(self.visible_rows));
        }
    }

    pub fn ensure_selection_visible(&mut self) {
        self.clamp_selection();
    }

    fn move_selection(&mut self, delta: i64) {
        if self.stations.is_empty() {
            return;
        }
        let max = self.stations.len() as i64 - 1;
        self.selected = (self.selected as i64 + delta).clamp(0, max) as usize;
        self.ensure_selection_visible();
    }

    fn sync_local_view(&mut self) {
        if !self.view.is_local() {
            return;
        }
        let source = match self.view {
            View::Favorites => &self.snapshot.favorites,
            View::Recent => &self.snapshot.recent,
            _ => return,
        };
        let query = self.search_query.trim().to_lowercase();
        let country_code = self.country.as_ref().map(|c| c.code.as_str());
        self.stations = source
            .iter()
            .filter(|station| {
                let matches_query =
                    query.is_empty() || station.name.to_lowercase().contains(&query);
                let matches_country =
                    country_code.is_none_or(|code| station.countrycode.as_deref() == Some(code));
                matches_query && matches_country
            })
            .cloned()
            .collect();
        self.loading = false;
        self.fetch_error = None;
        self.clamp_selection();
    }

    /// Start (or schedule) a directory request for the current view. Local
    /// views (favourites and history) are filtered in memory instead.
    pub fn refresh(&mut self, delay_ms: u64) -> Vec<Effect> {
        if self.view.is_local() {
            self.sync_local_view();
            return Vec::new();
        }
        if self.snapshot.enabled_genres.is_empty() {
            self.fetch_seq += 1;
            self.stations.clear();
            self.selected = 0;
            self.offset = 0;
            self.loading = false;
            self.fetch_error = None;
            return Vec::new();
        }
        self.fetch_seq += 1;
        self.loading = true;
        self.fetch_error = None;
        let request = FetchRequest {
            query: self.search_query.trim().to_string(),
            genre: match &self.view {
                View::Genre(id) => Some(id.clone()),
                _ => None,
            },
            country_code: self.country.as_ref().map(|c| c.code.clone()),
        };
        vec![Effect::Fetch {
            seq: self.fetch_seq,
            request,
            delay_ms,
        }]
    }

    pub fn apply_fetch(&mut self, seq: u64, result: Result<Vec<Station>, String>) {
        if seq != self.fetch_seq {
            return;
        }
        self.loading = false;
        match result {
            Ok(stations) => {
                let previous_id = self.selected_station().map(|s| s.id.clone());
                self.stations = stations;
                self.fetch_error = None;
                self.selected = previous_id
                    .and_then(|id| self.stations.iter().position(|s| s.id == id))
                    .unwrap_or(0);
                self.offset = 0;
                self.ensure_selection_visible();
            }
            Err(err) => {
                self.stations.clear();
                self.selected = 0;
                self.offset = 0;
                self.fetch_error = Some(err);
            }
        }
    }

    pub fn apply_snapshot(&mut self, snapshot: Snapshot) -> Vec<Effect> {
        let enabled_changed = snapshot.enabled_genres != self.enabled_seen;
        self.enabled_seen = snapshot.enabled_genres.clone();
        self.snapshot = snapshot;

        if let View::Genre(id) = &self.view
            && !self.snapshot.enabled_genres.iter().any(|g| g == id)
        {
            self.view = View::All;
            self.sidebar_index = self.sidebar_index_for(&View::All);
            self.selected = 0;
            self.offset = 0;
        }
        self.clamp_sidebar();

        if self.view.is_local() {
            self.sync_local_view();
            return Vec::new();
        }
        if enabled_changed {
            self.stations.clear();
            self.fetch_error = None;
            self.selected = 0;
            self.offset = 0;
            return self.refresh(0);
        }
        Vec::new()
    }

    pub fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = Some(StatusMessage {
            text: text.into(),
            error,
            at: Instant::now(),
        });
    }

    pub fn show_error(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.set_status(message.clone(), true);
        self.modal = Some(Modal::Message {
            title: "Something went wrong".to_string(),
            body: message,
        });
    }

    pub fn on_tick(&mut self) {
        self.spinner = self.spinner.wrapping_add(1);
        if let Some(status) = &self.status
            && status.at.elapsed() >= STATUS_TTL
        {
            self.status = None;
        }
    }

    // ── Modals ───────────────────────────────────────────────────────────

    fn open_genres_modal(&mut self) -> Vec<Effect> {
        let index = match &self.view {
            View::Genre(id) => GENRES.iter().position(|g| g.id == id).unwrap_or(0),
            _ => 0,
        };
        self.modal = Some(Modal::Genres { index });
        Vec::new()
    }

    fn open_countries_modal(&mut self) -> Vec<Effect> {
        if self.countries.is_empty() {
            self.modal = Some(Modal::Countries {
                index: 0,
                loading: true,
                error: None,
                filter: String::new(),
            });
            vec![Effect::LoadCountries]
        } else {
            let index = self.current_country_row();
            self.modal = Some(Modal::Countries {
                index,
                loading: false,
                error: None,
                filter: String::new(),
            });
            Vec::new()
        }
    }

    fn current_country_row(&self) -> usize {
        let code = self.country.as_ref().map(|c| c.code.as_str());
        match code {
            None => 0,
            Some(code) => self
                .country_rows("")
                .iter()
                .position(|row| row.as_ref().is_some_and(|c| c.code == code))
                .unwrap_or(0),
        }
    }

    /// Country picker rows: the first row is "All countries", followed by
    /// countries matching the typed filter (case-insensitive name or code).
    pub fn country_rows(&self, filter: &str) -> Vec<Option<CountryOption>> {
        let needle = filter.trim().to_lowercase();
        let mut rows: Vec<Option<CountryOption>> = vec![None];
        for country in &self.countries {
            let matches = needle.is_empty()
                || country.name.to_lowercase().contains(&needle)
                || country.code.to_lowercase().contains(&needle);
            if matches {
                rows.push(Some(country.clone()));
            }
        }
        rows
    }

    pub fn apply_countries(&mut self, result: Result<Vec<CountryOption>, String>) {
        match result {
            Ok(countries) => {
                self.countries = countries;
                let rows_len = self.country_rows("").len();
                let selected_row = self.current_country_row().min(rows_len.saturating_sub(1));
                if let Some(Modal::Countries {
                    index,
                    loading,
                    error,
                    ..
                }) = &mut self.modal
                {
                    *index = selected_row;
                    *loading = false;
                    *error = None;
                }
            }
            Err(err) => {
                if let Some(Modal::Countries { loading, error, .. }) = &mut self.modal {
                    *loading = false;
                    *error = Some(err);
                } else {
                    self.show_error(err);
                }
            }
        }
    }

    fn close_modal(&mut self) {
        self.modal = None;
    }

    // ── Key handling ─────────────────────────────────────────────────────

    pub fn handle_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
            return vec![Effect::Quit];
        }
        if self.modal.is_some() {
            return self.handle_modal_key(key);
        }
        if self.search_editing {
            return self.handle_search_key(key);
        }
        self.handle_normal_key(key)
    }

    fn handle_modal_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let Some(modal) = self.modal.clone() else {
            return Vec::new();
        };
        match modal {
            Modal::Help => {
                if matches!(
                    key.code,
                    KeyCode::Esc
                        | KeyCode::Char('?')
                        | KeyCode::Char('q')
                        | KeyCode::Enter
                        | KeyCode::Char(' ')
                ) {
                    self.close_modal();
                }
                Vec::new()
            }
            Modal::Genres { index } => match key.code {
                KeyCode::Esc | KeyCode::Char('g') => {
                    self.close_modal();
                    Vec::new()
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.set_genre_index((index + 1).min(GENRES.len() - 1));
                    Vec::new()
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.set_genre_index(index.saturating_sub(1));
                    Vec::new()
                }
                KeyCode::PageDown => {
                    self.set_genre_index((index + 10).min(GENRES.len() - 1));
                    Vec::new()
                }
                KeyCode::PageUp => {
                    self.set_genre_index(index.saturating_sub(10));
                    Vec::new()
                }
                KeyCode::Home => {
                    self.set_genre_index(0);
                    Vec::new()
                }
                KeyCode::End => {
                    self.set_genre_index(GENRES.len() - 1);
                    Vec::new()
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let def = &GENRES[index.min(GENRES.len() - 1)];
                    let enabled = self.snapshot.enabled_genres.iter().any(|g| g == def.id);
                    vec![Effect::SetGenreEnabled {
                        id: def.id.to_string(),
                        enabled: !enabled,
                    }]
                }
                _ => Vec::new(),
            },
            Modal::Countries {
                index,
                loading,
                error,
                filter,
            } => {
                let row_count = self.country_rows(&filter).len();
                match key.code {
                    KeyCode::Esc => {
                        self.close_modal();
                        Vec::new()
                    }
                    KeyCode::Down => {
                        self.set_country_index((index + 1).min(row_count.saturating_sub(1)));
                        Vec::new()
                    }
                    KeyCode::Up => {
                        self.set_country_index(index.saturating_sub(1));
                        Vec::new()
                    }
                    KeyCode::PageDown => {
                        self.set_country_index((index + 10).min(row_count.saturating_sub(1)));
                        Vec::new()
                    }
                    KeyCode::PageUp => {
                        self.set_country_index(index.saturating_sub(10));
                        Vec::new()
                    }
                    KeyCode::Home => {
                        self.set_country_index(0);
                        Vec::new()
                    }
                    KeyCode::End => {
                        self.set_country_index(row_count.saturating_sub(1));
                        Vec::new()
                    }
                    KeyCode::Enter => {
                        if loading {
                            return Vec::new();
                        }
                        let rows = self.country_rows(&filter);
                        let Some(choice) = rows.get(index.min(rows.len().saturating_sub(1))) else {
                            return Vec::new();
                        };
                        self.country = choice.clone();
                        let label = match &self.country {
                            Some(c) => format!("Country filter: {}", c.name),
                            None => "Country filter cleared".to_string(),
                        };
                        self.close_modal();
                        self.set_status(label, false);
                        if self.view.is_local() {
                            self.sync_local_view();
                            Vec::new()
                        } else {
                            self.stations.clear();
                            self.fetch_error = None;
                            self.selected = 0;
                            self.offset = 0;
                            self.refresh(0)
                        }
                    }
                    KeyCode::Backspace => {
                        let mut new_filter = filter.clone();
                        new_filter.pop();
                        self.set_country_filter(new_filter);
                        Vec::new()
                    }
                    KeyCode::Char(c) if !ctrl && !c.is_control() => {
                        let mut new_filter = filter.clone();
                        if new_filter.chars().count() < 40 {
                            new_filter.push(c);
                        }
                        self.set_country_filter(new_filter);
                        Vec::new()
                    }
                    KeyCode::Char('r') if error.is_some() => vec![Effect::LoadCountries],
                    _ => Vec::new(),
                }
            }
            Modal::Sleep { index } => match key.code {
                KeyCode::Esc | KeyCode::Char('s') => {
                    self.close_modal();
                    Vec::new()
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.set_sleep_index((index + 1).min(SLEEP_OPTIONS.len() - 1));
                    Vec::new()
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.set_sleep_index(index.saturating_sub(1));
                    Vec::new()
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let (minutes, _) = SLEEP_OPTIONS[index.min(SLEEP_OPTIONS.len() - 1)];
                    self.close_modal();
                    vec![Effect::SetSleepTimer(minutes)]
                }
                _ => Vec::new(),
            },
            Modal::PathInput { kind, input } => match key.code {
                KeyCode::Esc => {
                    self.close_modal();
                    Vec::new()
                }
                KeyCode::Enter => {
                    let path = input.trim().to_string();
                    if path.is_empty() {
                        self.set_status("Enter a file path first", true);
                        return Vec::new();
                    }
                    self.close_modal();
                    match kind {
                        PathKind::Import => vec![Effect::ImportFile(path)],
                        PathKind::Export => vec![Effect::ExportFile(path)],
                    }
                }
                KeyCode::Backspace => {
                    let mut next = input;
                    next.pop();
                    self.set_path_input(kind, next);
                    Vec::new()
                }
                KeyCode::Char('u') if ctrl => {
                    self.set_path_input(kind, String::new());
                    Vec::new()
                }
                KeyCode::Char(c) if !ctrl && !c.is_control() => {
                    let mut next = input;
                    if next.chars().count() < 512 {
                        next.push(c);
                    }
                    self.set_path_input(kind, next);
                    Vec::new()
                }
                _ => Vec::new(),
            },
            Modal::Message { .. } => {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Char('q')
                ) {
                    self.close_modal();
                }
                Vec::new()
            }
        }
    }

    fn set_genre_index(&mut self, index: usize) {
        if let Some(Modal::Genres { index: current }) = &mut self.modal {
            *current = index;
        }
    }

    fn set_sleep_index(&mut self, index: usize) {
        if let Some(Modal::Sleep { index: current }) = &mut self.modal {
            *current = index;
        }
    }

    fn set_country_index(&mut self, index: usize) {
        if let Some(Modal::Countries { index: current, .. }) = &mut self.modal {
            *current = index;
        }
    }

    fn set_country_filter(&mut self, new_filter: String) {
        if let Some(Modal::Countries { filter, index, .. }) = &mut self.modal {
            *filter = new_filter;
            *index = 0;
        }
    }

    fn set_path_input(&mut self, kind: PathKind, new_input: String) {
        if let Some(Modal::PathInput { input, .. }) = &mut self.modal {
            *input = new_input;
        } else {
            self.modal = Some(Modal::PathInput {
                kind,
                input: new_input,
            });
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                self.search_editing = false;
                if self.search_query.is_empty() {
                    Vec::new()
                } else {
                    self.search_query.clear();
                    self.stations.clear();
                    self.fetch_error = None;
                    self.selected = 0;
                    self.offset = 0;
                    self.refresh(0)
                }
            }
            KeyCode::Enter => {
                self.search_editing = false;
                self.focus = Focus::Stations;
                self.refresh(0)
            }
            // Fuzzy-finder feel: arrows move the selection while typing,
            // so results can be scrolled without leaving the input line.
            KeyCode::Down => {
                self.move_selection(1);
                Vec::new()
            }
            KeyCode::Up => {
                self.move_selection(-1);
                Vec::new()
            }
            KeyCode::Backspace => {
                if self.search_query.pop().is_some() {
                    self.on_search_changed()
                } else {
                    Vec::new()
                }
            }
            KeyCode::Char('u') if ctrl => {
                self.search_query.clear();
                self.on_search_changed()
            }
            KeyCode::Char(c) if !ctrl && !c.is_control() => {
                if self.search_query.chars().count() < MAX_SEARCH_CHARS {
                    self.search_query.push(c);
                }
                self.on_search_changed()
            }
            _ => Vec::new(),
        }
    }

    fn on_search_changed(&mut self) -> Vec<Effect> {
        self.selected = 0;
        self.offset = 0;
        self.refresh(SEARCH_DEBOUNCE_MS)
    }

    fn handle_normal_key(&mut self, key: KeyEvent) -> Vec<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('q') if !ctrl && !alt => vec![Effect::Quit],
            KeyCode::Char('Q') if !ctrl && !alt => vec![Effect::Quit],
            KeyCode::Char('?') => {
                self.modal = Some(Modal::Help);
                Vec::new()
            }
            KeyCode::Char('g') => self.open_genres_modal(),
            KeyCode::Char('c') => self.open_countries_modal(),
            KeyCode::Char('s') => {
                let index = self
                    .snapshot
                    .sleep_remaining_secs
                    .filter(|s| *s > 0)
                    .and_then(|secs| {
                        SLEEP_OPTIONS
                            .iter()
                            .position(|(m, _)| m.is_some_and(|m| u64::from(m) * 60 == secs))
                    })
                    .unwrap_or(0);
                self.modal = Some(Modal::Sleep { index });
                Vec::new()
            }
            KeyCode::Char('i') => {
                self.modal = Some(Modal::PathInput {
                    kind: PathKind::Import,
                    input: DEFAULT_EXPORT_PATH.to_string(),
                });
                Vec::new()
            }
            KeyCode::Char('e') => {
                self.modal = Some(Modal::PathInput {
                    kind: PathKind::Export,
                    input: DEFAULT_EXPORT_PATH.to_string(),
                });
                Vec::new()
            }
            KeyCode::Char('/') => {
                self.search_editing = true;
                self.focus = Focus::Stations;
                Vec::new()
            }
            KeyCode::Char('r') => {
                self.set_status("Refreshing stations…", false);
                self.refresh(0)
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                let volume = (u16::from(self.snapshot.volume) + 5).min(100) as u8;
                vec![Effect::SetVolume(volume)]
            }
            KeyCode::Char('-') | KeyCode::Char('_') => {
                let volume = self.snapshot.volume.saturating_sub(5);
                vec![Effect::SetVolume(volume)]
            }
            KeyCode::Char(' ') => vec![Effect::PlayPause],
            KeyCode::Char('f') => match self.selected_station().cloned() {
                Some(station) => vec![Effect::ToggleFavorite(station)],
                None => Vec::new(),
            },
            KeyCode::Enter => match self.focus {
                Focus::Sidebar => self.activate_sidebar(),
                Focus::Stations => match self.selected_station().cloned() {
                    Some(station) => {
                        // Feedback right away: the core confirms via a snapshot
                        // moments later, but streams can take a moment to load.
                        self.set_status(format!("Tuning to {}…", station.name), false);
                        vec![Effect::PlayStation(station)]
                    }
                    None => Vec::new(),
                },
            },
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Stations => Focus::Sidebar,
                    Focus::Sidebar => Focus::Stations,
                };
                Vec::new()
            }
            KeyCode::Left => {
                self.focus = Focus::Sidebar;
                self.sidebar_index = self.sidebar_index_for(&self.view);
                Vec::new()
            }
            KeyCode::Right => {
                self.focus = Focus::Stations;
                Vec::new()
            }
            KeyCode::Down | KeyCode::Char('j') => {
                match self.focus {
                    Focus::Sidebar => {
                        let len = self.sidebar_entries().len();
                        self.sidebar_index = (self.sidebar_index + 1).min(len - 1);
                    }
                    Focus::Stations => self.move_selection(1),
                }
                Vec::new()
            }
            KeyCode::Up | KeyCode::Char('k') => {
                match self.focus {
                    Focus::Sidebar => self.sidebar_index = self.sidebar_index.saturating_sub(1),
                    Focus::Stations => self.move_selection(-1),
                }
                Vec::new()
            }
            KeyCode::PageDown => {
                if self.focus == Focus::Stations {
                    self.move_selection(10);
                }
                Vec::new()
            }
            KeyCode::PageUp => {
                if self.focus == Focus::Stations {
                    self.move_selection(-10);
                }
                Vec::new()
            }
            KeyCode::Home => {
                if self.focus == Focus::Stations {
                    self.selected = 0;
                    self.ensure_selection_visible();
                } else {
                    self.sidebar_index = 0;
                }
                Vec::new()
            }
            KeyCode::End => {
                if self.focus == Focus::Stations {
                    self.selected = self.stations.len().saturating_sub(1);
                    self.ensure_selection_visible();
                } else {
                    self.sidebar_index = self.sidebar_entries().len().saturating_sub(1);
                }
                Vec::new()
            }
            KeyCode::Esc => {
                if self.search_query.is_empty() {
                    self.focus = Focus::Stations;
                    Vec::new()
                } else {
                    self.search_query.clear();
                    self.stations.clear();
                    self.fetch_error = None;
                    self.selected = 0;
                    self.offset = 0;
                    self.refresh(0)
                }
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PlaybackState;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn station(id: &str, name: &str, country: &str, tags: &str) -> Station {
        Station {
            id: id.into(),
            name: name.into(),
            url: format!("https://example.com/{id}.mp3"),
            country: Some(country.into()),
            countrycode: Some(
                match country {
                    "Sweden" => "SE",
                    "Germany" => "DE",
                    "France" => "FR",
                    other => other,
                }
                .to_string(),
            ),
            tags: tags.into(),
            ..Default::default()
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            enabled_genres: vec!["rock".into(), "metal".into()],
            volume: 70,
            favorites: vec![
                station("f1", "Favourite Rock", "Germany", "rock"),
                station("f2", "Favourite Metal", "Sweden", "metal"),
            ],
            recent: vec![station("r1", "Recent Rock", "France", "rock")],
            ..Default::default()
        }
    }

    fn fetch_effects(effects: &[Effect]) -> Vec<(u64, FetchRequest, u64)> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Fetch {
                    seq,
                    request,
                    delay_ms,
                } => Some((*seq, request.clone(), *delay_ms)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn sidebar_lists_only_enabled_genres_and_actions() {
        let app = App::new(snapshot());
        let entries = app.sidebar_entries();
        assert_eq!(entries[0], SidebarEntry::Favorites);
        assert_eq!(entries[1], SidebarEntry::Recent);
        assert_eq!(entries[2], SidebarEntry::All);
        assert_eq!(entries[3], SidebarEntry::Genre("rock".into()));
        assert_eq!(entries[4], SidebarEntry::Genre("metal".into()));
        assert_eq!(entries.last(), Some(&SidebarEntry::Countries));
        assert!(
            !entries
                .iter()
                .any(|e| matches!(e, SidebarEntry::Genre(id) if id == "jazz"))
        );
    }

    #[test]
    fn switching_views_requests_matching_fetch() {
        let mut app = App::new(snapshot());
        let effects = app.handle_key(key(KeyCode::Left));
        assert!(effects.is_empty());
        assert_eq!(app.focus, Focus::Sidebar);
        // Favourites is local and needs no directory request.
        app.handle_key(key(KeyCode::Home));
        let effects = app.handle_key(key(KeyCode::Enter));
        assert!(fetch_effects(&effects).is_empty());
        assert_eq!(app.view, View::Favorites);
        assert_eq!(app.stations.len(), 2);

        // Move to All (index 2).
        app.handle_key(key(KeyCode::Left));
        app.handle_key(key(KeyCode::Home));
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Down));
        let effects = app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.view, View::All);
        let fetches = fetch_effects(&effects);
        assert_eq!(fetches.len(), 1);
        assert_eq!(fetches[0].1.genre, None);
        assert_eq!(fetches[0].2, 0);
        assert!(app.loading);

        // A specific genre view sends the genre id.
        app.sidebar_index = app.sidebar_index_for(&View::Genre("rock".into()));
        app.focus = Focus::Sidebar;
        let effects = app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.view, View::Genre("rock".into()));
        assert_eq!(fetch_effects(&effects)[0].1.genre.as_deref(), Some("rock"));
    }

    #[test]
    fn search_is_debounced_and_stale_results_are_ignored() {
        let mut app = App::new(snapshot());
        app.handle_key(key(KeyCode::Char('/')));
        assert!(app.search_editing);
        let e1 = app.handle_key(key(KeyCode::Char('r')));
        let e2 = app.handle_key(key(KeyCode::Char('o')));
        let f1 = fetch_effects(&e1);
        let f2 = fetch_effects(&e2);
        assert_eq!(f1[0].2, SEARCH_DEBOUNCE_MS);
        assert_eq!(f2[0].1.query, "ro");
        assert!(f2[0].0 > f1[0].0);

        let stale_seq = f1[0].0;
        let live_seq = f2[0].0;
        app.apply_fetch(
            stale_seq,
            Ok(vec![station("stale", "Stale", "Germany", "rock")]),
        );
        assert!(app.stations.is_empty(), "stale result must be ignored");
        assert!(app.loading);
        app.apply_fetch(
            live_seq,
            Ok(vec![station("live", "Live", "Germany", "rock")]),
        );
        assert_eq!(app.stations.len(), 1);
        assert_eq!(app.stations[0].id, "live");
        assert!(!app.loading);

        // Enter commits and triggers an immediate fetch.
        let effects = app.handle_key(key(KeyCode::Enter));
        assert!(!app.search_editing);
        assert_eq!(fetch_effects(&effects)[0].2, 0);
        assert_eq!(fetch_effects(&effects)[0].1.query, "ro");

        // Esc clears the query.
        app.handle_key(key(KeyCode::Char('/')));
        let effects = app.handle_key(key(KeyCode::Esc));
        assert!(app.search_query.is_empty());
        assert_eq!(fetch_effects(&effects)[0].1.query, "");
    }

    #[test]
    fn local_views_filter_by_search_and_country() {
        let mut app = App::new(snapshot());
        app.country = Some(CountryOption {
            code: "SE".into(),
            name: "Sweden".into(),
            stationcount: 1,
        });
        app.view = View::Favorites;
        let effects = app.refresh(0);
        assert!(effects.is_empty());
        assert_eq!(app.stations.len(), 1);
        assert_eq!(app.stations[0].id, "f2");

        app.search_query = "nothing".into();
        app.refresh(0);
        assert!(app.stations.is_empty());
    }

    #[test]
    fn arrows_move_selection_while_typing_a_search() {
        let mut app = App::new(snapshot());
        app.stations = vec![
            station("a", "Alpha", "Germany", "rock"),
            station("b", "Beta", "Germany", "rock"),
            station("c", "Gamma", "Germany", "rock"),
        ];
        app.handle_key(key(KeyCode::Char('/')));
        assert!(app.search_editing);
        assert!(app.handle_key(key(KeyCode::Down)).is_empty());
        assert_eq!(app.selected, 1);
        assert!(app.search_editing, "arrow keys keep the input active");
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.selected, 2);
        app.handle_key(key(KeyCode::Up));
        assert_eq!(app.selected, 1);
        // Typing still works after moving around.
        app.handle_key(key(KeyCode::Char('x')));
        assert_eq!(app.search_query, "x");
    }

    #[test]
    fn transport_and_favorite_keys_emit_effects() {
        let mut app = App::new(snapshot());
        app.stations = vec![station("a", "Rock FM", "Germany", "rock")];
        assert_eq!(
            app.handle_key(key(KeyCode::Enter)),
            vec![Effect::PlayStation(app.stations[0].clone())]
        );
        assert_eq!(
            app.handle_key(key(KeyCode::Char(' '))),
            vec![Effect::PlayPause]
        );
        assert_eq!(
            app.handle_key(key(KeyCode::Char('f'))),
            vec![Effect::ToggleFavorite(app.stations[0].clone())]
        );
        assert_eq!(
            app.handle_key(key(KeyCode::Char('+'))),
            vec![Effect::SetVolume(75)]
        );
        assert_eq!(
            app.handle_key(key(KeyCode::Char('-'))),
            vec![Effect::SetVolume(65)]
        );
        assert_eq!(app.handle_key(key(KeyCode::Char('q'))), vec![Effect::Quit]);
        assert_eq!(app.handle_key(key(KeyCode::Char('Q'))), vec![Effect::Quit]);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(app.handle_key(ctrl_c), vec![Effect::Quit]);
    }

    #[test]
    fn navigation_moves_selection_and_scrolls() {
        let mut app = App::new(snapshot());
        app.stations = (0..20)
            .map(|i| station(&format!("s{i}"), &format!("Station {i}"), "Germany", "rock"))
            .collect();
        app.visible_rows = 5;
        app.ensure_selection_visible();
        for _ in 0..7 {
            app.handle_key(key(KeyCode::Char('j')));
        }
        assert_eq!(app.selected, 7);
        assert_eq!(app.offset, 3, "selection stays inside the visible window");
        app.handle_key(key(KeyCode::PageUp));
        assert_eq!(app.selected, 0);
        assert_eq!(app.offset, 0);
        app.handle_key(key(KeyCode::End));
        assert_eq!(app.selected, 19);
        assert_eq!(app.offset, 15);
        app.handle_key(key(KeyCode::Char('k')));
        assert_eq!(app.selected, 18);
    }

    #[test]
    fn genre_modal_toggles_and_closes() {
        let mut app = App::new(snapshot());
        let effects = app.handle_key(key(KeyCode::Char('g')));
        assert!(effects.is_empty());
        let Some(Modal::Genres { index }) = app.modal else {
            panic!("genre modal should open");
        };
        assert_eq!(index, 0);
        // Rock is enabled, so toggling turns it off.
        let effects = app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(
            effects,
            vec![Effect::SetGenreEnabled {
                id: "rock".into(),
                enabled: false
            }]
        );
        app.handle_key(key(KeyCode::Char('j')));
        assert!(matches!(app.modal, Some(Modal::Genres { index: 1 })));
        app.handle_key(key(KeyCode::Esc));
        assert!(app.modal.is_none());
    }

    #[test]
    fn disabling_the_current_genre_switches_to_all_and_refetches() {
        let mut app = App::new(snapshot());
        app.view = View::Genre("rock".into());
        let mut next = snapshot();
        next.enabled_genres = vec!["metal".into()];
        let effects = app.apply_snapshot(next);
        assert_eq!(app.view, View::All);
        let fetches = fetch_effects(&effects);
        assert_eq!(fetches.len(), 1);
        assert_eq!(fetches[0].1.genre, None);
    }

    #[test]
    fn empty_genre_selection_skips_network_and_shows_hint_state() {
        let mut app = App::new(snapshot());
        let mut next = snapshot();
        next.enabled_genres.clear();
        let effects = app.apply_snapshot(next);
        assert!(effects.is_empty());
        assert!(!app.loading);
        assert!(app.stations.is_empty());
    }

    #[test]
    fn sleep_modal_sets_and_clears_timer() {
        let mut app = App::new(snapshot());
        app.handle_key(key(KeyCode::Char('s')));
        assert!(matches!(app.modal, Some(Modal::Sleep { index: 0 })));
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Char('j')));
        let effects = app.handle_key(key(KeyCode::Enter));
        assert_eq!(effects, vec![Effect::SetSleepTimer(Some(30))]);
        assert!(app.modal.is_none());
    }

    #[test]
    fn path_modal_validates_input_and_emits_import_export() {
        let mut app = App::new(snapshot());
        app.handle_key(key(KeyCode::Char('i')));
        let Some(Modal::PathInput { kind, input }) = &app.modal else {
            panic!("path modal should open");
        };
        assert_eq!(*kind, PathKind::Import);
        assert_eq!(input, DEFAULT_EXPORT_PATH);
        let effects = app.handle_key(key(KeyCode::Enter));
        assert_eq!(
            effects,
            vec![Effect::ImportFile(DEFAULT_EXPORT_PATH.into())]
        );
        assert!(app.modal.is_none());

        app.handle_key(key(KeyCode::Char('e')));
        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        let effects = app.handle_key(key(KeyCode::Enter));
        assert!(effects.is_empty(), "empty path must not start an export");
        assert!(app.modal.is_some());
        app.handle_key(key(KeyCode::Esc));
        assert!(app.modal.is_none());
    }

    #[test]
    fn country_modal_loads_filters_and_selects_country() {
        let mut app = App::new(snapshot());
        let effects = app.handle_key(key(KeyCode::Char('c')));
        assert_eq!(effects, vec![Effect::LoadCountries]);
        assert!(matches!(
            app.modal,
            Some(Modal::Countries { loading: true, .. })
        ));

        app.apply_countries(Ok(vec![
            CountryOption {
                code: "DE".into(),
                name: "Germany".into(),
                stationcount: 10,
            },
            CountryOption {
                code: "SE".into(),
                name: "Sweden".into(),
                stationcount: 5,
            },
        ]));
        // Type a filter; "Sw" narrows to Sweden and resets the selection.
        app.handle_key(key(KeyCode::Char('S')));
        app.handle_key(key(KeyCode::Char('w')));
        let rows = app.country_rows("Sw");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].as_ref().unwrap().code, "SE");
        app.handle_key(key(KeyCode::Down));
        let effects = app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.country.as_ref().unwrap().code, "SE");
        assert!(app.modal.is_none());
        let fetches = fetch_effects(&effects);
        assert_eq!(fetches.len(), 1);
        assert_eq!(fetches[0].1.country_code.as_deref(), Some("SE"));

        // "All countries" clears the filter.
        app.handle_key(key(KeyCode::Char('c')));
        let effects = app.handle_key(key(KeyCode::Home));
        assert!(effects.is_empty());
        app.handle_key(key(KeyCode::Up));
        let effects = app.handle_key(key(KeyCode::Enter));
        assert!(app.country.is_none());
        assert_eq!(fetch_effects(&effects)[0].1.country_code, None);
    }

    #[test]
    fn help_and_error_modals_are_dismissible() {
        let mut app = App::new(snapshot());
        app.handle_key(key(KeyCode::Char('?')));
        assert!(matches!(app.modal, Some(Modal::Help)));
        app.handle_key(key(KeyCode::Esc));
        assert!(app.modal.is_none());

        app.show_error("boom");
        assert!(matches!(app.modal, Some(Modal::Message { .. })));
        assert!(app.status.as_ref().unwrap().error);
        // Errors take priority over normal keys until dismissed.
        assert!(app.handle_key(key(KeyCode::Char('q'))).is_empty());
        assert!(app.modal.is_none());
    }

    #[test]
    fn apply_snapshot_keeps_selection_and_resyncs_favorites() {
        let mut app = App::new(snapshot());
        app.view = View::Favorites;
        app.refresh(0);
        app.selected = 1;
        let mut next = snapshot();
        next.favorites.remove(1);
        let effects = app.apply_snapshot(next);
        assert!(effects.is_empty());
        assert_eq!(app.stations.len(), 1);
        assert_eq!(app.selected, 0);
        app.view = View::All;
        let mut next = snapshot();
        next.playback = PlaybackState::Playing;
        let effects = app.apply_snapshot(next);
        assert!(
            fetch_effects(&effects).is_empty(),
            "unchanged genres do not refetch"
        );
        assert_eq!(app.snapshot.playback, PlaybackState::Playing);
    }
}
