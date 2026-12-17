//! Native embedded terminal.
//!
//! This is deliberately a real terminal, not a command-line facade: a PTY
//! (ConPTY on Windows) owns the child process, `vt100` interprets the byte
//! stream, and the egui view renders cells. Running `ssh user@host` in this
//! terminal therefore gives a real remote shell, with ANSI colors, cursor
//! positioning and interactive password prompts.

use eframe::egui;
use portable_pty::{Child, CommandBuilder, MasterPty, PtyPair, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use tool_panels::theme;

const INITIAL_ROWS: u16 = 24;
const INITIAL_COLS: u16 = 80;
const SCROLLBACK_LINES: usize = 2_000;

pub(crate) struct ConsoleTerminal {
    parser: vt100::Parser,
    session: Option<PtySession>,
    command: String,
    rows: u16,
    cols: u16,
    scrollback: usize,
    status: Option<String>,
    error: Option<String>,
    started_once: bool,
    repaint: egui::Context,
}

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    rx: Receiver<Vec<u8>>,
    exited: bool,
}

impl Drop for PtySession {
    fn drop(&mut self) {
        // Closing the PTY and killing the child is enough; the reader thread
        // observes EOF and exits. We deliberately do not join it here: a
        // console widget must never block the UI thread during restart/exit.
        let _ = self.child.kill();
    }
}

impl ConsoleTerminal {
    pub(crate) fn new(repaint: egui::Context) -> Self {
        Self {
            parser: vt100::Parser::new(INITIAL_ROWS, INITIAL_COLS, SCROLLBACK_LINES),
            session: None,
            command: default_command(),
            rows: INITIAL_ROWS,
            cols: INITIAL_COLS,
            scrollback: 0,
            status: None,
            error: None,
            started_once: false,
            repaint,
        }
    }

    pub(crate) fn ui(&mut self, ui: &mut egui::Ui) {
        self.toolbar(ui);

        let available = ui.available_size();
        if available.x < 40.0 || available.y < 20.0 {
            return;
        }
        let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click());
        if response.clicked() {
            response.request_focus();
        }
        let focused = response.has_focus();

        let font_id = egui::TextStyle::Monospace.resolve(ui.style());
        let (char_width, row_height) = ui.fonts_mut(|fonts| {
            (
                fonts.glyph_width(&font_id, 'M').max(1.0),
                fonts.row_height(&font_id).max(1.0),
            )
        });
        let cols = ((rect.width() / char_width).floor() as u16).clamp(2, 500);
        let rows = ((rect.height() / row_height).floor() as u16).clamp(2, 500);
        self.resize(rows, cols);
        self.ensure_started();
        self.pump();

        if response.hovered() {
            let wheel = ui.input(|input| input.smooth_scroll_delta.y);
            if wheel.abs() > 0.5 {
                let delta = (wheel / row_height).round() as i32;
                self.scroll(delta);
            }
        }
        if focused {
            self.handle_keyboard(ui);
        }

        self.paint(ui, rect, &font_id, char_width, row_height, focused);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("终端");
            ui.add(
                egui::TextEdit::singleline(&mut self.command)
                    .desired_width(320.0)
                    .hint_text("powershell.exe -NoLogo / ssh user@host"),
            );
            if ui.button("重启").clicked() {
                self.restart();
            }
            if ui.button("复制全部").clicked() {
                let contents = self.parser.screen().contents();
                ui.ctx().copy_text(contents);
            }
            if ui.button("清屏").clicked() {
                self.send_bytes(b"\x0c");
            }
            let status = self
                .error
                .clone()
                .or_else(|| self.status.clone())
                .unwrap_or_else(|| "未启动".to_owned());
            ui.small(egui::RichText::new(status).color(if self.error.is_some() {
                theme::red()
            } else {
                theme::text_secondary()
            }));
            if !self.command.trim().is_empty() {
                ui.small("在终端内输入 ssh user@host 即可连接远端");
            }
        });
    }

    fn ensure_started(&mut self) {
        if self.started_once {
            // A failed or exited profile stays put until the user edits the
            // command and presses restart; never respawn from the render loop.
            return;
        }
        self.started_once = true;
        self.spawn();
    }

    fn spawn(&mut self) {
        self.error = None;
        self.scrollback = 0;
        self.parser = vt100::Parser::new(self.rows, self.cols, SCROLLBACK_LINES);
        match self.open_session() {
            Ok(session) => {
                self.session = Some(session);
                self.status = Some("运行中".to_owned());
            }
            Err(error) => {
                self.session = None;
                self.error = Some(format!("启动失败：{error}"));
            }
        }
    }

    fn open_session(&self) -> Result<PtySession, String> {
        let argv = shell_words::split(&self.command)
            .map_err(|error| format!("命令解析失败：{error}"))?;
        if argv.is_empty() {
            return Err("命令为空".to_owned());
        }
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: self.rows,
                cols: self.cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| format!("创建伪终端失败：{error}"))?;
        let PtyPair { slave, master } = pair;
        let mut command = CommandBuilder::new(&argv[0]);
        command.args(&argv[1..]);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        if let Some(home) = home_dir() {
            command.cwd(home);
        }
        let child = slave
            .spawn_command(command)
            .map_err(|error| format!("启动进程失败：{error}"))?;
        drop(slave);
        let writer = master
            .take_writer()
            .map_err(|error| format!("打开终端写入端失败：{error}"))?;
        let mut reader = master
            .try_clone_reader()
            .map_err(|error| format!("打开终端读取端失败：{error}"))?;
        let (tx, rx) = channel();
        let repaint = self.repaint.clone();
        std::thread::Builder::new()
            .name("pty-reader".to_owned())
            .spawn(move || {
                let mut buffer = [0_u8; 8192];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(count) => {
                            if tx.send(buffer[..count].to_vec()).is_err() {
                                break;
                            }
                            repaint.request_repaint();
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
            })
            .map_err(|error| format!("启动终端读取线程失败：{error}"))?;
        Ok(PtySession {
            master,
            writer,
            child,
            rx,
            exited: false,
        })
    }

    fn restart(&mut self) {
        self.session = None;
        self.status = None;
        self.error = None;
        self.scrollback = 0;
        self.parser = vt100::Parser::new(self.rows, self.cols, SCROLLBACK_LINES);
        self.spawn();
    }

    fn resize(&mut self, rows: u16, cols: u16) {
        if rows == self.rows && cols == self.cols {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        self.parser.set_size(rows, cols);
        if let Some(session) = self.session.as_mut() {
            let _ = session.master.resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            });
        }
    }

    fn pump(&mut self) {
        let mut output = Vec::new();
        let mut exited = None;
        if let Some(session) = self.session.as_mut() {
            loop {
                match session.rx.try_recv() {
                    Ok(bytes) => output.extend_from_slice(&bytes),
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            if !session.exited {
                match session.child.try_wait() {
                    Ok(Some(status)) => {
                        session.exited = true;
                        exited = Some(status);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        session.exited = true;
                        self.error = Some(format!("读取进程状态失败：{error}"));
                    }
                }
            }
        }
        if !output.is_empty() {
            self.parser.process(&output);
        }
        if let Some(status) = exited {
            self.status = Some(format!("已退出：{status:?}"));
        }
    }

    fn scroll(&mut self, delta: i32) {
        if self.session.is_none() {
            return;
        }
        let next = (self.scrollback as i32 + delta).max(0) as usize;
        self.parser.set_scrollback(next);
        self.scrollback = self.parser.screen().scrollback();
    }

    fn handle_keyboard(&mut self, ui: &egui::Ui) {
        let events = ui.input(|input| input.events.clone());
        let mut bytes = Vec::new();
        for event in events {
            match event {
                egui::Event::Text(text) => bytes.extend_from_slice(text.as_bytes()),
                egui::Event::Paste(text) => bytes.extend_from_slice(text.as_bytes()),
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if modifiers.ctrl && modifiers.shift && key == egui::Key::C {
                        let contents = self.parser.screen().contents();
                        ui.ctx().copy_text(contents);
                        continue;
                    }
                    if modifiers.ctrl && !modifiers.alt {
                        if key == egui::Key::V || key == egui::Key::C {
                            // Ctrl+C is an interrupt and is sent below; Ctrl+V
                            // is delivered by the Paste event.
                            if key == egui::Key::V {
                                continue;
                            }
                        }
                        if let Some(byte) = ctrl_byte(key) {
                            bytes.push(byte);
                            continue;
                        }
                    }
                    if let Some(sequence) = special_key(key, modifiers.shift) {
                        bytes.extend_from_slice(sequence);
                    }
                }
                _ => {}
            }
        }
        if !bytes.is_empty() {
            self.send_bytes(&bytes);
        }
    }

    fn send_bytes(&mut self, bytes: &[u8]) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let Err(error) = session.writer.write_all(bytes).and_then(|_| session.writer.flush()) {
            self.error = Some(format!("写入终端失败：{error}"));
            return;
        }
        self.scrollback = 0;
        self.parser.set_scrollback(0);
    }

    fn paint(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        font_id: &egui::FontId,
        char_width: f32,
        row_height: f32,
        focused: bool,
    ) {
        let painter = ui.painter_at(rect);
        let background = theme::bg_deep();
        let default_fg = theme::text_primary();
        painter.rect_filled(rect, 0.0, background);
        let screen = self.parser.screen();
        let (screen_rows, screen_cols) = screen.size();
        let visible_rows = screen_rows.min(self.rows);
        let visible_cols = screen_cols.min(self.cols);

        for row in 0..visible_rows {
            for col in 0..visible_cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                let mut fg = vt_color(cell.fgcolor(), default_fg);
                let mut bg = vt_color(cell.bgcolor(), background);
                if cell.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                let origin = egui::pos2(
                    rect.left() + f32::from(col) * char_width,
                    rect.top() + f32::from(row) * row_height,
                );
                let cell_rect =
                    egui::Rect::from_min_size(origin, egui::vec2(char_width, row_height));
                if bg != background {
                    painter.rect_filled(cell_rect, 0.0, bg);
                }
                let contents = cell.contents();
                if contents.is_empty() || contents == " " {
                    continue;
                }
                painter.text(
                    origin,
                    egui::Align2::LEFT_TOP,
                    contents,
                    font_id.clone(),
                    fg,
                );
                if cell.underline() {
                    painter.line_segment(
                        [
                            egui::pos2(origin.x, origin.y + row_height - 1.5),
                            egui::pos2(origin.x + char_width, origin.y + row_height - 1.5),
                        ],
                        egui::Stroke::new(1.0, fg),
                    );
                }
            }
        }

        if self.scrollback == 0 && !screen.hide_cursor() {
            let (cursor_row, cursor_col) = screen.cursor_position();
            if cursor_row < visible_rows && cursor_col < visible_cols {
                let origin = egui::pos2(
                    rect.left() + f32::from(cursor_col) * char_width,
                    rect.top() + f32::from(cursor_row) * row_height,
                );
                let cursor_rect =
                    egui::Rect::from_min_size(origin, egui::vec2(char_width, row_height));
                if focused {
                    painter.rect_filled(cursor_rect, 0.0, theme::blue().gamma_multiply(0.65));
                } else {
                    painter.rect_stroke(
                        cursor_rect,
                        0.0,
                        egui::Stroke::new(1.0, theme::text_secondary()),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }

        if self.scrollback > 0 {
            painter.text(
                egui::pos2(rect.right() - 8.0, rect.bottom() - 6.0),
                egui::Align2::RIGHT_BOTTOM,
                format!("回滚 {} 行", self.scrollback),
                egui::FontId::proportional(11.0),
                theme::text_secondary(),
            );
        }
    }
}

impl Drop for ConsoleTerminal {
    fn drop(&mut self) {
        self.session = None;
    }
}

fn default_command() -> String {
    if cfg!(windows) {
        "powershell.exe -NoLogo".to_owned()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned())
    }
}

fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_dir())
}

fn ctrl_byte(key: egui::Key) -> Option<u8> {
    Some(match key {
        egui::Key::A => 0x01,
        egui::Key::B => 0x02,
        egui::Key::C => 0x03,
        egui::Key::D => 0x04,
        egui::Key::E => 0x05,
        egui::Key::F => 0x06,
        egui::Key::G => 0x07,
        egui::Key::H => 0x08,
        egui::Key::I => 0x09,
        egui::Key::J => 0x0a,
        egui::Key::K => 0x0b,
        egui::Key::L => 0x0c,
        egui::Key::M => 0x0d,
        egui::Key::N => 0x0e,
        egui::Key::O => 0x0f,
        egui::Key::P => 0x10,
        egui::Key::Q => 0x11,
        egui::Key::R => 0x12,
        egui::Key::S => 0x13,
        egui::Key::T => 0x14,
        egui::Key::U => 0x15,
        egui::Key::V => 0x16,
        egui::Key::W => 0x17,
        egui::Key::X => 0x18,
        egui::Key::Y => 0x19,
        egui::Key::Z => 0x1a,
        egui::Key::OpenBracket => 0x1b,
        egui::Key::Backslash => 0x1c,
        egui::Key::CloseBracket => 0x1d,
        egui::Key::Space => 0x00,
        _ => return None,
    })
}

fn special_key(key: egui::Key, shift: bool) -> Option<&'static [u8]> {
    Some(match key {
        egui::Key::Enter => b"\r",
        egui::Key::Backspace => b"\x7f",
        egui::Key::Tab if shift => b"\x1b[Z",
        egui::Key::Tab => b"\t",
        egui::Key::Escape => b"\x1b",
        egui::Key::ArrowUp => b"\x1b[A",
        egui::Key::ArrowDown => b"\x1b[B",
        egui::Key::ArrowRight => b"\x1b[C",
        egui::Key::ArrowLeft => b"\x1b[D",
        egui::Key::Home => b"\x1b[H",
        egui::Key::End => b"\x1b[F",
        egui::Key::Insert => b"\x1b[2~",
        egui::Key::Delete => b"\x1b[3~",
        egui::Key::PageUp => b"\x1b[5~",
        egui::Key::PageDown => b"\x1b[6~",
        egui::Key::F1 => b"\x1bOP",
        egui::Key::F2 => b"\x1bOQ",
        egui::Key::F3 => b"\x1bOR",
        egui::Key::F4 => b"\x1bOS",
        egui::Key::F5 => b"\x1b[15~",
        egui::Key::F6 => b"\x1b[17~",
        egui::Key::F7 => b"\x1b[18~",
        egui::Key::F8 => b"\x1b[19~",
        egui::Key::F9 => b"\x1b[20~",
        egui::Key::F10 => b"\x1b[21~",
        egui::Key::F11 => b"\x1b[23~",
        egui::Key::F12 => b"\x1b[24~",
        _ => return None,
    })
}

fn vt_color(color: vt100::Color, default: egui::Color32) -> egui::Color32 {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Idx(index) => ansi_color(index),
        vt100::Color::Rgb(red, green, blue) => egui::Color32::from_rgb(red, green, blue),
    }
}

fn ansi_color(index: u8) -> egui::Color32 {
    const ANSI: [egui::Color32; 16] = [
        egui::Color32::from_rgb(0, 0, 0),
        egui::Color32::from_rgb(205, 49, 49),
        egui::Color32::from_rgb(13, 188, 121),
        egui::Color32::from_rgb(229, 229, 16),
        egui::Color32::from_rgb(36, 114, 200),
        egui::Color32::from_rgb(188, 63, 188),
        egui::Color32::from_rgb(17, 168, 205),
        egui::Color32::from_rgb(229, 229, 229),
        egui::Color32::from_rgb(102, 102, 102),
        egui::Color32::from_rgb(241, 76, 76),
        egui::Color32::from_rgb(35, 209, 139),
        egui::Color32::from_rgb(245, 245, 67),
        egui::Color32::from_rgb(59, 142, 234),
        egui::Color32::from_rgb(214, 112, 214),
        egui::Color32::from_rgb(41, 184, 219),
        egui::Color32::from_rgb(229, 229, 229),
    ];
    if index < 16 {
        return ANSI[index as usize];
    }
    if index >= 232 {
        let value = 8 + (index - 232) * 10;
        return egui::Color32::from_rgb(value, value, value);
    }
    let index = index - 16;
    let red = index / 36;
    let green = (index % 36) / 6;
    let blue = index % 6;
    let component = |value: u8| if value == 0 { 0 } else { 55 + value * 40 };
    egui::Color32::from_rgb(component(red), component(green), component(blue))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_keys_are_encoded_as_terminal_bytes() {
        assert_eq!(ctrl_byte(egui::Key::C), Some(0x03));
        assert_eq!(ctrl_byte(egui::Key::D), Some(0x04));
        assert_eq!(special_key(egui::Key::Enter, false), Some(&b"\r"[..]));
        assert_eq!(special_key(egui::Key::ArrowUp, false), Some(&b"\x1b[A"[..]));
        assert_eq!(special_key(egui::Key::Tab, true), Some(&b"\x1b[Z"[..]));
    }

    #[test]
    fn ansi_256_palette_maps_cube_and_grayscale() {
        assert_eq!(ansi_color(196), egui::Color32::from_rgb(255, 0, 0));
        assert_eq!(ansi_color(232), egui::Color32::from_rgb(8, 8, 8));
        assert_eq!(ansi_color(255), egui::Color32::from_rgb(238, 238, 238));
    }
}
