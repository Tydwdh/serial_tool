use std::collections::{BTreeMap, HashMap};

use gpui::{AppContext, Context, px};
use serde_json::{Map, Value};
use tool_core::{Event, Payload, topics};
use tool_databus::TopicFilter;
use tool_ui::TextInput;

use super::schema::{DynamicFieldKind, parse_fields};
use super::terminal::TerminalState;
use super::{
    AttitudeState, ChartState, DynamicKind, DynamicPanel, DynamicPanels, DynamicTick, FieldOp,
    FormState, GaugeState, MAX_TABLE_ROWS, SUB_CAP, TableOp, TableState, UI_EVENT_DRAIN,
    ingest_attitude, ingest_chart, ingest_gauge, panel_hash, parse_columns, parse_zones,
    publish_form_changed, typed_field_value, value_text,
};
use crate::WorkbenchApp;

impl DynamicPanels {
    pub(super) fn ingest_ui_events(
        &mut self,
        cx: &mut Context<WorkbenchApp>,
        tick: &mut DynamicTick,
    ) {
        for event in self.ui_sub.drain_limited(UI_EVENT_DRAIN) {
            self.apply_ui_event(event, cx, tick);
        }
    }

    fn apply_ui_event(
        &mut self,
        event: Event,
        cx: &mut Context<WorkbenchApp>,
        tick: &mut DynamicTick,
    ) {
        let topic = event.topic.clone();
        if let Some(op) = table_op_for_topic(&topic) {
            tick.changed |= self.apply_table(event, op);
            return;
        }
        match topic.as_str() {
            topics::UI_PANEL_CREATE => self.handle_create_event(event, cx, tick),
            topics::UI_PANEL_REMOVE => self.handle_remove_event(event, tick),
            topics::UI_FORM_SET_VALUE => {
                tick.changed |= self.apply_field_update(event, FieldOp::Set, cx);
            }
            topics::UI_PANEL_SET_VALUES => {
                tick.changed |= self.apply_values_update(event, cx);
            }
            topics::UI_FORM_SET_ENABLED => {
                tick.changed |= self.apply_field_update(event, FieldOp::Enabled, cx);
            }
            topics::UI_FORM_SET_VISIBLE => {
                tick.changed |= self.apply_field_update(event, FieldOp::Visible, cx);
            }
            topics::UI_FORM_SET_OPTIONS => {
                tick.changed |= self.apply_options_update(event);
            }
            topics::UI_TERMINAL_WRITE => {
                tick.changed |= self.apply_terminal_write(event);
            }
            topics::UI_TERMINAL_CLEAR => {
                tick.changed |= self.apply_terminal_clear(event);
            }
            topics::UI_FORM_FILE_SELECTED => {
                tick.changed |= self.apply_file_selected(event);
            }
            _ => {}
        }
    }

    fn handle_create_event(
        &mut self,
        event: Event,
        cx: &mut Context<WorkbenchApp>,
        tick: &mut DynamicTick,
    ) {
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

    fn handle_remove_event(&mut self, event: Event, tick: &mut DynamicTick) {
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
            return;
        }
        let id = panel_hash(&key);
        if self.panels.remove(&id).is_some() {
            tick.closed.push(id);
            tick.changed = true;
        }
    }

    pub(super) fn create_from_event(
        &mut self,
        event: Event,
        cx: &mut Context<WorkbenchApp>,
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

    pub(super) fn build_kind(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<WorkbenchApp>,
    ) -> Result<DynamicKind, String> {
        let kind = object
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("chart");
        match kind {
            "chart" => Ok(self.build_chart_kind(object)),
            "form" => self.build_form_kind(object, cx),
            "attitude" | "attitude3d" => Ok(self.build_attitude_kind(object)),
            "gauge" => Ok(self.build_gauge_kind(object)),
            "table" => Ok(Self::build_table_kind(object)),
            "terminal" => Ok(self.build_terminal_kind(object, cx)),
            other => Err(format!("不支持的动态面板类型 '{other}'")),
        }
    }

    fn build_chart_kind(&self, object: &Map<String, Value>) -> DynamicKind {
        let filter = if let Some(topic) = object.get("topic").and_then(Value::as_str) {
            TopicFilter::exact(topic)
        } else {
            let prefix = object
                .get("topic_prefix")
                .and_then(Value::as_str)
                .unwrap_or("protocol.");
            TopicFilter::prefix(prefix)
        };
        DynamicKind::Chart(ChartState {
            subscription: self.bus.subscribe_lossy_bounded(filter, 4096),
            series: BTreeMap::new(),
        })
    }

    fn build_form_kind(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<WorkbenchApp>,
    ) -> Result<DynamicKind, String> {
        let fields = parse_fields(object.get("fields"))?;
        let auto_apply = object
            .get("auto_apply")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let show_apply = object
            .get("show_apply")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let mut inputs = HashMap::new();
        let mut cache = HashMap::new();
        let mut subscriptions = Vec::new();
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
                let multiline = field.kind == DynamicFieldKind::TextArea;
                let entity = cx.new(|cx| {
                    let input =
                        TextInput::new(label.clone(), initial.clone(), cx).font_size(px(11.5));
                    if multiline { input.multiline() } else { input }
                });
                subscriptions.push(cx.observe(&entity, |this, _, cx| {
                    this.wake.notify();
                    cx.notify();
                }));
                inputs.insert(field.id.clone(), entity);
                cache.insert(field.id.clone(), initial);
            }
        }
        Ok(DynamicKind::Form(FormState {
            fields,
            auto_apply,
            show_apply,
            inputs,
            input_cache: cache,
            _subscriptions: subscriptions,
        }))
    }

    fn build_terminal_kind(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<WorkbenchApp>,
    ) -> DynamicKind {
        let prompt = object
            .get("prompt")
            .and_then(Value::as_str)
            .filter(|prompt| !prompt.is_empty())
            .unwrap_or("#")
            .to_owned();
        let input = cx.new(|cx| {
            TextInput::new("输入命令，Enter 执行", "", cx)
                .mono()
                .font_size(px(12.))
                .submit_on_enter()
                .history_navigation()
        });
        let sub = cx.observe(&input, |this, _, cx| {
            this.wake.notify();
            cx.notify();
        });
        DynamicKind::Terminal(TerminalState::new(prompt, input, vec![sub]))
    }

    fn build_attitude_kind(&self, object: &Map<String, Value>) -> DynamicKind {
        let topic = object
            .get("topic")
            .and_then(Value::as_str)
            .unwrap_or(topics::PROTOCOL_IMU_ATTITUDE);
        DynamicKind::Attitude(AttitudeState {
            subscription: self
                .bus
                .subscribe_lossy_bounded(TopicFilter::exact(topic), SUB_CAP),
            roll: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            samples: 0,
        })
    }

    fn build_gauge_kind(&self, object: &Map<String, Value>) -> DynamicKind {
        let topic = object
            .get("topic")
            .and_then(Value::as_str)
            .unwrap_or("protocol.gauge");
        let min = object.get("min").and_then(Value::as_f64).unwrap_or(0.0);
        let max = object.get("max").and_then(Value::as_f64).unwrap_or(100.0);
        DynamicKind::Gauge(GaugeState {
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
        })
    }

    fn build_table_kind(object: &Map<String, Value>) -> DynamicKind {
        DynamicKind::Table(TableState {
            columns: parse_columns(object.get("columns")),
            rows: Vec::new(),
            max_rows: object
                .get("max_rows")
                .and_then(Value::as_u64)
                .map(|v| (v as usize).min(MAX_TABLE_ROWS))
                .unwrap_or(1000),
        })
    }

    pub(super) fn apply_field_update(
        &mut self,
        event: Event,
        op: FieldOp,
        cx: &mut Context<WorkbenchApp>,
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
            (DynamicKind::Terminal(terminal), FieldOp::Set) if field_id == "prompt" => {
                if let Some(prompt) = new_value.as_str().filter(|prompt| !prompt.is_empty()) {
                    terminal.prompt = prompt.to_owned();
                    result = true;
                }
            }
            _ => {}
        }
        result
    }

    pub(super) fn apply_values_update(
        &mut self,
        event: Event,
        cx: &mut Context<WorkbenchApp>,
    ) -> bool {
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
            DynamicKind::Terminal(terminal) => {
                if let Some(prompt) = values
                    .get("prompt")
                    .and_then(Value::as_str)
                    .filter(|prompt| !prompt.is_empty())
                {
                    terminal.prompt = prompt.to_owned();
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn apply_options_update(&mut self, event: Event) -> bool {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return false;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        let field_id = value.get("field_id").and_then(Value::as_str).unwrap_or("");
        if !self.is_allowed(panel_id, &source) {
            return false;
        }
        let options_value = value
            .get("options")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let options = match super::schema::parse_options(Some(&options_value)) {
            Ok(options) => options,
            Err(error) => {
                self.report_error(format!("更新选项失败：{error}"));
                return false;
            }
        };
        let id = panel_hash(panel_id);
        let Some(panel) = self.panels.get_mut(&id) else {
            return false;
        };
        let DynamicKind::Form(form) = &mut panel.kind else {
            return false;
        };
        let Some(field) = form.fields.iter_mut().find(|field| field.id == field_id) else {
            return false;
        };
        field.options = options;
        true
    }

    fn terminal_panel_mut(&mut self, panel_id: &str, source: &str) -> Option<&mut TerminalState> {
        if !self.is_allowed(panel_id, source) {
            return None;
        }
        let id = panel_hash(panel_id);
        let panel = self.panels.get_mut(&id)?;
        let DynamicKind::Terminal(terminal) = &mut panel.kind else {
            return None;
        };
        Some(terminal)
    }

    fn apply_terminal_write(&mut self, event: Event) -> bool {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return false;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        let text = value.get("text").and_then(Value::as_str).unwrap_or("");
        let Some(terminal) = self.terminal_panel_mut(panel_id, &source) else {
            return false;
        };
        terminal.write(text);
        true
    }

    fn apply_terminal_clear(&mut self, event: Event) -> bool {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return false;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        let Some(terminal) = self.terminal_panel_mut(panel_id, &source) else {
            return false;
        };
        terminal.clear();
        true
    }

    fn apply_file_selected(&mut self, event: Event) -> bool {
        if event.source != "ui" && event.source != "app" {
            return false;
        }
        let Payload::Json(value) = event.payload else {
            return false;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        let field_id = value.get("field_id").and_then(Value::as_str).unwrap_or("");
        let path = value
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let id = panel_hash(panel_id);
        let mut changed = false;
        let mut publish = None;
        if let Some(panel) = self.panels.get_mut(&id)
            && let DynamicKind::Form(form) = &mut panel.kind
        {
            if let Some(field) = form.fields.iter_mut().find(|f| f.id == field_id) {
                field.value = Value::String(path);
                changed = true;
            }
            if form.auto_apply {
                publish = Some((panel.key.clone(), form.fields.clone()));
            }
        }
        if let Some((key, fields)) = publish {
            publish_form_changed(&self.bus, &key, &fields);
        }
        changed
    }

    pub(super) fn apply_table(&mut self, event: Event, op: TableOp) -> bool {
        let source = event.source.clone();
        let Payload::Json(value) = event.payload else {
            return false;
        };
        let panel_id = value.get("panel_id").and_then(Value::as_str).unwrap_or("");
        if !self.is_allowed(panel_id, &source) {
            return false;
        }
        let id = panel_hash(panel_id);
        let Some(panel) = self.panels.get_mut(&id) else {
            return false;
        };
        let DynamicKind::Table(table) = &mut panel.kind else {
            return false;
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
        true
    }

    pub(super) fn ingest_data(&mut self) -> bool {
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

    pub(super) fn sync_form_inputs(&mut self, cx: &mut Context<WorkbenchApp>) -> bool {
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
                    field.value = typed_field_value(field, text);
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
}

pub(super) fn table_op_for_topic(topic: &str) -> Option<TableOp> {
    match topic {
        topics::UI_TABLE_SET_ROWS => Some(TableOp::Set),
        topics::UI_TABLE_APPEND_ROWS => Some(TableOp::Append),
        topics::UI_TABLE_REMOVE_ROWS => Some(TableOp::Remove),
        topics::UI_TABLE_CLEAR => Some(TableOp::Clear),
        _ => None,
    }
}
