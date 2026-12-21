//! Raw keyboard forwarding for the interactive terminal mode.

use super::*;
use gpui::{KeyDownEvent, Modifiers};

fn control_byte(key: &str) -> Option<u8> {
    if key.len() == 1 {
        let ch = key.as_bytes()[0].to_ascii_lowercase();
        if ch.is_ascii_lowercase() {
            return Some(ch - b'a' + 1);
        }
        return match ch {
            b'@' | b' ' | b'`' => Some(0),
            b'[' => Some(0x1b),
            b'\\' => Some(0x1c),
            b']' => Some(0x1d),
            b'^' => Some(0x1e),
            b'_' => Some(0x1f),
            b'?' => Some(0x7f),
            _ => None,
        };
    }
    match key {
        "space" => Some(0),
        _ => None,
    }
}

fn special_sequence(key: &str, shift: bool) -> Option<&'static str> {
    Some(match key {
        "enter" | "return" => "\r",
        "tab" if shift => "\x1b[Z",
        "tab" => "\t",
        "backspace" => "\x7f",
        "delete" => "\x1b[3~",
        "insert" => "\x1b[2~",
        "escape" => "\x1b",
        "up" => "\x1b[A",
        "down" => "\x1b[B",
        "right" => "\x1b[C",
        "left" => "\x1b[D",
        "home" => "\x1b[H",
        "end" => "\x1b[F",
        "pageup" => "\x1b[5~",
        "pagedown" => "\x1b[6~",
        "space" => " ",
        "f1" => "\x1bOP",
        "f2" => "\x1bOQ",
        "f3" => "\x1bOR",
        "f4" => "\x1bOS",
        "f5" => "\x1b[15~",
        "f6" => "\x1b[17~",
        "f7" => "\x1b[18~",
        "f8" => "\x1b[19~",
        "f9" => "\x1b[20~",
        "f10" => "\x1b[21~",
        "f11" => "\x1b[23~",
        "f12" => "\x1b[24~",
        _ => return None,
    })
}

fn raw_key_bytes(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Option<Vec<u8>> {
    if modifiers.platform {
        return None;
    }
    if modifiers.control
        && let Some(byte) = control_byte(key)
    {
        return Some(vec![byte]);
    }
    if let Some(sequence) = special_sequence(key, modifiers.shift) {
        if modifiers.alt && !sequence.starts_with('\x1b') {
            let mut bytes = vec![0x1b];
            bytes.extend_from_slice(sequence.as_bytes());
            return Some(bytes);
        }
        return Some(sequence.as_bytes().to_vec());
    }
    if let Some(text) = key_char.filter(|text| !text.is_empty()) {
        let mut bytes = Vec::with_capacity(text.len() + usize::from(modifiers.alt));
        if modifiers.alt {
            bytes.push(0x1b);
        }
        bytes.extend_from_slice(text.as_bytes());
        return Some(bytes);
    }
    let mut chars = key.chars();
    let ch = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let ch = if modifiers.shift && ch.is_ascii_lowercase() {
        ch.to_ascii_uppercase()
    } else {
        ch
    };
    let mut buffer = [0_u8; 4];
    let encoded = ch.encode_utf8(&mut buffer);
    let mut bytes = Vec::with_capacity(encoded.len() + usize::from(modifiers.alt));
    if modifiers.alt {
        bytes.push(0x1b);
    }
    bytes.extend_from_slice(encoded.as_bytes());
    Some(bytes)
}

pub(crate) fn interactive_key_bytes(event: &KeyDownEvent) -> Option<Vec<u8>> {
    raw_key_bytes(
        &event.keystroke.key,
        event.keystroke.key_char.as_deref(),
        event.keystroke.modifiers,
    )
}

impl Showcase {
    pub(crate) fn toggle_terminal_interactive(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.terminal.interactive {
            self.terminal.interactive = false;
            self.status_message = "已退出交互模式".to_owned();
            cx.notify();
            return;
        }
        let Some(port) = self.connected_port() else {
            self.status_message =
                "请先连接串口再进入交互模式（SSH 请使用 Dock 中的 SSH 面板）".to_owned();
            cx.notify();
            return;
        };
        if self.is_network_port(&port) {
            self.status_message = "网络模拟串口不支持交互模式".to_owned();
            cx.notify();
            return;
        }
        self.terminal.interactive = true;
        self.terminal.ctx_menu = None;
        if let Some(focus) = self.terminal.focus.clone() {
            window.focus(&focus, cx);
        }
        self.status_message = format!("交互模式已开启：按键直接发送到 {port}（Ctrl+Shift+X 退出）");
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods(control: bool, alt: bool, shift: bool) -> Modifiers {
        Modifiers {
            control,
            alt,
            shift,
            platform: false,
            ..Modifiers::default()
        }
    }

    #[test]
    fn printable_and_modified_characters_map_to_raw_bytes() {
        assert_eq!(
            raw_key_bytes("a", Some("a"), mods(false, false, false)),
            Some(b"a".to_vec())
        );
        assert_eq!(
            raw_key_bytes("a", Some("A"), mods(false, false, true)),
            Some(b"A".to_vec())
        );
        assert_eq!(
            raw_key_bytes("c", Some("c"), mods(true, false, false)),
            Some(vec![0x03])
        );
        assert_eq!(
            raw_key_bytes("x", Some("x"), mods(false, true, false)),
            Some(vec![0x1b, b'x'])
        );
        assert_eq!(
            raw_key_bytes(
                "a",
                Some("a"),
                Modifiers {
                    platform: true,
                    ..Modifiers::default()
                }
            ),
            None
        );
    }

    #[test]
    fn control_editing_and_navigation_sequences_are_terminal_standard() {
        assert_eq!(
            raw_key_bytes("enter", None, mods(false, false, false)),
            Some(b"\r".to_vec())
        );
        assert_eq!(
            raw_key_bytes("tab", None, mods(false, false, true)),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            raw_key_bytes("backspace", None, mods(false, false, false)),
            Some(vec![0x7f])
        );
        assert_eq!(
            raw_key_bytes("delete", None, mods(false, false, false)),
            Some(b"\x1b[3~".to_vec())
        );
        assert_eq!(
            raw_key_bytes("up", None, mods(false, false, false)),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            raw_key_bytes("d", Some("d"), mods(true, false, false)),
            Some(vec![0x04])
        );
        assert_eq!(
            raw_key_bytes("escape", None, mods(false, false, false)),
            Some(vec![0x1b])
        );
    }
}
