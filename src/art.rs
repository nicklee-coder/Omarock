//! Pixel artwork and animation helpers.
//!
//! Everything here is drawn from the live [`Theme`]: no RGB value is baked
//! into the artwork. The logo is composed once from half-block layers and can
//! be painted either fully lit, dimmed as a silhouette, or swept from left to
//! right for the splash and loading animations.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use std::sync::OnceLock;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::theme::Theme;

pub const FULL_WIDTH: u16 = 61;
pub const FULL_HEIGHT: u16 = 16;
pub const WORDMARK_WIDTH: u16 = 23;
pub const WORDMARK_HEIGHT: u16 = 16;
pub const TAGLINE: &str = "live rock · metal · alternative · progressive";
pub const TAGLINE_WIDTH: u16 = 45;

const TELE_WIDTH: usize = 16;
const FONT_HEIGHT: usize = 16;
const GUTTER: usize = 3;
const STATIC_WIDTH: usize = 41;

/// The two guitars and the wordmark are placed in fixed, non-overlapping
/// columns. Keeping these constants next to each other makes the layout (and
/// its tests) unambiguous: Telecaster left, 3-column gutter, wordmark,
/// 3-column gutter, Flying V right.
const WORDMARK_X: usize = TELE_WIDTH + GUTTER;
const VEE_X: usize = WORDMARK_X + WORDMARK_WIDTH as usize + GUTTER;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogoVariant {
    Full,
    Wordmark,
    Badge,
}

pub fn preferred_logo_variant(area: Rect) -> LogoVariant {
    if area.width >= FULL_WIDTH && area.height >= FULL_HEIGHT {
        LogoVariant::Full
    } else if area.width >= WORDMARK_WIDTH && area.height >= WORDMARK_HEIGHT {
        LogoVariant::Wordmark
    } else {
        LogoVariant::Badge
    }
}

pub fn logo_width(variant: LogoVariant) -> u16 {
    match variant {
        LogoVariant::Full => FULL_WIDTH,
        LogoVariant::Wordmark => WORDMARK_WIDTH,
        LogoVariant::Badge => 12,
    }
}

pub fn logo_height(variant: LogoVariant) -> u16 {
    match variant {
        LogoVariant::Full | LogoVariant::Wordmark => FULL_HEIGHT,
        LogoVariant::Badge => 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    Empty,
    TeleBody,
    TeleShade,
    TeleGuard,
    TeleMetal,
    TeleChrome,
    VeeBody,
    VeeShade,
    VeeGuard,
    VeeMetal,
    VeeChrome,
    WordA,
    WordB,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PixelCell {
    top: Layer,
    bottom: Layer,
}

impl PixelCell {
    const EMPTY: Self = Self {
        top: Layer::Empty,
        bottom: Layer::Empty,
    };

    fn solid(layer: Layer) -> Self {
        Self {
            top: layer,
            bottom: layer,
        }
    }

    fn is_empty(self) -> bool {
        self.top == Layer::Empty && self.bottom == Layer::Empty
    }
}

const TELE_ROWS: [&str; 32] = [
    " ++   ###s      ",
    "    #######s    ",
    " ++ #######s    ",
    "    #######s    ",
    " ++ #######s    ",
    "    #######s    ",
    " ++ #######s    ",
    "    #######s    ",
    " ++ #######s    ",
    "     #####s     ",
    " ++  #####s     ",
    "      ###s      ",
    "      ====      ",
    "      ====      ",
    "      #==s      ",
    "      #==s      ",
    "      ====      ",
    "      #==#   #s ",
    "      ====  ###s",
    "  #####==#  ###s",
    " ######==######s",
    "#######==ggggg#s",
    "#######==ggggg#s",
    " ######==gggggs ",
    " ######==gggg#s ",
    "#######==gggg##s",
    "#####=+=+=+####s",
    "#####======####s",
    "##########=+=##s",
    " #########==+#s ",
    "   #########s   ",
    "     #####s     ",
];

const VEE_ROWS: [&str; 32] = [
    "       #s       ",
    "      ###s      ",
    "  ++ ###### ++  ",
    "    #######s    ",
    "++ ########## ++",
    "    #######s    ",
    "  ++ ###### ++  ",
    "      ###s      ",
    "      ====      ",
    "      ====      ",
    "      #==s      ",
    "      #==s      ",
    "      ====      ",
    "      #==s      ",
    "      ====      ",
    "      #==s      ",
    "     #g==gs     ",
    "    #gg==ggs    ",
    "   ##gg==gg#s   ",
    "   ##g+==+g#s   ",
    "  ####s  ####s  ",
    "  ####s  ####s  ",
    " ####s    ##+#s ",
    " ####s    ####s ",
    " ####s    ###+s ",
    "####s      ####s",
    "####s      ###+s",
    "####s      ####s",
    "###s        ###s",
    "###s        ###s",
    "##s          ##s",
    "#s            #s",
];

// 5×7 pixel lettering. OMA is three glyphs (17 columns) centred over ROCK
// (four glyphs, 23 columns). Every row is exactly 23 columns wide.
const OMA_ROWS: [&str; 7] = [
    "    ███  █   █  ███    ",
    "   █   █ ██ ██ █   █   ",
    "   █   █ █ █ █ █   █   ",
    "   █   █ █   █ █████   ",
    "   █   █ █   █ █   █   ",
    "   █   █ █   █ █   █   ",
    "    ███  █   █ █   █   ",
];
const ROCK_ROWS: [&str; 7] = [
    "████   ███   ████ █   █",
    "█   █ █   █ █     █  █ ",
    "█   █ █   █ █     █ █  ",
    "████  █   █ █     ██   ",
    "█ █   █   █ █     █ █  ",
    "█  █  █   █ █     █  █ ",
    "█   █  ███   ████ █   █",
];

fn tele_layer(ch: char) -> Layer {
    match ch {
        '#' => Layer::TeleBody,
        's' => Layer::TeleShade,
        'g' => Layer::TeleGuard,
        '=' => Layer::TeleMetal,
        '+' => Layer::TeleChrome,
        _ => Layer::Empty,
    }
}

fn vee_layer(ch: char) -> Layer {
    match ch {
        '#' => Layer::VeeBody,
        's' => Layer::VeeShade,
        'g' => Layer::VeeGuard,
        '=' => Layer::VeeMetal,
        '+' => Layer::VeeChrome,
        _ => Layer::Empty,
    }
}

fn instrument_cells(rows: &[&str; 32], map: fn(char) -> Layer) -> Vec<Vec<PixelCell>> {
    rows.chunks(2)
        .map(|pair| {
            (0..TELE_WIDTH)
                .map(|x| {
                    let top = pair[0].chars().nth(x).map(map).unwrap_or(Layer::Empty);
                    let bottom = pair[1].chars().nth(x).map(map).unwrap_or(Layer::Empty);
                    PixelCell { top, bottom }
                })
                .collect()
        })
        .collect()
}

fn wordmark_cells() -> Vec<Vec<PixelCell>> {
    (0..FONT_HEIGHT)
        .map(|row| {
            let mut cells = vec![PixelCell::EMPTY; WORDMARK_WIDTH as usize];
            let (line, layer) = if row < 7 {
                (Some(OMA_ROWS[row]), Layer::WordA)
            } else if row >= 9 {
                (Some(ROCK_ROWS[row - 9]), Layer::WordB)
            } else {
                (None, Layer::Empty)
            };
            if let Some(line) = line {
                for (x, ch) in line.chars().enumerate() {
                    if ch == '█' && x < cells.len() {
                        cells[x] = PixelCell::solid(layer);
                    }
                }
            }
            cells
        })
        .collect()
}

fn wordmark_layers() -> &'static Vec<Vec<PixelCell>> {
    static LAYERS: OnceLock<Vec<Vec<PixelCell>>> = OnceLock::new();
    LAYERS.get_or_init(wordmark_cells)
}

fn full_layers() -> &'static Vec<Vec<PixelCell>> {
    static LAYERS: OnceLock<Vec<Vec<PixelCell>>> = OnceLock::new();
    LAYERS.get_or_init(|| {
        let tele = instrument_cells(&TELE_ROWS, tele_layer);
        let vee = instrument_cells(&VEE_ROWS, vee_layer);
        let word = wordmark_layers();
        (0..FONT_HEIGHT)
            .map(|row| {
                let mut line = vec![PixelCell::EMPTY; FULL_WIDTH as usize];
                line[..TELE_WIDTH].copy_from_slice(&tele[row]);
                line[WORDMARK_X..WORDMARK_X + WORDMARK_WIDTH as usize].copy_from_slice(&word[row]);
                line[VEE_X..VEE_X + TELE_WIDTH].copy_from_slice(&vee[row]);
                line
            })
            .collect()
    })
}

#[derive(Clone, Debug)]
struct Palette {
    background: Color,
    muted: Color,
    darker_bg: Color,
    foreground: Color,
    accent: Color,
    orange: Color,
    red: Color,
    tele_body: Color,
    tele_shade: Color,
    vee_body: Color,
    vee_shade: Color,
}

fn color_distance(a: Color, b: Color) -> Option<i32> {
    let (Color::Rgb(ar, ag, ab), Color::Rgb(br, bg, bb)) = (a, b) else {
        return None;
    };
    let dr = ar as i32 - br as i32;
    let dg = ag as i32 - bg as i32;
    let db = ab as i32 - bb as i32;
    Some(dr * dr + dg * dg + db * db)
}

fn colors_are_near(a: Color, b: Color, min_distance: i32) -> bool {
    color_distance(a, b).is_some_and(|d| d < min_distance * min_distance)
}

impl Palette {
    fn new(theme: &Theme) -> Self {
        let tele_body = theme.accent;
        let tele_shade = if colors_are_near(theme.orange, tele_body, 48) {
            if colors_are_near(theme.red, tele_body, 48) {
                theme.foreground
            } else {
                theme.red
            }
        } else {
            theme.orange
        };

        let mut vee_body = theme.red;
        if colors_are_near(theme.accent, vee_body, 55) {
            vee_body = [theme.magenta, theme.orange, theme.cyan, theme.blue]
                .into_iter()
                .find(|candidate| !colors_are_near(theme.accent, *candidate, 55))
                .unwrap_or(theme.magenta);
        }
        let vee_shade = if !colors_are_near(theme.orange, vee_body, 45) {
            theme.orange
        } else if !colors_are_near(theme.accent, vee_body, 45) {
            theme.accent
        } else {
            theme.foreground
        };

        Self {
            background: theme.background,
            muted: theme.muted,
            darker_bg: theme.darker_bg,
            foreground: theme.foreground,
            accent: theme.accent,
            orange: theme.orange,
            red: theme.red,
            tele_body,
            tele_shade,
            vee_body,
            vee_shade,
        }
    }

    fn lit(&self, layer: Layer) -> Option<Color> {
        match layer {
            Layer::Empty => None,
            Layer::TeleBody => Some(self.tele_body),
            Layer::TeleShade => Some(self.tele_shade),
            Layer::TeleGuard => Some(self.darker_bg),
            Layer::TeleMetal => Some(self.foreground),
            Layer::TeleChrome => Some(self.red),
            Layer::VeeBody => Some(self.vee_body),
            Layer::VeeShade => Some(self.vee_shade),
            Layer::VeeGuard => Some(self.darker_bg),
            Layer::VeeMetal => Some(self.foreground),
            Layer::VeeChrome => Some(self.accent),
            Layer::WordA => Some(self.foreground),
            Layer::WordB => Some(self.accent),
        }
    }

    fn dim(&self, layer: Layer) -> Option<Color> {
        match layer {
            Layer::Empty => None,
            Layer::TeleBody | Layer::TeleShade | Layer::VeeBody | Layer::VeeShade => {
                Some(self.muted)
            }
            Layer::WordA | Layer::WordB => Some(self.muted),
            Layer::TeleGuard
            | Layer::TeleMetal
            | Layer::TeleChrome
            | Layer::VeeGuard
            | Layer::VeeMetal
            | Layer::VeeChrome => Some(self.darker_bg),
        }
    }

    fn frontier(&self, layer: Layer) -> Option<Color> {
        (layer != Layer::Empty).then_some(self.orange)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FillState {
    Dim,
    Lit,
    Frontier,
}

fn fill_state(column: usize, progress: f32, width: usize) -> FillState {
    let progress = progress.clamp(0.0, 1.0);
    if progress >= 1.0 {
        return FillState::Lit;
    }
    let scanned = (progress * width as f32).floor() as usize;
    if progress > 0.0 && column == scanned {
        FillState::Frontier
    } else if column < scanned {
        FillState::Lit
    } else {
        FillState::Dim
    }
}

fn layer_color(layer: Layer, state: FillState, palette: &Palette) -> Option<Color> {
    match state {
        FillState::Lit => palette.lit(layer),
        FillState::Dim => palette.dim(layer),
        FillState::Frontier => palette.frontier(layer),
    }
}

fn paint_cell(
    buf: &mut Buffer,
    clip: Rect,
    x: u16,
    y: u16,
    top: Option<Color>,
    bottom: Option<Color>,
    palette: &Palette,
) {
    if x < clip.x || x >= clip.right() || y < clip.y || y >= clip.bottom() {
        return;
    }
    let Some(cell) = buf.cell_mut((x, y)) else {
        return;
    };
    match (top, bottom) {
        (None, None) => {
            cell.set_symbol(" ");
            cell.set_fg(palette.background);
            cell.set_bg(palette.background);
        }
        (Some(top), None) => {
            cell.set_symbol("▀");
            cell.set_fg(top);
            cell.set_bg(palette.background);
        }
        (None, Some(bottom)) => {
            cell.set_symbol("▄");
            cell.set_fg(bottom);
            cell.set_bg(palette.background);
        }
        (Some(top), Some(bottom)) if top == bottom => {
            cell.set_symbol("█");
            cell.set_fg(top);
            cell.set_bg(palette.background);
        }
        (Some(top), Some(bottom)) => {
            cell.set_symbol("▀");
            cell.set_fg(top);
            cell.set_bg(bottom);
        }
    }
}

fn paint_layers(
    buf: &mut Buffer,
    clip: Rect,
    x: u16,
    y: u16,
    layers: &[Vec<PixelCell>],
    progress: f32,
    palette: &Palette,
) {
    let width = layers.first().map(Vec::len).unwrap_or(0);
    for (row, cells) in layers.iter().enumerate() {
        let py = y.saturating_add(row as u16);
        if py < clip.y || py >= clip.bottom() {
            continue;
        }
        for (col, cell) in cells.iter().enumerate() {
            if cell.is_empty() {
                continue;
            }
            let px = x.saturating_add(col as u16);
            if px < clip.x || px >= clip.right() {
                continue;
            }
            let state = fill_state(col, progress, width);
            let top = layer_color(cell.top, state, palette);
            let bottom = layer_color(cell.bottom, state, palette);
            paint_cell(buf, clip, px, py, top, bottom, palette);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_segment(
    buf: &mut Buffer,
    clip: Rect,
    x: u16,
    y: u16,
    text: &str,
    fg: Color,
    bg: Color,
    bold: bool,
) {
    if y < clip.y || y >= clip.bottom() {
        return;
    }
    let mut cursor = x;
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
        if width == 0 {
            continue;
        }
        if cursor >= clip.x && cursor < clip.right() {
            let mut style = Style::default().fg(fg).bg(bg);
            if bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            buf.set_stringn(cursor, y, ch.to_string(), width as usize, style);
        }
        cursor = cursor.saturating_add(width);
    }
}

fn paint_badge(buf: &mut Buffer, area: Rect, top: u16, palette: &Palette) {
    const TEXT: &str = "▐ OMA ROCK ▌";
    let width = UnicodeWidthStr::width(TEXT) as u16;
    if width > area.width {
        return;
    }
    let x = area.x + (area.width - width) / 2;
    paint_segment(
        buf,
        area,
        x,
        top,
        "▐",
        palette.accent,
        palette.background,
        true,
    );
    paint_segment(
        buf,
        area,
        x + 1,
        top,
        " ",
        palette.background,
        palette.background,
        false,
    );
    paint_segment(
        buf,
        area,
        x + 2,
        top,
        "OMA",
        palette.foreground,
        palette.background,
        true,
    );
    paint_segment(
        buf,
        area,
        x + 5,
        top,
        " ",
        palette.background,
        palette.background,
        false,
    );
    paint_segment(
        buf,
        area,
        x + 6,
        top,
        "ROCK",
        palette.accent,
        palette.background,
        true,
    );
    paint_segment(
        buf,
        area,
        x + 10,
        top,
        " ",
        palette.background,
        palette.background,
        false,
    );
    paint_segment(
        buf,
        area,
        x + 11,
        top,
        "▌",
        palette.accent,
        palette.background,
        true,
    );
}

/// Paint the logo centred in `area`, starting at `top` (an absolute buffer
/// row). `progress` sweeps from left to right; `1.0` paints the finished logo.
/// Returns the vertical space used.
pub fn paint_logo(
    buf: &mut Buffer,
    area: Rect,
    top: u16,
    theme: &Theme,
    progress: f32,
    variant: LogoVariant,
) -> u16 {
    let palette = Palette::new(theme);
    if variant == LogoVariant::Badge {
        paint_badge(buf, area, top, &palette);
        return 1;
    }
    let width = logo_width(variant);
    if width > area.width || top >= area.bottom() {
        return 0;
    }
    let x = area.x + (area.width - width) / 2;
    let layers = if variant == LogoVariant::Full {
        full_layers()
    } else {
        wordmark_layers()
    };
    paint_layers(buf, area, x, top, layers, progress, &palette);
    logo_height(variant)
}

/// Paint the tagline under a full logo, filling with the same left-to-right
/// sweep. Only call this when `LogoVariant::Full` was used.
pub fn paint_tagline(buf: &mut Buffer, area: Rect, top: u16, theme: &Theme, progress: f32) {
    let palette = Palette::new(theme);
    if FULL_WIDTH > area.width || top >= area.bottom() || top < area.y {
        return;
    }
    let logo_x = area.x + (area.width - FULL_WIDTH) / 2;
    let start_x = logo_x + (FULL_WIDTH - TAGLINE_WIDTH) / 2;
    let mut column = 0usize;
    for ch in TAGLINE.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width == 0 {
            continue;
        }
        let relative = (start_x - logo_x) as usize + column;
        let state = fill_state(relative, progress, FULL_WIDTH as usize);
        let color = match state {
            FillState::Lit => palette.muted,
            FillState::Dim => palette.darker_bg,
            FillState::Frontier => palette.orange,
        };
        let x = start_x.saturating_add(column as u16);
        if x >= area.x && x < area.right() {
            paint_segment(
                buf,
                area,
                x,
                top,
                &ch.to_string(),
                color,
                palette.background,
                false,
            );
        }
        column += width;
    }
}

/// A centred strip of animated tuning static, rendered with live theme
/// colours. The strip is deliberately narrow so it sits under the tagline
/// without competing with the logo.
pub fn tuning_static(theme: &Theme, frame: usize, width: usize) -> Vec<Span<'static>> {
    let width = width.max(9) | 1;
    let frame = if reduced_motion() { 0 } else { frame };
    let mut spans = Vec::with_capacity(width);
    let center = (width as f32 - 1.0) / 2.0;
    for i in 0..width {
        let distance = ((i as f32 - center) / center.max(1.0)).abs();
        let wave = ((i as f32 * 0.56 - frame as f32 * 0.72).sin() + 1.0) * 0.5;
        let mut seed = (i as u64 + 1)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .wrapping_add((frame as u64 + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9));
        seed ^= seed >> 30;
        seed = seed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        seed ^= seed >> 27;
        seed = seed.wrapping_mul(0x94d0_49bb_1331_11eb);
        seed ^= seed >> 31;
        let jitter = ((seed >> 40) & 0xff) as f32 / 255.0;
        let envelope = 1.0 - distance * 0.38;
        let raw = (wave * 2.3 + jitter * 1.7) * envelope;
        let level = (raw.floor() as usize).min(3);
        let (symbol, color) = match level {
            0 => (" ", theme.muted),
            1 => ("░", theme.muted),
            2 => ("▒", theme.accent),
            _ => ("▓", theme.orange),
        };
        spans.push(Span::styled(
            symbol,
            Style::default().fg(color).bg(theme.background),
        ));
    }
    spans
}

pub fn tuning_static_width() -> usize {
    STATIC_WIDTH
}

const EQ_FRAMES: [&str; 8] = ["▂▄▆", "▃▅▇", "▄▇▅", "▅▆▃", "▆▄▂", "▇▃▄", "▆▂▅", "▅▁▃"];
const STATIC_GLYPHS: [&str; 4] = ["░▒░", "▒░▒", "░▓░", "▒░▓"];

pub fn equalizer(frame: usize) -> &'static str {
    if reduced_motion() {
        EQ_FRAMES[0]
    } else {
        EQ_FRAMES[frame % EQ_FRAMES.len()]
    }
}

pub fn loading_glyph(frame: usize) -> &'static str {
    if reduced_motion() {
        STATIC_GLYPHS[0]
    } else {
        STATIC_GLYPHS[frame % STATIC_GLYPHS.len()]
    }
}

pub fn env_flag(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| {
        let value = value.to_string_lossy();
        !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
    })
}

pub fn reduced_motion() -> bool {
    env_flag("OMAROCK_REDUCED_MOTION")
}

pub fn splash_disabled() -> bool {
    env_flag("OMAROCK_NO_SPLASH") || reduced_motion()
}

/// Eight-bit empty-state icon names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyIcon {
    Star,
    Clock,
    Search,
    Broadcast,
    Genres,
}

impl EmptyIcon {
    pub fn size(self) -> u16 {
        EMPTY_ICON_ROWS
    }
}

pub const EMPTY_ICON_ROWS: u16 = 6;

const STAR_ROWS: [&str; 12] = [
    "......#......",
    ".....###.....",
    ".....###.....",
    "#############",
    ".###########.",
    "..#########..",
    "...#######...",
    "...#######...",
    "..#########..",
    "..###...###..",
    "..##.....##..",
    "..#.......#..",
];
const CLOCK_ROWS: [&str; 12] = [
    "...#######...",
    "..##+++++##..",
    ".##+++++++##.",
    ".#++++X++++#.",
    "#+++++X+++++#",
    "#+++++X+++++#",
    "#+++++XXXXX+#",
    "#+++++++++++#",
    "#+++++++++++#",
    ".#+++++++++#.",
    ".##+++++++##.",
    "..##+++++##..",
];
const SEARCH_ROWS: [&str; 12] = [
    "...####......",
    "..#++++#.....",
    ".#++++++#....",
    ".#++++++#....",
    ".#++++++#....",
    ".#++++++#....",
    "..#++++#.....",
    "...####.##...",
    ".........##..",
    "..........##.",
    "...........##",
    ".............",
];
const BROADCAST_ROWS: [&str; 12] = [
    "..#.......#..",
    "...#.....#...",
    "....#...#....",
    ".....###.....",
    "......+......",
    "......+......",
    "......+......",
    "......+......",
    ".....+++.....",
    "....+++++....",
    "...+++.+++...",
    "..+++...+++..",
];
const GENRES_ROWS: [&str; 12] = [
    "......#......",
    "..##..#..##..",
    ".##...#...##.",
    "##....#....##",
    "#...........#",
    "#...........#",
    "#...........#",
    "##.........##",
    ".##.......##.",
    "..###...###..",
    "....#####....",
    ".............",
];

struct IconPalette {
    primary: Color,
    secondary: Color,
    tertiary: Color,
}

fn icon_palette(theme: &Theme, icon: EmptyIcon) -> IconPalette {
    match icon {
        EmptyIcon::Star => IconPalette {
            primary: theme.yellow,
            secondary: theme.orange,
            tertiary: theme.foreground,
        },
        EmptyIcon::Clock => IconPalette {
            primary: theme.accent,
            secondary: theme.selection,
            tertiary: theme.foreground,
        },
        EmptyIcon::Search => IconPalette {
            primary: theme.accent,
            secondary: theme.selection,
            tertiary: theme.foreground,
        },
        EmptyIcon::Broadcast => IconPalette {
            primary: theme.accent,
            secondary: theme.foreground,
            tertiary: theme.foreground,
        },
        EmptyIcon::Genres => IconPalette {
            primary: theme.orange,
            secondary: theme.accent,
            tertiary: theme.foreground,
        },
    }
}

fn icon_pixel(ch: char, palette: &IconPalette) -> Option<Color> {
    match ch {
        '#' => Some(palette.primary),
        '+' => Some(palette.secondary),
        'X' => Some(palette.tertiary),
        _ => None,
    }
}

/// Paint an empty-state icon centred horizontally in `area`, with its first
/// terminal row at `top`. Returns the terminal rows used.
pub fn paint_empty_icon(
    buf: &mut Buffer,
    area: Rect,
    top: u16,
    theme: &Theme,
    icon: EmptyIcon,
) -> u16 {
    let rows: &[&str; 12] = match icon {
        EmptyIcon::Star => &STAR_ROWS,
        EmptyIcon::Clock => &CLOCK_ROWS,
        EmptyIcon::Search => &SEARCH_ROWS,
        EmptyIcon::Broadcast => &BROADCAST_ROWS,
        EmptyIcon::Genres => &GENRES_ROWS,
    };
    let width = rows[0].chars().count() as u16;
    if width > area.width || top >= area.bottom() {
        return 0;
    }
    let x = area.x + (area.width - width) / 2;
    let palette = icon_palette(theme, icon);
    let logo_palette = Palette::new(theme);
    let total_rows = rows.len() / 2;
    for row in 0..total_rows {
        let y = top.saturating_add(row as u16);
        if y >= area.bottom() {
            break;
        }
        let top_row = icon_row(icon, row * 2);
        let bottom_row = icon_row(icon, row * 2 + 1);
        for col in 0..width as usize {
            let top_color = top_row
                .chars()
                .nth(col)
                .and_then(|ch| icon_pixel(ch, &palette));
            let bottom_color = bottom_row
                .chars()
                .nth(col)
                .and_then(|ch| icon_pixel(ch, &palette));
            paint_cell(
                buf,
                area,
                x + col as u16,
                y,
                top_color,
                bottom_color,
                &logo_palette,
            );
        }
    }
    total_rows as u16
}

fn icon_row(icon: EmptyIcon, row: usize) -> &'static str {
    let rows: &[&str; 12] = match icon {
        EmptyIcon::Star => &STAR_ROWS,
        EmptyIcon::Clock => &CLOCK_ROWS,
        EmptyIcon::Search => &SEARCH_ROWS,
        EmptyIcon::Broadcast => &BROADCAST_ROWS,
        EmptyIcon::Genres => &GENRES_ROWS,
    };
    rows.get(row).copied().unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockup_keeps_guitars_on_their_own_sides_with_clear_gutters() {
        let layers = full_layers();
        assert_eq!(layers.len(), 16);
        assert!(layers.iter().all(|row| row.len() == FULL_WIDTH as usize));
        for row in layers {
            for cell in &row[WORDMARK_X - GUTTER..WORDMARK_X] {
                assert!(cell.is_empty(), "left gutter must stay empty");
            }
            for cell in &row[VEE_X - GUTTER..VEE_X] {
                assert!(cell.is_empty(), "right gutter must stay empty");
            }
            assert!(
                row[..TELE_WIDTH].iter().any(|cell| !cell.is_empty()),
                "Telecaster must occupy the far-left block"
            );
            assert!(
                row[VEE_X..].iter().any(|cell| !cell.is_empty()),
                "Flying V must occupy the far-right block"
            );
        }
    }

    #[test]
    fn wordmark_rows_have_the_declared_width() {
        for line in OMA_ROWS.iter().chain(ROCK_ROWS.iter()) {
            assert_eq!(line.chars().count(), WORDMARK_WIDTH as usize);
        }
        let layers = wordmark_layers();
        assert_eq!(layers.len(), 16);
        assert!(layers[7].iter().all(|cell| cell.is_empty()));
        assert!(layers[8].iter().all(|cell| cell.is_empty()));
    }

    #[test]
    fn preferred_variants_cover_full_wordmark_and_badge_widths() {
        assert_eq!(
            preferred_logo_variant(Rect::new(0, 0, 80, 24)),
            LogoVariant::Full
        );
        assert_eq!(
            preferred_logo_variant(Rect::new(0, 0, 45, 24)),
            LogoVariant::Wordmark
        );
        assert_eq!(
            preferred_logo_variant(Rect::new(0, 0, 30, 10)),
            LogoVariant::Badge
        );
    }

    #[test]
    fn palette_adapts_when_theme_colours_are_close() {
        let mut theme = Theme::default();
        theme.red = theme.accent;
        let palette = Palette::new(&theme);
        assert!(!colors_are_near(palette.vee_body, palette.tele_body, 55));

        let mut warm = Theme::default();
        warm.red = warm.orange;
        let palette = Palette::new(&warm);
        assert!(colors_are_near(palette.vee_body, warm.orange, 10));
        assert!(!colors_are_near(palette.vee_shade, palette.vee_body, 45));
    }

    #[test]
    fn fill_sweeps_left_to_right_and_finishes_lit() {
        assert_eq!(fill_state(0, 0.0, 61), FillState::Dim);
        assert_eq!(fill_state(0, 0.5, 61), FillState::Lit);
        assert_eq!(fill_state(30, 0.5, 61), FillState::Frontier);
        assert_eq!(fill_state(60, 0.5, 61), FillState::Dim);
        assert_eq!(fill_state(0, 1.0, 61), FillState::Lit);
        assert_eq!(fill_state(60, 1.0, 61), FillState::Lit);
        assert_eq!(fill_state(60, 99.0, 61), FillState::Lit);
    }

    #[test]
    fn painting_half_blocks_uses_top_and_bottom_theme_colours() {
        let theme = Theme::default();
        let palette = Palette::new(&theme);
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 4));
        paint_cell(
            &mut buf,
            Rect::new(0, 0, 10, 4),
            1,
            1,
            Some(theme.accent),
            Some(theme.red),
            &palette,
        );
        let cell = &buf[(1, 1)];
        assert_eq!(cell.symbol(), "▀");
        assert_eq!(cell.fg, theme.accent);
        assert_eq!(cell.bg, theme.red);
    }

    #[test]
    fn empty_icon_masks_are_rectangular_and_fit_the_terminal_art_grid() {
        for icon in [
            EmptyIcon::Star,
            EmptyIcon::Clock,
            EmptyIcon::Search,
            EmptyIcon::Broadcast,
            EmptyIcon::Genres,
        ] {
            for row in 0..12 {
                assert_eq!(icon_row(icon, row).chars().count(), 13);
            }
        }
    }

    #[test]
    fn tagline_fits_inside_the_full_logo() {
        assert_eq!(UnicodeWidthStr::width(TAGLINE) as u16, TAGLINE_WIDTH);
        assert_eq!(TAGLINE_WIDTH, 45);
    }
}
