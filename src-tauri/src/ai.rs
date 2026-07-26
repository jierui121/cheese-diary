use std::fs;
use std::path::Path;

use base64::{engine::general_purpose, Engine as _};
use reqwest::Client;
use serde_json::{json, Value};

use crate::capture::exact_time_from_timestamp;
use crate::models::{AiEntryDraft, AppSettings, Capture, Entry};

pub async fn analyze_capture(
    client: &Client,
    settings: &AppSettings,
    api_key: &str,
    capture: &Capture,
) -> Result<(AiEntryDraft, String), String> {
    let image_data = image_data_url(&capture.file_path)?;
    let prompt = format!(
        "请把这张截图转成一条可保存的日程记录，只输出行为结果，不输出分析过程。\n截图时间：{}\n归属日期：{}\n前台应用：{}\n进程名：{}\n窗口标题：{}\n\n要求：\n1. title 写成一句简短概括，例如“进行奶酪日记 APP 开发”；description 用一两句补充用户正在做的核心事情。\n2. 只记录截图能直接证明的行为；不要写“可能、似乎、准备、看起来、猜测”等不确定内容。\n3. 忽略无关 UI 状态、统计数字、空列表、队列状态、窗口布局、后台露出的应用、运行命令、余额数字、侧边栏内容等背景噪声，除非它们本身就是用户正在处理的核心任务。\n4. 不要输出“页面显示了什么”“右侧有什么”“后台有什么”等分析细节；最终记录应像日记条目，而不是截图说明。\n5. 如果只能确认用户在查看某个应用，就保守写“查看某应用”，不要推断动机。\n6. fuzzy_time 必须使用截图时间的 HH:mm 精确时间，不要输出上午/下午等模糊时间。\n7. 只输出 JSON，字段为 title, description, date, fuzzy_time, location, people, task, confidence。\n8. title、description、date、fuzzy_time、location、people、task 必须是字符串或 null，不要输出数组或对象；confidence 必须是 0 到 1 的数字。",
        capture.created_at,
        capture.local_date,
        capture.app_name.clone().unwrap_or_else(|| "未知".to_string()),
        capture.process_name.clone().unwrap_or_else(|| "未知".to_string()),
        capture.window_title.clone().unwrap_or_else(|| "无".to_string())
    );
    let raw = call_json_model(
        client,
        settings,
        api_key,
        &prompt,
        Some(image_data),
        capture_schema(),
    )
    .await?;
    let value = parse_json_object(&raw)?;
    let mut draft: AiEntryDraft =
        serde_json::from_value(value).map_err(|err| format!("AI JSON 字段不完整：{err}"))?;
    draft.fuzzy_time = Some(exact_time_from_timestamp(&capture.created_at));
    draft.date = Some(capture.local_date.clone());
    Ok((draft, raw))
}

pub async fn generate_daily_summary(
    client: &Client,
    settings: &AppSettings,
    api_key: &str,
    date: &str,
    entries: &[Entry],
) -> Result<(String, String), String> {
    let facts = entries
        .iter()
        .map(|entry| {
            format!(
                "- [{}] {}：{}{}{}",
                entry.fuzzy_time,
                entry.title,
                entry.description,
                entry
                    .duration_minutes
                    .map(|minutes| format!("（约 {minutes} 分钟）"))
                    .unwrap_or_default(),
                if entry.user_locked {
                    "（用户修正事实）"
                } else {
                    ""
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let prompt = format!(
        "请根据以下事实，为 {date} 生成一段中文日总结。\n\n事实来源：\n{facts}\n\n要求：\n1. 使用总结化语言，合并同类活动，不要逐条复述。\n2. 只能基于事实来源写总结，不要加入情绪、动机、关系变化等没有明确出现的推测。\n3. 用户修正事实优先，不要改写成相反含义。\n4. 输出 1 到 3 句，简洁自然。\n5. 只输出 JSON，字段为 summary。"
    );
    let raw = call_json_model(client, settings, api_key, &prompt, None, summary_schema()).await?;
    let value = parse_json_object(&raw)?;
    let summary = value
        .get("summary")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| "AI 没有返回 summary 字段".to_string())?
        .to_string();
    Ok((summary, raw))
}

async fn call_json_model(
    client: &Client,
    settings: &AppSettings,
    api_key: &str,
    prompt: &str,
    image_data: Option<String>,
    schema: Value,
) -> Result<String, String> {
    match settings.api_mode.as_str() {
        "responses" if !is_kimi_settings(settings) => {
            call_responses(client, settings, api_key, prompt, image_data, schema).await
        }
        _ => call_chat_completions(client, settings, api_key, prompt, image_data).await,
    }
}

async fn call_chat_completions(
    client: &Client,
    settings: &AppSettings,
    api_key: &str,
    prompt: &str,
    image_data: Option<String>,
) -> Result<String, String> {
    let url = endpoint(&settings.base_url, "chat/completions");
    let user_content = if let Some(image_url) = image_data {
        json!([
            { "type": "text", "text": prompt },
            { "type": "image_url", "image_url": { "url": image_url } }
        ])
    } else {
        json!(prompt)
    };
    let mut body = json!({
        "model": settings.model,
        "messages": [
            { "role": "system", "content": "你是奶酪日记的严谨生活日志助手。只输出合法 JSON，不输出 Markdown。" },
            { "role": "user", "content": user_content }
        ],
        "response_format": { "type": "json_object" }
    });
    if is_kimi_settings(settings) {
        body["thinking"] = json!({ "type": "disabled" });
    } else {
        body["temperature"] = json!(0.2);
    }
    let response = client
        .post(url)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    let status = response.status();
    let text = response.text().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!("AI 请求失败：HTTP {status} {text}"));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|err| format!("AI 响应不是 JSON：{err}"))?;
    value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("无法从 Chat Completions 响应中读取内容：{text}"))
}

async fn call_responses(
    client: &Client,
    settings: &AppSettings,
    api_key: &str,
    prompt: &str,
    image_data: Option<String>,
    schema: Value,
) -> Result<String, String> {
    let url = endpoint(&settings.base_url, "responses");
    let mut content = vec![json!({ "type": "input_text", "text": prompt })];
    if let Some(image_url) = image_data {
        content.push(json!({ "type": "input_image", "image_url": image_url }));
    }
    let body = json!({
        "model": settings.model,
        "input": [
            { "role": "system", "content": [{ "type": "input_text", "text": "你是奶酪日记的严谨生活日志助手。只输出合法 JSON，不输出 Markdown。" }] },
            { "role": "user", "content": content }
        ],
        "temperature": 0.2,
        "text": {
            "format": {
                "type": "json_schema",
                "name": "cheese_diary_payload",
                "schema": schema,
                "strict": false
            }
        }
    });
    let response = client
        .post(url)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    let status = response.status();
    let text = response.text().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!("AI 请求失败：HTTP {status} {text}"));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|err| format!("AI 响应不是 JSON：{err}"))?;
    collect_first_text(&value).ok_or_else(|| format!("无法从 Responses 响应中读取内容：{text}"))
}

fn is_kimi_settings(settings: &AppSettings) -> bool {
    let base_url = settings.base_url.to_ascii_lowercase();
    let model = settings.model.to_ascii_lowercase();
    base_url.contains("moonshot") || model.starts_with("kimi")
}

fn endpoint(base_url: &str, path: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/v1") {
        format!("{base}/{path}")
    } else {
        format!("{base}/v1/{path}")
    }
}

fn image_data_url(path: &str) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|err| err.to_string())?;
    let mime = match Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "image/png",
    };
    Ok(format!(
        "data:{mime};base64,{}",
        general_purpose::STANDARD.encode(bytes)
    ))
}

fn parse_json_object(text: &str) -> Result<Value, String> {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return Ok(value);
    }
    let start = text
        .find('{')
        .ok_or_else(|| "AI 输出中没有 JSON 对象".to_string())?;
    let end = text
        .rfind('}')
        .ok_or_else(|| "AI 输出中没有完整 JSON 对象".to_string())?;
    serde_json::from_str(&text[start..=end]).map_err(|err| format!("AI JSON 解析失败：{err}"))
}

fn collect_first_text(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => {
            for key in ["output_text", "text", "content"] {
                if let Some(Value::String(text)) = map.get(key) {
                    return Some(text.clone());
                }
            }
            for child in map.values() {
                if let Some(text) = collect_first_text(child) {
                    return Some(text);
                }
            }
            None
        }
        Value::Array(values) => values.iter().find_map(collect_first_text),
        _ => None,
    }
}

fn capture_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "title": { "type": "string" },
            "description": { "type": "string" },
            "date": { "type": "string" },
            "fuzzy_time": { "type": "string" },
            "location": { "type": ["string", "null"] },
            "people": { "type": ["string", "null"] },
            "task": { "type": ["string", "null"] },
            "confidence": { "type": "number", "minimum": 0, "maximum": 1 }
        },
        "required": ["title", "description", "date", "fuzzy_time", "confidence"]
    })
}

fn summary_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "summary": { "type": "string" }
        },
        "required": ["summary"]
    })
}

#[cfg(test)]
mod tests {
    use super::parse_json_object;

    #[test]
    fn extracts_json_from_markdown_like_text() {
        let value = parse_json_object("```json\n{\"summary\":\"今天写作业\"}\n```").unwrap();
        assert_eq!(value["summary"], "今天写作业");
    }
}
