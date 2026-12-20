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
        if self.terminal.interactive
            && direction == Direction::Tx
            && self.connected_port().as_deref() == Some(port.as_str())
        {
            // 交互模式下远端 PTY 会回显输入；不再额外插入喧闹的 TX 行。
            return false;
        }
        let key = (port.clone(), is_rx);
        let (complete, leftover, pending_timestamp, leftover_ends_cr, carried_partial) = {
            let window = self.settings.terminal_merge_window_ms;
            let pending =
                self.serial_lines
                    .entry(key.clone())
                    .or_insert_with(|| PendingSerialLine {
                        bytes: Vec::new(),
                        timestamp: timestamp.clone(),
                        last_instant: Instant::now(),
                        skip_leading_lf: false,
                        partial_row_id: None,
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
            let carried_partial = pending.partial_row_id.take();
            (
                complete,
                leftover,
                pending.timestamp.clone(),
                ends_cr,
                carried_partial,
            )
        };
        let (changed, partial_row) = self.commit_serial_chunk(
            complete,
            &leftover,
            carried_partial,
            &pending_timestamp,
            &port,
            direction,
        );
        if let Some(pending) = self.serial_lines.get_mut(&key) {
            pending.partial_row_id = partial_row;
            if leftover_ends_cr && !leftover.is_empty() {
                pending.skip_leading_lf = true;
            }
        }
        let keep = self.serial_lines.get(&key).is_some_and(|pending| {
            !pending.bytes.is_empty() || pending.skip_leading_lf || pending.partial_row_id.is_some()
        });
        if !keep {
            self.serial_lines.remove(&key);
        }
        changed
    }

    fn commit_serial_chunk(
        &mut self,
        complete: Vec<(Vec<u8>, &'static str)>,
        leftover: &[u8],
        carried_partial: Option<u64>,
        timestamp: &str,
        port: &str,
        direction: Direction,
    ) -> (bool, Option<u64>) {
        let mut changed = false;
        let mut partial_row = carried_partial;
        let mut first_partial = partial_row.take();
        for (line, ending) in complete {
            if let Some(id) = first_partial.take()
                && self.terminal.append_row(id, &line, ending)
            {
                changed = true;
                continue;
            }
            self.push_terminal_row(timestamp, port, direction, &line, ending);
            changed = true;
        }
        if first_partial.is_some() {
            partial_row = first_partial;
        }
        if !leftover.is_empty() {
            for (line, ending) in split_line_bytes(leftover) {
                if let Some(id) = partial_row
                    && self.terminal.append_row(id, &line, ending)
                {
                    changed = true;
                    if !ending.is_empty() {
                        partial_row = None;
                    }
                    continue;
                }
                let id = self.push_terminal_row(timestamp, port, direction, &line, ending);
                changed = true;
                partial_row = ending.is_empty().then_some(id);
            }
        }
        (changed, partial_row)
    }

    fn push_terminal_row(
        &mut self,
        timestamp: &str,
        port: &str,
        direction: Direction,
        bytes: &[u8],
        ending: &str,
    ) -> u64 {
        let (text, hex) = terminal_row_payload(bytes, ending);
        self.terminal.push(TermRow {
            id: 0,
            timestamp: timestamp.to_owned(),
            port: port.to_owned(),
            direction,
            text,
            hex,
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
            let Some(mut pending) = self.serial_lines.remove(&key) else {
                continue;
            };
            if pending.bytes.is_empty() {
                continue;
            }
            let ends_cr = pending.bytes.last() == Some(&b'\r');
            let direction = if key.1 { Direction::Rx } else { Direction::Tx };
            if self.terminal.interactive && direction == Direction::Rx {
                let mut row_id = pending.partial_row_id;
                for (line, ending) in split_line_bytes(&pending.bytes) {
                    if let Some(id) = row_id
                        && self.terminal.append_row(id, &line, ending)
                    {
                        changed = true;
                        if !ending.is_empty() {
                            row_id = None;
                        }
                        continue;
                    }
                    let id = self.push_terminal_row(
                        &pending.timestamp,
                        &key.0,
                        direction,
                        &line,
                        ending,
                    );
                    changed = true;
                    row_id = ending.is_empty().then_some(id);
                }
                pending.bytes.clear();
                pending.last_instant = now;
                pending.partial_row_id = row_id;
                if ends_cr {
                    pending.skip_leading_lf = true;
                }
                self.serial_lines.insert(key, pending);
                continue;
            }
            for (line, ending) in split_line_bytes(&pending.bytes) {
                self.push_terminal_row(&pending.timestamp, &key.0, direction, &line, ending);
                changed = true;
            }
            if ends_cr {
                self.serial_lines.insert(
                    key,
                    PendingSerialLine {
                        bytes: Vec::new(),
                        timestamp: pending.timestamp,
                        last_instant: now,
                        skip_leading_lf: true,
                        partial_row_id: None,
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

fn terminal_row_payload(bytes: &[u8], ending: &str) -> (String, String) {
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    text.push_str(ending);
    let mut with_ending = Vec::with_capacity(bytes.len() + ending.len());
    with_ending.extend_from_slice(bytes);
    with_ending.extend_from_slice(ending.as_bytes());
    (text, format_hex(&with_ending))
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
