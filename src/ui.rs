use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Cell, Clear, Paragraph, Row, Table, Wrap};

use crate::app::{App, Focus, Modal, PathKind, SLEEP_OPTIONS, SidebarEntry, View};
use crate::art::{self, EmptyIcon, LogoVariant};
use crate::genres::{GENRES, genre_by_id, genre_name, is_group, show_indented};
use crate::model::{PlaybackState, Station, now_ms};
use crate::theme::Theme;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

fn spinner_char(frame: usize) -> &'static str {
    SPINNER[frame % SPINNER.len()]
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Shorten text to at most `width` terminal columns, adding an ellipsis when
/// something had to be cut. Keeps narrow layouts tidy instead of hard-clipping
/// names and metadata mid-word.
fn fit_text(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if display_width(text) <= width {
        return text.to_string();
    }
    if width == 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > width - 1 {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

/// Keep the end of a long input visible, the way a text field scrolls with
/// the cursor. Returns the visible text and its display width.
fn fit_tail(text: &str, width: usize) -> (String, usize) {
    if width == 0 {
        return (String::new(), 0);
    }
    let full = display_width(text);
    if full <= width {
        return (text.to_string(), full);
    }
    let mut taken: Vec<char> = Vec::new();
    let mut used = 0;
    for ch in text.chars().rev() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > width.saturating_sub(1) {
            break;
        }
        taken.push(ch);
        used += w;
    }
    taken.reverse();
    let mut out = String::from("…");
    out.extend(taken);
    let width = display_width(&out);
    (out, width)
}

/// One-line text fitted to `width` and padded so highlighted rows fill the
/// whole panel width.
fn padded_line(text: &str, width: usize, style: Style) -> Line<'static> {
    let fitted = fit_text(text, width);
    let used = display_width(&fitted);
    let mut spans = vec![Span::styled(fitted, style)];
    if used < width {
        spans.push(Span::styled(" ".repeat(width - used), style));
    }
    Line::from(spans)
}

pub fn draw(frame: &mut Frame, app: &mut App, theme: &Theme, spinner: usize) {
    let area = frame.area();
    let base = Style::default().bg(theme.background).fg(theme.foreground);
    frame.render_widget(Block::default().style(base), area);

    if area.width < 40 || area.height < 12 {
        let text = Paragraph::new("OmaRock needs a terminal of at least 40×12.\nPress q to quit.")
            .style(base)
            .wrap(Wrap { trim: true });
        frame.render_widget(text, area);
        return;
    }

    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(2),
        Constraint::Length(1),
    ])
    .split(area);

    draw_top_bar(frame, rows[0], app, theme, spinner);
    draw_search_bar(frame, rows[1], app, theme);
    draw_main(frame, rows[2], app, theme, spinner);
    draw_now_playing(frame, rows[3], app, theme, spinner);
    draw_hints(frame, rows[4], app, theme);
    draw_modal(frame, area, app, theme, spinner);
}

/// The opening splash uses the same lockup and sweep as the loading screen.
pub fn draw_splash(frame: &mut Frame, theme: &Theme, progress: f32) {
    let area = frame.area();
    let base = Style::default().bg(theme.background).fg(theme.foreground);
    frame.render_widget(Block::default().style(base), area);
    if area.width < 20 || area.height < 4 {
        return;
    }

    let variant = art::preferred_logo_variant(area);
    let mut used = art::logo_height(variant);
    let show_tagline = variant == LogoVariant::Full && area.height > used;
    if show_tagline {
        used += 1;
    }
    let top = area.y + area.height.saturating_sub(used) / 2;
    let painted = art::paint_logo(frame.buffer_mut(), area, top, theme, progress, variant);
    if show_tagline {
        art::paint_tagline(frame.buffer_mut(), area, top + painted, theme, progress);
    }

    if area.height >= 20 && area.width >= 20 {
        let hint_area = Rect {
            x: area.x,
            y: area.bottom().saturating_sub(1),
            width: area.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "press any key",
                Style::default().fg(theme.muted).bg(theme.background),
            )))
            .alignment(Alignment::Center)
            .style(base),
            hint_area,
        );
    }
}

fn draw_top_bar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, spinner: usize) {
    let base = Style::default().bg(theme.background).fg(theme.foreground);
    let split =
        Layout::horizontal([Constraint::Min(12), Constraint::Length(area.width / 2)]).split(area);

    let brand = " ▂▄▆ OmaRock ";
    let brand_width = display_width(brand);
    let mut left = vec![Span::styled(
        brand,
        Style::default()
            .bg(theme.accent)
            .fg(theme.on_accent())
            .add_modifier(Modifier::BOLD),
    )];
    let loading_verb = app.loading.then(|| {
        if app.search_query.trim().is_empty() {
            "checking"
        } else {
            "searching"
        }
    });
    let loading_width = loading_verb
        .map(|verb| 3 + 1 + display_width(verb) + 1)
        .unwrap_or(0);
    // Only show the view title if there is room for a meaningful slice of it
    // after leaving space for the loading verb.
    let title_space = (split[0].width as usize).saturating_sub(brand_width + 3 + loading_width);
    if title_space >= 4 {
        left.push(Span::styled(
            format!("  {} ", fit_text(&app.view.title(), title_space)),
            Style::default()
                .fg(theme.foreground)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(verb) = loading_verb {
        left.push(Span::styled(
            format!("{} {} ", art::loading_glyph(spinner), verb),
            Style::default()
                .fg(theme.yellow)
                .add_modifier(Modifier::BOLD),
        ));
    }
    let left_line = Line::from(left);
    frame.render_widget(Paragraph::new(left_line).style(base), split[0]);

    let right_width = split[1].width as usize;
    let sleep_text = app.snapshot.sleep_until_ms.map(|until| {
        let remaining = until.saturating_sub(now_ms()).div_ceil(1000);
        format!("Sleep {:02}:{:02} ", remaining / 60, remaining % 60)
    });
    let sleep_width = sleep_text
        .as_ref()
        .map(|text| display_width(text))
        .unwrap_or(0);

    let mut right: Vec<Span> = Vec::new();
    if let Some(country) = &app.country {
        let badge_max = right_width.saturating_sub(sleep_width);
        let code_suffix = format!(" ({}) ", country.code);
        let suffix_width = display_width(&code_suffix);
        let badge_style = Style::default()
            .bg(theme.selection)
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD);
        if badge_max >= suffix_width + 2 {
            let name_width = badge_max - suffix_width - 1;
            let label = format!(" {}{}", fit_text(&country.name, name_width), code_suffix);
            right.push(Span::styled(label, badge_style));
        } else if badge_max >= suffix_width + 1 {
            right.push(Span::styled(format!(" ({}) ", country.code), badge_style));
        }
    }
    if let Some(text) = sleep_text {
        right.push(Span::styled(
            text,
            Style::default()
                .fg(theme.orange)
                .add_modifier(Modifier::BOLD),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(right))
            .style(base)
            .alignment(Alignment::Right),
        split[1],
    );
}

fn draw_search_bar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let base = Style::default().bg(theme.background).fg(theme.foreground);
    let right_width = (area.width / 2).clamp(10, 48);
    let split =
        Layout::horizontal([Constraint::Min(10), Constraint::Length(right_width)]).split(area);
    let left_width = split[0].width as usize;

    let mut spans = vec![Span::styled(
        " / ",
        Style::default().bg(theme.accent).fg(theme.on_accent()),
    )];
    let mut cursor_x = None;
    let bold = Style::default()
        .fg(theme.foreground)
        .add_modifier(Modifier::BOLD);
    let muted = Style::default().fg(theme.muted);

    if app.search_editing {
        let edit_width = left_width.saturating_sub(3);
        let (visible, visible_width) = fit_tail(&app.search_query, edit_width);
        spans.push(Span::styled(visible, bold));
        let cursor = 3 + visible_width.min(edit_width);
        cursor_x = Some(split[0].x + cursor.min(left_width.saturating_sub(1)) as u16);
        if app.search_query.is_empty() {
            let placeholder = if left_width >= 44 {
                "Type a station name…"
            } else {
                "Station name…"
            };
            spans.push(Span::styled(
                fit_text(placeholder, left_width.saturating_sub(3)),
                muted,
            ));
        }
    } else if !app.search_query.is_empty() {
        let suffix = if app.loading {
            "   searching…".to_string()
        } else {
            format!("   {} shown", app.stations.len())
        };
        let query_width = display_width(&app.search_query);
        let suffix_width = display_width(&suffix);
        if 3 + query_width + suffix_width <= left_width {
            spans.push(Span::styled(app.search_query.clone(), bold));
            spans.push(Span::styled(suffix, muted));
        } else {
            let max_query = left_width.saturating_sub(3);
            spans.push(Span::styled(fit_text(&app.search_query, max_query), bold));
        }
    } else {
        let placeholder = if left_width >= 44 {
            "Search stations by name (press /)"
        } else {
            "Search stations (press /)"
        };
        let placeholder = fit_text(placeholder, left_width.saturating_sub(3));
        spans.push(Span::styled(placeholder.clone(), muted));
        let suffix = format!("   {} stations", app.stations.len());
        if !app.view.is_local()
            && !app.loading
            && app.fetch_error.is_none()
            && 3 + display_width(&placeholder) + display_width(&suffix) <= left_width
        {
            spans.push(Span::styled(suffix, muted));
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)).style(base), split[0]);
    if let Some(x) = cursor_x {
        frame.set_cursor_position((x, area.y));
    }

    if let Some(status) = &app.status {
        let style = if status.error {
            Style::default().fg(theme.red).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.green)
        };
        let text = fit_text(&status.text, right_width.saturating_sub(1).max(1) as usize);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(text, style)))
                .style(base)
                .alignment(Alignment::Right),
            split[1],
        );
    }
}

fn draw_main(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme, spinner: usize) {
    if app.loading && app.stations.is_empty() && app.fetch_error.is_none() {
        draw_loading(frame, area, app, theme, spinner);
        return;
    }
    let sidebar_width = if area.width >= 100 {
        26
    } else if area.width >= 80 {
        23
    } else {
        (area.width / 3).clamp(16, 22)
    };
    let cols =
        Layout::horizontal([Constraint::Length(sidebar_width), Constraint::Min(20)]).split(area);
    draw_sidebar(frame, cols[0], app, theme);
    draw_stations(frame, cols[1], app, theme, spinner);
}

fn loading_progress(spinner: usize) -> f32 {
    if art::reduced_motion() {
        return 1.0;
    }
    let cycle = spinner % 30;
    (cycle as f32 / 20.0).min(1.0)
}

fn draw_loading(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, spinner: usize) {
    let base = Style::default().bg(theme.background).fg(theme.foreground);
    frame.render_widget(Block::default().style(base), area);

    let progress = loading_progress(spinner);
    let variant = art::preferred_logo_variant(area);
    let caption = if app.search_query.trim().is_empty() {
        "Tuning the directory…"
    } else {
        "Searching stations…"
    };
    let suffix = " · only working streams are shown";
    let show_suffix = area.width as usize >= display_width(caption) + display_width(suffix);
    let caption_line = || {
        let mut spans = vec![Span::styled(
            caption,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )];
        if show_suffix {
            spans.push(Span::styled(suffix, Style::default().fg(theme.muted)));
        }
        Line::from(spans)
    };

    if variant == LogoVariant::Badge {
        let total = if area.height >= 3 { 2 } else { 1 };
        let top = area.y + area.height.saturating_sub(total) / 2;
        art::paint_logo(frame.buffer_mut(), area, top, theme, progress, variant);
        if area.height >= 3 {
            let line = caption_line();
            frame.render_widget(
                Paragraph::new(line)
                    .alignment(Alignment::Center)
                    .style(base)
                    .wrap(Wrap { trim: true }),
                Rect {
                    x: area.x,
                    y: top + 1,
                    width: area.width,
                    height: 1,
                },
            );
        }
        return;
    }

    let logo_height = art::logo_height(variant);
    let show_tagline = variant == LogoVariant::Full && area.height > logo_height + 1;
    let show_static = variant == LogoVariant::Full
        && show_tagline
        && area.height >= logo_height + 3
        && area.width as usize >= art::tuning_static_width() + 2;
    let show_caption = area.height > logo_height;
    let total =
        logo_height + u16::from(show_tagline) + u16::from(show_static) + u16::from(show_caption);
    let top = area.y + area.height.saturating_sub(total) / 2;
    let painted = art::paint_logo(frame.buffer_mut(), area, top, theme, progress, variant);
    let mut y = top + painted;

    if show_tagline {
        art::paint_tagline(frame.buffer_mut(), area, y, theme, progress);
        y += 1;
    }
    if show_static {
        let line = Line::from(art::tuning_static(
            theme,
            spinner,
            art::tuning_static_width(),
        ));
        frame.render_widget(
            Paragraph::new(line)
                .alignment(Alignment::Center)
                .style(base),
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            },
        );
        y += 1;
    }
    if show_caption {
        let line = caption_line();
        frame.render_widget(
            Paragraph::new(line)
                .alignment(Alignment::Center)
                .style(base)
                .wrap(Wrap { trim: true }),
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            },
        );
    }
}

fn draw_sidebar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.muted))
        .title(Span::styled(
            " Browse ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.background).fg(theme.foreground));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let entries = app.sidebar_entries();
    if entries.is_empty() || inner.height == 0 {
        return;
    }
    let height = inner.height as usize;
    let selected = app.sidebar_index.min(entries.len() - 1);
    let start = if selected >= height {
        selected + 1 - height
    } else {
        0
    };
    let end = (start + height).min(entries.len());

    let mut lines: Vec<Line> = Vec::new();
    for (index, entry) in entries.iter().enumerate().take(end).skip(start) {
        let is_highlighted = index == selected && app.focus == Focus::Sidebar;
        let is_active_view = app.is_sidebar_view_active(entry);
        let mut style = Style::default().fg(theme.foreground);
        if is_highlighted {
            style = Style::default()
                .bg(theme.accent)
                .fg(theme.on_accent())
                .add_modifier(Modifier::BOLD);
        } else if is_active_view {
            style = style.fg(theme.accent).add_modifier(Modifier::BOLD);
        }

        let marker = if is_active_view { "● " } else { "  " };
        let (text, muted, key_hint): (String, bool, Option<&'static str>) = match entry {
            SidebarEntry::Favorites => (
                format!("Favourites  {}", app.snapshot.favorites.len()),
                false,
                None,
            ),
            SidebarEntry::Recent => (
                format!("Recent  {}", app.snapshot.recent.len()),
                false,
                None,
            ),
            SidebarEntry::All => ("All enabled".to_string(), false, None),
            SidebarEntry::Genre(id) => {
                let indent = if show_indented(id, &app.snapshot.enabled_genres) {
                    "  "
                } else {
                    ""
                };
                (format!("{indent}{}", genre_name(id)), false, None)
            }
            SidebarEntry::ManageGenres => ("Manage genres…".to_string(), true, Some("g")),
            SidebarEntry::Countries => ("Countries…".to_string(), true, Some("c")),
        };
        let mut line_style = style;
        if muted && !is_highlighted {
            line_style = line_style.fg(theme.muted);
        }
        let row_width = inner.width as usize;
        let icon = match entry {
            SidebarEntry::Favorites => "★",
            SidebarEntry::Recent => "◷",
            SidebarEntry::All => "≡",
            SidebarEntry::Genre(_) => "♪",
            SidebarEntry::ManageGenres => "✎",
            SidebarEntry::Countries => "⊕",
        };
        let raw = format!("{marker}{icon} {text}");
        match key_hint {
            // Right-align the shortcut key so the hint reads like a menu.
            Some(hint) => {
                let lead = fit_text(&raw, row_width.saturating_sub(2));
                let used = display_width(&lead);
                let fill = row_width.saturating_sub(used + 1);
                let hint_style = if is_highlighted {
                    Style::default()
                        .fg(theme.on_accent())
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD)
                };
                lines.push(Line::from(vec![
                    Span::styled(lead, line_style),
                    Span::styled(" ".repeat(fill), line_style),
                    Span::styled(hint, hint_style),
                ]));
            }
            None => lines.push(padded_line(&raw, row_width, line_style)),
        }
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn genre_has_enabled_ancestor(id: &str, enabled: &[String]) -> bool {
    let mut current = genre_by_id(id);
    while let Some(def) = current {
        if enabled.iter().any(|e| e == def.id) {
            return true;
        }
        current = def.parent.and_then(genre_by_id);
    }
    false
}

/// Pick the most relevant genre label for a station row. A station can carry
/// many tags (KEXP lists jazz or afrobeats too), so prefer a specific genre
/// under one of the user's enabled groups rather than the last tag in catalog
/// order.
fn display_genre(station: &Station, enabled: &[String]) -> String {
    let specific = |g: &String| !is_group(g);
    if let Some(id) = station
        .genres
        .iter()
        .find(|g| specific(g) && genre_has_enabled_ancestor(g, enabled))
    {
        return genre_name(id).to_string();
    }
    if let Some(id) = station.genres.iter().find(|g| specific(g)) {
        return genre_name(id).to_string();
    }
    station
        .genres
        .first()
        .map(|g| genre_name(g).to_string())
        .unwrap_or_default()
}

fn draw_stations(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme, spinner: usize) {
    let count = app.stations.len();
    let title = if count == 0 {
        if app.loading {
            format!(" {} · loading… ", app.view.title())
        } else {
            format!(" {} ", app.view.title())
        }
    } else if app.loading {
        format!(
            " {} · {}/{} · updating… ",
            app.view.title(),
            app.selected.min(count - 1) + 1,
            count
        )
    } else {
        format!(
            " {} · {}/{} ",
            app.view.title(),
            app.selected.min(count - 1) + 1,
            count
        )
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.muted))
        .title(Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.background).fg(theme.foreground));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height == 0 || inner.width == 0 {
        return;
    }

    if let Some(error) = &app.fetch_error {
        let width = inner.width.max(1);
        let error_lines = (display_width(error) as u16).div_ceil(width).max(1);
        let text_lines = error_lines + 4;
        let icon_height = EmptyIcon::Broadcast.size();
        let show_icon = inner.width >= 13 && inner.height >= icon_height + 1 + text_lines;
        let art_height = if show_icon { icon_height + 1 } else { 0 };
        let total = art_height + text_lines;
        let top = inner.y + inner.height.saturating_sub(total) / 2;
        if show_icon {
            art::paint_empty_icon(frame.buffer_mut(), inner, top, theme, EmptyIcon::Broadcast);
        }
        let text = vec![
            Line::from(Span::styled(
                "Could not load stations",
                Style::default().fg(theme.red).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(error.clone(), Style::default().fg(theme.red))),
            Line::from(""),
            Line::from(Span::styled(
                "Press r to try again.",
                Style::default().fg(theme.muted),
            )),
        ];
        let rect = Rect {
            x: inner.x,
            y: top + art_height,
            width: inner.width,
            height: inner
                .height
                .saturating_sub((top - inner.y) + art_height)
                .max(1),
        };
        frame.render_widget(
            Paragraph::new(text)
                .alignment(Alignment::Center)
                .style(Style::default().bg(theme.background).fg(theme.foreground))
                .wrap(Wrap { trim: false }),
            rect,
        );
        return;
    }

    if app.stations.is_empty() {
        let (icon, message) = if app.snapshot.enabled_genres.is_empty() {
            (
                EmptyIcon::Genres,
                "No genres are enabled. Press g to enable some.",
            )
        } else if let View::Favorites = app.view {
            if app.snapshot.favorites.is_empty() {
                (
                    EmptyIcon::Star,
                    "No favourites yet. Select a station and press f to save it.",
                )
            } else {
                (
                    EmptyIcon::Star,
                    "No favourites match the current search or country filter.",
                )
            }
        } else if let View::Recent = app.view {
            if app.snapshot.recent.is_empty() {
                (
                    EmptyIcon::Clock,
                    "Nothing played yet. Pick a station and press Enter.",
                )
            } else {
                (
                    EmptyIcon::Clock,
                    "No recently played stations match the current filters.",
                )
            }
        } else if !app.search_query.trim().is_empty() || app.country.is_some() {
            (
                EmptyIcon::Search,
                "No reachable stations match your search and filters.",
            )
        } else {
            (
                EmptyIcon::Broadcast,
                "No reachable stations found. Press r to refresh.",
            )
        };
        let message_lines = (display_width(message) as u16)
            .div_ceil(inner.width.max(1))
            .max(1);
        let icon_height = icon.size();
        let show_icon = inner.width >= 13 && inner.height >= icon_height + 1 + message_lines;
        let art_height = if show_icon { icon_height + 1 } else { 0 };
        let total = art_height + message_lines;
        let top = inner.y + inner.height.saturating_sub(total) / 2;
        if show_icon {
            art::paint_empty_icon(frame.buffer_mut(), inner, top, theme, icon);
        }
        let rect = Rect {
            x: inner.x,
            y: top + art_height,
            width: inner.width,
            height: inner
                .height
                .saturating_sub((top - inner.y) + art_height)
                .max(1),
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                message,
                Style::default().fg(theme.muted),
            )))
            .alignment(Alignment::Center)
            .style(Style::default().bg(theme.background))
            .wrap(Wrap { trim: true }),
            rect,
        );
        return;
    }

    let full = inner.width >= 64;
    let medium = inner.width >= 40;
    let (widths, show_country, show_bitrate, genre_width): (Vec<Constraint>, bool, bool, usize) =
        if full {
            (
                vec![
                    Constraint::Length(2),
                    Constraint::Min(14),
                    Constraint::Length(15),
                    Constraint::Length(5),
                    Constraint::Length(6),
                ],
                true,
                true,
                15,
            )
        } else if medium {
            (
                vec![
                    Constraint::Length(2),
                    Constraint::Min(10),
                    Constraint::Length(12),
                    Constraint::Length(5),
                ],
                true,
                false,
                12,
            )
        } else {
            (
                vec![
                    Constraint::Length(2),
                    Constraint::Min(8),
                    Constraint::Length(8),
                ],
                false,
                false,
                8,
            )
        };
    let fixed_width: u16 = widths
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != 1)
        .map(|(_, constraint)| match constraint {
            Constraint::Length(len) => *len,
            _ => 0,
        })
        .sum();
    let spacing = widths.len().saturating_sub(1) as u16;
    let station_width = (inner.width as usize)
        .saturating_sub((fixed_width + spacing) as usize)
        .max(6);

    let mut header_cells = vec![Cell::from("★"), Cell::from("Station"), Cell::from("Genre")];
    if show_country {
        header_cells.push(Cell::from("Ctry"));
    }
    if show_bitrate {
        header_cells.push(Cell::from("kbps"));
    }
    let header = Row::new(header_cells).style(
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    );

    // Reserve one line for the header.
    let visible = inner.height.saturating_sub(1) as usize;
    app.visible_rows = visible.max(1);
    app.ensure_selection_visible();
    let start = app.offset.min(app.stations.len().saturating_sub(1));
    let end = (start + visible.max(1)).min(app.stations.len());

    let view_app = AppRef {
        snapshot: &app.snapshot,
        stations: &app.stations[start..end],
        selected: app.selected.saturating_sub(start),
        focus: app.focus,
    };
    let rows = rows_for_window(
        &view_app,
        theme,
        spinner,
        show_country,
        show_bitrate,
        station_width,
        genre_width,
    );
    let table = Table::new(rows, widths).header(header).column_spacing(1);
    frame.render_widget(table, inner);
}

struct AppRef<'a> {
    snapshot: &'a crate::model::Snapshot,
    stations: &'a [Station],
    selected: usize,
    focus: Focus,
}

#[allow(clippy::too_many_arguments)]
fn rows_for_window(
    app: &AppRef<'_>,
    theme: &Theme,
    spinner: usize,
    show_country: bool,
    show_bitrate: bool,
    station_width: usize,
    genre_width: usize,
) -> Vec<Row<'static>> {
    let mut rows = Vec::new();
    let equalizer = art::equalizer(spinner);
    for (index, station) in app.stations.iter().enumerate() {
        let selected = index == app.selected;
        let playing = app
            .snapshot
            .current
            .as_ref()
            .is_some_and(|c| c.id == station.id);
        let favourite = app.snapshot.is_favorite(&station.id);
        let row_style = if selected {
            if app.focus == Focus::Stations {
                Style::default()
                    .bg(theme.accent)
                    .fg(theme.on_accent())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .bg(theme.selection)
                    .fg(theme.foreground)
                    .add_modifier(Modifier::BOLD)
            }
        } else if playing {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.foreground)
        };

        let star = if favourite { "★" } else { " " };
        let star_style = if favourite && !selected {
            Style::default()
                .fg(theme.yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        let station_cell = if playing {
            let prefix_width = 4;
            let label = fit_text(
                &station.name,
                station_width.saturating_sub(prefix_width).max(1),
            );
            let eq_style = if selected && app.focus == Focus::Stations {
                Style::default()
                    .fg(theme.on_accent())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(theme.green)
                    .add_modifier(Modifier::BOLD)
            };
            Cell::from(Line::from(vec![
                Span::styled(equalizer.to_string(), eq_style),
                Span::raw(" "),
                Span::raw(label),
            ]))
        } else {
            Cell::from(fit_text(&station.name, station_width))
        };
        let genre_label = fit_text(
            &display_genre(station, &app.snapshot.enabled_genres),
            genre_width,
        );
        let mut cells = vec![
            Cell::from(star).style(star_style),
            station_cell,
            Cell::from(genre_label),
        ];
        if show_country {
            let country = station
                .countrycode
                .clone()
                .or_else(|| station.country.clone())
                .unwrap_or_default();
            cells.push(Cell::from(country));
        }
        if show_bitrate {
            let rate = station.bitrate.map(|b| format!("{b}k")).unwrap_or_default();
            cells.push(Cell::from(rate));
        }
        rows.push(Row::new(cells).style(row_style));
    }
    rows
}

fn world_clock(until_ms: u64) -> String {
    let remaining = until_ms.saturating_sub(now_ms()).div_ceil(1000);
    format!("{:02}:{:02}", remaining / 60, remaining % 60)
}

fn draw_now_playing(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, spinner: usize) {
    let base = Style::default().bg(theme.panel_bg()).fg(theme.foreground);
    let snap = &app.snapshot;
    let width = area.width as usize;
    let mut line1: Vec<Span> = vec![Span::raw(" ")];

    let state_style = match snap.playback {
        PlaybackState::Playing => Style::default()
            .fg(theme.green)
            .add_modifier(Modifier::BOLD),
        PlaybackState::Paused => Style::default()
            .fg(theme.yellow)
            .add_modifier(Modifier::BOLD),
        PlaybackState::Loading => Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
        PlaybackState::Error => Style::default().fg(theme.red).add_modifier(Modifier::BOLD),
        PlaybackState::Stopped => Style::default().fg(theme.muted),
    };
    let (prefix, badge) = match snap.playback {
        PlaybackState::Playing => (art::equalizer(spinner), "[ ON AIR ]"),
        PlaybackState::Paused => ("▮ ▮", "[ PAUSED ]"),
        PlaybackState::Loading => (art::loading_glyph(spinner), "[ TUNING ]"),
        PlaybackState::Error => (" × ", "[ ERROR ]"),
        PlaybackState::Stopped => (" ■ ", "[ OFF AIR ]"),
    };
    line1.push(Span::styled(prefix.to_string(), state_style));
    line1.push(Span::styled(" ", base));
    line1.push(Span::styled(badge.to_string(), state_style));
    line1.push(Span::styled("  ", base));
    let mut used = 1 + display_width(prefix) + 1 + display_width(badge) + 2;
    let remaining = width.saturating_sub(used);

    match &snap.current {
        None => {
            let message = fit_text(
                "Nothing playing — choose a station and press Enter",
                remaining,
            );
            line1.push(Span::styled(message, Style::default().fg(theme.muted)));
        }
        Some(station) => {
            let star = if snap.is_favorite(&station.id) {
                " ★"
            } else {
                ""
            };
            let star_width = display_width(star);
            let name_budget = remaining.saturating_sub(star_width);
            let name = fit_text(&station.name, name_budget.max(1));
            used += display_width(&name);
            line1.push(Span::styled(
                name,
                Style::default()
                    .fg(theme.foreground)
                    .add_modifier(Modifier::BOLD),
            ));
            if !star.is_empty() && width.saturating_sub(used) >= star_width {
                line1.push(Span::styled(
                    star.to_string(),
                    Style::default()
                        .fg(theme.yellow)
                        .add_modifier(Modifier::BOLD),
                ));
                used += star_width;
            }

            let tail: Option<(String, Style)> = if let Some(error) = &snap.error {
                Some((
                    error.clone(),
                    Style::default().fg(theme.red).add_modifier(Modifier::BOLD),
                ))
            } else if let Some(title) = &snap.now_playing {
                Some((title.clone(), Style::default().fg(theme.accent)))
            } else {
                station
                    .country
                    .as_ref()
                    .map(|country| (country.clone(), Style::default().fg(theme.muted)))
            };
            if let Some((tail, style)) = tail {
                let separator = "  ·  ";
                let separator_width = display_width(separator);
                let room = width.saturating_sub(used);
                if room > separator_width + 2 {
                    line1.push(Span::styled(separator, Style::default().fg(theme.muted)));
                    let text = fit_text(&tail, room - separator_width);
                    line1.push(Span::styled(text, style));
                }
            }
        }
    }

    let mut line2: Vec<Span> = vec![Span::raw(" ")];
    line2.push(Span::styled("Vol ", Style::default().fg(theme.muted)));
    let filled = ((u16::from(snap.volume) + 5) / 10).min(10) as usize;
    line2.push(Span::styled(
        "▮".repeat(filled),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ));
    line2.push(Span::styled(
        "▯".repeat(10 - filled),
        Style::default().fg(theme.muted),
    ));
    line2.push(Span::styled(
        format!(" {:>3}%", snap.volume),
        Style::default().fg(theme.foreground),
    ));
    let mut used2 = 5 + 10 + 5;
    if let Some(until) = snap.sleep_until_ms {
        let text = format!("   Sleep {}", world_clock(until));
        used2 += display_width(&text);
        line2.push(Span::styled(
            text,
            Style::default()
                .fg(theme.orange)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(err) = &snap.storage_error {
        let room = width.saturating_sub(used2);
        if room > 6 {
            let text = fit_text(&format!("   ⚠ {err}"), room);
            line2.push(Span::styled(text, Style::default().fg(theme.red)));
        }
    }

    let text = vec![Line::from(line1), Line::from(line2)];
    frame.render_widget(Paragraph::new(text).style(base), area);
}

fn draw_hints(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let base = Style::default().bg(theme.background).fg(theme.muted);
    let text = if app.focus == Focus::Sidebar {
        if area.width >= 97 {
            " ↑↓ choose  Enter open  g genres  c countries  Tab stations  ? help  q quit"
        } else {
            " ↑↓ choose  Enter open  Tab stations  ? help  q quit"
        }
    } else if area.width >= 156 {
        " Enter play  Space pause  / search  Tab pane  f favourite  +/- volume  g genres  c country  s sleep  i/e import/export  r refresh  ? help  q quit"
    } else if area.width >= 97 {
        " Enter play  Space pause  / search  f fav  g genres  c country  s sleep  ? help  q quit"
    } else {
        " Enter play  Space pause  / search  ? help  q quit"
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(text, base))).style(base),
        area,
    );
}

// ── Modals ───────────────────────────────────────────────────────────────

fn centered_rect(desired_width: u16, desired_height: u16, area: Rect) -> Rect {
    let width = desired_width.min(area.width.saturating_sub(2)).max(10);
    let height = desired_height.min(area.height.saturating_sub(2)).max(4);
    Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    }
}

fn modal_frame<'a>(title: &'a str, theme: &Theme) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Thick)
        .border_style(Style::default().fg(theme.accent))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme.background).fg(theme.foreground))
}

fn draw_modal(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme, spinner: usize) {
    let Some(modal) = app.modal.clone() else {
        return;
    };
    match modal {
        Modal::Help => draw_help(frame, area, theme),
        Modal::Genres { index } => draw_genres(frame, area, app, theme, index),
        Modal::Countries {
            index,
            loading,
            error,
            filter,
        } => draw_countries(
            frame, area, app, theme, index, loading, error, filter, spinner,
        ),
        Modal::Sleep { index } => draw_sleep(frame, area, theme, index, app),
        Modal::PathInput { kind, input } => draw_path_input(frame, area, theme, kind, &input),
        Modal::Message { title, body } => draw_message(frame, area, theme, &title, &body),
    }
}

fn draw_help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let rect = centered_rect(66, 21, area);
    frame.render_widget(Clear, rect);
    let block = modal_frame("Help", theme);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let rows: &[(&str, &str)] = &[
        ("Enter", "Play selected station / open sidebar item"),
        ("Space", "Play or pause"),
        ("f", "Add or remove favourite"),
        ("+  -", "Volume up / down"),
        ("↑ ↓  j k", "Move selection"),
        ("PgUp PgDn", "Scroll ten stations"),
        ("Tab", "Switch between sidebar and stations"),
        ("←  →", "Focus sidebar / stations"),
        ("/", "Search: Esc clears · ↑↓ moves while typing"),
        ("g", "Manage genres"),
        ("c", "Filter by country"),
        ("s", "Sleep timer"),
        ("i  e", "Import / export favourites"),
        ("r", "Refresh reachable stations"),
        ("q Q Ctrl+C", "Stop playback and quit OmaRock"),
    ];
    let mut lines: Vec<Line> = rows
        .iter()
        .map(|(key, desc)| {
            Line::from(vec![
                Span::styled(
                    format!(" {key:<10}"),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled((*desc).to_string(), Style::default().fg(theme.foreground)),
            ])
        })
        .collect();
    lines.push(Line::from(Span::styled(
        " ? or Esc closes this help",
        Style::default().fg(theme.muted),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_genres(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, index: usize) {
    let rect = centered_rect(64, 28, area);
    frame.render_widget(Clear, rect);
    let block = modal_frame("Genres", theme);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height == 0 {
        return;
    }

    let list_height = inner.height.saturating_sub(1) as usize;
    let selected = index.min(GENRES.len() - 1);
    let start = if selected >= list_height {
        selected + 1 - list_height
    } else {
        0
    };
    let end = (start + list_height).min(GENRES.len());
    let mut lines: Vec<Line> = Vec::new();
    for (row, def) in GENRES.iter().enumerate().take(end).skip(start) {
        let enabled = app.snapshot.enabled_genres.iter().any(|g| g == def.id);
        let is_selected = row == selected;
        let style = if is_selected {
            Style::default()
                .bg(theme.accent)
                .fg(theme.on_accent())
                .add_modifier(Modifier::BOLD)
        } else if def.parent.is_none() {
            Style::default()
                .fg(theme.foreground)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.foreground)
        };
        let indent = if def.parent.is_some() { "  " } else { "" };
        let checkbox = if enabled { "[x]" } else { "[ ]" };
        lines.push(padded_line(
            &format!(" {checkbox} {indent}{}", def.name),
            inner.width as usize,
            style,
        ));
    }
    frame.render_widget(Paragraph::new(lines), inner);

    let footer_y = inner.y + inner.height - 1;
    if inner.height >= 1 {
        let footer = Line::from(Span::styled(
            " Space/Enter toggle · ↑↓ move · Esc close",
            Style::default().fg(theme.muted),
        ));
        frame.render_widget(
            Paragraph::new(footer),
            Rect {
                x: inner.x,
                y: footer_y,
                width: inner.width,
                height: 1,
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_countries(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    theme: &Theme,
    index: usize,
    loading: bool,
    error: Option<String>,
    filter: String,
    spinner: usize,
) {
    let rect = centered_rect(58, 22, area);
    frame.render_widget(Clear, rect);
    let block = modal_frame("Countries", theme);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height == 0 {
        return;
    }

    if loading {
        let text = vec![
            Line::from(""),
            Line::from(Span::styled(
                format!(" {} Loading countries…", spinner_char(spinner)),
                Style::default().fg(theme.accent),
            )),
        ];
        frame.render_widget(Paragraph::new(text), inner);
        return;
    }
    if let Some(err) = error {
        let text = vec![
            Line::from(Span::styled(
                "Could not load the country list",
                Style::default().fg(theme.red).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(err, Style::default().fg(theme.red))),
            Line::from(""),
            Line::from(Span::styled(
                "Press r to retry, Esc to close.",
                Style::default().fg(theme.muted),
            )),
        ];
        frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
        return;
    }
    if inner.height < 3 {
        return;
    }

    let filter_line = Line::from(vec![
        Span::styled(" Filter: ", Style::default().fg(theme.muted)),
        Span::styled(
            filter.clone(),
            Style::default()
                .fg(theme.foreground)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("▏", Style::default().fg(theme.accent)),
    ]);
    frame.render_widget(
        Paragraph::new(filter_line),
        Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: 1,
        },
    );
    let cursor_x = inner.x + 9 + filter.chars().count() as u16;
    frame.set_cursor_position((
        cursor_x.min(inner.x + inner.width.saturating_sub(1)),
        inner.y,
    ));

    let rows = app.country_rows(&filter);
    let list_top = inner.y + 1;
    let list_height = inner.height.saturating_sub(2) as usize; // filter + footer
    let selected = index.min(rows.len().saturating_sub(1));
    let start = if selected >= list_height {
        selected + 1 - list_height
    } else {
        0
    };
    let end = (start + list_height).min(rows.len());
    let current_code = app.country.as_ref().map(|c| c.code.as_str());

    let mut lines: Vec<Line> = Vec::new();
    let row_width = inner.width as usize;
    let usable_width = row_width.saturating_sub(1);
    for (row, option) in rows.iter().enumerate().take(end).skip(start) {
        let is_selected = row == selected;
        let row_style = if is_selected {
            Style::default()
                .bg(theme.accent)
                .fg(theme.on_accent())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.foreground)
        };
        let count_style = if is_selected {
            row_style
        } else {
            Style::default().fg(theme.muted)
        };
        let (marker, label, count) = match option {
            None => (
                if current_code.is_none() { "● " } else { "  " },
                "All countries".to_string(),
                None,
            ),
            Some(country) => (
                if current_code == Some(country.code.as_str()) {
                    "● "
                } else {
                    "  "
                },
                format!("{} ({})", country.name, country.code),
                Some(format!("{} stations", country.stationcount)),
            ),
        };
        let lead = format!(" {marker}");
        let lead_width = display_width(&lead);
        let mut spans: Vec<Span> = Vec::new();
        match count {
            Some(count) if lead_width + 12 + display_width(&count) + 2 <= usable_width => {
                let count_width = display_width(&count);
                let label_max = usable_width - lead_width - count_width - 2;
                let label = fit_text(&label, label_max);
                let used = lead_width + display_width(&label) + count_width;
                let fill = usable_width.saturating_sub(used).max(2);
                spans.push(Span::styled(format!("{lead}{label}"), row_style));
                spans.push(Span::styled(" ".repeat(fill), row_style));
                spans.push(Span::styled(count, count_style));
            }
            _ => {
                let label = fit_text(&label, usable_width.saturating_sub(lead_width));
                spans.push(Span::styled(format!("{lead}{label}"), row_style));
                let used = lead_width + display_width(&label);
                if used < usable_width {
                    spans.push(Span::styled(" ".repeat(usable_width - used), row_style));
                }
            }
        }
        spans.push(Span::styled(" ", row_style));
        lines.push(Line::from(spans));
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect {
            x: inner.x,
            y: list_top,
            width: inner.width,
            height: list_height as u16,
        },
    );
    let footer = Line::from(Span::styled(
        " Type to filter · ↑↓ move · Enter choose · Esc close",
        Style::default().fg(theme.muted),
    ));
    frame.render_widget(
        Paragraph::new(footer),
        Rect {
            x: inner.x,
            y: inner.y + inner.height - 1,
            width: inner.width,
            height: 1,
        },
    );
}

fn draw_sleep(frame: &mut Frame, area: Rect, theme: &Theme, index: usize, app: &App) {
    let rect = centered_rect(44, 12, area);
    frame.render_widget(Clear, rect);
    let block = modal_frame("Sleep timer", theme);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let active = app.snapshot.sleep_until_ms;
    let mut lines: Vec<Line> = Vec::new();
    for (row, (_, label)) in SLEEP_OPTIONS.iter().enumerate() {
        let selected = row == index;
        let style = if selected {
            Style::default()
                .bg(theme.accent)
                .fg(theme.on_accent())
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.foreground)
        };
        let marker = if row == 0 && active.is_none() {
            "● "
        } else {
            "  "
        };
        lines.push(padded_line(
            &format!(" {marker}{label}"),
            inner.width as usize,
            style,
        ));
    }
    if let Some(until) = active {
        lines.push(Line::from(Span::styled(
            format!(" Active: {} remaining", world_clock(until)),
            Style::default()
                .fg(theme.orange)
                .add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::from(Span::styled(
        " Enter set · Esc close",
        Style::default().fg(theme.muted),
    )));
    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_path_input(frame: &mut Frame, area: Rect, theme: &Theme, kind: PathKind, input: &str) {
    let rect = centered_rect(64, 7, area);
    frame.render_widget(Clear, rect);
    let title = match kind {
        PathKind::Import => "Import favourites",
        PathKind::Export => "Export favourites",
    };
    let block = modal_frame(title, theme);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    if inner.height < 3 {
        return;
    }
    let prompt = match kind {
        PathKind::Import => "JSON file to import from:",
        PathKind::Export => "JSON file to export to:",
    };
    let input_width = inner.width.saturating_sub(4) as usize;
    let (visible, visible_width) = fit_tail(input, input_width);
    let lines = vec![
        Line::from(Span::styled(
            format!(" {prompt}"),
            Style::default().fg(theme.muted),
        )),
        Line::from(vec![
            Span::styled(" > ", Style::default().fg(theme.accent)),
            Span::styled(
                visible,
                Style::default()
                    .fg(theme.foreground)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(Span::styled(
            " Enter confirm · Esc cancel · Ctrl+U clear",
            Style::default().fg(theme.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
    let cursor_x = inner.x + 3 + visible_width.min(input_width) as u16;
    frame.set_cursor_position((
        cursor_x.min(inner.x + inner.width.saturating_sub(1)),
        inner.y + 1,
    ));
}

fn draw_message(frame: &mut Frame, area: Rect, theme: &Theme, title: &str, body: &str) {
    let max_body_lines = 10u16;
    let rect = centered_rect(64, max_body_lines + 4, area);
    frame.render_widget(Clear, rect);
    let block = modal_frame(title, theme);
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let mut lines = vec![Line::from("")];
    for line in body.lines() {
        lines.push(Line::from(Span::styled(
            format!(" {line}"),
            Style::default().fg(theme.foreground),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " Enter or Esc closes this message",
        Style::default().fg(theme.muted),
    )));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::model::{CountryOption, Snapshot, Station};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn station(id: &str, name: &str, tags: &str) -> Station {
        let mut station = Station {
            id: id.into(),
            name: name.into(),
            url: format!("https://example.com/{id}.mp3"),
            tags: tags.into(),
            country: Some("Germany".into()),
            countrycode: Some("DE".into()),
            bitrate: Some(192),
            ..Default::default()
        };
        station.sanitize();
        crate::genres::reclassify_station(&mut station);
        station
    }

    fn populated_app() -> App {
        let rock = station("a", "Rock Antenna", "classic rock");
        let metal = station("b", "Metal Hammer Radio", "thrash metal");
        let snapshot = Snapshot {
            enabled_genres: vec![
                "rock".into(),
                "metal".into(),
                "alternative".into(),
                "progressive".into(),
            ],
            volume: 70,
            current: Some(rock.clone()),
            now_playing: Some("Band - Song".into()),
            favorites: vec![rock.clone()],
            recent: vec![rock.clone(), metal.clone()],
            playback: PlaybackState::Playing,
            sleep_until_ms: Some(now_ms() + 90_000),
            ..Default::default()
        };
        let mut app = App::new(snapshot);
        app.stations = vec![rock, metal];
        app
    }

    fn render(app: &mut App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        let theme = Theme::default();
        terminal.draw(|frame| draw(frame, app, &theme, 0)).unwrap();
        buffer_text(terminal.backend().buffer())
    }

    fn buffer_text(buffer: &ratatui::buffer::Buffer) -> String {
        let mut out = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn render_splash(width: u16, height: u16, theme: &Theme, progress: f32) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_splash(frame, theme, progress))
            .unwrap();
        buffer_text(terminal.backend().buffer())
    }

    #[test]
    fn main_screen_renders_all_regions_at_100x30() {
        let mut app = populated_app();
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("OmaRock"));
        assert!(screen.contains("All enabled genres"));
        assert!(screen.contains("Rock Antenna"));
        assert!(screen.contains("Metal Hammer Radio"));
        assert!(
            screen.contains("Classic Rock"),
            "genre column should show the specific genre"
        );
        assert!(screen.contains("[ ON AIR ]"));
        assert!(screen.contains("▂▄▆ [ ON AIR ]"));
        assert!(screen.contains("Band - Song"));
        assert!(screen.contains("Vol"));
        assert!(screen.contains("▮▮▮▮▮▮▮▯▯▯"));
        assert!(screen.contains("70%"));
        assert!(screen.contains("★ Favourites"));
        assert!(screen.contains("✎ Manage genres…"));
        assert!(screen.contains("Sleep 01:30"));
        assert!(screen.contains("Enter play"));
        assert!(screen.contains("q quit"));
        assert!(screen.contains("Manage genres"));
        // Sidebar has only enabled genres.
        assert!(screen.contains("Progressive"));
        assert!(!screen.contains("Delta Blues"));
    }

    #[test]
    fn station_genre_prefers_enabled_groups_over_unrelated_tags() {
        let mut station = Station {
            id: "kexp".into(),
            name: "KEXP".into(),
            url: "https://example.com/kexp.aac".into(),
            tags: "afrobeats,alternative,alternative rock,indie rock,jazz,rock,world".into(),
            ..Default::default()
        };
        crate::genres::reclassify_station(&mut station);
        let enabled = vec![
            "rock".to_string(),
            "metal".to_string(),
            "alternative".to_string(),
            "progressive".to_string(),
        ];
        assert_eq!(display_genre(&station, &enabled), "Indie Rock");
    }

    #[test]
    fn compact_screen_renders_at_80x24_and_selected_row_is_used() {
        let mut app = populated_app();
        app.selected = 1;
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Metal Hammer Radio"));
        assert!(screen.contains("All enabled genres"));
        assert!(screen.contains("Enter play"));
        // Loading spinner / status line must not overflow the frame.
        assert_eq!(screen.lines().count(), 24);
    }

    #[test]
    fn splash_and_loading_use_the_same_theme_coloured_lockup() {
        let theme = Theme::default();
        let splash = render_splash(80, 24, &theme, 1.0);
        assert!(splash.contains(art::TAGLINE));
        assert!(splash.contains("press any key"));
        assert!(splash.contains("███"));
        assert_eq!(splash.lines().count(), 24);
        assert!(
            splash.lines().all(|line| display_width(line) == 80),
            "the splash must fit exactly inside an 80-column terminal"
        );

        // The splash is drawn entirely from the live theme: every non-space
        // foreground colour in the artwork is one of the theme's colours.
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| draw_splash(frame, &theme, 1.0))
            .unwrap();
        let allowed = [
            theme.background,
            theme.darker_bg,
            theme.foreground,
            theme.muted,
            theme.accent,
            theme.red,
            theme.orange,
            theme.selection,
            theme.yellow,
        ];
        for cell in terminal.backend().buffer().content() {
            if cell.symbol() != " " {
                assert!(
                    allowed.contains(&cell.fg),
                    "unexpected splash colour {:?} for {:?}",
                    cell.fg,
                    cell.symbol()
                );
            }
        }

        let mut app = App::new(Snapshot {
            enabled_genres: vec!["rock".into()],
            ..Default::default()
        });
        app.loading = true;
        let loading = render(&mut app, 80, 24);
        assert!(loading.contains("Tuning the directory…"));
        assert!(loading.contains("only working streams are shown"));
        assert!(loading.contains(art::TAGLINE));
        assert!(loading.contains("░") || loading.contains("▒") || loading.contains("▓"));
        assert_eq!(loading.lines().count(), 24);

        app.search_query = "jazz".into();
        let searching = render(&mut app, 80, 24);
        assert!(searching.contains("Searching stations…"));
        assert!(searching.contains("[ OFF AIR ]"));
    }

    #[test]
    fn compact_loading_falls_back_cleanly_without_clipping_captions() {
        let mut app = App::new(Snapshot {
            enabled_genres: vec!["rock".into()],
            ..Default::default()
        });
        app.loading = true;
        let wordmark = render(&mut app, 60, 24);
        assert!(wordmark.contains("Tuning the directory…"));
        assert!(wordmark.contains("only working streams are shown"));
        assert_eq!(wordmark.lines().count(), 24);

        let badge = render(&mut app, 45, 18);
        assert!(badge.contains("▐ OMA ROCK ▌"));
        assert!(badge.contains("Tuning the directory…"));
        assert!(!badge.contains("only working"));
        assert_eq!(badge.lines().count(), 18);
    }

    #[test]
    fn playback_state_badges_cover_each_state() {
        let mut app = populated_app();
        for (state, badge) in [
            (PlaybackState::Playing, "[ ON AIR ]"),
            (PlaybackState::Paused, "[ PAUSED ]"),
            (PlaybackState::Loading, "[ TUNING ]"),
            (PlaybackState::Error, "[ ERROR ]"),
            (PlaybackState::Stopped, "[ OFF AIR ]"),
        ] {
            app.snapshot.playback = state;
            let screen = render(&mut app, 80, 24);
            assert!(
                screen.contains(badge),
                "{state:?} should render its badge {badge}"
            );
        }
    }

    #[test]
    fn empty_loading_and_error_states_have_helpful_text() {
        let mut app = App::new(Snapshot {
            enabled_genres: vec!["rock".into()],
            ..Default::default()
        });
        app.loading = true;
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Tuning the directory"));

        app.loading = false;
        app.fetch_error = Some("Could not reach Radio Browser: connection failed".into());
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Could not load stations"));
        assert!(screen.contains("Press r to try again"));

        app.fetch_error = None;
        app.snapshot.enabled_genres.clear();
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("No genres are enabled"));
    }

    #[test]
    fn favourites_and_recent_empty_states() {
        let mut app = App::new(Snapshot {
            enabled_genres: vec!["rock".into()],
            ..Default::default()
        });
        app.view = View::Favorites;
        app.refresh(0);
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("No favourites yet"));
        assert!(
            screen.contains('█'),
            "the favourites empty state should show pixel artwork"
        );

        app.view = View::Recent;
        app.refresh(0);
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Nothing played yet"));
        assert!(
            screen.contains('█'),
            "the recent empty state should show pixel artwork"
        );
    }

    #[test]
    fn help_modal_fits_and_shows_keys() {
        let mut app = populated_app();
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('?'),
            crossterm::event::KeyModifiers::NONE,
        ));
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Help"));
        assert!(screen.contains("Stop playback and quit"));
        assert!(screen.contains("Sleep timer"));
        assert!(screen.contains("closes this help"));
    }

    #[test]
    fn genres_modal_lists_catalog_with_checkboxes() {
        let mut app = populated_app();
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('g'),
            crossterm::event::KeyModifiers::NONE,
        ));
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("Genres"));
        assert!(screen.contains("┏ Genres"));
        assert!(screen.contains('┛'), "modals should use thick frames");
        assert!(screen.contains("[x] Rock"));
        assert!(screen.contains("[ ]   Classic Rock"));
        assert!(screen.contains("Classic Rock"));
        assert!(screen.contains("Space/Enter toggle"));
    }

    #[test]
    fn countries_modal_renders_loaded_list_and_filters() {
        let mut app = populated_app();
        app.countries = vec![
            CountryOption {
                code: "DE".into(),
                name: "Germany".into(),
                stationcount: 100,
            },
            CountryOption {
                code: "SE".into(),
                name: "Sweden".into(),
                stationcount: 20,
            },
        ];
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('c'),
            crossterm::event::KeyModifiers::NONE,
        ));
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("Countries"));
        assert!(screen.contains("All countries"));
        assert!(screen.contains("Germany (DE)"));
        assert!(screen.contains("Sweden (SE)"));

        for ch in "sw".chars() {
            app.handle_key(crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(ch),
                crossterm::event::KeyModifiers::NONE,
            ));
        }
        let screen = render(&mut app, 100, 30);
        assert!(screen.contains("Filter: sw"));
        assert!(screen.contains("Sweden (SE)"));
        assert!(!screen.contains("Germany (DE)"));
    }

    #[test]
    fn sleep_and_path_modals_render() {
        let mut app = populated_app();
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('s'),
            crossterm::event::KeyModifiers::NONE,
        ));
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Sleep timer"));
        assert!(screen.contains("1 hour 30 minutes"));
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        ));
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('e'),
            crossterm::event::KeyModifiers::NONE,
        ));
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Export favourites"));
        assert!(screen.contains("~/omarock-favorites.json"));
    }

    #[test]
    fn error_modal_is_shown_on_top() {
        let mut app = populated_app();
        app.show_error("Import failed: not a valid favourites file");
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains("Something went wrong"));
        assert!(screen.contains("Import failed"));
        assert!(screen.contains("closes this message"));
    }

    #[test]
    fn tiny_terminal_gets_a_simple_message() {
        let mut app = populated_app();
        let screen = render(&mut app, 30, 8);
        assert!(screen.contains("Press q to quit"));
    }

    #[test]
    fn fit_helpers_truncate_and_scroll_like_a_text_field() {
        assert_eq!(fit_text("Short", 8), "Short");
        assert_eq!(fit_text("Hello World", 8), "Hello W…");
        assert_eq!(fit_text("tiny", 1), "…");
        assert_eq!(fit_text("anything", 0), "");
        let (tail, width) = fit_tail("a-very-long-query", 10);
        assert_eq!(tail, "…ong-query");
        assert_eq!(width, 10);
        let (same, same_width) = fit_tail("short", 10);
        assert_eq!(same, "short");
        assert_eq!(same_width, 5);
    }

    #[test]
    fn long_names_are_ellipsized_instead_of_overflowing() {
        let mut app = populated_app();
        app.stations = vec![station(
            "long",
            &"Very Long Rock Station Name With Many Words ".repeat(2),
            "classic rock",
        )];
        let screen = render(&mut app, 80, 24);
        assert!(screen.contains('…'), "long station names get an ellipsis");
        for line in screen.lines() {
            assert!(
                line.chars().count() <= 80,
                "no row may exceed the terminal width"
            );
        }
    }
}
