//! 插件动态面板宿主：订阅 `ui.*` 总线事件，维护表单/图表/仪表盘/姿态/表格状态。

pub mod ingest;
mod render;
mod render_widgets;
mod schema;

use crate::Showcase;
use gpui::{AppContext, Context, Entity, px};
use schema::{DynamicField, DynamicFieldKind, compact_number, parse_fields};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use tool_core::{Direction, Event, LogLevel, Payload, topics};
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_ui::TextInput;

const SUB_CAP: usize = 1024;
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
}

pub struct ChartState {
    subscription: Subscription,
    pub series: BTreeMap<String, VecDeque<(f64, f64)>>,
}

pub struct FormState {
    pub fields: Vec<DynamicField>,
    pub auto_apply: bool,
    pub inputs: HashMap<String, Entity<TextInput>>,
    input_cache: HashMap<String, String>,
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
    create_sub: Subscription,
    remove_sub: Subscription,
    set_value_sub: Subscription,
    set_values_sub: Subscription,
    set_enabled_sub: Subscription,
    set_visible_sub: Subscription,
    file_selected_sub: Subscription,
    table_set_sub: Subscription,
    table_append_sub: Subscription,
    table_remove_sub: Subscription,
    table_clear_sub: Subscription,
    panels: BTreeMap<u64, DynamicPanel>,
    last_error: Option<String>,
}

impl DynamicPanels {
    pub fn new(bus: &DataBus) -> Self {
        let sub = |topic: &str| bus.subscribe_lossy_bounded(TopicFilter::exact(topic), SUB_CAP);
        Self {
            bus: bus.clone(),
            create_sub: sub(topics::UI_PANEL_CREATE),
            remove_sub: sub(topics::UI_PANEL_REMOVE),
            set_value_sub: sub(topics::UI_FORM_SET_VALUE),
            set_values_sub: sub(topics::UI_PANEL_SET_VALUES),
            set_enabled_sub: sub(topics::UI_FORM_SET_ENABLED),
            set_visible_sub: sub(topics::UI_FORM_SET_VISIBLE),
            file_selected_sub: sub(topics::UI_FORM_FILE_SELECTED),
            table_set_sub: sub(topics::UI_TABLE_SET_ROWS),
            table_append_sub: sub(topics::UI_TABLE_APPEND_ROWS),
            table_remove_sub: sub(topics::UI_TABLE_REMOVE_ROWS),
            table_clear_sub: sub(topics::UI_TABLE_CLEAR),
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

    pub fn tick(&mut self, cx: &mut Context<Showcase>) -> DynamicTick {
        let mut tick = DynamicTick::default();
        self.ingest_creates(cx, &mut tick);
        self.ingest_removes(&mut tick);
        tick.changed |= self.ingest_field_events(cx);
        self.ingest_file_selected(cx);
        tick.changed |= self.ingest_table_events();
        tick.changed |= self.ingest_data();
        tick.changed |= self.sync_form_inputs(cx);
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

    pub fn toggle_bool(&mut self, id: u64, field_id: &str, cx: &mut Context<Showcase>) {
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

    pub fn step_field(&mut self, id: u64, field_id: &str, delta: f64, cx: &mut Context<Showcase>) {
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

    pub fn cycle_field(&mut self, id: u64, field_id: &str, values: &[String]) {
        if values.is_empty() {
            return;
        }
        if let Some(panel) = self.panels.get_mut(&id)
            && let DynamicKind::Form(form) = &mut panel.kind
            && let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id)
        {
            let current = value_text(&field.value);
            let index = values.iter().position(|item| *item == current).unwrap_or(0);
            let next = values[(index + 1) % values.len()].clone();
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
        for (index, row) in rows.into_iter().enumerate() {
            let Value::Object(cells) = row else {
                continue;
            };
            let id = cells
                .get("id")
                .map(value_text)
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| format!("{}", self.rows.len() + index));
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

fn clamp_field_value(field: &DynamicField, value: f64) -> f64 {
    let min = field.min.unwrap_or(f64::NEG_INFINITY);
    let max = field.max.unwrap_or(f64::INFINITY);
    value.clamp(min, max)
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
