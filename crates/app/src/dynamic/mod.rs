//! 插件动态面板宿主：订阅 `ui.*` 总线事件，维护表单/图表/仪表盘/姿态/表格状态。

pub mod ingest;
mod render;
mod render_terminal;
mod render_widgets;
mod schema;
mod terminal;

use crate::WorkbenchApp;
use gpui::{App, Context, Entity, FocusHandle, Focusable};
use schema::{DynamicField, DynamicFieldKind, compact_number};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use terminal::TerminalState;
use tool_core::{Direction, Event, LogLevel, Payload, topics};
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_ui::TextInput;

const SUB_CAP: usize = 1024;
const UI_EVENT_CAP: usize = 4096;
const UI_EVENT_DRAIN: usize = 1024;
const MAX_SERIES_SAMPLES: usize = 600;
const MAX_TABLE_ROWS: usize = 2000;

pub fn panel_hash(id: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[derive(Debug, Clone, Default)]
pub struct DynamicTick {
    pub changed: bool,
    pub opened: Vec<u64>,
    pub closed: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct GaugeZone {
    pub from: f64,
    pub to: f64,
    pub color: String,
}

#[derive(Debug, Clone)]
pub struct TableColumn {
    pub id: String,
    pub title: String,
    pub width: f32,
}

#[derive(Debug, Clone)]
pub struct TableRow {
    pub id: String,
    pub cells: Map<String, Value>,
}

pub struct DynamicPanel {
    pub key: String,
    pub title: String,
    pub owner: Option<String>,
    pub card: bool,
    pub kind: DynamicKind,
}

pub enum DynamicKind {
    Chart(ChartState),
    Form(FormState),
    Attitude(AttitudeState),
    Gauge(GaugeState),
    Table(TableState),
    Terminal(TerminalState),
}

pub struct ChartState {
    subscription: Subscription,
    pub series: BTreeMap<String, VecDeque<(f64, f64)>>,
}

pub struct FormState {
    pub fields: Vec<DynamicField>,
    pub auto_apply: bool,
    pub show_apply: bool,
    pub inputs: HashMap<String, Entity<TextInput>>,
    input_cache: HashMap<String, String>,
    pub(super) _subscriptions: Vec<gpui::Subscription>,
}

pub struct AttitudeState {
    subscription: Subscription,
    pub roll: f64,
    pub pitch: f64,
    pub yaw: f64,
    pub samples: u64,
}

pub struct GaugeState {
    subscription: Subscription,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub unit: String,
    pub label: String,
    pub status: String,
    pub zones: Vec<GaugeZone>,
    pub samples: u64,
}

pub struct TableState {
    pub columns: Vec<TableColumn>,
    pub rows: Vec<TableRow>,
    pub max_rows: usize,
}

pub struct DynamicPanels {
    bus: DataBus,
    ui_sub: Subscription,
    panels: BTreeMap<u64, DynamicPanel>,
    last_error: Option<String>,
}

impl DynamicPanels {
    pub fn new(bus: &DataBus) -> Self {
        Self {
            bus: bus.clone(),
            ui_sub: bus.subscribe_lossy_bounded(TopicFilter::prefix("ui."), UI_EVENT_CAP),
            panels: BTreeMap::new(),
            last_error: None,
        }
    }

    pub fn title(&self, id: u64) -> Option<&str> {
        self.panels.get(&id).map(|panel| panel.title.as_str())
    }

    pub fn panel(&self, id: u64) -> Option<&DynamicPanel> {
        self.panels.get(&id)
    }

    pub fn input_focus_panel(&self, focus: &FocusHandle, cx: &App) -> Option<u64> {
        self.panels
            .iter()
            .find_map(|(id, panel)| match &panel.kind {
                DynamicKind::Form(form) => form
                    .inputs
                    .values()
                    .any(|input| &input.focus_handle(cx) == focus)
                    .then_some(*id),
                DynamicKind::Terminal(terminal) => {
                    (&terminal.input.focus_handle(cx) == focus).then_some(*id)
                }
                _ => None,
            })
    }

    pub fn owner_of(&self, key: &str) -> Option<&str> {
        self.panels
            .values()
            .find(|panel| panel.key == key)
            .and_then(|panel| panel.owner.as_deref())
    }

    pub fn remove_by_plugin(&mut self, plugin_id: &str) -> Vec<u64> {
        let ids: Vec<u64> = self
            .panels
            .iter()
            .filter(|(_, panel)| panel.owner.as_deref() == Some(plugin_id))
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            self.panels.remove(id);
        }
        ids
    }

    pub fn tick(&mut self, cx: &mut Context<WorkbenchApp>) -> DynamicTick {
        let mut tick = DynamicTick::default();
        self.ingest_ui_events(cx, &mut tick);
        tick.changed |= self.ingest_data();
        tick.changed |= self.sync_form_inputs(cx);
        tick.changed |= self.sync_terminal_inputs(cx);
        tick
    }

    fn is_allowed(&self, panel_id: &str, source: &str) -> bool {
        let id = panel_hash(panel_id);
        match self.panels.get(&id) {
            None => true,
            Some(panel) => match &panel.owner {
                Some(owner) => source == format!("plugin:{owner}"),
                None => !source.starts_with("plugin:"),
            },
        }
    }

    fn report_error(&mut self, message: String) {
        self.bus.publish(Event::system_log(
            LogLevel::Warn,
            "ui.dynamic",
            message.clone(),
        ));
        self.last_error = Some(message);
    }

    pub fn toggle_bool(&mut self, id: u64, field_id: &str, cx: &mut Context<WorkbenchApp>) {
        if let Some(panel) = self.panels.get_mut(&id)
            && let DynamicKind::Form(form) = &mut panel.kind
            && let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id)
        {
            let current = field.value.as_bool().unwrap_or(false);
            field.value = Value::Bool(!current);
            if form.auto_apply {
                let key = panel.key.clone();
                let fields = form.fields.clone();
                publish_form_changed(&self.bus, &key, &fields);
            }
        }
        let _ = cx;
    }

    pub fn step_field(
        &mut self,
        id: u64,
        field_id: &str,
        delta: f64,
        cx: &mut Context<WorkbenchApp>,
    ) {
        if let Some(panel) = self.panels.get_mut(&id)
            && let DynamicKind::Form(form) = &mut panel.kind
            && let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id)
        {
            let value = field.value.as_f64().unwrap_or(0.0) + delta;
            let value = clamp_field_value(field, value);
            field.value = Value::from(value);
            if let Some(input) = form.inputs.get(field_id).cloned() {
                form.input_cache
                    .insert(field_id.to_owned(), value.to_string());
                input.update(cx, |input, cx| {
                    input.set_text_silent(value.to_string(), cx);
                });
            }
            if form.auto_apply {
                publish_form_changed(&self.bus, &panel.key, &form.fields);
            }
        }
    }

    pub fn select_list_option(&mut self, id: u64, field_id: &str, value: String) {
        if let Some(panel) = self.panels.get_mut(&id)
            && let DynamicKind::Form(form) = &mut panel.kind
            && let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id)
        {
            field.value = Value::String(value);
            if form.auto_apply {
                publish_form_changed(&self.bus, &panel.key, &form.fields);
            }
        }
    }

    pub fn cycle_field(&mut self, id: u64, field_id: &str, values: &[String]) {
        if values.is_empty() {
            return;
        }
        if let Some(panel) = self.panels.get_mut(&id)
            && let DynamicKind::Form(form) = &mut panel.kind
            && let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id)
        {
            let current = value_text(&field.value);
            let Some(next) = next_cycle_value(values, &current) else {
                return;
            };
            field.value = Value::String(next);
            if form.auto_apply {
                publish_form_changed(&self.bus, &panel.key, &form.fields);
            }
        }
    }

    pub fn apply_form(&mut self, id: u64) {
        if let Some(panel) = self.panels.get(&id)
            && let DynamicKind::Form(form) = &panel.kind
        {
            publish_form_changed(&self.bus, &panel.key, &form.fields);
        }
    }

    pub fn press_button(&self, id: u64, field_id: &str) {
        let Some(panel) = self.panels.get(&id) else {
            return;
        };
        let DynamicKind::Form(form) = &panel.kind else {
            return;
        };
        let Some(field) = form.fields.iter().find(|f| f.id == field_id) else {
            return;
        };
        let values: Map<String, Value> = form
            .fields
            .iter()
            .filter(|f| !is_display_only(f.kind))
            .map(|f| (f.id.clone(), f.value.clone()))
            .collect();
        self.bus.publish(Event::new(
            topics::UI_FORM_ACTION,
            format!("ui.panel:{}", panel.key),
            Direction::Internal,
            Payload::Json(json!({
                "panel_id": panel.key,
                "field_id": field.id,
                "kind": "button_clicked",
                "action": field.action,
                "values": values
            })),
        ));
    }

    pub fn browse_file(&self, id: u64, field_id: &str) {
        let Some(panel) = self.panels.get(&id) else {
            return;
        };
        let DynamicKind::Form(form) = &panel.kind else {
            return;
        };
        let Some(field) = form.fields.iter().find(|f| f.id == field_id) else {
            return;
        };
        let filters: Vec<Value> = field
            .filters
            .iter()
            .map(|filter| json!({"name": filter.name, "extensions": filter.extensions}))
            .collect();
        self.bus.publish(Event::new(
            topics::UI_FORM_FILE_BROWSE,
            format!("ui.panel:{}", panel.key),
            Direction::Internal,
            Payload::Json(json!({
                "panel_id": panel.key,
                "field_id": field.id,
                "filters": filters
            })),
        ));
    }
}

impl TableState {
    fn set_rows(&mut self, value: Value) {
        self.rows.clear();
        self.append_rows(value);
    }

    fn append_rows(&mut self, value: Value) {
        let Value::Array(rows) = value else {
            return;
        };
        let incoming: Vec<Map<String, Value>> = rows
            .into_iter()
            .filter_map(|row| match row {
                Value::Object(cells) => Some(cells),
                _ => None,
            })
            .collect();
        let explicit: HashSet<String> = incoming
            .iter()
            .filter_map(|cells| cells.get("id").map(value_text).filter(|id| !id.is_empty()))
            .collect();
        let mut used: HashSet<String> = self.rows.iter().map(|row| row.id.clone()).collect();
        let mut next = self.rows.len();
        for cells in incoming {
            let explicit_id = cells.get("id").map(value_text).filter(|id| !id.is_empty());
            let id = match explicit_id {
                Some(id) => id,
                None => loop {
                    let candidate = next.to_string();
                    next += 1;
                    if !used.contains(&candidate) && !explicit.contains(&candidate) {
                        break candidate;
                    }
                },
            };
            used.insert(id.clone());
            self.rows.push(TableRow { id, cells });
        }
        if self.rows.len() > self.max_rows {
            let remove = self.rows.len() - self.max_rows;
            self.rows.drain(0..remove);
        }
    }

    fn remove_rows(&mut self, value: Value) {
        let Value::Array(ids) = value else {
            return;
        };
        let ids: Vec<String> = ids.iter().map(value_text).collect();
        self.rows.retain(|row| !ids.contains(&row.id));
    }
}

#[derive(Clone, Copy)]
enum FieldOp {
    Set,
    Enabled,
    Visible,
}

#[derive(Clone, Copy)]
enum TableOp {
    Set,
    Append,
    Remove,
    Clear,
}

fn publish_form_changed(bus: &DataBus, key: &str, fields: &[DynamicField]) {
    let mut values = Map::new();
    for field in fields {
        if !is_display_only(field.kind) {
            values.insert(field.id.clone(), field.value.clone());
        }
    }
    bus.publish(Event::new(
        topics::UI_FORM_CHANGED,
        format!("ui.panel:{key}"),
        Direction::Internal,
        Payload::Json(json!({"panel_id": key, "values": values})),
    ));
}

fn is_display_only(kind: DynamicFieldKind) -> bool {
    matches!(
        kind,
        DynamicFieldKind::Separator
            | DynamicFieldKind::Label
            | DynamicFieldKind::Progress
            | DynamicFieldKind::Status
            | DynamicFieldKind::Button
    )
}

pub fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number
            .as_f64()
            .map(compact_number)
            .unwrap_or_else(|| number.to_string()),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn typed_field_value(field: &DynamicField, text: String) -> Value {
    if matches!(
        field.kind,
        DynamicFieldKind::Number | DynamicFieldKind::Slider
    ) {
        return match text.parse::<f64>() {
            Ok(value) => Value::from(clamp_field_value(field, value)),
            Err(_) => Value::String(text),
        };
    }
    Value::String(text)
}

fn clamp_field_value(field: &DynamicField, value: f64) -> f64 {
    let min = field
        .min
        .filter(|value| !value.is_nan())
        .unwrap_or(f64::NEG_INFINITY);
    let max = field
        .max
        .filter(|value| !value.is_nan())
        .unwrap_or(f64::INFINITY)
        .max(min);
    let value = if value.is_nan() { min } else { value };
    value.clamp(min, max)
}

/// 循环控件的下一个选项：当前值不在选项里时落到第一项，而不是跳过它。
fn next_cycle_value(values: &[String], current: &str) -> Option<String> {
    if values.is_empty() {
        return None;
    }
    match values.iter().position(|item| item == current) {
        Some(index) => values.get((index + 1) % values.len()).cloned(),
        None => values.first().cloned(),
    }
}

fn parse_zones(value: Option<&Value>) -> Vec<GaugeZone> {
    let Some(Value::Array(zones)) = value else {
        return Vec::new();
    };
    zones
        .iter()
        .filter_map(|zone| {
            Some(GaugeZone {
                from: zone.get("from").and_then(Value::as_f64)?,
                to: zone.get("to").and_then(Value::as_f64)?,
                color: zone
                    .get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("blue")
                    .to_owned(),
            })
        })
        .collect()
}

fn parse_columns(value: Option<&Value>) -> Vec<TableColumn> {
    let Some(Value::Array(columns)) = value else {
        return Vec::new();
    };
    columns
        .iter()
        .filter_map(|column| {
            let id = column
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| column.as_str())?
                .to_owned();
            Some(TableColumn {
                title: column
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_owned(),
                width: column.get("width").and_then(Value::as_f64).unwrap_or(110.0) as f32,
                id,
            })
        })
        .collect()
}

fn ingest_chart(chart: &mut ChartState) -> bool {
    let mut changed = false;
    for event in chart.subscription.drain_limited(500) {
        let fallback = event.timestamp_ms as f64;
        match &event.payload {
            Payload::Json(Value::Object(object)) => {
                let x = ["t", "time", "timestamp"]
                    .iter()
                    .find_map(|key| object.get(*key).and_then(Value::as_f64))
                    .unwrap_or(fallback);
                for (name, value) in object {
                    if matches!(name.as_str(), "t" | "time" | "timestamp") {
                        continue;
                    }
                    if let Some(y) = value.as_f64() {
                        push_sample(chart, name, x, y);
                        changed = true;
                    }
                }
            }
            Payload::Text(text) if push_text_sample(chart, fallback, text) => {
                changed = true;
            }
            _ => {}
        }
    }
    changed
}

fn push_sample(chart: &mut ChartState, name: &str, x: f64, y: f64) {
    let samples = chart.series.entry(name.to_owned()).or_default();
    samples.push_back((x, y));
    while samples.len() > MAX_SERIES_SAMPLES {
        samples.pop_front();
    }
}

fn push_text_sample(chart: &mut ChartState, fallback_x: f64, text: &str) -> bool {
    let mut x = fallback_x;
    let mut values = Vec::new();
    for part in text.split(',') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let Ok(value) = value.trim().parse::<f64>() else {
            continue;
        };
        if matches!(key, "t" | "time" | "timestamp") {
            x = value;
        } else {
            values.push((key.to_owned(), value));
        }
    }
    let changed = !values.is_empty();
    for (name, value) in values {
        push_sample(chart, &name, x, value);
    }
    changed
}

fn ingest_gauge(gauge: &mut GaugeState) -> bool {
    let mut changed = false;
    for event in gauge.subscription.drain_limited(500) {
        let value = match &event.payload {
            Payload::Json(Value::Number(number)) => number.as_f64(),
            Payload::Json(Value::Object(object)) => {
                object.get("value").and_then(Value::as_f64).or_else(|| {
                    object.iter().find_map(|(key, value)| {
                        (!matches!(key.as_str(), "t" | "time" | "timestamp"))
                            .then(|| value.as_f64())
                            .flatten()
                    })
                })
            }
            Payload::Text(text) => text.split(',').find_map(|part| {
                let (key, value) = part.split_once('=')?;
                (key.trim() == "value")
                    .then(|| value.trim().parse::<f64>().ok())
                    .flatten()
            }),
            _ => None,
        };
        if let Some(value) = value {
            gauge.value = value;
            gauge.samples += 1;
            changed = true;
        }
    }
    changed
}

fn ingest_attitude(attitude: &mut AttitudeState) -> bool {
    let mut changed = false;
    for event in attitude.subscription.drain_limited(500) {
        let angles = match &event.payload {
            Payload::Json(value) => (
                value.get("roll").and_then(Value::as_f64),
                value.get("pitch").and_then(Value::as_f64),
                value.get("yaw").and_then(Value::as_f64),
            ),
            Payload::Text(text) => parse_text_angles(text),
            _ => (None, None, None),
        };
        if let (Some(roll), Some(pitch), Some(yaw)) = angles {
            attitude.roll = roll;
            attitude.pitch = pitch;
            attitude.yaw = yaw;
            attitude.samples += 1;
            changed = true;
        }
    }
    changed
}

fn parse_text_angles(text: &str) -> (Option<f64>, Option<f64>, Option<f64>) {
    let (mut roll, mut pitch, mut yaw) = (None, None, None);
    for part in text.split(',') {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let Ok(value) = value.trim().parse::<f64>() else {
            continue;
        };
        match key.trim() {
            "roll" => roll = Some(value),
            "pitch" => pitch = Some(value),
            "yaw" => yaw = Some(value),
            _ => {}
        }
    }
    (roll, pitch, yaw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slider_field(min: Option<f64>, max: Option<f64>) -> DynamicField {
        DynamicField {
            id: "value".to_owned(),
            label: "Value".to_owned(),
            kind: DynamicFieldKind::Slider,
            value: Value::Null,
            options: Vec::new(),
            min,
            max,
            step: None,
            rows: None,
            variant: None,
            text: None,
            filters: Vec::new(),
            enabled: true,
            visible: true,
            action: None,
        }
    }

    fn table_state() -> TableState {
        TableState {
            columns: Vec::new(),
            rows: Vec::new(),
            max_rows: 100,
        }
    }

    #[test]
    fn typed_slider_text_becomes_clamped_number() {
        let field = slider_field(Some(0.0), Some(10.0));
        assert_eq!(
            typed_field_value(&field, "7.5".to_owned()),
            Value::from(7.5)
        );
        assert_eq!(
            typed_field_value(&field, "99".to_owned()),
            Value::from(10.0)
        );
        assert_eq!(
            typed_field_value(&field, "oops".to_owned()),
            Value::String("oops".to_owned())
        );
        let text = DynamicField {
            kind: DynamicFieldKind::Text,
            ..slider_field(None, None)
        };
        assert_eq!(
            typed_field_value(&text, "42".to_owned()),
            Value::String("42".to_owned())
        );
    }

    #[test]
    fn clamp_field_value_normalizes_inverted_bounds() {
        let inverted = slider_field(Some(10.0), Some(5.0));
        assert_eq!(clamp_field_value(&inverted, 7.0), 10.0);
        assert_eq!(clamp_field_value(&inverted, 99.0), 10.0);
        let lower_only = slider_field(Some(10.0), None);
        assert_eq!(clamp_field_value(&lower_only, 2.0), 10.0);
        let nan_min = slider_field(Some(f64::NAN), Some(5.0));
        assert_eq!(clamp_field_value(&nan_min, 7.0), 5.0);
    }

    #[test]
    fn table_append_ids_are_sequential_and_skip_explicit_ids() {
        let mut table = table_state();
        table.append_rows(json!([{"a": 1}, {"a": 2}]));
        table.append_rows(json!([{"a": 3}]));
        let ids: Vec<&str> = table.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["0", "1", "2"]);

        let mut explicit = table_state();
        explicit.append_rows(json!([
            {"a": 1},
            {"id": "0", "a": 2},
            {"a": 3}
        ]));
        let ids: Vec<&str> = explicit.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, vec!["1", "0", "2"]);
    }

    #[test]
    fn cycle_unknown_current_selects_first_option() {
        let values: Vec<String> = ["A", "B", "C"]
            .iter()
            .map(|value| (*value).to_owned())
            .collect();
        assert_eq!(next_cycle_value(&values, "missing").as_deref(), Some("A"));
        assert_eq!(next_cycle_value(&values, "A").as_deref(), Some("B"));
        assert_eq!(next_cycle_value(&values, "C").as_deref(), Some("A"));
        assert_eq!(next_cycle_value(&[], "A"), None);
    }

    #[test]
    fn ui_subscription_preserves_table_clear_and_append_order() {
        let bus = DataBus::new();
        let mut panels = DynamicPanels::new(&bus);
        let key = "table.order";
        let id = panel_hash(key);
        panels.panels.insert(
            id,
            DynamicPanel {
                key: key.to_owned(),
                title: key.to_owned(),
                owner: None,
                card: false,
                kind: DynamicKind::Table(table_state()),
            },
        );
        bus.publish(Event::new(
            topics::UI_TABLE_CLEAR,
            "app",
            Direction::Internal,
            Payload::Json(json!({ "panel_id": key })),
        ));
        bus.publish(Event::new(
            topics::UI_TABLE_APPEND_ROWS,
            "app",
            Direction::Internal,
            Payload::Json(json!({
                "panel_id": key,
                "rows": [{"a": 1}, {"a": 2}]
            })),
        ));
        let events = panels.ui_sub.drain_limited(16);
        let ordered: Vec<&str> = events.iter().map(|event| event.topic.as_str()).collect();
        assert_eq!(
            ordered,
            vec![topics::UI_TABLE_CLEAR, topics::UI_TABLE_APPEND_ROWS]
        );
        for event in events {
            let Some(op) = ingest::table_op_for_topic(&event.topic) else {
                continue;
            };
            assert!(panels.apply_table(event, op));
        }
        let DynamicKind::Table(table) = &panels.panels[&id].kind else {
            panic!("expected table panel");
        };
        assert_eq!(table.rows.len(), 2);
    }

    #[test]
    fn ui_subscription_preserves_remove_and_create_order() {
        let bus = DataBus::new();
        let panels = DynamicPanels::new(&bus);
        let key = "panel.order";
        bus.publish(Event::new(
            topics::UI_PANEL_REMOVE,
            "app",
            Direction::Internal,
            Payload::Json(json!({ "id": key })),
        ));
        bus.publish(Event::new(
            topics::UI_PANEL_CREATE,
            "app",
            Direction::Internal,
            Payload::Json(json!({ "id": key, "kind": "table" })),
        ));
        let events = panels.ui_sub.drain_limited(16);
        let ordered: Vec<&str> = events.iter().map(|event| event.topic.as_str()).collect();
        assert_eq!(
            ordered,
            vec![topics::UI_PANEL_REMOVE, topics::UI_PANEL_CREATE]
        );
    }
}
