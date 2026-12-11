use std::collections::HashSet;

use ratatui::layout::{Alignment, Constraint, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Cell, Clear, Paragraph, Row, Table, TableState, Wrap};
use ratatui::Frame;

use crate::app::{
    App, Level, LyricsState, MenuAction, Mode, PlayState, SearchKind, SixelImage, View, NO_KEY,
};
use crate::lyrics::Lyrics;
use crate::model::{fmt_time, Track};
use crate::store::LIKED_SONGS;
use ratatui_image::picker::ProtocolType;
use ratatui_image::{Resize, StatefulImage};

/* The five ways lyrics get drawn: the side panel, centered fullscreen, the
left-aligned column next to the cover art, the small centered window under
the cover in the stage view, and the small left-aligned window in the card. */
#[derive(Clone, Copy, PartialEq, Eq)]
enum LyricsLayout {
    Panel,
    Full,
    Cover,
    Stage,
    Card,
    Side,
}

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/* Cursor row: accent-colored bold text plus a bar, no filled background. */
const CURSOR: &str = "▎";
const HEART: &str = "♥";
const LYRIC_HIGHLIGHT_BG: Color = Color::Rgb(30, 30, 30);

fn selected_style(accent: Color) -> Style {
    Style::new().fg(accent).add_modifier(Modifier::BOLD)
}

/* Swap the leading space of a menu line for the cursor bar. */
fn cursor_text(text: &str) -> String {
    match text.strip_prefix(' ') {
        Some(rest) => format!("{CURSOR}{rest}"),
        None => text.to_string(),
    }
}

fn liked_style() -> Style {
    Style::new().fg(Color::Red)
}

fn header_style() -> Style {
    Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD)
}

fn dim() -> Style {
    Style::new().fg(Color::DarkGray)
}

pub fn draw(f: &mut Frame, app: &mut App) {
    app.sixel = None;
    let area = f.area();
    if app.panel_layout() {
        draw_panels(f, app, area);
        draw_overlays(f, app, area);
        return;
    }
    let artwork_mode = app.mode.shows_cover();
    let [top, body, playing] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(4),
    ])
    .areas(area);

    if app.mode.is_lyrics() {
        draw_lyrics_header(f, app, top);
        if artwork_mode {
            let artwork = Rect::new(
                body.x,
                body.y,
                body.width,
                area.bottom().saturating_sub(body.y),
            );
            match app.mode {
                Mode::LyricsStage => draw_lyrics_stage(f, app, artwork),
                Mode::LyricsCard => draw_lyrics_card(f, app, artwork),
                _ => draw_lyrics_artwork(f, app, artwork),
            }
        } else {
            draw_lyrics(f, app, body, LyricsLayout::Full);
        }
    } else {
        draw_tabs(f, app, top);
        let list = if app.lyrics_panel && body.width >= 70 {
            let [list, side] =
                Layout::horizontal([Constraint::Min(40), Constraint::Percentage(40)]).areas(body);
            draw_lyrics(f, app, side, LyricsLayout::Panel);
            list
        } else if body.width >= 100
            && app.queue_sidebar
            && matches!(
                app.view,
                View::Results | View::RecentlyPlayed | View::MostPlayed
            )
        {
            let [list, side] =
                Layout::horizontal([Constraint::Min(50), Constraint::Length(32)]).areas(body);
            draw_queue_sidebar(f, app, side);
            list
        } else {
            body
        };
        match app.view {
            View::Results => draw_tracks(f, app, list, View::Results),
            View::Queue => draw_tracks(f, app, list, View::Queue),
            View::Playlists => draw_playlists(f, app, list),
            View::RecentlyPlayed => draw_history(f, app, list, false),
            View::MostPlayed => draw_history(f, app, list, true),
        }
    }
    if !artwork_mode {
        draw_now_playing(f, app, playing);
    }
    draw_overlays(f, app, area);
    if !artwork_mode {
        draw_toast(f, app, body);
    }
}

fn draw_overlays(f: &mut Frame, app: &mut App, area: Rect) {
    if app.mode == Mode::Command {
        draw_palette(f, app, area);
    }
    if app.mode == Mode::ConfirmDelete {
        draw_confirm(f, app, area);
    }
    if app.mode == Mode::Menu {
        draw_menu(f, app, area);
    }
    if app.mode == Mode::Help {
        draw_help(f, app, area);
    }
    if app.mode == Mode::ArtistPick {
        draw_artist_picker(f, app, area);
    }
    if app.mode == Mode::CollectionPick {
        draw_collection_picker(f, app, area);
    }
    if app.mode == Mode::Info {
        draw_info(f, app, area);
    }
}

fn panel_block() -> Block<'static> {
    Block::bordered().border_style(dim())
}

fn draw_panels(f: &mut Frame, app: &mut App, area: Rect) {
    let [top, tabs, body, foot] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(area);
    draw_panel_player(f, app, top);
    draw_panel_tabs(f, app, tabs);

    let (main, side) = if body.width >= 90 {
        let [main, side] =
            Layout::horizontal([Constraint::Percentage(70), Constraint::Percentage(30)])
                .areas(body);
        (main, Some(side))
    } else {
        (body, None)
    };
    let vis_height = if body.height >= 18 {
        (body.height / 4).clamp(5, 9)
    } else {
        0
    };
    let [list, vis] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(vis_height)]).areas(main);
    match app.view {
        View::Results => draw_tracks(f, app, list, View::Results),
        View::Queue => draw_tracks(f, app, list, View::Queue),
        View::Playlists => draw_playlists(f, app, list),
        View::RecentlyPlayed => draw_history(f, app, list, false),
        View::MostPlayed => draw_history(f, app, list, true),
    }
    if vis_height > 0 {
        draw_visualizer(f, app, vis);
    }
    if let Some(side) = side {
        draw_panel_side(f, app, side);
    }
    draw_panel_footer(f, app, foot);
}

fn draw_panel_player(f: &mut Frame, app: &App, area: Rect) {
    let block = panel_block();
    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.width < 4 || inner.height == 0 {
        return;
    }

    let track = app.now_track();
    let active = app.play_state != PlayState::Stopped;
    let duration = track.map_or(0.0, |t| track_duration(app, t));

    let (glyph, glyph_style) = match app.play_state {
        PlayState::Playing => ("▶", Style::new().fg(app.accent)),
        PlayState::Paused => ("⏸", Style::new().fg(Color::Yellow)),
        PlayState::Loading => (
            SPINNER[app.tick % SPINNER.len()],
            Style::new().fg(Color::Yellow),
        ),
        _ => ("■", dim()),
    };
    let mut left = vec![
        Span::raw(" "),
        Span::styled(glyph, glyph_style),
        Span::raw(" "),
    ];
    if active {
        left.push(Span::styled(
            fmt_time(app.position),
            Style::new().fg(Color::Gray),
        ));
        left.push(Span::styled(" / ", dim()));
        left.push(Span::styled(
            if duration > 0.0 {
                fmt_time(duration)
            } else {
                "--:--".to_string()
            },
            dim(),
        ));
    } else {
        left.push(Span::styled("--:--", dim()));
    }

    let on = Style::new().fg(app.accent).bold();
    let mut right = vec![
        Span::styled("⇄", if app.shuffle { on } else { dim() }),
        Span::raw(" "),
        Span::styled(
            match app.repeat {
                crate::model::RepeatMode::Off => "↻".to_string(),
                m => format!("↻ {}", m.label()),
            },
            if app.repeat == crate::model::RepeatMode::Off {
                dim()
            } else {
                on
            },
        ),
    ];
    if let Some(label) = app.sleep_label() {
        right.push(Span::styled(format!("  sleep {label}"), on));
    }
    right.push(Span::raw("  "));
    right.extend(volume_bar(app.volume, 10, app.accent));
    right.push(Span::raw(" "));

    let width_of = |spans: &[Span]| spans.iter().map(|s| cell_width(&s.content)).sum::<usize>();
    let side = width_of(&left)
        .max(width_of(&right))
        .min((inner.width as usize).saturating_sub(12) / 2) as u16;
    let [left_area, center_area, right_area] = Layout::horizontal([
        Constraint::Length(side),
        Constraint::Min(1),
        Constraint::Length(side),
    ])
    .areas(inner);
    f.render_widget(Paragraph::new(Line::from(left)), left_area);
    f.render_widget(
        Paragraph::new(Line::from(right)).alignment(Alignment::Right),
        right_area,
    );

    let room = center_area.width as usize;
    let center = match track.filter(|_| active) {
        Some(t) => {
            let artist = truncate_cells(&t.artist, room / 3);
            let heart = if app.store.is_liked(&t.id) { 2 } else { 0 };
            let title_room = room.saturating_sub(cell_width(&artist) + 3 + heart);
            let mut spans = vec![
                Span::styled(
                    truncate_cells(&t.title, title_room),
                    Style::new().fg(Color::White).bold(),
                ),
                Span::styled(" · ", dim()),
                Span::styled(artist, Style::new().fg(app.accent)),
            ];
            if heart > 0 {
                spans.push(Span::styled(format!(" {HEART}"), liked_style()));
            }
            Line::from(spans)
        }
        None => Line::styled(truncate_cells("Nothing playing", room), dim()),
    };
    f.render_widget(
        Paragraph::new(center).alignment(Alignment::Center),
        center_area,
    );

    let bar = Rect::new(area.x + 1, area.bottom() - 1, area.width - 2, 1);
    let line = if active && duration > 0.0 {
        thin_bar(bar.width as usize, app.position / duration, app.accent)
    } else {
        Line::styled("─".repeat(bar.width as usize), dim())
    };
    f.render_widget(Paragraph::new(line), bar);
}

fn draw_panel_tabs(f: &mut Frame, app: &App, area: Rect) {
    let titles = [
        ("Results", app.results.len()),
        ("Queue", app.queue.len()),
        ("Playlists", app.store.playlists.len()),
        ("Recent", app.history_data.entries.len()),
        ("Top", app.history_data.entries.len()),
    ];
    let active = Style::new()
        .fg(app.accent)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    let mut spans = Vec::new();
    for (i, (title, count)) in titles.into_iter().enumerate() {
        spans.push(Span::raw("  "));
        if i == app.view.idx() {
            spans.push(Span::styled(format!("{title} {count}"), active));
        } else {
            spans.push(Span::styled(title, Style::new().fg(Color::Gray)));
            spans.push(Span::styled(format!(" {count}"), dim()));
        }
        spans.push(Span::raw("  "));
    }
    f.render_widget(
        Paragraph::new(Line::from(spans)).alignment(Alignment::Center),
        area,
    );
}

fn draw_panel_side(f: &mut Frame, app: &mut App, area: Rect) {
    let cover_rows = (area.width.saturating_sub(2) / 2 + 2).min(area.height * 11 / 20);
    let cover_rows = if cover_rows >= 6 { cover_rows } else { 0 };
    let [lyrics, cover] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(cover_rows)]).areas(area);

    let block = panel_block();
    let inner = block.inner(lyrics).inner(Margin::new(1, 0));
    f.render_widget(block, lyrics);
    draw_lyrics(f, app, inner, LyricsLayout::Side);

    if cover_rows == 0 {
        return;
    }
    let block = panel_block();
    let inner = block.inner(cover);
    f.render_widget(block, cover);
    let id = app
        .now_track()
        .filter(|_| app.play_state != PlayState::Stopped)
        .map(|t| t.id.clone());
    match id {
        Some(id) => draw_cover_art(f, app, &id, inner, inner),
        None => f.render_widget(
            Paragraph::new(Line::styled("No cover", dim())).alignment(Alignment::Center),
            Rect::new(
                inner.x,
                inner.y + inner.height / 2,
                inner.width,
                1.min(inner.height),
            ),
        ),
    }
}

fn draw_visualizer(f: &mut Frame, app: &App, area: Rect) {
    let block = panel_block();
    let inner = block.inner(area).inner(Margin::new(1, 0));
    f.render_widget(block, area);
    if inner.width < 3 || inner.height == 0 {
        return;
    }
    let playing = app.play_state == PlayState::Playing;
    let style = Style::new().fg(if playing { app.accent } else { Color::DarkGray });
    let bars = (usize::from(inner.width) + 1) / 3;
    let rows = usize::from(inner.height);
    let used = (bars * 3).saturating_sub(1) as u16;
    let area = Rect::new(
        inner.x + (inner.width - used) / 2,
        inner.y,
        used,
        inner.height,
    );

    let eighths: Vec<usize> = (0..bars)
        .map(|i| {
            if !playing {
                return 1;
            }
            let tilt = 1.0 - 0.45 * (i as f64 / bars as f64);
            let level = ((wave(app.tick, i) * tilt - 0.1) / 0.8).clamp(0.0, 1.0);
            ((level * (rows * 8) as f64).round() as usize).max(1)
        })
        .collect();
    let lines: Vec<Line> = (0..rows)
        .map(|row| {
            let from_bottom = rows - 1 - row;
            let mut spans = Vec::with_capacity(bars * 2);
            for (i, &height) in eighths.iter().enumerate() {
                if i > 0 {
                    spans.push(Span::raw(" "));
                }
                let fill = height.saturating_sub(from_bottom * 8).min(8);
                let glyph = match fill {
                    0 => " ",
                    8 => "█",
                    n => BARS[n - 1],
                };
                spans.push(Span::styled(glyph.repeat(2), style));
            }
            Line::from(spans)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_panel_footer(f: &mut Frame, app: &App, area: Rect) {
    let mut pending = String::new();
    if let Some(c) = app.count {
        pending.push_str(&c.to_string());
    }
    for key in &app.pending {
        pending.push_str(&key.to_string());
    }
    let activity = match (&app.busy, &app.download_status) {
        (Some(busy), Some(download)) => Some(format!("{busy} · {download}")),
        (busy, download) => busy.as_ref().or(download.as_ref()).cloned(),
    };
    // only shown while something is happening: a spinner, or half-typed keys
    let indicator = if activity.is_some() {
        Some(Span::styled(
            SPINNER[app.tick % SPINNER.len()],
            Style::new().fg(Color::Yellow),
        ))
    } else if !pending.is_empty() {
        Some(Span::styled(pending, Style::new().fg(Color::Yellow).bold()))
    } else {
        None
    };

    let lead = indicator.as_ref().map_or(0, |i| cell_width(&i.content) + 2);
    let [left, middle] =
        Layout::horizontal([Constraint::Length(lead as u16), Constraint::Min(0)]).areas(area);
    if let Some(indicator) = indicator {
        f.render_widget(
            Paragraph::new(Line::from(vec![Span::raw(" "), indicator, Span::raw(" ")])),
            left,
        );
    }

    let message = match (app.visible_status(), activity) {
        (Some(s), _) => {
            let (icon, color) = match s.level {
                Level::Error => ("✖", Color::Red),
                Level::Info => ("●", Color::Green),
            };
            let text = s.text.lines().next().unwrap_or("");
            Some(Line::from(vec![
                Span::styled(format!("{icon} "), Style::new().fg(color)),
                Span::styled(
                    truncate_cells(text, (middle.width as usize).saturating_sub(2)),
                    Style::new().fg(Color::Gray),
                ),
            ]))
        }
        (None, Some(busy)) => Some(Line::styled(
            truncate_cells(&format!("{busy}…"), middle.width as usize),
            Style::new().fg(Color::Yellow),
        )),
        (None, None) => None,
    };
    if let Some(line) = message {
        f.render_widget(Paragraph::new(line), middle);
    }
}

fn hints(items: &[(&str, &str)], width: u16) -> Option<Line<'static>> {
    let mut spans: Vec<Span<'static>> = vec![Span::raw(" ")];
    let mut len = 2usize;
    for (i, (key, label)) in items.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled("  ", dim()));
            len += 2;
        }
        spans.push(Span::styled(
            key.to_string(),
            Style::new().fg(Color::Yellow),
        ));
        spans.push(Span::styled(format!(" {label}"), dim()));
        len += key.chars().count() + 1 + label.chars().count();
    }
    spans.push(Span::raw(" "));
    (len + 4 <= width as usize).then(|| Line::from(spans).right_aligned())
}

fn draw_tabs(f: &mut Frame, app: &App, area: Rect) {
    let activity = match (&app.busy, &app.download_status) {
        (Some(busy), Some(download)) => Some(format!("{busy} · {download}")),
        (busy, download) => busy.as_ref().or(download.as_ref()).cloned(),
    };
    let [name, tabs, right] = Layout::horizontal([
        Constraint::Length(10),
        Constraint::Min(10),
        Constraint::Length(
            activity
                .as_ref()
                .map_or(0, |b| b.chars().count() as u16 + 5),
        ),
    ])
    .areas(area);

    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" ♪ ", Style::new().fg(app.accent)),
            Span::styled("Drift", Style::new().fg(app.accent).bold()),
        ])),
        name,
    );

    let titles = [
        ("Results", app.results.len()),
        ("Queue", app.queue.len()),
        ("Playlists", app.store.playlists.len()),
        ("Recently Played", app.history_data.entries.len()),
        ("Most Played", app.history_data.entries.len()),
    ];
    let active = Style::new()
        .fg(app.accent)
        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    let mut spans: Vec<Span> = Vec::new();
    for (i, (title, count)) in titles.into_iter().enumerate() {
        spans.push(Span::raw("  "));
        if i == app.view.idx() {
            spans.push(Span::styled(format!("{title} {count}"), active));
        } else {
            spans.push(Span::styled(title, Style::new().fg(Color::Gray)));
            spans.push(Span::styled(format!(" {count}"), dim()));
        }
        spans.push(Span::raw("  "));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), tabs);

    if let Some(busy) = &activity {
        let spin = SPINNER[app.tick % SPINNER.len()];
        f.render_widget(
            Paragraph::new(format!("{spin} {busy}… "))
                .alignment(Alignment::Right)
                .style(Style::new().fg(Color::Yellow)),
            right,
        );
    }
}

fn playing_marker(app: &App) -> Option<(String, &'static str)> {
    let id = app
        .now_track()
        .filter(|_| app.play_state != PlayState::Stopped)?
        .id
        .clone();
    let marker = match app.play_state {
        PlayState::Paused => "⏸",
        PlayState::Loading => "…",
        _ => "▶",
    };
    Some((id, marker))
}

fn heart_cell(liked: &HashSet<&str>, id: &str) -> Cell<'static> {
    if liked.contains(id) {
        Cell::from(HEART).style(liked_style())
    } else {
        Cell::from("")
    }
}

fn count_label(shown: usize, total: usize) -> String {
    if shown == total {
        total.to_string()
    } else {
        format!("{shown}/{total}")
    }
}

fn filter_line(app: &App) -> Option<Line<'static>> {
    if !app.filter_active() && app.mode != Mode::Filter {
        return None;
    }
    let accent = Style::new().fg(app.accent);
    let tail = if app.mode == Mode::Filter {
        Span::styled("█ ", accent)
    } else {
        Span::styled("  Esc clears ", dim())
    };
    Some(Line::from(vec![
        Span::styled(" / ", accent),
        Span::raw(app.filter_buf.clone()),
        tail,
    ]))
}

fn render_rows(f: &mut Frame, table: Table, area: Rect, state: &mut TableState, rows: &[usize]) {
    let selected = state.selected();
    state.select(selected.and_then(|row| rows.binary_search(&row).ok()));
    f.render_stateful_widget(table, area, state);
    state.select(selected);
}

fn duration_text(track: &Track) -> String {
    track
        .duration
        .map_or(String::new(), |d| fmt_time(f64::from(d)))
}

fn playing_row(row: Row<'_>, is_playing: bool) -> Row<'_> {
    if is_playing {
        row.style(Style::new().fg(Color::Green).add_modifier(Modifier::BOLD))
    } else {
        row
    }
}

fn title_cell(marker: &str, title: &str, liked: bool) -> Cell<'static> {
    let mut spans = Vec::new();
    if !marker.is_empty() {
        spans.push(Span::raw(format!("{marker} ")));
    }
    spans.push(Span::raw(title.to_string()));
    if liked {
        spans.push(Span::styled(format!(" {HEART}"), liked_style()));
    }
    Cell::from(Line::from(spans))
}

fn panel_header_style() -> Style {
    Style::new().fg(Color::Gray).add_modifier(Modifier::BOLD)
}

fn track_rows<'a>(
    tracks: impl IntoIterator<Item = &'a Track>,
    playing: Option<(&str, &'a str)>,
    show_album: bool,
    liked: &HashSet<&str>,
    panel: bool,
) -> Vec<Row<'a>> {
    tracks
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let is_playing = playing.is_some_and(|(id, _)| id == t.id);
            let marker = if is_playing {
                playing.map_or("", |p| p.1)
            } else {
                ""
            };
            if panel {
                let mut cells = vec![
                    Cell::from(t.artist.as_str()),
                    title_cell(marker, &t.title, liked.contains(t.id.as_str())),
                ];
                if show_album {
                    cells.push(Cell::from(t.album.as_deref().unwrap_or("")));
                }
                cells.push(Cell::from(duration_text(t)).style(dim()));
                return playing_row(Row::new(cells), is_playing);
            }
            let mut cells = vec![
                Cell::from(marker),
                heart_cell(liked, &t.id),
                Cell::from(format!("{:>3}", i + 1)).style(dim()),
                Cell::from(t.title.as_str()),
                Cell::from(t.artist.as_str()),
            ];
            if show_album {
                cells.push(Cell::from(t.album.as_deref().unwrap_or("")));
            }
            cells.push(
                Cell::from(t.duration.map_or(String::new(), |d| fmt_time(d as f64))).style(dim()),
            );
            let row = Row::new(cells);
            if is_playing {
                row.style(Style::new().fg(Color::Green).add_modifier(Modifier::BOLD))
            } else {
                row
            }
        })
        .collect()
}

fn track_table<'a>(
    rows: Vec<Row<'a>>,
    show_album: bool,
    block: Block<'a>,
    accent: Color,
    panel: bool,
) -> Table<'a> {
    if panel {
        let mut header = vec!["Artist", "Title"];
        let mut widths = vec![Constraint::Fill(2), Constraint::Fill(3)];
        if show_album {
            header.push("Album");
            widths.push(Constraint::Fill(2));
        }
        header.push("Time");
        // wide enough for "1:02:03"
        widths.push(Constraint::Length(7));
        return Table::new(rows, widths)
            .header(Row::new(header).style(panel_header_style()))
            .block(block)
            .column_spacing(2)
            .row_highlight_style(selected_style(accent))
            .highlight_symbol(CURSOR);
    }
    let mut header = vec!["", "", "  #", "Title", "Artist"];
    let mut widths = vec![
        Constraint::Length(2),
        Constraint::Length(2),
        Constraint::Length(4),
        Constraint::Fill(3),
        Constraint::Fill(2),
    ];
    if show_album {
        header.push("Album");
        widths.push(Constraint::Fill(2));
    }
    header.push("Time");
    widths.push(Constraint::Length(7));

    Table::new(rows, widths)
        .header(Row::new(header).style(header_style()))
        .block(block)
        .column_spacing(1)
        .row_highlight_style(selected_style(accent))
        .highlight_symbol(CURSOR)
}

fn empty_hint(f: &mut Frame, block: Block, area: Rect, lines: &[&str]) {
    let text: Vec<Line> = lines.iter().map(|l| Line::from(*l).style(dim())).collect();
    f.render_widget(
        Paragraph::new(text)
            .alignment(Alignment::Center)
            .block(block),
        area,
    );
}

fn draw_tracks(f: &mut Frame, app: &mut App, area: Rect, view: View) {
    let panel = app.panel_layout();
    let show_album = if panel {
        area.width >= 60
    } else {
        area.width >= 76 && view == View::Results
    };
    let now = playing_marker(app);
    let playing = now.as_ref().map(|(id, marker)| (id.as_str(), *marker));

    let (tracks, title) = match view {
        View::Queue => (&app.queue, " Queue ".to_string()),
        _ => (&app.results, format!(" {} ", app.results_title)),
    };
    let rows = app.visible_rows();
    let mut block = Block::bordered()
        .title(format!(
            "{title}({}) ",
            count_label(rows.len(), tracks.len())
        ))
        .border_style(Style::new().fg(app.accent));
    if let Some(line) = filter_line(app) {
        block = block.title_bottom(line);
    } else if !tracks.is_empty() {
        let keys: &[(&str, &str)] = if view == View::Queue {
            &[
                ("⏎", "play"),
                ("x", "remove"),
                ("J/K", "move"),
                ("/", "filter"),
                ("G", "menu"),
                ("?", "help"),
            ]
        } else {
            &[
                ("⏎", "play"),
                ("a", "queue"),
                ("G", "menu"),
                ("/", "search"),
                ("?", "help"),
            ]
        };
        if let Some(h) = hints(keys, area.width) {
            block = block.title_bottom(h);
        }
    }

    if tracks.is_empty() {
        let hint: &[&str] = if view == View::Queue {
            &[
                "",
                "The queue is empty.",
                "Press `a` on a search result to queue it.",
            ]
        } else {
            &[
                "",
                "No results yet.",
                "Press / and type a query, or use  :search \"daft punk\"",
            ]
        };
        return empty_hint(f, block, area, hint);
    }
    if rows.is_empty() {
        return empty_hint(f, block, area, &["", "No matches."]);
    }
    let liked = app.store.liked_ids();
    let shown = rows.iter().map(|&row| &tracks[row]);
    let table_rows = track_rows(shown, playing, show_album, &liked, panel);
    let table = track_table(table_rows, show_album, block, app.accent, panel);
    render_rows(f, table, area, &mut app.states[view.idx()], &rows);
}

fn clipped(text: &str, width: usize) -> String {
    truncate_cells(text, width)
}

fn draw_queue_sidebar(f: &mut Frame, app: &App, area: Rect) {
    let mut block = Block::bordered()
        .title(format!(" Queue ({}) ", app.queue.len()))
        .border_style(Style::new().fg(app.accent));
    if let Some(h) = hints(&[("gq", "full queue")], area.width) {
        block = block.title_bottom(h);
    }

    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let text_width = inner.width.saturating_sub(1) as usize;
    let mut lines = Vec::new();
    let current = app.now_track();
    if let Some(track) = current {
        let label = if app.play_state == PlayState::Stopped {
            " Selected"
        } else {
            " Now playing"
        };
        lines.push(Line::styled(label, Style::new().fg(app.accent).bold()));
        lines.push(Line::styled(
            format!("  {}", clipped(&track.title, text_width.saturating_sub(2))),
            Style::new().fg(Color::White).bold(),
        ));
        lines.push(Line::styled(
            format!("  {}", clipped(&track.artist, text_width.saturating_sub(2))),
            dim(),
        ));
    } else {
        lines.push(Line::styled(" Nothing playing", dim()));
    }

    lines.push(Line::raw(""));
    lines.push(Line::styled(" Up next", header_style()));

    let current_queue_index = app.current.filter(|&i| {
        app.queue
            .get(i)
            .zip(current)
            .is_some_and(|(queued, now)| queued.id == now.id)
    });
    let upcoming = app
        .queue
        .iter()
        .enumerate()
        .filter(|(i, _)| current_queue_index.is_none_or(|current| *i > current));

    let mut shown = 0usize;
    for (i, track) in upcoming {
        if lines.len() >= inner.height as usize {
            break;
        }
        shown += 1;
        lines.push(Line::from(vec![
            Span::styled(format!(" {:>2} ", i + 1), dim()),
            Span::styled(
                clipped(&track.title, text_width.saturating_sub(5)),
                Style::new().fg(Color::Gray),
            ),
        ]));
    }
    if shown == 0 {
        lines.push(Line::styled(" No queued tracks", dim()));
    }

    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

fn draw_history(f: &mut Frame, app: &mut App, area: Rect, most_played: bool) {
    let entries = app.history_data.sorted(most_played);
    let title = if most_played {
        " Most Played "
    } else {
        " Recently Played "
    };
    let mut block = Block::bordered()
        .title(format!("{title}({}) ", entries.len()))
        .border_style(Style::new().fg(app.accent));
    if !entries.is_empty() {
        if let Some(h) = hints(
            &[("⏎", "play"), ("a", "queue"), ("G", "menu"), ("?", "help")],
            area.width,
        ) {
            block = block.title_bottom(h);
        }
    }
    if entries.is_empty() {
        return empty_hint(
            f,
            block,
            area,
            &[
                "",
                "No listening history yet.",
                "Play a song to start building it.",
            ],
        );
    }

    let panel = app.panel_layout();
    let show_album = area.width >= if panel { 60 } else { 88 };
    let now = playing_marker(app);
    let playing = now.as_ref().map(|(id, marker)| (id.as_str(), *marker));
    let liked = app.store.liked_ids();
    let mut rows = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        let track = &entry.track;
        let is_playing = playing.is_some_and(|(id, _)| id == track.id);
        let marker = if is_playing {
            playing.map_or("", |p| p.1)
        } else {
            ""
        };
        let mut cells = if panel {
            vec![
                Cell::from(track.artist.as_str()),
                title_cell(marker, &track.title, liked.contains(track.id.as_str())),
            ]
        } else {
            vec![
                Cell::from(marker),
                heart_cell(&liked, &track.id),
                Cell::from(format!("{:>3}", i + 1)).style(dim()),
                Cell::from(track.title.as_str()),
                Cell::from(track.artist.as_str()),
            ]
        };
        if show_album {
            cells.push(Cell::from(track.album.as_deref().unwrap_or("")));
        }
        cells.push(Cell::from(duration_text(track)).style(dim()));
        cells.push(Cell::from(format!("{}", entry.play_count)).style(dim()));
        let row = Row::new(cells);
        rows.push(if is_playing {
            row.style(Style::new().fg(Color::Green).add_modifier(Modifier::BOLD))
        } else {
            row
        });
    }
    let (mut header, mut widths) = if panel {
        (
            vec!["Artist", "Title"],
            vec![Constraint::Fill(2), Constraint::Fill(3)],
        )
    } else {
        (
            vec!["", "", "  #", "Title", "Artist"],
            vec![
                Constraint::Length(2),
                Constraint::Length(2),
                Constraint::Length(4),
                Constraint::Fill(3),
                Constraint::Fill(2),
            ],
        )
    };
    if show_album {
        header.push("Album");
        widths.push(Constraint::Fill(2));
    }
    header.extend(["Time", "Plays"]);
    widths.extend([Constraint::Length(7), Constraint::Length(7)]);
    let table = Table::new(rows, widths)
        .header(Row::new(header).style(if panel {
            panel_header_style()
        } else {
            header_style()
        }))
        .block(block)
        .column_spacing(1)
        .row_highlight_style(selected_style(app.accent))
        .highlight_symbol(CURSOR);
    f.render_stateful_widget(
        table,
        area,
        &mut app.states[if most_played {
            View::MostPlayed.idx()
        } else {
            View::RecentlyPlayed.idx()
        }],
    );
}

fn draw_open_playlist(f: &mut Frame, app: &mut App, area: Rect, name: &str) {
    let now = playing_marker(app);
    let playing = now.as_ref().map(|(id, marker)| (id.as_str(), *marker));

    let Some(tracks) = app.store.playlists.get(name) else {
        return;
    };
    let rows = app.visible_rows();
    let mut block = Block::bordered()
        .title(format!(
            " {name} ({}) ",
            count_label(rows.len(), tracks.len())
        ))
        .border_style(Style::new().fg(app.accent));
    if let Some(line) = filter_line(app) {
        block = block.title_bottom(line);
    } else if !tracks.is_empty() {
        let keys = [
            ("⏎", "play"),
            ("a", "queue"),
            ("x", "remove"),
            ("/", "filter"),
            ("G", "menu"),
            ("←", "back"),
        ];
        if let Some(h) = hints(&keys, area.width) {
            block = block.title_bottom(h);
        }
    }
    if tracks.is_empty() {
        return empty_hint(
            f,
            block,
            area,
            &[
                "",
                "This playlist is empty.",
                "Add songs with  :addto \"name\"  from Results or Queue.",
            ],
        );
    }
    if rows.is_empty() {
        return empty_hint(f, block, area, &["", "No matches."]);
    }
    let panel = app.panel_layout();
    let show_album = area.width >= if panel { 60 } else { 76 };
    let liked = app.store.liked_ids();
    let shown = rows.iter().map(|&row| &tracks[row]);
    let table_rows = track_rows(shown, playing, show_album, &liked, panel);
    let table = track_table(table_rows, show_album, block, app.accent, panel);
    render_rows(f, table, area, &mut app.pl_state, &rows);
}

fn draw_playlists(f: &mut Frame, app: &mut App, area: Rect) {
    if app.in_playlist() {
        if let Some(name) = app.open.clone() {
            return draw_open_playlist(f, app, area, &name);
        }
    }
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(35), Constraint::Percentage(65)]).areas(area);

    let rows = app.visible_rows();
    let mut block = Block::bordered()
        .title(format!(
            " Playlists ({}) ",
            count_label(rows.len(), app.store.playlists.len())
        ))
        .border_style(Style::new().fg(app.accent));
    if let Some(line) = filter_line(app) {
        block = block.title_bottom(line);
    } else if !app.store.playlists.is_empty() {
        let keys = [("⏎", "load"), ("→", "open"), ("/", "filter"), ("G", "menu")];
        if let Some(h) = hints(&keys, left.width) {
            block = block.title_bottom(h);
        }
    }

    if rows.is_empty() {
        let hint: &[&str] = if app.store.playlists.is_empty() {
            &[
                "",
                "No playlists yet.",
                "Queue some songs, then",
                ":save \"name\"",
            ]
        } else {
            &["", "No matches."]
        };
        empty_hint(f, block, left, hint);
        let b = Block::bordered().title(" Preview ").border_style(dim());
        f.render_widget(b, right);
        return;
    }

    let names = app.store.names();
    let table_rows: Vec<Row> = rows
        .iter()
        .enumerate()
        .map(|(position, &row)| {
            let name = names[row];
            let count = app.store.playlists.get(name).map_or(0, Vec::len);
            let name_cell = if name == LIKED_SONGS {
                Cell::from(Line::from(vec![
                    Span::styled(format!("{HEART} "), liked_style()),
                    Span::raw(name),
                ]))
            } else {
                Cell::from(name)
            };
            Row::new(vec![
                Cell::from(format!("{:>2}", position + 1)).style(dim()),
                name_cell,
                Cell::from(count.to_string()).style(dim()),
            ])
        })
        .collect();
    let table = Table::new(
        table_rows,
        [
            Constraint::Length(3),
            Constraint::Fill(1),
            Constraint::Length(5),
        ],
    )
    .header(Row::new(vec!["", "Name", "Songs"]).style(header_style()))
    .block(block)
    .row_highlight_style(selected_style(app.accent))
    .highlight_symbol(CURSOR);
    render_rows(
        f,
        table,
        left,
        &mut app.states[View::Playlists.idx()],
        &rows,
    );

    let sel = app.selected();
    let preview_block = Block::bordered().title(" Preview ").border_style(dim());
    match app
        .playlist_name(sel)
        .and_then(|n| app.store.playlists.get(&n))
    {
        Some(tracks) if !tracks.is_empty() => {
            let show_album = right.width >= 70;
            let liked = app.store.liked_ids();
            let panel = app.panel_layout();
            let rows = track_rows(tracks, None, show_album, &liked, panel);
            f.render_widget(
                track_table(rows, show_album, preview_block, app.accent, panel),
                right,
            );
        }
        _ => f.render_widget(preview_block, right),
    }
}

const BARS: [&str; 8] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

fn gradient(_t: f64, accent: Color) -> Color {
    accent
}

fn wave(tick: usize, i: usize) -> f64 {
    let (t, x) = (tick as f64, i as f64);
    (((t * 0.45 + x * 1.3).sin() + (t * 0.23 + x * 2.1).sin()) / 4.0 + 0.5).clamp(0.0, 1.0)
}

fn volume_bar(volume: u8, cells: usize, accent: Color) -> Vec<Span<'static>> {
    let fill = ((usize::from(volume) * cells) + 50) / 100;
    let mut spans: Vec<Span<'static>> = (0..cells)
        .map(|i| {
            if i < fill.min(cells) {
                Span::styled(
                    "━",
                    Style::new().fg(gradient(i as f64 / cells as f64, accent)),
                )
            } else {
                Span::styled("─", dim())
            }
        })
        .collect();
    spans.push(Span::styled(
        format!(" {volume:>3}%"),
        Style::new().fg(Color::Gray),
    ));
    spans
}

fn equalizer(app: &App, n: usize) -> Vec<Span<'static>> {
    (0..n)
        .map(|i| {
            let x = i as f64;
            let level = match app.play_state {
                PlayState::Playing => (wave(app.tick, i) * 7.0).round() as usize,
                _ => 0,
            };
            let color = if app.play_state == PlayState::Playing {
                gradient(x / n as f64, app.accent)
            } else {
                Color::DarkGray
            };
            Span::styled(BARS[level], Style::new().fg(color))
        })
        .collect()
}

fn draw_now_playing(f: &mut Frame, app: &App, area: Rect) {
    let active = app.play_state != PlayState::Stopped;
    let mut block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if active { app.accent } else { Color::DarkGray }))
        .title(Line::from(vec![
            Span::styled(" ♪ ", Style::new().fg(app.accent).bold()),
            Span::styled("Now Playing ", Style::new().fg(app.accent).bold()),
        ]));

    let mut pending = String::new();
    if let Some(c) = app.count {
        pending.push_str(&c.to_string());
    }
    for key in &app.pending {
        pending.push_str(&key.to_string());
    }
    if !pending.is_empty() {
        block = block.title_bottom(
            Line::styled(
                format!(" {pending} "),
                Style::new().fg(Color::Yellow).bold(),
            )
            .right_aligned(),
        );
    }

    let inner = block.inner(area);
    f.render_widget(block, area);
    let [l1, l2] = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(inner);

    let on = Style::new().fg(app.accent).bold();
    let mut flags = vec![
        Span::styled("⇄", if app.shuffle { on } else { dim() }),
        Span::raw("  "),
        Span::styled(
            match app.repeat {
                crate::model::RepeatMode::Off => "↻".to_string(),
                m => format!("↻ {}", m.label()),
            },
            if app.repeat != crate::model::RepeatMode::Off {
                on
            } else {
                dim()
            },
        ),
    ];
    if let Some(label) = app.sleep_label() {
        flags.push(Span::raw("   "));
        flags.push(Span::styled(format!("sleep {label}"), on));
    }
    flags.push(Span::raw("   "));
    flags.push(Span::styled("vol ", dim()));
    flags.extend(volume_bar(app.volume, 5, app.accent));
    flags.push(Span::raw(" "));
    let flags_w: usize = flags.iter().map(|s| s.content.chars().count()).sum();
    let [title_area, flags_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(flags_w as u16)]).areas(l1);
    f.render_widget(Paragraph::new(Line::from(flags)), flags_area);

    let mut spans: Vec<Span> = vec![Span::raw(" ")];
    match app.play_state {
        PlayState::Loading => spans.push(Span::styled(
            format!("{}      ", SPINNER[app.tick % SPINNER.len()]),
            Style::new().fg(Color::Yellow),
        )),
        PlayState::Playing => {
            spans.extend(equalizer(app, 6));
            spans.push(Span::raw(" "));
        }
        PlayState::Paused => {
            spans.push(Span::styled("⏸ ", Style::new().fg(Color::Yellow)));
            spans.push(Span::raw("     "));
        }
        _ => {}
    }
    spans.push(Span::raw(" "));
    match (app.now_track(), active) {
        (Some(t), true) => {
            spans.push(Span::styled(
                t.title.clone(),
                Style::new().fg(Color::White).bold(),
            ));
            spans.push(Span::styled("  ·  ", dim()));
            spans.push(Span::styled(t.artist.clone(), Style::new().fg(app.accent)));
            if app.store.is_liked(&t.id) {
                spans.push(Span::styled(format!("  {HEART}"), liked_style()));
            }
        }
        (Some(t), false) => spans.push(Span::styled(
            format!("Last played: {} — {}", t.title, t.artist),
            dim(),
        )),
        _ => spans.push(Span::styled("Nothing playing  ·  press / to search", dim())),
    }
    f.render_widget(Paragraph::new(Line::from(spans)), title_area);

    let left = format!(" {} ", fmt_time(app.position));
    let right = format!(
        " {} ",
        if app.duration > 0.0 {
            fmt_time(app.duration)
        } else {
            "--:--".into()
        }
    );
    let bar_w = (l2.width as usize).saturating_sub(left.chars().count() + right.chars().count());
    let ratio = if app.duration > 0.0 {
        (app.position / app.duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let head = ((ratio * bar_w as f64) as usize).min(bar_w.saturating_sub(1));
    let mut line = vec![Span::styled(left, Style::new().fg(Color::Gray))];
    for i in 0..bar_w {
        line.push(if !active || app.duration <= 0.0 {
            Span::styled("─", dim())
        } else if i < head {
            Span::styled(
                "━",
                Style::new().fg(gradient(i as f64 / bar_w.max(1) as f64, app.accent)),
            )
        } else if i == head {
            Span::styled("●", Style::new().fg(Color::White).bold())
        } else {
            Span::styled("─", dim())
        });
    }
    line.push(Span::styled(right, Style::new().fg(Color::Gray)));
    f.render_widget(Paragraph::new(Line::from(line)), l2);
}

fn draw_lyrics_header(f: &mut Frame, app: &App, area: Rect) {
    let unsynced = matches!(&app.lyrics, LyricsState::Ready(l) if !l.synced);
    // the stage and card views stay clean, so they skip the "Drift · ..." title
    let show_title = !matches!(app.mode, Mode::LyricsStage | Mode::LyricsCard);
    let mut title = Vec::new();
    if show_title {
        title.push(Span::styled(" Drift", Style::new().fg(app.accent).bold()));
        title.push(Span::styled(
            match app.mode {
                Mode::LyricsArtwork => "  ·  Lyrics / cover",
                _ => "  ·  Lyrics",
            },
            dim(),
        ));
    }
    if unsynced {
        // still worth knowing about, even without the title
        let note = if show_title {
            "  ·  not synced"
        } else {
            " not synced"
        };
        title.push(Span::styled(note, dim()));
    }
    f.render_widget(Paragraph::new(Line::from(title)), area);

    let mut keys = vec![
        ("space", "pause"),
        ("h l", "seek"),
        ("n N", "skip"),
        ("+ -", "volume"),
        ("s r", "shuffle/repeat"),
    ];
    if unsynced {
        keys.insert(0, ("j k", "scroll"));
    }
    keys.push((
        "F",
        match app.mode {
            Mode::Lyrics => "cover view",
            Mode::LyricsArtwork => "stage view",
            Mode::LyricsStage => "card view",
            _ => "close",
        },
    ));
    keys.push(("Esc", "close"));
    if let Some(h) = hints(&keys, area.width.saturating_sub(30)) {
        f.render_widget(Paragraph::new(h), area);
    }
}

fn draw_lyrics_artwork(f: &mut Frame, app: &mut App, area: Rect) {
    let [track, lyrics] =
        Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)])
            .horizontal_margin(3)
            .spacing(4)
            .areas(area);
    draw_cover_track(f, app, track);
    draw_lyrics(f, app, lyrics, LyricsLayout::Cover);
}

/* Third fullscreen view: a centered "now playing poster". Cover on top, then
the title, artist and progress bar, and a small window of lyrics below it
with the current line in the middle. Whatever doesn't fit is dropped: the
cover goes first, then the lyric window shrinks. */
fn draw_lyrics_stage(f: &mut Frame, app: &mut App, area: Rect) {
    if area.is_empty() {
        return;
    }
    let Some(track) = app
        .now_track()
        .filter(|_| app.play_state != PlayState::Stopped)
        .cloned()
    else {
        // draw_lyrics prints the "Nothing playing" notice
        draw_lyrics(f, app, area, LyricsLayout::Stage);
        return;
    };

    // title, artist, gap, bar, times, rule
    const TEXT_ROWS: u16 = 6;
    let col_w = area.width.saturating_sub(6).clamp(1, 60);
    let lyric_h = area.height.saturating_sub(TEXT_ROWS).min(5);
    // one more row for the gap under the cover; cells are twice as tall as
    // wide, so a square cover is at most col_w / 2 rows
    let room = area.height.saturating_sub(TEXT_ROWS + lyric_h + 1);
    let art_h = room.min(col_w / 2).min(16);
    let art_h = if art_h >= 4 { art_h } else { 0 };
    let gap = u16::from(art_h > 0);
    let total = (art_h + gap + TEXT_ROWS + lyric_h).min(area.height);
    let col = Rect::new(
        area.x + (area.width - col_w) / 2,
        area.y + (area.height - total) / 2,
        col_w,
        total,
    );
    let [art, _, title_row, artist_row, _, bar_row, time_row, rule_row, lyric_area] =
        Layout::vertical([
            Constraint::Length(art_h),
            Constraint::Length(gap),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(lyric_h),
        ])
        .areas(col);

    // the cover and the progress bar share a width, narrower than the lyrics
    let info_w = (art_h * 2).max(30).min(col_w);
    let info_x = col.x + (col_w - info_w) / 2;
    let narrow = |r: Rect| Rect::new(info_x, r.y, info_w, r.height);

    draw_cover_art(f, app, &track.id, narrow(art), col);

    // title, centered, with the heart just after it
    let title = truncate_cells(&track.title, (title_row.width as usize).saturating_sub(4));
    let title_w = title.chars().count() as u16;
    f.render_widget(
        Paragraph::new(Line::styled(title, Style::new().fg(Color::White).bold()))
            .alignment(Alignment::Center),
        title_row,
    );
    if title_row.width >= 16 {
        let heart_x = title_row.x + (title_row.width - title_w) / 2 + title_w + 2;
        if heart_x < title_row.right() {
            let heart = if app.store.is_liked(&track.id) {
                Span::styled(HEART, liked_style())
            } else {
                Span::styled("♡", Style::new().fg(Color::Gray))
            };
            f.render_widget(
                Paragraph::new(Line::from(heart)),
                Rect::new(heart_x, title_row.y, 1, 1),
            );
        }
    }

    // artist in the accent color, album dimmed
    let width = artist_row.width as usize;
    let artists = truncate_cells(&track.artist_names().join(", "), width);
    let left = width.saturating_sub(artists.chars().count());
    let mut by_line = vec![Span::styled(artists, Style::new().fg(app.accent))];
    if let Some(album) = track.album.as_deref().filter(|a| !a.is_empty()) {
        if left > 4 {
            by_line.push(Span::styled(
                truncate_cells(&format!(" · {album}"), left),
                dim(),
            ));
        }
    }
    f.render_widget(
        Paragraph::new(Line::from(by_line)).alignment(Alignment::Center),
        artist_row,
    );

    draw_progress(f, app, &track, narrow(bar_row), narrow(time_row));

    if lyric_h > 0 {
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("─── ", dim()),
                Span::styled("♪", Style::new().fg(app.accent)),
                Span::styled(" ───", dim()),
            ]))
            .alignment(Alignment::Center),
            rule_row,
        );
    }
    draw_lyrics(f, app, lyric_area, LyricsLayout::Stage);
}

/* Fourth fullscreen view: a wide "now playing card". The cover sits on the
left; on the right are the playback state, the title, artist, album, a
divider, a small window of lyrics and the progress bar. When the window is too small for that (or
nothing is playing) it falls back to the stage view. */
fn draw_lyrics_card(f: &mut Frame, app: &mut App, area: Rect) {
    let avail_w = area.width.saturating_sub(4).min(110);
    // cells are twice as tall as wide, so a square cover is 2 * rows wide;
    // keep at least 32 columns for the text next to it
    let rows = area
        .height
        .saturating_sub(2)
        .min(18)
        .min(avail_w.saturating_sub(3 + 32) / 2);
    let track = app
        .now_track()
        .filter(|_| app.play_state != PlayState::Stopped)
        .cloned();
    let Some(track) = track.filter(|_| rows >= 12) else {
        draw_lyrics_stage(f, app, area);
        return;
    };

    let text_w = (avail_w - rows * 2 - 3).min(60);
    let card_w = rows * 2 + 3 + text_w;
    let card = Rect::new(
        area.x + (area.width - card_w) / 2,
        area.y + (area.height - rows) / 2,
        card_w,
        rows,
    );
    let [art, _, info] = Layout::horizontal([
        Constraint::Length(rows * 2),
        Constraint::Length(3),
        Constraint::Length(text_w),
    ])
    .areas(card);
    draw_cover_art(f, app, &track.id, art, art);

    let [state_row, _, title_row, artist_row, album_row, rule_row, lyrics, _, bar_row, time_row] =
        Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(info);

    // what the player is doing, with the same glyphs as the player bar
    let (marker, word, marker_style) = match app.play_state {
        PlayState::Paused => ("⏸", "PAUSED", Style::new().fg(Color::Yellow)),
        PlayState::Loading => ("…", "LOADING", dim()),
        _ => ("▶", "PLAYING", Style::new().fg(app.accent)),
    };
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(marker, marker_style),
            Span::styled(format!("  {word}"), dim()),
        ])),
        state_row,
    );

    // title on the left, heart on the right edge
    let [title_area, heart_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(2)]).areas(title_row);
    f.render_widget(
        Paragraph::new(Line::styled(
            truncate_cells(&track.title, title_area.width as usize),
            Style::new().fg(Color::White).bold(),
        )),
        title_area,
    );
    let heart = if app.store.is_liked(&track.id) {
        Span::styled(HEART, liked_style())
    } else {
        Span::styled("♡", Style::new().fg(Color::Gray))
    };
    f.render_widget(
        Paragraph::new(Line::from(heart)).alignment(Alignment::Right),
        heart_area,
    );

    f.render_widget(
        Paragraph::new(Line::styled(
            truncate_cells(&track.artist_names().join(", "), artist_row.width as usize),
            Style::new().fg(Color::Gray),
        )),
        artist_row,
    );
    if let Some(album) = track.album.as_deref().filter(|a| !a.is_empty()) {
        f.render_widget(
            Paragraph::new(Line::styled(
                truncate_cells(album, album_row.width as usize),
                dim().italic(),
            )),
            album_row,
        );
    }

    // divider: a short accent stub on a dim line
    let stub = 6.min(rule_row.width as usize);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("━".repeat(stub), Style::new().fg(app.accent)),
            Span::styled(
                "─".repeat((rule_row.width as usize).saturating_sub(stub)),
                dim(),
            ),
        ])),
        rule_row,
    );

    draw_lyrics(f, app, lyrics, LyricsLayout::Card);
    draw_progress(f, app, &track, bar_row, time_row);
}

/* Average color of one cell in a gw x gh grid laid over the image. */
fn sample_color(img: &image::RgbImage, gx: u32, gy: u32, gw: u32, gh: u32) -> Color {
    let (w, h) = img.dimensions();
    let x0 = (gx * w / gw).min(w - 1);
    let x1 = ((gx + 1) * w / gw).clamp(x0 + 1, w);
    let y0 = (gy * h / gh).min(h - 1);
    let y1 = ((gy + 1) * h / gh).clamp(y0 + 1, h);
    let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let [pr, pg, pb] = img.get_pixel(x, y).0;
            r += u32::from(pr);
            g += u32::from(pg);
            b += u32::from(pb);
            n += 1;
        }
    }
    let n = n.max(1);
    Color::Rgb((r / n) as u8, (g / n) as u8, (b / n) as u8)
}

/* Fallback for terminals with no image protocol. Every cell shows two
pixels stacked on top of each other (upper half block: fg is the top
one, bg is the bottom one). It's blocky, but you can still tell what the
cover is. */
fn draw_cover_blocks(f: &mut Frame, img: &image::RgbImage, area: Rect) {
    if area.is_empty() || img.width() == 0 || img.height() == 0 {
        return;
    }
    // cells are about twice as tall as wide, so square = 2 columns per row
    let cols = area.width.min(area.height.saturating_mul(2));
    let rows = cols / 2;
    if rows == 0 {
        return;
    }
    let x0 = area.x + (area.width - cols) / 2;
    let y0 = area.y + (area.height - rows) / 2;
    let (gw, gh) = (u32::from(cols), u32::from(rows) * 2);
    let buf = f.buffer_mut();
    for cy in 0..rows {
        for cx in 0..cols {
            let top = sample_color(img, u32::from(cx), u32::from(cy) * 2, gw, gh);
            let bottom = sample_color(img, u32::from(cx), u32::from(cy) * 2 + 1, gw, gh);
            buf[(x0 + cx, y0 + cy)]
                .set_symbol("▀")
                .set_fg(top)
                .set_bg(bottom);
        }
    }
}

/* Cut text down to `max` cells and add an ellipsis if anything got lost. */
/* On-screen width of `text` in terminal cells (CJK and emoji take two). */
fn cell_width(text: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(text)
}

fn truncate_cells(text: &str, max: usize) -> String {
    if cell_width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    // leave one cell for the ellipsis
    let budget = max - 1;
    let mut used = 0;
    let mut out = String::new();
    for c in text.chars() {
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w > budget {
            break;
        }
        used += w;
        out.push(c);
    }
    out.push('…');
    out
}

/* Thin progress bar with a little knob at the current spot. */
fn thin_bar(width: usize, ratio: f64, accent: Color) -> Line<'static> {
    let width = width.max(1);
    let ratio = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let head = ((ratio * width as f64) as usize).min(width - 1);
    let spans: Vec<Span<'static>> = (0..width)
        .map(|i| {
            if i < head {
                Span::styled("━", Style::new().fg(accent))
            } else if i == head {
                Span::styled("●", Style::new().fg(Color::White).bold())
            } else {
                Span::styled("─", dim())
            }
        })
        .collect();
    Line::from(spans)
}

fn detach_sixel(f: &mut Frame, area: Rect) -> Option<SixelImage> {
    let buf = f.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            if cell.symbol().contains('\x1b') {
                let data = cell.symbol().to_owned();
                cell.set_symbol(" ");
                cell.set_diff_option(ratatui::buffer::CellDiffOption::Skip);
                return Some(SixelImage { x, y, data });
            }
        }
    }
    None
}

/* Draws the cover into `art`. If there's nothing to show yet, prints a short
message across the whole `column` instead, so it doesn't wrap in the
narrow art box. */
fn draw_cover_art(f: &mut Frame, app: &mut App, track_id: &str, art: Rect, column: Rect) {
    // a cover only counts if it belongs to the song playing right now
    let fresh = app.cover_id.as_deref() == Some(track_id);
    if let Some(cover) = app.cover.as_mut().filter(|_| fresh) {
        if art.is_empty() {
            return;
        }
        let fit = cover.size_for(Resize::Fit(None), art);
        // the fitted image can be smaller than the box, so center it
        let image_area = Rect::new(
            art.x + art.width.saturating_sub(fit.width) / 2,
            art.y + art.height.saturating_sub(fit.height) / 2,
            fit.width.min(art.width),
            fit.height.min(art.height),
        );
        f.render_stateful_widget(StatefulImage::default(), image_area, cover);
        let is_sixel = app
            .image_picker
            .as_ref()
            .is_some_and(|picker| picker.protocol_type() == ProtocolType::Sixel);
        if is_sixel {
            app.sixel = detach_sixel(f, image_area);
        }
        return;
    }
    if let Some(thumb) = app.cover_thumb.as_ref().filter(|_| fresh) {
        draw_cover_blocks(f, thumb, art);
        return;
    }
    if art.is_empty() {
        return;
    }
    let message = if app.cover_loading || !fresh {
        "Loading cover…"
    } else {
        "Cover art unavailable"
    };
    f.render_widget(
        Paragraph::new(message)
            .style(dim())
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        Rect::new(column.x, art.y, column.width, art.height),
    );
}

/* Title (with the heart and menu glyphs on the right) and "artist — album". */
fn draw_track_text(f: &mut Frame, track: &Track, liked: bool, title_row: Rect, artist_row: Rect) {
    // skip the glyphs when there's barely any room
    let side = if title_row.width >= 16 { 6 } else { 0 };
    let [title_area, side_area] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(side)]).areas(title_row);
    f.render_widget(
        Paragraph::new(Line::styled(
            truncate_cells(&track.title, title_area.width as usize),
            Style::new().fg(Color::White).bold(),
        )),
        title_area,
    );
    if side > 0 {
        let heart = if liked {
            Span::styled(HEART, liked_style())
        } else {
            Span::styled("♡", Style::new().fg(Color::Gray))
        };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                heart,
                Span::styled("  ···", Style::new().fg(Color::Gray)),
            ]))
            .alignment(Alignment::Right),
            side_area,
        );
    }

    let mut by_line = track.artist_names().join(", ");
    if let Some(album) = track.album.as_deref().filter(|a| !a.is_empty()) {
        by_line.push_str(" — ");
        by_line.push_str(album);
    }
    f.render_widget(
        Paragraph::new(Line::styled(
            truncate_cells(&by_line, artist_row.width as usize),
            dim(),
        )),
        artist_row,
    );
}

fn track_duration(app: &App, track: &Track) -> f64 {
    if app.duration.is_finite() && app.duration > 0.0 {
        app.duration
    } else {
        track.duration.map_or(0.0, f64::from)
    }
}

/* Progress bar, with elapsed time on the left and time left on the right. */
fn draw_progress(f: &mut Frame, app: &App, track: &Track, bar_row: Rect, time_row: Rect) {
    // the player doesn't always know the length yet, fall back to the track's
    let duration = track_duration(app, track);
    let position = app.position.max(0.0);
    let ratio = if duration > 0.0 {
        (position / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    f.render_widget(
        Paragraph::new(thin_bar(bar_row.width as usize, ratio, app.accent)),
        bar_row,
    );

    let remaining = if duration > 0.0 {
        format!("-{}", fmt_time((duration - position).max(0.0)))
    } else {
        "--:--".to_string()
    };
    let [elapsed_area, _, remaining_area] = Layout::horizontal([
        Constraint::Length(8),
        Constraint::Min(0),
        Constraint::Length(8),
    ])
    .areas(time_row);
    f.render_widget(
        Paragraph::new(fmt_time(position)).style(dim()),
        elapsed_area,
    );
    f.render_widget(
        Paragraph::new(remaining)
            .style(dim())
            .alignment(Alignment::Right),
        remaining_area,
    );
}

/* Left column of the cover view. Everything is stacked and centered
vertically: cover, gap, title, artist, progress bar, times. */
fn draw_cover_track(f: &mut Frame, app: &mut App, area: Rect) {
    if area.is_empty() {
        return;
    }
    let Some(track) = app
        .now_track()
        .filter(|_| app.play_state != PlayState::Stopped)
        .cloned()
    else {
        f.render_widget(Paragraph::new("Nothing playing").style(dim()), area);
        return;
    };

    // gap under the cover + title + artist + progress + times
    const INFO_ROWS: u16 = 5;
    // Cells are about twice as tall as wide, so a square cover can't be
    // taller than width / 2. Take 3/4 of that so it doesn't hog the column,
    // and drop the cover completely when the terminal is really short.
    let max_art = area.height.saturating_sub(INFO_ROWS).min(area.width / 2);
    let art_h = if max_art >= 4 { max_art * 3 / 4 } else { 0 };
    let used = if art_h > 0 {
        art_h + INFO_ROWS
    } else {
        INFO_ROWS - 1
    };
    let total = used.min(area.height);
    // the text below lines up with the cover's edges
    let stack_w = if art_h > 0 {
        (art_h * 2).min(area.width)
    } else {
        area.width
    };
    let stack = Rect::new(
        area.x + (area.width - stack_w) / 2,
        area.y + (area.height - total) / 2,
        stack_w,
        total,
    );
    let gap = u16::from(art_h > 0);
    let [art, _, title_row, artist_row, bar_row, time_row] = Layout::vertical([
        Constraint::Length(art_h),
        Constraint::Length(gap),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(stack);

    let liked = app.store.is_liked(&track.id);
    draw_cover_art(f, app, &track.id, art, area);
    draw_track_text(f, &track, liked, title_row, artist_row);
    draw_progress(f, app, &track, bar_row, time_row);
}

fn spotlight_style(color: Color, bg: Option<Color>) -> Style {
    let style = Style::new().fg(color).bold();
    bg.map_or(style, |bg| style.bg(bg))
}

fn lyric_rows(
    lyrics: &Lyrics,
    position: f64,
    width: usize,
    roomy: bool,
    fade: bool,
    accent: Color,
) -> (Vec<Line<'static>>, Option<usize>) {
    let active = lyrics.active(position);
    let mut rows: Vec<Line<'static>> = Vec::new();
    let mut focus = None;
    for (i, line) in lyrics.lines.iter().enumerate() {
        let is_active = active == Some(i);
        let bg = (is_active && roomy).then_some(LYRIC_HIGHLIGHT_BG);
        let wrap_width = if bg.is_some() {
            width.saturating_sub(4).max(1)
        } else {
            width
        };
        let parts = wrap_words(&line.text, wrap_width);
        if is_active {
            if roomy {
                rows.push(Line::raw(""));
            }
            focus = Some(rows.len() + parts.len().max(1) / 2);
        }
        if parts.is_empty() {
            if is_active {
                let mut spans = Vec::new();
                if let Some(bg) = bg {
                    spans.push(Span::styled("  ", Style::new().bg(bg)));
                }
                spans.push(Span::styled("♪", spotlight_style(accent, bg)));
                if let Some(bg) = bg {
                    spans.push(Span::styled("  ", Style::new().bg(bg)));
                }
                rows.push(Line::from(spans));
            } else {
                rows.push(Line::raw(""));
            }
            if roomy {
                rows.push(Line::raw(""));
                if is_active {
                    rows.push(Line::raw(""));
                }
            }
            continue;
        }
        if is_active {
            let total: usize = parts.iter().map(|p| p.chars().count()).sum();
            let mut fill = (lyrics.progress(i, position) * total as f64).round() as usize;
            for part in parts {
                let done = fill.min(part.chars().count());
                fill -= done;
                let sung: String = part.chars().take(done).collect();
                let rest: String = part.chars().skip(done).collect();
                let mut spans = Vec::new();
                if let Some(bg) = bg {
                    spans.push(Span::styled("  ", Style::new().bg(bg)));
                }
                spans.push(Span::styled(sung, spotlight_style(accent, bg)));
                spans.push(Span::styled(rest, spotlight_style(Color::White, bg)));
                if let Some(bg) = bg {
                    spans.push(Span::styled("  ", Style::new().bg(bg)));
                }
                rows.push(Line::from(spans));
            }
        } else {
            let ahead = active.map_or(i as isize + 1, |a| i as isize - a as isize);
            let style = if fade && lyrics.synced && active.is_some() {
                // closest lines stay readable, the rest fade out with distance
                match ahead.unsigned_abs() {
                    0..=1 => Style::new().fg(Color::Gray),
                    2 => Style::new().fg(Color::DarkGray),
                    _ => Style::new().fg(Color::DarkGray).add_modifier(Modifier::DIM),
                }
            } else {
                let color = match (lyrics.synced, ahead) {
                    (false, _) | (_, 1..=2) => Color::Gray,
                    _ => Color::DarkGray,
                };
                Style::new().fg(color)
            };
            rows.extend(parts.into_iter().map(|p| Line::styled(p, style)));
        }
        if roomy {
            rows.push(Line::raw(""));
            if is_active {
                rows.push(Line::raw(""));
            }
        }
    }
    (rows, focus)
}

fn draw_lyrics(f: &mut Frame, app: &mut App, area: Rect, layout: LyricsLayout) {
    let full = layout != LyricsLayout::Panel;
    let inner = if matches!(
        layout,
        LyricsLayout::Cover | LyricsLayout::Stage | LyricsLayout::Card | LyricsLayout::Side
    ) {
        area
    } else if full {
        let w = area.width.saturating_sub(4).min(76);
        Rect {
            x: area.x + (area.width - w) / 2,
            width: w,
            ..area
        }
    } else {
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(dim())
            .title(Span::styled(
                " ♪ Lyrics ",
                Style::new().fg(app.accent).bold(),
            ));
        let inner = block.inner(area);
        f.render_widget(block, area);
        inner.inner(Margin::new(1, 0))
    };
    if inner.width < 4 || inner.height == 0 {
        return;
    }

    let now = app.now_track().map(|t| t.id.clone());
    let playing = now.is_some() && app.play_state != PlayState::Stopped;
    let fresh = playing && app.lyrics_id == now;
    let notice: Option<Vec<Line>> = match &app.lyrics {
        _ if !playing => Some(vec![Line::styled("Nothing playing", dim())]),
        LyricsState::Ready(_) if fresh => None,
        LyricsState::Missing if fresh => Some(vec![
            Line::styled("No lyrics found", Style::new().fg(Color::Gray)),
            Line::styled("not every song has them", dim()),
        ]),
        LyricsState::Failed(e) if fresh => Some(vec![
            Line::styled("Couldn't load lyrics", Style::new().fg(Color::Red)),
            Line::styled(e.clone(), dim()),
        ]),
        _ => Some(vec![Line::styled(
            format!("{} Searching lyrics…", SPINNER[app.tick % SPINNER.len()]),
            Style::new().fg(Color::Yellow),
        )]),
    };
    if let Some(lines) = notice {
        let h = (lines.len() as u16 + 1).min(inner.height);
        let rect = Rect {
            y: inner.y + (inner.height - h) / 2,
            height: h,
            ..inner
        };
        f.render_widget(
            Paragraph::new(lines)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
            rect,
        );
        return;
    }

    let LyricsState::Ready(lyrics) = &app.lyrics else {
        return;
    };
    let (rows, focus) = lyric_rows(
        lyrics,
        app.position,
        inner.width as usize,
        matches!(layout, LyricsLayout::Full | LyricsLayout::Cover),
        matches!(
            layout,
            LyricsLayout::Cover | LyricsLayout::Stage | LyricsLayout::Card | LyricsLayout::Side
        ),
        app.accent,
    );
    let height = inner.height as usize;
    let max_start = rows.len().saturating_sub(height);
    let start = if lyrics.synced {
        focus.map_or(0, |r| r.saturating_sub(height / 2))
    } else {
        app.lyrics_scroll
    }
    .min(max_start);
    app.lyrics_scroll = start;
    let visible: Vec<Line> = rows.into_iter().skip(start).take(height).collect();
    let align = if matches!(layout, LyricsLayout::Full | LyricsLayout::Stage) {
        Alignment::Center
    } else {
        Alignment::Left
    };
    f.render_widget(Paragraph::new(visible).alignment(align), inner);
}

fn draw_toast(f: &mut Frame, app: &App, body: Rect) {
    let Some(s) = app.visible_status() else {
        return;
    };
    if body.width < 16 || body.height < 5 {
        return;
    }
    let (icon, color) = match s.level {
        Level::Error => ("✖", Color::Red),
        Level::Info => ("●", Color::Green),
    };
    let max_text = (body.width as usize).saturating_sub(8).min(120);
    let mut text: String = s.text.lines().next().unwrap_or("").to_string();
    if text.chars().count() > max_text {
        text = text
            .chars()
            .take(max_text.saturating_sub(1))
            .collect::<String>()
            + "…";
    }
    let w = (text.chars().count() as u16 + 6).min(body.width);
    let rect = Rect::new(
        body.right().saturating_sub(w + 1).max(body.x),
        body.bottom().saturating_sub(4),
        w,
        3,
    );
    f.render_widget(Clear, rect);
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {icon} "), Style::new().fg(color).bold()),
            Span::styled(text, Style::new().fg(Color::White)),
        ]))
        .block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(Style::new().fg(color)),
        ),
        rect,
    );
}

fn draw_info(f: &mut Frame, app: &App, area: Rect) {
    let Some(t) = &app.info_track else {
        return;
    };
    let rows: Vec<(&str, String)> = vec![
        ("Title", t.title.clone()),
        ("Artist", t.artist.clone()),
        ("Album", t.album.clone().unwrap_or_else(|| "—".into())),
        (
            "Length",
            t.duration.map_or("—".into(), |d| fmt_time(d as f64)),
        ),
        ("ID", t.id.clone()),
    ];
    let label_w = 8usize;
    let widest = rows
        .iter()
        .map(|(_, v)| v.chars().count())
        .max()
        .unwrap_or(0);
    let w = ((label_w + widest + 6).max(40) as u16).min(area.width.min(80));
    let value_w = (w as usize).saturating_sub(label_w + 4).max(1);
    let mut lines: Vec<Line> = Vec::new();
    for (k, v) in &rows {
        let mut parts = wrap_words(v, value_w).into_iter();
        let first = parts.next().unwrap_or_default();
        lines.push(Line::from(vec![
            Span::styled(format!(" {k:<label_w$}"), header_style()),
            Span::styled(first, Style::new().fg(Color::White)),
        ]));
        for rest in parts {
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(label_w + 1)),
                Span::styled(rest, Style::new().fg(Color::White)),
            ]));
        }
    }
    let popup = popup_rect(area, w, lines.len() as u16 + 2, false);
    if popup.width < 12 || popup.height < 3 {
        return;
    }
    f.render_widget(Clear, popup);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(Style::new().fg(app.accent))
                .title(Span::styled(
                    " ♪ Song info ",
                    Style::new().fg(app.accent).bold(),
                ))
                .title_bottom(Line::styled(" any key to close ", dim()).right_aligned()),
        ),
        popup,
    );
}

fn popup_rect(area: Rect, want_w: u16, want_h: u16, top_third: bool) -> Rect {
    let w = want_w.min(area.width);
    let x = area.x + (area.width - w) / 2;
    let y = if top_third {
        area.y + area.height / 5
    } else {
        area.y + area.height.saturating_sub(want_h) / 2
    };
    let h = want_h.min(area.bottom().saturating_sub(y));
    Rect::new(x, y, w, h)
}

const CMD_INFO: &[(&str, &str)] = &[
    ("search", "search YouTube Music"),
    ("play", "play / resume  ·  play N plays row N"),
    ("pause", "pause playback"),
    ("resume", "resume playback"),
    ("toggle", "toggle pause"),
    ("stop", "stop playback"),
    ("next", "skip to the next track"),
    ("prev", "go back to the previous track"),
    ("quit", "exit drift"),
    ("add", "queue the selected result  ·  add N"),
    ("addall", "queue all results"),
    ("playall", "play all results"),
    (
        "download",
        "save audio files  ·  download [current|selected|all]",
    ),
    ("remove", "remove from the queue  ·  remove N"),
    ("clear", "empty the queue"),
    ("results", "show the Results tab"),
    ("queue", "show the Queue tab"),
    ("playlists", "show the Playlists tab"),
    ("recent", "show recently played songs"),
    ("mostplayed", "show songs ordered by play count"),
    ("volume", "set volume  ·  50 | +5 | -5"),
    ("speed", "playback speed  ·  1.25 | +0.25 | reset"),
    ("sleep", "stop playback later  ·  30 | song | off"),
    ("seek", "seek  ·  90 | 1:30 | +10 | -10"),
    ("shuffle", "toggle shuffle"),
    ("repeat", "repeat  ·  off | all | one"),
    ("save", "save the queue as a playlist"),
    ("savealbum", "save album as a playlist  ·  savealbum [name]"),
    (
        "saveresults",
        "save results as a playlist  ·  saveresults [name]",
    ),
    ("load", "load a playlist into the queue"),
    ("append", "append a playlist to the queue"),
    ("delpl", "delete a playlist"),
    ("rename", "rename a playlist"),
    ("addto", "add the selected track to a playlist"),
    ("like", "add the selected song to Liked Songs"),
    ("unlike", "remove the selected song from Liked Songs"),
    ("import", "import a YouTube / YT Music playlist URL"),
    ("artist", "songs by the selected artist"),
    ("similar", "radio: songs similar to the selected one"),
    (
        "album",
        "open the selected song's album, or :album <query> to search",
    ),
    ("playlist", "search YouTube Music playlists"),
    ("lyrics", "show or hide the lyrics panel"),
    (
        "layout",
        "switch screen layout: layout 1 or layout 2, or toggle",
    ),
    ("scan", "rescan your music folder for local songs"),
    ("help", "show key bindings"),
];

fn cmd_info(name: &str) -> &'static str {
    CMD_INFO
        .iter()
        .find(|(n, _)| *n == name)
        .map_or("", |(_, d)| *d)
}

fn draw_palette(f: &mut Frame, app: &App, area: Rect) {
    const MAX_ROWS: usize = 8;
    let search = app.cmd_search;
    let matches = app.command_matches();
    let recent = if search && app.cmd_buf.is_empty() {
        app.recent_searches(4)
    } else {
        Vec::new()
    };
    let first_word = app.cmd_buf.split_whitespace().next().unwrap_or("");
    let typing_args = !search && app.cmd_buf.contains(' ');

    let list_rows = if search {
        2 + if recent.is_empty() {
            0
        } else {
            recent.len() + 1
        }
    } else if typing_args {
        1
    } else {
        matches.len().clamp(1, MAX_ROWS)
    };
    let want_h = 2 + 1 + 1 + list_rows as u16;
    let popup = popup_rect(area, 64, want_h, true);
    if popup.width < 12 || popup.height < 3 {
        return;
    }

    let (title, prompt) = if search {
        (
            format!(" Search YouTube Music · {} ", app.search_kind.label()),
            " / ".to_string(),
        )
    } else {
        (" Command ".to_string(), " : ".to_string())
    };
    let footer = if search {
        " ↑↓ type · Ctrl-↑↓ history · ⏎ search · Esc close "
    } else {
        " ⏎ run · Tab complete · Esc close "
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(app.accent))
        .title(Span::styled(title, Style::new().fg(app.accent).bold()))
        .title_bottom(Line::styled(footer, dim()).right_aligned());
    let inner = block.inner(popup);
    f.render_widget(Clear, popup);
    f.render_widget(block, popup);

    let [input, sep, list] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);

    let prompt_w = prompt.chars().count();
    let avail = (input.width as usize).saturating_sub(prompt_w + 1);
    let chars: Vec<char> = app.cmd_buf.chars().collect();
    let shown: String = chars[chars.len().saturating_sub(avail)..].iter().collect();
    let shown_w = shown.chars().count();
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(prompt, Style::new().fg(Color::Black).bg(app.accent).bold()),
            Span::raw(" "),
            Span::styled(shown, Style::new().fg(Color::White)),
        ])),
        input,
    );
    if input.width as usize > prompt_w + 1 {
        f.set_cursor_position((input.x + (prompt_w + 1 + shown_w) as u16, input.y));
    }
    f.render_widget(
        Paragraph::new("─".repeat(sep.width as usize)).style(dim()),
        sep,
    );

    let mut lines: Vec<Line> = Vec::new();
    if search {
        let mut type_line = vec![Span::styled(" Search as ", dim())];
        for (i, kind) in SearchKind::ALL.into_iter().enumerate() {
            if i > 0 {
                type_line.push(Span::raw("  "));
            }
            let style = if kind == app.search_kind {
                Style::new().fg(Color::Black).bg(app.accent).bold()
            } else {
                Style::new().fg(Color::Gray)
            };
            type_line.push(Span::styled(format!(" {} ", kind.label()), style));
        }
        lines.push(Line::from(type_line));
        lines.push(Line::styled(
            " ↑↓ choose type · Enter search · Ctrl-↑↓ history",
            dim(),
        ));
        if !recent.is_empty() {
            lines.push(Line::styled(
                " Recent searches",
                Style::new().fg(app.accent).bold(),
            ));
            for r in recent {
                lines.push(Line::from(vec![
                    Span::styled("  ↺ ", Style::new().fg(app.accent)),
                    Span::styled(r.to_string(), Style::new().fg(Color::Gray)),
                ]));
            }
        }
    } else if typing_args {
        let d = cmd_info(first_word);
        lines.push(if d.is_empty() {
            Line::styled(" ⏎ run", dim())
        } else {
            Line::from(vec![
                Span::styled(
                    format!(" {first_word} "),
                    Style::new().fg(app.accent).bold(),
                ),
                Span::styled(d, dim()),
            ])
        });
    } else if matches.is_empty() {
        lines.push(Line::styled(
            " no matching command",
            Style::new().fg(Color::Red),
        ));
    } else {
        let sel = app.cycling().then_some(app.cmd_sel);
        let visible = MAX_ROWS.min(list.height as usize);
        let start = sel.map_or(0, |s| (s + 1).saturating_sub(visible));
        let width = list.width as usize;
        for (i, name) in matches.iter().enumerate().skip(start).take(visible) {
            let text = format!(" {name:<10}{}", cmd_info(name));
            let text: String = text.chars().take(width).collect();
            lines.push(if Some(i) == sel {
                let pad = width.saturating_sub(text.chars().count());
                Line::styled(
                    format!("{}{}", cursor_text(&text), " ".repeat(pad)),
                    selected_style(app.accent),
                )
            } else {
                Line::from(vec![
                    Span::styled(
                        text.chars().take(11).collect::<String>(),
                        Style::new().fg(app.accent),
                    ),
                    Span::styled(text.chars().skip(11).collect::<String>(), dim()),
                ])
            });
        }
    }
    f.render_widget(Paragraph::new(lines), list);
}

fn draw_menu(f: &mut Frame, app: &App, area: Rect) {
    let items = &app.menu_items;
    if items.is_empty() {
        return;
    }
    let label_w = items
        .iter()
        .map(|i| i.label.chars().count())
        .max()
        .unwrap_or(0);
    let detail_w = items
        .iter()
        .map(|i| i.detail.chars().count())
        .max()
        .unwrap_or(0);
    let body_w = 5 + label_w + if detail_w > 0 { detail_w + 3 } else { 0 } + 2;
    let title_w = app.menu_title.chars().count() + 6;
    let w = body_w.max(title_w).clamp(34, 60) as u16;
    let popup = popup_rect(area, w, items.len() as u16 + 2, false);
    if popup.width < 12 || popup.height < 3 {
        return;
    }

    let max_title = (popup.width as usize).saturating_sub(8);
    let mut title: String = app.menu_title.chars().take(max_title).collect();
    if app.menu_title.chars().count() > max_title {
        title.push('…');
    }
    let title = if app.menu_sub {
        format!(" {title} ")
    } else {
        format!(" ♪ {title} ")
    };
    let footer = if app.menu_sub {
        " ⏎ add · Esc back "
    } else {
        " ⏎ select · Esc close "
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(app.accent))
        .title(Span::styled(title, Style::new().fg(app.accent).bold()))
        .title_bottom(Line::styled(footer, dim()).right_aligned());
    let inner = block.inner(popup);
    f.render_widget(Clear, popup);
    f.render_widget(block, popup);

    let width = inner.width as usize;
    let accent = app.accent;
    let visible = inner.height as usize;
    let start = (app.menu_sel + 1).saturating_sub(visible);
    let lines: Vec<Line> = items
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(i, it)| {
            let key = if it.key == NO_KEY { ' ' } else { it.key };
            let label = format!("{:<label_w$}", it.label);
            let selected = i == app.menu_sel;
            if selected {
                let mut text = format!(" {key}  {label}");
                if !it.detail.is_empty() {
                    text.push_str(&format!("   {}", it.detail));
                }
                let text: String = text.chars().take(width).collect();
                let pad = width.saturating_sub(text.chars().count());
                return Line::styled(
                    format!("{}{}", cursor_text(&text), " ".repeat(pad)),
                    selected_style(accent),
                );
            }
            let danger = matches!(
                it.action,
                MenuAction::Remove | MenuAction::DeletePlaylist | MenuAction::ClearQueue
            );
            let label_style = if danger {
                Style::new().fg(Color::Red)
            } else {
                Style::new().fg(Color::White)
            };
            let mut spans = vec![
                Span::raw(" "),
                Span::styled(key.to_string(), Style::new().fg(Color::Yellow).bold()),
                Span::raw("  "),
                Span::styled(label, label_style),
            ];
            if !it.detail.is_empty() {
                spans.push(Span::styled(format!("   {}", it.detail), dim()));
            }
            Line::from(spans)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_confirm(f: &mut Frame, app: &App, area: Rect) {
    let name = app.pending_delete.as_deref().unwrap_or_default();
    let msg = format!(" Delete playlist \u{201c}{name}\u{201d}? ");
    let w = (msg.chars().count() as u16 + 4).max(34);
    let popup = popup_rect(area, w, 5, false);
    if popup.width < 12 || popup.height < 3 {
        return;
    }
    let lines = vec![
        Line::styled(msg, Style::new().fg(Color::White).bold()),
        Line::from(vec![
            Span::styled(" y ", Style::new().fg(Color::Black).bg(Color::Red).bold()),
            Span::styled(" delete   ", dim()),
            Span::styled(" any other key ", Style::new().fg(Color::Gray)),
            Span::styled(" cancel", dim()),
        ]),
    ];
    f.render_widget(Clear, popup);
    f.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .title(" Confirm ")
                .border_style(Style::new().fg(Color::Yellow)),
        ),
        popup,
    );
}

type HelpEntries = &'static [(&'static str, &'static str)];

const HELP_START: HelpEntries = &[
    ("QUICK START", "#"),
    ("/", "search songs, or filter the Queue and playlists"),
    ("Enter", "play the selected row"),
    ("Space", "pause / resume"),
    ("a", "add the selected song to the queue"),
    ("G", "open the song menu"),
    (":", "command palette (see the Commands page)"),
    ("?", "open this help"),
    ("q", "quit"),
    ("HELP PAGES", "#"),
    ("→ l Tab  / ← h S-Tab", "next / previous page"),
    ("1 - 6", "jump straight to a page"),
    ("j k  PgUp PgDn", "scroll a long page"),
    ("g  G", "top / bottom of the page"),
    ("q  Esc  ?  Enter", "close help"),
];

const HELP_NAV: HelpEntries = &[
    ("NAVIGATION", "#"),
    ("j k / ↓ ↑", "move (counts work: 5j)"),
    ("gg  ge  Home  End", "top / bottom (5gg or 5ge → row 5)"),
    ("Ctrl-d  Ctrl-u", "half page down / up"),
    ("Tab  S-Tab", "cycle Results / Queue / Playlists / History"),
    ("Q", "show or hide the queue sidebar"),
    (
        "gr  gq  gp  gh  gm",
        "jump to Results / Queue / Playlists / Recent / Most Played",
    ),
];

const HELP_PLAY: HelpEntries = &[
    ("PLAYBACK", "#"),
    (
        "Enter",
        "play selected (on a playlist: load it; inside one: play from there)",
    ),
    ("Space", "pause / resume"),
    ("n  N  (or > <)", "next / previous track"),
    ("h l  / ← →", "seek -5s / +5s (counts: 6l)"),
    ("+  -", "volume up / down"),
    ("s  r", "toggle shuffle / cycle repeat"),
    (
        "L  F",
        "lyrics panel / cycle fullscreen lyrics, cover, stage and card views (Esc closes)",
    ),
    (
        "Ctrl+L  or  :layout",
        "switch between layout 1 (list) and layout 2 (panels); :layout 2 picks one",
    ),
    (
        "ga  or  :artist",
        "songs by the artist of the selected song; a popup asks which one when there are several",
    ),
    (
        "gb  or  :album",
        "open the album of the selected song; :album <query> searches albums",
    ),
    (
        ":playlist <query>",
        "search YouTube Music playlists (pick one, then ⏎)",
    ),
    (
        "gs  or  :similar",
        "radio: load songs similar to the selected one and start playing them",
    ),
];

const HELP_LIBRARY: HelpEntries = &[
    ("QUEUE", "#"),
    ("a  A  P", "add selected / add all / play all results"),
    (
        "dd  x",
        "remove from queue / delete playlist / delete track in a playlist",
    ),
    ("J K", "move queue or playlist item down / up"),
    ("LIKED SONGS", "#"),
    (
        "f  or  :like",
        "like the highlighted (or playing) song; f again unlikes it. Liked songs get a ♥ and live in the Liked Songs playlist",
    ),
    (":unlike", "remove the highlighted (or playing) song from Liked Songs"),
    ("PLAYLISTS", "#"),
    ("→ or l", "open the highlighted playlist"),
    ("← h Esc Backspace", "back to the playlist list"),
    ("DOWNLOADS", "#"),
    ("D", "download the current song to audio.download_dir"),
    ("gd", "download the highlighted song"),
    (
        "gD",
        "download the album, playlist, queue or all loaded results",
    ),
    (
        ":download [target]",
        "target: current (default), selected or all; alias :dl",
    ),
    (
        "d in album picker",
        "download the whole album or playlist; Enter opens it to choose one song",
    ),
];

const HELP_MENU: HelpEntries = &[
    ("SONG MENU  ( G )", "#"),
    ("G", "menu for the highlighted song or playlist"),
    ("j k  ⏎", "move / choose (the yellow letter is a shortcut)"),
    (
        "p n a g s b l",
        "play · next · queue · artist · similar · album · playlist",
    ),
    ("f x i", "like · remove · song info"),
    ("Esc  q  G", "close (Esc goes back from a sub-menu)"),
];

const HELP_CMDS: HelpEntries = &[
    ("COMMANDS  ( : or / )", "#"),
    (
        ":search \"q\"",
        "search songs; / then ↑↓ switches Songs / Albums / Playlists",
    ),
    (":play [N]", "play or resume; N plays row N"),
    (":pause :resume :stop", "playback state"),
    (":next  :prev", "skip"),
    (":seek 90 | 1:30 | +10", "absolute or relative seek"),
    (":vol 50 | +5", "set or change the volume"),
    (":speed 1.25 | +0.25 | reset", "playback speed, 0.25 to 4"),
    (
        ":sleep 30 | song | off",
        "stop after 30 minutes or after this song; off cancels",
    ),
    (":shuffle  :repeat [m]", "modes: off, all or one"),
    (":add [N]  :addall", "queue a result / all results"),
    (
        ":playall  :remove [N]",
        "play all results / remove from queue",
    ),
    (":clear", "empty the queue"),
    (":recent  :mostplayed", "show recently or most played songs"),
    (
        ":save n  :load n",
        "save the queue as a playlist / load one (:save! n replaces an existing one)",
    ),
    (
        ":savealbum [n]",
        "save album or current album results as a playlist",
    ),
    (":saveresults [n]", "save current results as a playlist"),
    (
        ":append n  :delpl n",
        "append a playlist to the queue / delete it",
    ),
    (":addto n", "add the selected track to playlist n"),
    (
        ":like  :unlike",
        "add / remove the selected song in Liked Songs",
    ),
    (":import URL", "load a YouTube / YT Music playlist"),
    (":artist", "same as ga"),
    (":similar", "same as gs (also :radio)"),
    (":album [q]", "same as gb, or search albums"),
    (":lyrics", "same as L"),
    (":quit  (or q, Ctrl-c)", ""),
];

const HELP_PAGES: &[(&str, HelpEntries)] = &[
    ("Start", HELP_START),
    ("Navigate", HELP_NAV),
    ("Playback", HELP_PLAY),
    ("Library", HELP_LIBRARY),
    ("Menus", HELP_MENU),
    ("Commands", HELP_CMDS),
];

pub fn help_page_count() -> usize {
    HELP_PAGES.len()
}

const HELP_KEY_W: usize = 24;

fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cur_len = cur.chars().count();
        if !cur.is_empty() && cur_len + 1 + word.chars().count() > width {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn help_lines(entries: HelpEntries, inner_w: usize, accent: Color) -> Vec<Line<'static>> {
    let key_w = HELP_KEY_W.min(inner_w / 2).max(1);
    let desc_w = inner_w.saturating_sub(key_w);
    let key_style = Style::new().fg(accent).add_modifier(Modifier::BOLD);
    let mut lines: Vec<Line<'static>> = Vec::new();

    for (k, d) in entries {
        if *d == "#" {
            if !lines.is_empty() {
                lines.push(Line::raw(""));
            }
            lines.push(Line::from(vec![
                Span::styled("▎ ", Style::new().fg(accent)),
                Span::styled(k.to_string(), header_style()),
            ]));
            continue;
        }
        let mut desc = wrap_words(d, desc_w).into_iter();
        if k.chars().count() < key_w {
            let first = desc.next().unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(format!("{k:<key_w$}"), key_style),
                Span::raw(first),
            ]));
        } else {
            for part in wrap_words(k, inner_w) {
                lines.push(Line::styled(part, key_style));
            }
        }
        for rest in desc {
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(key_w)),
                Span::raw(rest),
            ]));
        }
    }
    lines
}

fn draw_artist_picker(f: &mut Frame, app: &App, area: Rect) {
    let n = app.artist_opts.len() as u16;
    let widest = app
        .artist_opts
        .iter()
        .map(|a| a.chars().count())
        .max()
        .unwrap_or(0) as u16;
    let w = (widest + 10).max(34).min(area.width);
    let h = (n + 3).min(area.height);
    let popup = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    let visible = h.saturating_sub(3) as usize;
    let start = (app.artist_sel + 1).saturating_sub(visible);
    let mut lines: Vec<Line> = app
        .artist_opts
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(i, name)| {
            let text = format!(" {} {name}", i + 1);
            if i == app.artist_sel {
                Line::styled(cursor_text(&text), selected_style(app.accent))
            } else {
                Line::raw(text)
            }
        })
        .collect();
    lines.push(Line::styled(" Enter/1-9 select · Esc cancel", dim()));
    f.render_widget(Clear, popup);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .title(" Go to which artist? ")
                .border_style(Style::new().fg(Color::Yellow)),
        ),
        popup,
    );
}

fn draw_collection_picker(f: &mut Frame, app: &App, area: Rect) {
    let n = app.picks.len();
    let w = area.width.min(78);
    let h = (n as u16).saturating_add(3).min(area.height);
    let visible = h.saturating_sub(3) as usize;
    let start = if app.pick_sel < visible {
        0
    } else {
        app.pick_sel + 1 - visible
    };
    let popup = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    let inner = w.saturating_sub(2) as usize;
    let mut lines: Vec<Line> = app
        .picks
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(i, c)| {
            let mut text = format!(" {:>2} {}", i + 1, c.title);
            if !c.subtitle.is_empty() {
                text.push_str(&format!("  ·  {}", c.subtitle));
            }
            let text: String = text.chars().take(inner).collect();
            if i == app.pick_sel {
                let pad = inner.saturating_sub(text.chars().count());
                Line::styled(
                    format!("{}{}", cursor_text(&text), " ".repeat(pad)),
                    selected_style(app.accent),
                )
            } else {
                Line::raw(text)
            }
        })
        .collect();
    lines.push(Line::styled(
        " Enter open · d download all · s save playlist · j k move · Esc cancel",
        dim(),
    ));
    f.render_widget(Clear, popup);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .title(format!(" {} ", app.pick_title))
                .border_style(Style::new().fg(Color::Yellow)),
        ),
        popup,
    );
}

fn help_tab_bar(page: usize, width: usize, accent: Color) -> Line<'static> {
    let label = |i: usize, title: &str| format!(" {} {title} ", i + 1);
    let full: usize = HELP_PAGES
        .iter()
        .enumerate()
        .map(|(i, (title, _))| label(i, title).chars().count() + 1)
        .sum();
    let compact = full > width;

    let mut spans = Vec::new();
    for (i, (title, _)) in HELP_PAGES.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(if i == page {
            Span::styled(
                label(i, title),
                Style::new().fg(Color::Black).bg(accent).bold(),
            )
        } else if compact {
            Span::styled(format!(" {} ", i + 1), dim())
        } else {
            Span::styled(label(i, title), dim())
        });
    }
    Line::from(spans)
}

fn draw_help(f: &mut Frame, app: &mut App, area: Rect) {
    let w = area.width.min(84);
    let h = area.height.min(26);
    let popup = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };

    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(" Help ")
        .border_style(Style::new().fg(Color::Yellow));
    let inner = block.inner(popup);
    f.render_widget(Clear, popup);
    f.render_widget(block, popup);
    if inner.height < 4 || inner.width < 10 {
        return;
    }

    let [tabs, rule, content, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let pad = Margin::new(1, 0);
    let (tabs, content, footer) = (tabs.inner(pad), content.inner(pad), footer.inner(pad));

    let page = app.help_page;
    let lines = help_lines(HELP_PAGES[page].1, content.width as usize, app.accent);
    let visible = content.height as usize;
    let max_scroll = lines.len().saturating_sub(visible);
    app.help_scroll = app.help_scroll.min(max_scroll);
    let scroll = app.help_scroll;

    let up = if scroll > 0 { "▲" } else { " " };
    let down = if scroll < max_scroll { "▼" } else { " " };
    let [left, right] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(2)]).areas(footer);

    f.render_widget(
        Paragraph::new(help_tab_bar(page, tabs.width as usize, app.accent)),
        tabs,
    );
    f.render_widget(
        Paragraph::new(Line::styled("─".repeat(rule.width as usize), dim())),
        rule,
    );
    f.render_widget(
        Paragraph::new(
            lines
                .into_iter()
                .skip(scroll)
                .take(visible)
                .collect::<Vec<_>>(),
        ),
        content,
    );
    f.render_widget(
        Paragraph::new(Line::styled(
            format!("←/→ page {}/{} · q close", page + 1, HELP_PAGES.len()),
            dim(),
        )),
        left,
    );
    f.render_widget(
        Paragraph::new(Line::styled(format!("{up}{down}"), dim())),
        right,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use std::sync::mpsc;

    fn text(term: &Terminal<TestBackend>) -> String {
        term.backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn active_lyric_gets_fullscreen_spotlight() {
        let lyrics = Lyrics {
            lines: crate::lyrics::parse_lrc(
                "[00:00.00]first line\n[00:10.00]current line\n[00:20.00]third line",
            ),
            synced: true,
        };
        let (rows, focus) = lyric_rows(&lyrics, 11.0, 40, true, true, Color::Cyan);
        let focus = focus.unwrap();
        let active = &rows[focus];
        let active_text: String = active
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(active_text.contains("current"));
        assert_eq!(active.spans[0].style.bg, Some(LYRIC_HIGHLIGHT_BG));
        assert_eq!(rows[focus - 1].width(), 0);
        assert_eq!(rows[focus + 1].width(), 0);
        assert_eq!(rows[focus + 2].width(), 0);
        assert!(active.width() <= 40);

        let (panel, focus) = lyric_rows(&lyrics, 11.0, 40, false, false, Color::Cyan);
        assert!(panel[focus.unwrap()]
            .spans
            .iter()
            .all(|span| span.style.bg.is_none()));
    }

    fn panel_app() -> App {
        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(tx);
        app.layout = 2;
        app.status = None;
        app.queue = vec![
            Track {
                id: "aaaaaaaaaaa".into(),
                title: "Cover Song".into(),
                artist: "First Artist".into(),
                artists: vec!["First Artist".into()],
                album: Some("Long Album".into()),
                duration: Some(90),
            },
            Track {
                id: "bbbbbbbbbbb".into(),
                title: "Second Song".into(),
                artist: "Other Artist".into(),
                artists: vec!["Other Artist".into()],
                album: None,
                duration: Some(150),
            },
        ];
        app.view = View::Queue;
        app.current = Some(0);
        app.play_state = PlayState::Playing;
        app.position = 27.0;
        app.duration = 90.0;
        app
    }

    fn screen(term: &Terminal<TestBackend>) -> Vec<String> {
        let buf = term.backend().buffer();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn panel_layout_shows_every_section() {
        let mut app = panel_app();
        let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        let rows = screen(&term);
        let all = rows.join("\n");

        assert!(rows[1].contains("0:27 / 1:30"), "{}", rows[1]);
        assert!(rows[1].contains("Cover Song"));
        assert!(rows[1].contains("80%"));
        assert!(
            rows[2].contains('━'),
            "progress runs along the bottom border"
        );
        assert!(rows[3].contains("Queue 2"));
        assert!(rows[5].contains("Artist") && rows[5].contains("Title"));
        assert!(rows[5].contains("Album") && rows[5].contains("Time"));
        assert!(rows[6].contains("First Artist") && rows[6].contains("1:30"));
        assert!(rows[6].contains('▶'));
        if std::env::var_os("DRIFT_DUMP").is_some() {
            println!("{all}");
        }
        assert!(all.contains("No lyrics") || all.contains("Searching lyrics"));
        assert!(all.contains("Cover art unavailable") || all.contains("Loading cover"));
        assert!(all.contains('█') || all.contains('▁'));
        let footer = rows.last().unwrap();
        assert!(
            footer.trim().is_empty(),
            "footer is blank when idle: {footer}"
        );
        assert!(!all.contains("Now Playing"));
    }

    #[test]
    fn truncate_cells_counts_display_width() {
        assert_eq!(truncate_cells("abcdef", 4), "abc…");
        assert_eq!(truncate_cells("abc", 3), "abc");
        assert_eq!(truncate_cells("abc", 0), "");
        // each CJK character is two cells wide
        let t = truncate_cells("日本語のタイトル", 7);
        assert_eq!(t, "日本語…");
        assert!(cell_width(&t) <= 7);
        assert!(cell_width(&truncate_cells("日本語", 2)) <= 2);
    }

    #[test]
    fn panel_layout_fits_wide_text_and_long_times() {
        let mut app = panel_app();
        app.queue[0].title = "日本語のとても長いタイトルです日本語のとても長いタイトル".into();
        app.queue[0].artist = "宇多田ヒカル".into();
        app.queue[0].duration = Some(3723);
        app.duration = 3723.0;
        let mut term = Terminal::new(TestBackend::new(100, 20)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        let rows = screen(&term);
        assert!(rows[6].contains("1:02:03"), "{}", rows[6]);
        assert!(
            rows[1].contains('…'),
            "long title is truncated: {}",
            rows[1]
        );
        assert!(rows[1].contains('·'), "artist stays visible: {}", rows[1]);
    }

    #[test]
    fn panel_layout_survives_any_size() {
        for (w, h) in [
            (120, 32),
            (90, 18),
            (89, 24),
            (60, 10),
            (30, 6),
            (10, 3),
            (1, 1),
            (200, 60),
        ] {
            for view in [
                View::Results,
                View::Queue,
                View::Playlists,
                View::RecentlyPlayed,
                View::MostPlayed,
            ] {
                let mut app = panel_app();
                app.view = view;
                let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
                term.draw(|f| draw(f, &mut app)).unwrap();
            }
        }
    }

    #[test]
    fn panel_layout_is_off_in_fullscreen_lyrics_and_layout_one() {
        let mut app = panel_app();
        app.layout = 1;
        assert!(!app.panel_layout());
        let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains("Now Playing"));

        app.layout = 2;
        app.mode = Mode::Lyrics;
        assert!(!app.panel_layout());
    }

    #[test]
    fn layout_command_and_key_switch_layouts() {
        let mut app = panel_app();
        app.layout = 1;
        let press = |app: &mut App, key| app.on_key(KeyEvent::new(key, KeyModifiers::CONTROL));
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.layout, 2);
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.layout, 1);

        app.run_command("layout 2");
        assert_eq!(app.layout, 2);
        app.run_command("layout 1");
        assert_eq!(app.layout, 1);
    }

    #[test]
    fn panel_footer_shows_status_but_no_mode_or_totals() {
        let mut app = panel_app();
        app.mode = Mode::Filter;
        let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        let footer = screen(&term).last().unwrap().clone();
        assert!(
            !footer.contains("FILTER") && !footer.contains("songs"),
            "{footer}"
        );

        app.info("hello there");
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(screen(&term).last().unwrap().contains("hello there"));
    }

    fn check_artwork_layout(app: &mut App) {
        app.status = None;
        app.queue = vec![Track {
            id: "aaaaaaaaaaa".into(),
            title: "Cover Song".into(),
            artist: "First Artist & Second Artist".into(),
            artists: vec!["First Artist".into(), "Second Artist".into()],
            album: None,
            duration: Some(90),
        }];
        app.current = Some(0);
        app.play_state = PlayState::Playing;
        app.position = 27.0;
        app.duration = 90.0;
        app.lyrics_id = Some("aaaaaaaaaaa".into());
        app.lyrics = LyricsState::Ready(Lyrics {
            lines: crate::lyrics::parse_lrc("[00:00.00]First lyric\n[00:10.00]Second lyric"),
            synced: true,
        });
        app.cover_id = Some("aaaaaaaaaaa".into());
        let press = |app: &mut App, key| app.on_key(KeyEvent::new(key, KeyModifiers::NONE));
        press(app, KeyCode::Char('F'));
        assert!(app.mode == Mode::Lyrics);
        press(app, KeyCode::Char('F'));
        assert!(app.mode == Mode::LyricsArtwork);

        let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
        term.draw(|f| draw(f, app)).unwrap();
        assert!(text(&term).contains("Cover art unavailable"));
        assert!(!text(&term).contains("Now Playing"));

        // Without an image protocol the cover is drawn with half blocks.
        app.cover_thumb = Some(image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])));
        term.draw(|f| draw(f, app)).unwrap();
        assert!(text(&term).contains('▀'));
        assert!(!text(&term).contains("Cover art unavailable"));
        app.cover_thumb = None;

        let mut picker = ratatui_image::picker::Picker::halfblocks();
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Kitty);
        app.set_image_picker(picker);
        app.on_event(crate::app::AppEvent::Cover {
            id: "aaaaaaaaaaa".into(),
            image: Some(image::RgbImage::from_pixel(16, 16, image::Rgb([255, 0, 0]))),
        });
        assert!(matches!(
            app.cover.as_ref().unwrap().protocol_type(),
            ratatui_image::protocol::StatefulProtocolType::Kitty(_)
        ));
        term.draw(|f| draw(f, app)).unwrap();
        assert!(text(&term).contains("\x1b_G"));
        let buffer = term.backend().buffer();
        let find = |needle: &str| {
            (1..32)
                .find_map(|y| {
                    let row: String = (0..120).map(|x| buffer[(x, y)].symbol()).collect();
                    row.find(needle).map(|x| (x, y))
                })
                .unwrap_or_else(|| panic!("{needle:?} not found in: {}", text(&term)))
        };
        let (title_x, title_y) = find("Cover Song");
        let (artist_x, artist_y) = find("First Artist, Second Artist");
        let (lyric_x, _) = find("First lyric");
        let (time_x, time_y) = find("0:27");
        assert!(title_x < lyric_x && artist_x < lyric_x && artist_y > title_y);
        assert!(time_x < lyric_x && time_y > artist_y);
        assert!(text(&term).contains("0:27") && text(&term).contains("-1:03"));
        // the glyph next to the title is an empty heart until the song is liked
        assert!(text(&term).contains("♡"));
        let playing = app.now_track().cloned().unwrap();
        app.store.set_liked(&playing, true);
        term.draw(|f| draw(f, app)).unwrap();
        assert!(text(&term).contains(HEART) && !text(&term).contains("♡"));
        app.store.set_liked(&playing, false);
        app.store.playlists.remove(LIKED_SONGS);
        term.draw(|f| draw(f, app)).unwrap();
        assert!(!text(&term).contains("Now Playing"));
        assert!(!text(&term).contains("🔈") && !text(&term).contains("⏸"));

        // Stale artwork is hidden immediately when playback changes tracks.
        app.cover_id = Some("bbbbbbbbbbb".into());
        term.draw(|f| draw(f, app)).unwrap();
        assert!(text(&term).contains("Loading cover"));
        app.cover_id = app.lyrics_id.clone();
        app.cover = None;
        term.draw(|f| draw(f, app)).unwrap();
        assert!(text(&term).contains("Cover art unavailable"));

        app.lyrics = LyricsState::Ready(Lyrics {
            lines: (0..30)
                .map(|i| crate::lyrics::Line {
                    at: 0.0,
                    text: format!("Verse {i}"),
                })
                .collect(),
            synced: false,
        });
        press(app, KeyCode::Char('j'));
        term.draw(|f| draw(f, app)).unwrap();
        assert_eq!(app.lyrics_scroll, 1);
        for (width, height) in [(80, 24), (50, 20)] {
            let mut small = Terminal::new(TestBackend::new(width, height)).unwrap();
            small.draw(|f| draw(f, app)).unwrap();
        }

        // The third `F` opens the stage view: centered cover, details and a
        // small lyric window, with no bottom player bar.
        press(app, KeyCode::Char('F'));
        assert!(app.mode == Mode::LyricsStage);
        let mut stage = Terminal::new(TestBackend::new(120, 32)).unwrap();
        stage.draw(|f| draw(f, app)).unwrap();
        assert!(text(&stage).contains("Cover Song"));
        assert!(text(&stage).contains("First Artist, Second Artist"));
        assert!(text(&stage).contains("0:27") && text(&stage).contains("-1:03"));
        assert!(text(&stage).contains("Verse"));
        assert!(text(&stage).contains("Cover art unavailable"));
        assert!(!text(&stage).contains("Now Playing"));
        assert!(!text(&stage).contains("·  Stage"));
        for (width, height) in [(80, 24), (50, 20), (40, 10)] {
            let mut small = Terminal::new(TestBackend::new(width, height)).unwrap();
            small.draw(|f| draw(f, app)).unwrap();
        }

        // The fourth `F` opens the card view: cover on the left, playback
        // state, details and a small lyric window on the right.
        press(app, KeyCode::Char('F'));
        assert!(app.mode == Mode::LyricsCard);
        let mut card = Terminal::new(TestBackend::new(120, 32)).unwrap();
        card.draw(|f| draw(f, app)).unwrap();
        assert!(text(&card).contains("PLAYING") || text(&card).contains("PAUSED"));
        assert!(text(&card).contains("Cover Song"));
        assert!(text(&card).contains("First Artist, Second Artist"));
        assert!(text(&card).contains("0:27") && text(&card).contains("-1:03"));
        assert!(text(&card).contains("Verse"));
        assert!(text(&card).contains("Cover art unavailable"));
        assert!(!text(&card).contains("·  Card"));
        // too small for the card, so it falls back to the stage view
        for (width, height) in [(80, 24), (50, 20), (40, 10)] {
            let mut small = Terminal::new(TestBackend::new(width, height)).unwrap();
            small.draw(|f| draw(f, app)).unwrap();
        }

        press(app, KeyCode::Char('F'));
        assert!(app.mode == Mode::Normal);
        press(app, KeyCode::Char('F'));
        press(app, KeyCode::Esc);
        assert!(app.mode == Mode::Normal);

        app.lyrics = LyricsState::Ready(Lyrics {
            lines: vec![crate::lyrics::Line {
                at: 0.0,
                text: "Original layout".into(),
            }],
            synced: false,
        });
        press(app, KeyCode::Char('F'));
        let mut original = Terminal::new(TestBackend::new(120, 32)).unwrap();
        original.draw(|f| draw(f, app)).unwrap();
        let row = (0..120)
            .map(|x| original.backend().buffer()[(x, 1)].symbol())
            .collect::<String>();
        assert!((52..=53).contains(&row.find("Original layout").unwrap()));
        press(app, KeyCode::Char('F'));
        press(app, KeyCode::Esc);
        assert!(app.mode == Mode::Normal);
    }

    #[test]
    fn liked_songs_show_hearts() {
        let dir = std::env::temp_dir().join(format!("drift-ui-likes-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("DRIFT_CONFIG_DIR", &dir);
        std::env::set_var("DRIFT_STATE_DIR", &dir);

        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(tx);
        app.store.playlists.clear();
        let t = |id: &str, title: &str| Track {
            id: id.into(),
            title: title.into(),
            artist: "Someone".into(),
            artists: Vec::new(),
            album: None,
            duration: Some(90),
        };
        app.results = vec![
            t("aaaaaaaaaaa", "Loved Song"),
            t("bbbbbbbbbbb", "Plain Song"),
        ];
        app.store.set_liked(&app.results[0], true);
        app.store.playlists.insert("Ambient".into(), Vec::new());

        let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
        term.draw(|f| draw(f, &mut app)).unwrap();
        let s = text(&term);
        assert!(s.contains("Loved Song") && s.contains("Plain Song"));
        assert_eq!(s.matches(HEART).count(), 1);

        // the Playlists tab lists Liked Songs first, with a heart
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        app.on_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        term.draw(|f| draw(f, &mut app)).unwrap();
        let s = text(&term);
        let liked_row = s.find("Liked Songs").unwrap();
        assert!(liked_row < s.find("Ambient").unwrap());
        assert!(s.matches(HEART).count() >= 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_playlist_renders() {
        let dir = std::env::temp_dir().join(format!("drift-ui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("DRIFT_CONFIG_DIR", &dir);
        std::env::set_var("DRIFT_STATE_DIR", &dir);

        let (tx, _rx) = mpsc::channel();
        let mut app = App::new(tx);
        let t = |id: &str, title: &str| Track {
            id: id.into(),
            title: title.into(),
            artist: "Someone".into(),
            artists: Vec::new(),
            album: None,
            duration: Some(90),
        };
        app.store.playlists.insert("empty".into(), vec![]);
        app.store.playlists.insert(
            "mix".into(),
            vec![
                t("aaaaaaaaaaa", "First Song"),
                t("bbbbbbbbbbb", "Second Song"),
            ],
        );
        let key = |app: &mut App, c| app.on_key(KeyEvent::new(c, KeyModifiers::NONE));

        let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
        key(&mut app, KeyCode::Tab);
        key(&mut app, KeyCode::Tab);
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains("Playlists"));

        key(&mut app, KeyCode::Right);
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains("This playlist is empty"));
        key(&mut app, KeyCode::Left);

        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Right);
        term.draw(|f| draw(f, &mut app)).unwrap();
        let s = text(&term);
        assert!(s.contains("First Song") && s.contains("Second Song") && s.contains("mix"));
        assert!(!s.contains("Preview"));

        let mut tiny = Terminal::new(TestBackend::new(20, 6)).unwrap();
        tiny.draw(|f| draw(f, &mut app)).unwrap();

        key(&mut app, KeyCode::Char(':'));
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains("Command"));
        key(&mut app, KeyCode::Tab);
        term.draw(|f| draw(f, &mut app)).unwrap();
        tiny.draw(|f| draw(f, &mut app)).unwrap();
        key(&mut app, KeyCode::Esc);
        key(&mut app, KeyCode::Char('/'));
        for c in "sec".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        term.draw(|f| draw(f, &mut app)).unwrap();
        let s = text(&term);
        assert!(s.contains("Second Song") && !s.contains("First Song"));
        tiny.draw(|f| draw(f, &mut app)).unwrap();
        key(&mut app, KeyCode::Esc);
        term.draw(|f| draw(f, &mut app)).unwrap();
        let s = text(&term);
        assert!(s.contains("Second Song") && s.contains("First Song"));

        key(&mut app, KeyCode::Char('G'));
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains("Play now"));
        tiny.draw(|f| draw(f, &mut app)).unwrap();
        key(&mut app, KeyCode::Char('l'));
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains("New playlist"));
        key(&mut app, KeyCode::Esc);
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains("Play now"));
        key(&mut app, KeyCode::Esc);
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(!text(&term).contains("Play now"));

        key(&mut app, KeyCode::Char('?'));
        term.draw(|f| draw(f, &mut app)).unwrap();
        let s = text(&term);
        assert!(s.contains("QUICK START") && !s.contains(":quit"));
        key(&mut app, KeyCode::Char('6'));
        term.draw(|f| draw(f, &mut app)).unwrap();
        let s = text(&term);
        assert!(s.contains(":search") && !s.contains(":quit"));
        key(&mut app, KeyCode::Char('G'));
        term.draw(|f| draw(f, &mut app)).unwrap();
        assert!(text(&term).contains(":quit"));
        tiny.draw(|f| draw(f, &mut app)).unwrap();
        let mut narrow = Terminal::new(TestBackend::new(12, 5)).unwrap();
        narrow.draw(|f| draw(f, &mut app)).unwrap();
        key(&mut app, KeyCode::Char('q'));

        check_artwork_layout(&mut app);

        app.mode = Mode::Menu;
        app.menu_items = (0..20)
            .map(|i| crate::app::MenuItem {
                key: NO_KEY,
                label: format!("Option {i}"),
                detail: String::new(),
                action: MenuAction::Info,
            })
            .collect();
        app.menu_sel = 19;
        let mut short = Terminal::new(TestBackend::new(60, 10)).unwrap();
        short.draw(|f| draw_menu(f, &app, f.area())).unwrap();
        assert!(text(&short).contains("Option 19"));
        app.artist_opts = (0..20).map(|i| format!("Artist {i}")).collect();
        app.artist_sel = 19;
        short
            .draw(|f| draw_artist_picker(f, &app, f.area()))
            .unwrap();
        assert!(text(&short).contains("Artist 19"));

        app.mode = Mode::Normal;
        app.on_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        app.on_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE));
        short.draw(|f| draw_palette(f, &app, f.area())).unwrap();
        assert!(text(&short).contains("help"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
