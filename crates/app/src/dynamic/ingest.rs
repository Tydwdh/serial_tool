use super::*;

impl DynamicPanels {
    pub(super) fn ingest_creates(&mut self, cx: &mut Context<Showcase>, tick: &mut DynamicTick) {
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

    pub(super) fn ingest_removes(&mut self, tick: &mut DynamicTick) {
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

    pub(super) fn create_from_event(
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

    pub(super) fn build_kind(
        &self,
        object: &Map<String, Value>,
        cx: &mut Context<Showcase>,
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
        cx: &mut Context<Showcase>,
    ) -> Result<DynamicKind, String> {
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

    pub(super) fn ingest_field_events(&mut self, cx: &mut Context<Showcase>) -> bool {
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

    pub(super) fn apply_field_update(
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

    pub(super) fn apply_values_update(&mut self, event: Event, cx: &mut Context<Showcase>) -> bool {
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

    pub(super) fn ingest_file_selected(&mut self, cx: &mut Context<Showcase>) {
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

    pub(super) fn ingest_table_events(&mut self) -> bool {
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

    pub(super) fn apply_table(&mut self, event: Event, op: TableOp) {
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

    pub(super) fn sync_form_inputs(&mut self, cx: &mut Context<Showcase>) -> bool {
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
}
