use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

pub const DEFAULT_KIMI_BASE_URL: &str = "https://api.moonshot.cn/v1";
pub const DEFAULT_KIMI_MODEL: &str = "kimi-k2.6";
pub const DEFAULT_API_MODE: &str = "chat_completions";
pub const LEGACY_OPENAI_BASE_URL: &str = "https://api.openai.com/v1";
pub const LEGACY_OPENAI_MODEL: &str = "gpt-4.1-mini";

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: String,
    pub database_path: String,
    pub default_capture_dir: String,
    pub default_export_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub base_url: String,
    pub model: String,
    pub api_mode: String,
    pub shortcut: String,
    pub daily_start_time: String,
    pub screenshot_dir: String,
    pub export_dir: String,
    pub language: String,
    pub release_url: String,
}

impl AppSettings {
    pub fn defaults(paths: &AppPaths) -> Self {
        Self {
            base_url: DEFAULT_KIMI_BASE_URL.to_string(),
            model: DEFAULT_KIMI_MODEL.to_string(),
            api_mode: DEFAULT_API_MODE.to_string(),
            shortcut: "Ctrl+Alt+R".to_string(),
            daily_start_time: "00:00".to_string(),
            screenshot_dir: paths.default_capture_dir.clone(),
            export_dir: paths.default_export_dir.clone(),
            language: "zh-CN".to_string(),
            release_url: "https://github.com/your-name/cheese-diary/releases".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub id: String,
    pub file_path: String,
    pub created_at: String,
    pub local_date: String,
    pub app_name: Option<String>,
    pub process_name: Option<String>,
    pub window_title: Option<String>,
    pub status: String,
    pub error_message: Option<String>,
    pub raw_ai_output: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub capture_id: Option<String>,
    pub date: String,
    pub fuzzy_time: String,
    pub title: String,
    pub description: String,
    pub location: Option<String>,
    pub people: Option<String>,
    pub task: Option<String>,
    pub confidence: Option<f64>,
    pub source_type: String,
    pub user_locked: bool,
    pub created_at: String,
    pub updated_at: String,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub duration_minutes: Option<i64>,
    pub images: Vec<EntryImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryImage {
    pub id: String,
    pub entry_id: String,
    pub file_path: String,
    pub thumbnail_path: Option<String>,
    pub thumbnail_version: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailySummary {
    pub date: String,
    pub body: String,
    pub generated_at: String,
    pub model: String,
    pub user_edited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardData {
    pub date: String,
    pub captures: Vec<Capture>,
    pub entries: Vec<Entry>,
    pub summary: Option<DailySummary>,
    pub settings: AppSettings,
    pub has_api_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualEntryInput {
    pub date: String,
    pub fuzzy_time: String,
    pub title: String,
    pub description: String,
    pub location: Option<String>,
    pub people: Option<String>,
    pub task: Option<String>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub duration_minutes: Option<i64>,
    #[serde(default)]
    pub image_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSettingsInput {
    pub settings: AppSettings,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiEntryDraft {
    #[serde(default, deserialize_with = "deserialize_string_field")]
    pub title: String,
    #[serde(default, deserialize_with = "deserialize_string_field")]
    pub description: String,
    #[serde(default, deserialize_with = "deserialize_optional_string_field")]
    pub date: Option<String>,
    #[serde(
        default,
        alias = "fuzzyTime",
        deserialize_with = "deserialize_optional_string_field"
    )]
    pub fuzzy_time: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_field")]
    pub location: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_field")]
    pub people: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_field")]
    pub task: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_f64_field")]
    pub confidence: Option<f64>,
}

fn deserialize_string_field<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok(value_to_text(&value).unwrap_or_default())
}

fn deserialize_optional_string_field<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok(value_to_text(&value))
}

fn deserialize_optional_f64_field<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok(value_to_f64(&value))
}

fn value_to_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => non_empty_text(text),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        Value::Array(values) => {
            let parts = values.iter().filter_map(value_to_text).collect::<Vec<_>>();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join("、"))
            }
        }
        Value::Object(map) => ["text", "name", "title", "value"]
            .iter()
            .find_map(|key| map.get(*key).and_then(value_to_text))
            .or_else(|| non_empty_text(&value.to_string())),
    }
}

fn value_to_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let trimmed = text.trim();
            let numeric = trimmed.trim_end_matches('%').trim().parse::<f64>().ok()?;
            if trimmed.ends_with('%') {
                Some((numeric / 100.0).clamp(0.0, 1.0))
            } else {
                Some(numeric.clamp(0.0, 1.0))
            }
        }
        Value::Array(values) => values.iter().find_map(value_to_f64),
        Value::Object(map) => ["confidence", "probability", "score", "value"]
            .iter()
            .find_map(|key| map.get(*key).and_then(value_to_f64)),
        _ => None,
    }
}

fn non_empty_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::AiEntryDraft;

    #[test]
    fn parses_ai_draft_with_sequence_fields() {
        let draft: AiEntryDraft = serde_json::from_value(json!({
            "title": ["阅读文档"],
            "description": ["查看 Kimi API", "调试截图识别"],
            "date": ["2026-06-01"],
            "fuzzy_time": ["晚上"],
            "location": [],
            "people": ["用户"],
            "task": { "text": "修复识别失败" },
            "confidence": "80%"
        }))
        .unwrap();

        assert_eq!(draft.title, "阅读文档");
        assert_eq!(draft.description, "查看 Kimi API、调试截图识别");
        assert_eq!(draft.location, None);
        assert_eq!(draft.people.as_deref(), Some("用户"));
        assert_eq!(draft.task.as_deref(), Some("修复识别失败"));
        assert_eq!(draft.confidence, Some(0.8));
    }
}
