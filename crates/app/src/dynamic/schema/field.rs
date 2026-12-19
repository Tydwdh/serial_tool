//! 单个表单字段的 JSON 解析：kind 别名、id 兜底与值/选项取值。

use serde_json::{Map, Value};

use super::{DynamicField, DynamicFieldKind, fallback_field_value, parse_filters, parse_options};

pub(super) fn parse_field(index: usize, field: &Value) -> Result<DynamicField, String> {
    let object = field
        .as_object()
        .ok_or_else(|| "form field must be an object".to_owned())?;

    // 先解析 kind，display-only 类型可以不提供 id
    // kind 大小写不敏感
    let kind = parse_field_kind(object);

    // separator 和 label 不强制要求 id，自动生成 fallback
    let id = parse_field_id(object, kind, index)?;

    let label = object
        .get("label")
        .or_else(|| object.get("title"))
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .to_owned();

    let options = parse_options(object.get("options"))?;
    let filters = parse_filters(object.get("filters"))?;

    // value 优先使用 value 字段，否则 default，最后按类型兜底
    let field_value = object
        .get("value")
        .cloned()
        .or_else(|| object.get("default").cloned())
        .unwrap_or_else(|| fallback_field_value(kind, &options));

    Ok(DynamicField {
        id,
        label,
        kind,
        value: field_value,
        options,
        min: object.get("min").and_then(Value::as_f64),
        max: object.get("max").and_then(Value::as_f64),
        step: object
            .get("step")
            .and_then(Value::as_f64)
            .map(|s| s.max(f64::EPSILON)),
        rows: object
            .get("rows")
            .and_then(Value::as_u64)
            .map(|v| v as usize),
        variant: object
            .get("variant")
            .and_then(Value::as_str)
            .map(String::from),
        text: object.get("text").and_then(Value::as_str).map(String::from),
        filters,
        enabled: object
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        visible: object
            .get("visible")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        action: object
            .get("action")
            .and_then(Value::as_str)
            .map(String::from),
    })
}

fn parse_field_kind(object: &Map<String, Value>) -> DynamicFieldKind {
    let kind_raw = object
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("text")
        .to_ascii_lowercase();
    match kind_raw.as_str() {
        "number" => DynamicFieldKind::Number,
        "boolean" | "bool" | "checkbox" => DynamicFieldKind::Boolean,
        "select" | "choice" | "enum" | "dropdown" => DynamicFieldKind::Select,
        "slider" | "range" => DynamicFieldKind::Slider,
        // ── v0.2 新增 ──
        "button" => DynamicFieldKind::Button,
        "textarea" => DynamicFieldKind::TextArea,
        "file" => DynamicFieldKind::File,
        "progress" => DynamicFieldKind::Progress,
        "status" => DynamicFieldKind::Status,
        "separator" => DynamicFieldKind::Separator,
        "label" => DynamicFieldKind::Label,
        "serial" | "serial_port" | "comport" => DynamicFieldKind::Serial,
        "list" => DynamicFieldKind::List,
        _ => DynamicFieldKind::Text,
    }
}

fn parse_field_id(
    object: &Map<String, Value>,
    kind: DynamicFieldKind,
    index: usize,
) -> Result<String, String> {
    object
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| {
            if matches!(kind, DynamicFieldKind::Separator | DynamicFieldKind::Label) {
                Some(format!("__field_{index}"))
            } else {
                None
            }
        })
        .ok_or_else(|| "form field requires id".to_owned())
}
