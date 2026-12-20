//! Embedded terminal emulator for the dedicated SSH window.
//!
//! Uses the mature `vt100` parser/screen (same engine family used by terminal
//! widgets): cursor addressing, alternate screen, scroll regions, ANSI colors,
//! unicode width and scrollback are handled by the emulator. This module only
//! snapshots its grid into styled runs that GPUI renders as a monospace cell
//! grid.

use std::sync::Arc;
use vt100::{Cell, Color, Parser};

pub(crate) const CELL_WIDTH: f32 = 7.8;
pub(crate) const CELL_HEIGHT: f32 = 18.0;
pub(crate) const TERMINAL_FONT_SIZE: f32 = 12.5;
pub(crate) const TERMINAL_BG: u32 = 0x0b0b0e;
const TERMINAL_FG: u32 = 0xe6e6e8;
const CURSOR_BG: u32 = 0x3b82f6;
const CURSOR_FG: u32 = 0xffffff;
const SCROLLBACK_LINES: usize = 4_000;

const ANSI_PALETTE: [u32; 16] = [
    0x1f2328, 0xcd3131, 0x00b35a, 0xc7a100, 0x2f7de1, 0xbc3fbc, 0x11a8cd, 0xd7d7d7, 0x6e7681,
    0xf47067, 0x4ac26b, 0xe3b341, 0x6ea8fe, 0xd982e8, 0x56d4dd, 0xffffff,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GridRun {
    pub(crate) text: String,
    pub(crate) fg: u32,
    pub(crate) bg: Option<u32>,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) underline: bool,
    pub(crate) width_cells: usize,
}

impl GridRun {
    pub(crate) fn width_px(&self) -> f32 {
        self.width_cells as f32 * CELL_WIDTH
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GridRow {
    pub(crate) runs: Vec<GridRun>,
}

pub(crate) struct SshTerminal {
    parser: Parser,
    rows: u16,
    cols: u16,
    grid: Arc<Vec<GridRow>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CellStyle {
    fg: u32,
    bg: Option<u32>,
    bold: bool,
    italic: bool,
    underline: bool,
}

impl SshTerminal {
    pub(crate) fn new(rows: u16, cols: u16, cursor_enabled: bool) -> Self {
        let rows = rows.max(2);
        let cols = cols.max(20);
        let mut terminal = Self {
            parser: Parser::new(rows, cols, SCROLLBACK_LINES),
            rows,
            cols,
            grid: Arc::new(Vec::new()),
        };
        terminal.rebuild(cursor_enabled);
        terminal
    }

    pub(crate) fn rows(&self) -> u16 {
        self.rows
    }

    pub(crate) fn cols(&self) -> u16 {
        self.cols
    }

    pub(crate) fn grid(&self) -> Arc<Vec<GridRow>> {
        Arc::clone(&self.grid)
    }

    pub(crate) fn process(&mut self, bytes: &[u8], cursor_enabled: bool) -> Vec<u8> {
        self.parser.process(bytes);
        self.rebuild(cursor_enabled);
        self.terminal_responses(bytes)
    }

    fn terminal_responses(&self, bytes: &[u8]) -> Vec<u8> {
        let mut response = Vec::new();
        if bytes.windows(4).any(|window| window == b"\x1b[6n") {
            let (row, col) = self.parser.screen().cursor_position();
            response.extend_from_slice(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
        }
        if bytes.windows(4).any(|window| window == b"\x1b[5n") {
            response.extend_from_slice(b"\x1b[0n");
        }
        if bytes.windows(3).any(|window| window == b"\x1b[c") {
            response.extend_from_slice(b"\x1b[?1;2c");
        }
        response
    }

    pub(crate) fn resize(&mut self, rows: u16, cols: u16, cursor_enabled: bool) -> bool {
        let rows = rows.max(2);
        let cols = cols.max(20);
        if rows == self.rows && cols == self.cols {
            return false;
        }
        self.rows = rows;
        self.cols = cols;
        self.parser.set_size(rows, cols);
        self.rebuild(cursor_enabled);
        true
    }

    pub(crate) fn reset(&mut self, cursor_enabled: bool) {
        self.parser = Parser::new(self.rows, self.cols, SCROLLBACK_LINES);
        self.rebuild(cursor_enabled);
    }

    pub(crate) fn refresh(&mut self, cursor_enabled: bool) {
        self.rebuild(cursor_enabled);
    }

    pub(crate) fn plain_text(&self) -> String {
        self.parser.screen().contents()
    }

    pub(crate) fn scrollback(&self) -> usize {
        self.parser.screen().scrollback()
    }

    pub(crate) fn set_scrollback(&mut self, offset: usize, cursor_enabled: bool) -> usize {
        self.parser.set_scrollback(offset);
        let current = self.parser.screen().scrollback();
        self.rebuild(cursor_enabled);
        current
    }

    pub(crate) fn application_cursor(&self) -> bool {
        self.parser.screen().application_cursor()
    }

    pub(crate) fn title(&self) -> String {
        self.parser.screen().title().to_owned()
    }

    fn rebuild(&mut self, cursor_enabled: bool) {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let cursor = screen.cursor_position();
        let cursor_visible = cursor_enabled && screen.scrollback() == 0 && !screen.hide_cursor();
        let mut grid = Vec::with_capacity(rows as usize);
        for row in 0..rows {
            let mut runs: Vec<GridRun> = Vec::new();
            let mut last_style: Option<CellStyle> = None;
            let mut col = 0;
            while col < cols {
                let Some(cell) = screen.cell(row, col) else {
                    break;
                };
                if cell.is_wide_continuation() {
                    col += 1;
                    continue;
                }
                let wide = cell.is_wide();
                let span = if wide { 2 } else { 1 };
                let mut text = cell.contents();
                if text.is_empty() {
                    text.push(' ');
                }
                let style = cell_style(cell, cursor_visible && cursor == (row, col));
                if last_style == Some(style)
                    && let Some(last) = runs.last_mut()
                {
                    last.text.push_str(&text);
                    last.width_cells += span;
                } else {
                    runs.push(GridRun {
                        text,
                        fg: style.fg,
                        bg: style.bg,
                        bold: style.bold,
                        italic: style.italic,
                        underline: style.underline,
                        width_cells: span,
                    });
                    last_style = Some(style);
                }
                col += span as u16;
            }
            grid.push(GridRow { runs });
        }
        self.grid = Arc::new(grid);
    }
}

fn cell_style(cell: &Cell, cursor: bool) -> CellStyle {
    let bold = cell.bold();
    let mut fg = resolve_color(cell.fgcolor(), TERMINAL_FG, bold);
    let mut bg = match cell.bgcolor() {
        Color::Default => None,
        color => Some(resolve_color(color, TERMINAL_BG, false)),
    };
    if cell.inverse() {
        let inverse_fg = bg.unwrap_or(TERMINAL_BG);
        let inverse_bg = fg;
        fg = inverse_fg;
        bg = Some(inverse_bg);
    }
    if cursor {
        fg = CURSOR_FG;
        bg = Some(CURSOR_BG);
    }
    CellStyle {
        fg,
        bg,
        bold,
        italic: cell.italic(),
        underline: cell.underline(),
    }
}

fn resolve_color(color: Color, default: u32, bold: bool) -> u32 {
    match color {
        Color::Default => default,
        Color::Idx(index) => {
            let index = if bold && index < 8 { index + 8 } else { index };
            indexed_color(index)
        }
        Color::Rgb(red, green, blue) => {
            (u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)
        }
    }
}

fn indexed_color(index: u8) -> u32 {
    match index {
        0..=15 => ANSI_PALETTE[index as usize],
        16..=231 => {
            let value = index - 16;
            let levels = [0_u32, 95, 135, 175, 215, 255];
            let red = levels[(value / 36) as usize];
            let green = levels[((value % 36) / 6) as usize];
            let blue = levels[(value % 6) as usize];
            (red << 16) | (green << 8) | blue
        }
        232..=255 => {
            let gray = 8 + 10 * u32::from(index - 232);
            (gray << 16) | (gray << 8) | gray
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_text(row: &GridRow) -> String {
        row.runs.iter().map(|run| run.text.as_str()).collect()
    }

    #[test]
    fn ansi_colors_bold_and_cursor_render_as_styled_runs() {
        let mut terminal = SshTerminal::new(6, 40, false);
        let _ = terminal.process(b"\x1b[1;32mok\x1b[0m plain", true);
        let grid = terminal.grid();
        let green = grid
            .iter()
            .flat_map(|row| row.runs.iter())
            .find(|run| run.text.contains("ok"))
            .cloned()
            .expect("green run");
        assert_eq!(green.fg, ANSI_PALETTE[10]);
        assert!(green.bold);
        let cursor_row = &terminal.grid()[0];
        assert!(
            cursor_row
                .runs
                .iter()
                .any(|run| run.bg == Some(CURSOR_BG) && run.fg == CURSOR_FG)
        );
    }

    #[test]
    fn cursor_positioning_and_clearing_drive_the_grid() {
        let mut terminal = SshTerminal::new(4, 20, false);
        let _ = terminal.process(b"hello\x1b[2;3Hxy", false);
        let grid = terminal.grid();
        assert_eq!(row_text(&grid[0]).trim_end(), "hello");
        assert!(row_text(&grid[1]).starts_with("  xy"));
        let _ = terminal.process(b"\x1b[2J\x1b[Hworld", false);
        let grid = terminal.grid();
        assert!(row_text(&grid[0]).starts_with("world"));
        assert!(row_text(&grid[1]).trim().is_empty());
    }

    #[test]
    fn scrollback_and_resize_preserve_terminal_history() {
        let mut terminal = SshTerminal::new(2, 12, false);
        let _ = terminal.process(b"one\r\ntwo\r\nthree\r\nfour", false);
        assert!(row_text(&terminal.grid()[0]).starts_with("three"));
        let offset = terminal.set_scrollback(2, false);
        assert_eq!(offset, 2);
        assert!(row_text(&terminal.grid()[0]).starts_with("one"));
        terminal.set_scrollback(0, false);
        assert!(terminal.resize(3, 20, false));
        assert_eq!((terminal.rows(), terminal.cols()), (3, 20));
        assert_eq!(terminal.grid().len(), 3);
    }

    #[test]
    fn alternate_screen_restores_previous_screen() {
        let mut terminal = SshTerminal::new(4, 20, false);
        let _ = terminal.process(b"shell", false);
        let _ = terminal.process(b"\x1b[?1049h\x1b[2Jfullscreen", false);
        assert!(row_text(&terminal.grid()[0]).starts_with("fullscreen"));
        let _ = terminal.process(b"\x1b[?1049l", false);
        assert!(row_text(&terminal.grid()[0]).starts_with("shell"));
    }

    #[test]
    fn answers_dsr_cursor_position_queries_with_one_based_position() {
        let mut terminal = SshTerminal::new(4, 20, false);
        let _ = terminal.process(b"ab\x1b[6n", false);
        assert_eq!(terminal_responses_for(&terminal, b"\x1b[6n"), b"\x1b[1;3R");
        let _ = terminal.process(b"\x1b[3;5H\x1b[6n", false);
        assert_eq!(terminal_responses_for(&terminal, b"\x1b[6n"), b"\x1b[3;5R");
    }

    fn terminal_responses_for(terminal: &SshTerminal, bytes: &[u8]) -> Vec<u8> {
        terminal.terminal_responses(bytes)
    }
}
