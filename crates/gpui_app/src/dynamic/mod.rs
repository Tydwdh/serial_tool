//! 插件动态面板宿主：订阅 `ui.*` 总线事件，维护表单/图表/仪表盘/姿态/表格状态。

mod render;
pub mod schema;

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

    fn ingest_creates(&mut self, cx: &mut Context<Showcase>, tick: &mut DynamicTick) {
        for event in self.create_sub.drain_limited(64) {
            match self.create_from_event(event, cx) {
                Ok(Some((_key, id))) => {
                    tick.opened.push(id);
                    tick.changed = true;
                    self.last_error = None;
                }
                Ok(None) => {}
                Err(error) => self.report_error(error),
            }
        }
    }

    fn ingest_removes(&mut self, tick: &mut DynamicTick) {
        for event in self.remove_sub.drain_limited(64) {
            let source = event.source.clone();
            let key = match &event.payload {
                Payload::Json(value) => value
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                Payload::Text(text) => text.trim().to_owned(),
                _ => String::new(),
            };
            if key.is_empty() || !self.is_allowed(&key, &source) {
                continue;
            }
            let id = panel_hash(&key);
            if self.panels.remove(&id).is_some() {
                tick.closed.push(id);
                tick.changed = true;
            }
        }
    }

    fn create_from_event(
        &mut self,
        event: Event,
        cx: &mut Context<Showcase>,
    ) -> Result<Option<(String, u64)>, String> {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return Ok(None);
        };
        let Some(object) = value.as_object() else {
            return Err("ui.panel.create payload must be an object".to_owned());
        };
        let Some(key) = object.get("id").and_then(Value::as_str) else {
            return Err("ui.panel.create requires id".to_owned());
        };
        let id = panel_hash(key);
        let new_owner = source.strip_prefix("plugin:");
        if self.panels.contains_key(&id) {
            let existing = self.panels[&id].owner.as_deref();
            if existing != new_owner {
                return Err(format!("panel id '{key}' owner conflict"));
            }
        }
        let title = object
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_owned();
        let card = object.get("card").and_then(Value::as_bool).unwrap_or(false);
        let kind = self.build_kind(object, cx)?;
        self.panels.insert(
            id,
            DynamicPanel {
                key: key.to_owned(),
                title,
                owner: new_owner.map(str::to_owned),
                card,
                kind,
            },
        );
        Ok(Some((key.to_owned(), id)))
    }

    fn build_kind(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<Showcase>,
    ) -> Result<DynamicKind, String> {
        let kind = object
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("chart");
        match kind {
            "chart" => {
                let filter = if let Some(topic) = object.get("topic").and_then(Value::as_str) {
                    TopicFilter::exact(topic)
                } else {
                    let prefix = object
                        .get("topic_prefix")
                        .and_then(Value::as_str)
                        .unwrap_or("protocol.");
                    TopicFilter::prefix(prefix)
                };
                Ok(DynamicKind::Chart(ChartState {
                    subscription: self.bus.subscribe_lossy_bounded(filter, 4096),
                    series: BTreeMap::new(),
                }))
            }
            "form" => {
                let fields = parse_fields(object.get("fields"))?;
                let auto_apply = object
                    .get("auto_apply")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let mut inputs = HashMap::new();
                let mut cache = HashMap::new();
                for field in &fields {
                    if matches!(
                        field.kind,
                        DynamicFieldKind::Text
                            | DynamicFieldKind::Number
                            | DynamicFieldKind::TextArea
                            | DynamicFieldKind::Slider
                    ) {
                        let initial = value_text(&field.value);
                        let label = field.label.clone();
                        let entity = cx.new(|cx| {
                            TextInput::new(label.clone(), initial.clone(), cx).font_size(px(11.5))
                        });
                        inputs.insert(field.id.clone(), entity);
                        cache.insert(field.id.clone(), initial);
                    }
                }
                Ok(DynamicKind::Form(FormState {
                    fields,
                    auto_apply,
                    inputs,
                    input_cache: cache,
                }))
            }
            "attitude" | "attitude3d" => {
                let topic = object
                    .get("topic")
                    .and_then(Value::as_str)
                    .unwrap_or(topics::PROTOCOL_IMU_ATTITUDE);
                Ok(DynamicKind::Attitude(AttitudeState {
                    subscription: self
                        .bus
                        .subscribe_lossy_bounded(TopicFilter::exact(topic), SUB_CAP),
                    roll: 0.0,
                    pitch: 0.0,
                    yaw: 0.0,
                    samples: 0,
                }))
            }
            "gauge" => {
                let topic = object
                    .get("topic")
                    .and_then(Value::as_str)
                    .unwrap_or("protocol.gauge");
                let min = object.get("min").and_then(Value::as_f64).unwrap_or(0.0);
                let max = object.get("max").and_then(Value::as_f64).unwrap_or(100.0);
                Ok(DynamicKind::Gauge(GaugeState {
                    subscription: self
                        .bus
                        .subscribe_lossy_bounded(TopicFilter::exact(topic), SUB_CAP),
                    value: min,
                    min,
                    max,
                    unit: object
                        .get("unit")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    label: object
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    status: String::new(),
                    zones: parse_zones(object.get("zones")),
                    samples: 0,
                }))
            }
            "table" => Ok(DynamicKind::Table(TableState {
                columns: parse_columns(object.get("columns")),
                rows: Vec::new(),
                max_rows: object
                    .get("max_rows")
                    .and_then(Value::as_u64)
                    .map(|v| (v as usize).min(MAX_TABLE_ROWS))
                    .unwrap_or(1000),
            })),
            other => Err(format!("不支持的动态面板类型 '{other}'")),
        }
    }

    fn ingest_field_events(&mut self, cx: &mut Context<Showcase>) -> bool {
        let mut changed = false;
        for event in self.set_value_sub.drain_limited(128) {
            changed |= self.apply_field_update(event, FieldOp::Set, cx);
        }
        for event in self.set_values_sub.drain_limited(128) {
            changed |= self.apply_values_update(event, cx);
        }
        for event in self.set_enabled_sub.drain_limited(128) {
            changed |= self.apply_field_update(event, FieldOp::Enabled, cx);
        }
        for event in self.set_visible_sub.drain_limited(128) {
            changed |= self.apply_field_update(event, FieldOp::Visible, cx);
        }
        changed
    }

    fn apply_field_update(
        &mut self,
        event: Event,
        op: FieldOp,
        cx: &mut Context<Showcase>,
    ) -> bool {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return false;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        let field_id = value.get("field_id").and_then(Value::as_str).unwrap_or("");
        let new_value = value.get("value").cloned().unwrap_or(Value::Null);
        if !self.is_allowed(panel_id, &source) {
            return false;
        }
        let id = panel_hash(panel_id);
        let Some(panel) = self.panels.get_mut(&id) else {
            return false;
        };
        let mut result = false;
        match (&mut panel.kind, op) {
            (DynamicKind::Form(form), FieldOp::Set) => {
                if let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id) {
                    field.value = new_value.clone();
                    if let Some(input) = form.inputs.get(field_id).cloned() {
                        let text = value_text(&new_value);
                        form.input_cache.insert(field_id.to_owned(), text.clone());
                        input.update(cx, |input, cx| input.set_text_silent(text, cx));
                    }
                    result = true;
                }
            }
            (DynamicKind::Form(form), FieldOp::Enabled) => {
                if let (Some(field), Some(enabled)) = (
                    form.fields.iter_mut().find(|f| f.id == field_id),
                    new_value.as_bool(),
                ) {
                    field.enabled = enabled;
                    result = true;
                }
            }
            (DynamicKind::Form(form), FieldOp::Visible) => {
                if let (Some(field), Some(visible)) = (
                    form.fields.iter_mut().find(|f| f.id == field_id),
                    new_value.as_bool(),
                ) {
                    field.visible = visible;
                    result = true;
                }
            }
            (DynamicKind::Gauge(gauge), FieldOp::Set) if field_id == "value" => {
                if let Some(value) = new_value.as_f64() {
                    gauge.value = value;
                    result = true;
                }
            }
            (DynamicKind::Gauge(gauge), FieldOp::Set) if field_id == "status" => {
                if let Some(status) = new_value.as_str() {
                    gauge.status = status.to_owned();
                    result = true;
                }
            }
            _ => {}
        }
        result
    }

    fn apply_values_update(&mut self, event: Event, cx: &mut Context<Showcase>) -> bool {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return false;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        let Some(values) = value.get("values").and_then(Value::as_object) else {
            return false;
        };
        if !self.is_allowed(panel_id, &source) {
            return false;
        }
        let id = panel_hash(panel_id);
        let Some(panel) = self.panels.get_mut(&id) else {
            return false;
        };
        match &mut panel.kind {
            DynamicKind::Form(form) => {
                for field in &mut form.fields {
                    if let Some(value) = values.get(&field.id) {
                        field.value = value.clone();
                        if let Some(input) = form.inputs.get(&field.id).cloned() {
                            let text = value_text(value);
                            form.input_cache.insert(field.id.clone(), text.clone());
                            input.update(cx, |input, cx| input.set_text_silent(text, cx));
                        }
                    }
                }
                true
            }
            DynamicKind::Gauge(gauge) => {
                if let Some(value) = values.get("value").and_then(Value::as_f64) {
                    gauge.value = value;
                }
                if let Some(status) = values.get("status").and_then(Value::as_str) {
                    gauge.status = status.to_owned();
                }
                true
            }
            DynamicKind::Table(table) => {
                if let Some(rows) = values.get("rows") {
                    table.set_rows(rows.clone());
                }
                true
            }
            _ => false,
        }
    }

    fn ingest_file_selected(&mut self, cx: &mut Context<Showcase>) {
        for event in self.file_selected_sub.drain_limited(32) {
            if event.source != "ui" && event.source != "app" {
                continue;
            }
            let Payload::Json(value) = event.payload else {
                continue;
            };
            let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
            let field_id = value.get("field_id").and_then(Value::as_str).unwrap_or("");
            let path = value
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let id = panel_hash(panel_id);
            let mut publish = None;
            if let Some(panel) = self.panels.get_mut(&id)
                && let DynamicKind::Form(form) = &mut panel.kind
            {
                if let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id) {
                    field.value = Value::String(path);
                }
                if form.auto_apply {
                    publish = Some((panel.key.clone(), form.fields.clone()));
                }
            }
            if let Some((key, fields)) = publish {
                publish_form_changed(&self.bus, &key, &fields);
            }
            let _ = cx;
        }
    }

    fn ingest_table_events(&mut self) -> bool {
        for event in self.table_set_sub.drain_limited(128) {
            self.apply_table(event, TableOp::Set);
        }
        for event in self.table_append_sub.drain_limited(128) {
            self.apply_table(event, TableOp::Append);
        }
        for event in self.table_remove_sub.drain_limited(128) {
            self.apply_table(event, TableOp::Remove);
        }
        for event in self.table_clear_sub.drain_limited(128) {
            self.apply_table(event, TableOp::Clear);
        }
        false
    }

    fn apply_table(&mut self, event: Event, op: TableOp) {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        if !self.is_allowed(panel_id, &source) {
            return;
        }
        let id = panel_hash(panel_id);
        let Some(panel) = self.panels.get_mut(&id) else {
            return;
        };
        let DynamicKind::Table(table) = &mut panel.kind else {
            return;
        };
        let rows = value
            .get("rows")
            .cloned()
            .unwrap_or(Value::Array(Vec::new()));
        match op {
            TableOp::Set => table.set_rows(rows),
            TableOp::Append => table.append_rows(rows),
            TableOp::Remove => table.remove_rows(rows),
            TableOp::Clear => table.rows.clear(),
        }
    }

    fn ingest_data(&mut self) -> bool {
        let mut changed = false;
        for panel in self.panels.values_mut() {
            match &mut panel.kind {
                DynamicKind::Chart(chart) => changed |= ingest_chart(chart),
                DynamicKind::Gauge(gauge) => changed |= ingest_gauge(gauge),
                DynamicKind::Attitude(attitude) => changed |= ingest_attitude(attitude),
                _ => {}
            }
        }
        changed
    }

    fn sync_form_inputs(&mut self, cx: &mut Context<Showcase>) -> bool {
        let mut changed = false;
        let mut publish = Vec::new();
        for panel in self.panels.values_mut() {
            let DynamicKind::Form(form) = &mut panel.kind else {
                continue;
            };
            let mut field_changed = false;
            let ids: Vec<String> = form.inputs.keys().cloned().collect();
            for id in ids {
                let Some(input) = form.inputs.get(&id) else {
                    continue;
                };
                let text = input.read(cx).value().to_owned();
                if form
                    .input_cache
                    .get(&id)
                    .is_some_and(|cache| *cache == text)
                {
                    continue;
                }
                form.input_cache.insert(id.clone(), text.clone());
                if let Some(field) = form.fields.iter_mut().find(|f| f.id == id) {
                    field.value = if field.kind == DynamicFieldKind::Number {
                        text.parse::<f64>()
                            .ok()
                            .map(Value::from)
                            .unwrap_or(Value::String(text))
                    } else {
                        Value::String(text)
                    };
                    field_changed = true;
                }
            }
            if field_changed {
                changed = true;
                if form.auto_apply {
                    publish.push((panel.key.clone(), form.fields.clone()));
                }
            }
        }
        for (key, fields) in publish {
            publish_form_changed(&self.bus, &key, &fields);
        }
        changed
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
