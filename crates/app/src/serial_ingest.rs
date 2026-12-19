use super::*;

impl Showcase {
    pub(crate) fn ingest_serial_event(&mut self, event: Event) -> bool {
        let Some((direction, port, timestamp, is_rx, bytes)) = parse_serial_event(event) else {
            return false;
        };
        if direction == Direction::Rx {
            self.rx_bytes += bytes.len() as u64;
        } else if direction == Direction::Tx {
            self.tx_bytes += bytes.len() as u64;
        }
        let key = (port.clone(), is_rx);
        let (complete, leftover, pending_timestamp, leftover_ends_cr) = {
            let window = self.settings.terminal_merge_window_ms;
            let pending =
                self.serial_lines
                    .entry(key.clone())
                    .or_insert_with(|| PendingSerialLine {
                        bytes: Vec::new(),
                        timestamp: timestamp.clone(),
                        last_instant: Instant::now(),
                        skip_leading_lf: false,
                    });
            let mut slice = bytes.as_slice();
            if pending.bytes.is_empty() && pending.skip_leading_lf {
                if slice.first() == Some(&b'\n') {
                    slice = &slice[1..];
                }
                pending.skip_leading_lf = false;
                pending.timestamp = timestamp.clone();
            }
            pending.bytes.extend_from_slice(slice);
            pending.last_instant = Instant::now();
            let complete = drain_complete_lines(&mut pending.bytes);
            let flush_now = !pending.bytes.is_empty()
                && (window == 0 || pending.bytes.len() >= MAX_PENDING_SERIAL_BYTES);
            let leftover = if flush_now {
                std::mem::take(&mut pending.bytes)
            } else {
                Vec::new()
            };
            let ends_cr = leftover.last() == Some(&b'\r');
            (complete, leftover, pending.timestamp.clone(), ends_cr)
        };
        let mut changed = false;
        for (line, ending) in complete {
            changed |=
                self.push_terminal_bytes(&pending_timestamp, &port, direction, &line, ending);
        }
        if !leftover.is_empty() {
            for (line, ending) in split_line_bytes(&leftover) {
                changed |=
                    self.push_terminal_bytes(&pending_timestamp, &port, direction, &line, ending);
            }
            if leftover_ends_cr && let Some(pending) = self.serial_lines.get_mut(&key) {
                pending.skip_leading_lf = true;
            }
        }
        if !self
            .serial_lines
            .get(&key)
            .is_some_and(|pending| !pending.bytes.is_empty() || pending.skip_leading_lf)
        {
            self.serial_lines.remove(&key);
        }
        changed
    }

    fn push_terminal_bytes(
        &mut self,
        timestamp: &str,
        port: &str,
        direction: Direction,
        bytes: &[u8],
        ending: &str,
    ) -> bool {
        let mut text = String::from_utf8_lossy(bytes).into_owned();
        text.push_str(ending);
        let mut with_ending = Vec::with_capacity(bytes.len() + ending.len());
        with_ending.extend_from_slice(bytes);
        with_ending.extend_from_slice(ending.as_bytes());
        self.terminal.push(TermRow {
            id: 0,
            timestamp: timestamp.to_owned(),
            port: port.to_owned(),
            direction,
            text,
            hex: format_hex(&with_ending),
        })
    }

    pub(crate) fn flush_idle_serial_lines(&mut self) -> bool {
        let window = Duration::from_millis(self.settings.terminal_merge_window_ms);
        let now = Instant::now();
        let ready: Vec<(String, bool)> = self
            .serial_lines
            .iter()
            .filter(|(_, pending)| {
                !pending.bytes.is_empty() && now.duration_since(pending.last_instant) >= window
            })
            .map(|(key, _)| key.clone())
            .collect();
        let mut changed = false;
        for key in ready {
            let Some(pending) = self.serial_lines.remove(&key) else {
                continue;
            };
            if pending.bytes.is_empty() {
                continue;
            }
            let ends_cr = pending.bytes.last() == Some(&b'\r');
            let direction = if key.1 { Direction::Rx } else { Direction::Tx };
            for (line, ending) in split_line_bytes(&pending.bytes) {
                changed |=
                    self.push_terminal_bytes(&pending.timestamp, &key.0, direction, &line, ending);
            }
            if ends_cr {
                self.serial_lines.insert(
                    key,
                    PendingSerialLine {
                        bytes: Vec::new(),
                        timestamp: pending.timestamp,
                        last_instant: now,
                        skip_leading_lf: true,
                    },
                );
            }
        }
        changed
    }

    pub(crate) fn ingest_log_event(&mut self, event: Event) -> bool {
        let level = event
            .meta_get("level")
            .and_then(|value| value.as_str())
            .and_then(LogLevel::parse_name)
            .unwrap_or(LogLevel::Info);
        let message = event.payload.text_lossy();
        let timestamp = format_timestamp_ms(event.timestamp_ms);
        self.logs.push(LogRow {
            id: 0,
            timestamp,
            level,
            source: event.source,
            message,
        })
    }
}

fn parse_serial_event(event: Event) -> Option<(Direction, String, String, bool, Vec<u8>)> {
    let direction = event.direction;
    let bytes = match &event.payload {
        Payload::Bytes(bytes) => bytes.clone(),
        Payload::Text(text) => text.as_bytes().to_vec(),
        Payload::Json(value) => value.to_string().into_bytes(),
        Payload::Empty => Vec::new(),
    };
    if bytes.is_empty() {
        return None;
    }
    let port = event
        .meta_get("port")
        .and_then(|value| value.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            event
                .source
                .strip_prefix("serial:")
                .unwrap_or(&event.source)
                .to_owned()
        });
    let timestamp = format_timestamp_ms(event.timestamp_ms);
    Some((
        direction,
        port,
        timestamp,
        direction == Direction::Rx,
        bytes,
    ))
}
