use std::fs;
use std::path::{Path, PathBuf};

use html_escape::encode_text;
use printpdf::{
    Color, Mm, Op, ParsedFont, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt, Rgb,
    TextItem,
};
use rusqlite::Connection;
use serde_json::json;

use crate::models::{AppSettings, DailySummary, DashboardData};
use crate::storage;

pub fn export_day(
    conn: &Connection,
    settings: &AppSettings,
    date: &str,
    format: &str,
) -> Result<String, String> {
    let entries = storage::list_entries(conn, date)?;
    let summary = storage::get_daily_summary(conn, date)?;
    let data = DashboardData {
        date: date.to_string(),
        captures: Vec::new(),
        entries,
        summary: summary.clone(),
        settings: settings.clone(),
        has_api_key: false,
    };

    fs::create_dir_all(&settings.export_dir).map_err(|err| err.to_string())?;
    match format {
        "markdown" => write_markdown(&settings.export_dir, date, &data),
        "json" => write_json(&settings.export_dir, date, &data),
        "pdf" => write_pdf(&settings.export_dir, date, &data),
        other => Err(format!("不支持的导出格式：{other}")),
    }
}

pub fn render_markdown(data: &DashboardData) -> String {
    let mut output = String::new();
    output.push_str(&format!("# 奶酪日记 · {}\n\n", data.date));
    output.push_str("## 日总结\n\n");
    output.push_str(
        data.summary
            .as_ref()
            .map(|summary| summary.body.as_str())
            .unwrap_or("尚未生成日总结。"),
    );
    output.push_str("\n\n## 活动条目\n\n");
    if data.entries.is_empty() {
        output.push_str("- 暂无活动条目。\n");
    } else {
        for entry in &data.entries {
            let duration = entry
                .duration_minutes
                .map(|minutes| format!("，约 {minutes} 分钟"))
                .unwrap_or_default();
            output.push_str(&format!(
                "- **{}**｜{}：{}{}\n",
                entry.fuzzy_time, entry.title, entry.description, duration
            ));
        }
    }
    output
}

fn write_markdown(export_dir: &str, date: &str, data: &DashboardData) -> Result<String, String> {
    let path = Path::new(export_dir).join(format!("{date}.md"));
    fs::write(&path, render_markdown(data)).map_err(|err| err.to_string())?;
    Ok(path_to_string(&path))
}

fn write_json(export_dir: &str, date: &str, data: &DashboardData) -> Result<String, String> {
    let path = Path::new(export_dir).join(format!("{date}.json"));
    fs::write(&path, render_json(data)?).map_err(|err| err.to_string())?;
    Ok(path_to_string(&path))
}

fn render_json(data: &DashboardData) -> Result<String, String> {
    let entries = data
        .entries
        .iter()
        .map(|entry| {
            json!({
                "time": &entry.fuzzy_time,
                "title": &entry.title,
                "content": &entry.description,
            })
        })
        .collect::<Vec<_>>();
    let value = json!({
        "date": &data.date,
        "summary": data.summary.as_ref().map(|summary| &summary.body),
        "entries": entries,
    });
    serde_json::to_string_pretty(&value).map_err(|err| err.to_string())
}

fn write_pdf(export_dir: &str, date: &str, data: &DashboardData) -> Result<String, String> {
    let path = Path::new(export_dir).join(format!("{date}.pdf"));
    let font_bytes = load_chinese_font()?;
    let mut font_warnings = Vec::new();
    let font = ParsedFont::from_bytes(&font_bytes, 0, &mut font_warnings)
        .ok_or_else(|| "无法解析中文字体，PDF 导出失败".to_string())?;
    let mut doc = PdfDocument::new(&format!("奶酪日记 {date}"));
    let font_id = doc.add_font(&font);
    let lines = pdf_lines(date, data.summary.as_ref(), &render_markdown(data));
    let pages = build_pdf_pages(lines, font_id);
    let mut pdf_warnings = Vec::new();
    let bytes = doc
        .with_pages(pages)
        .save(&PdfSaveOptions::default(), &mut pdf_warnings);
    fs::write(&path, bytes).map_err(|err| err.to_string())?;
    Ok(path_to_string(&path))
}

fn pdf_lines(date: &str, summary: Option<&DailySummary>, markdown: &str) -> Vec<String> {
    let mut lines = vec![format!("奶酪日记 · {date}"), String::new()];
    if let Some(summary) = summary {
        lines.push("日总结".to_string());
        lines.extend(wrap_text(&summary.body, 34));
        lines.push(String::new());
    }
    for raw in markdown
        .lines()
        .skip_while(|line| !line.starts_with("## 活动条目"))
    {
        let clean = raw
            .replace("# ", "")
            .replace("## ", "")
            .replace("**", "")
            .replace("｜", " | ");
        if clean.trim().is_empty() {
            lines.push(String::new());
        } else {
            lines.extend(wrap_text(&encode_text(&clean).to_string(), 44));
        }
    }
    lines
}

fn build_pdf_pages(lines: Vec<String>, font_id: printpdf::FontId) -> Vec<PdfPage> {
    let mut pages = Vec::new();
    for chunk in lines.chunks(30) {
        let mut ops = vec![
            Op::SaveGraphicsState,
            Op::StartTextSection,
            Op::SetTextCursor {
                pos: Point::new(Mm(18.0), Mm(278.0)),
            },
            Op::SetFont {
                font: PdfFontHandle::External(font_id.clone()),
                size: Pt(11.5),
            },
            Op::SetLineHeight { lh: Pt(16.0) },
            Op::SetFillColor {
                col: Color::Rgb(Rgb {
                    r: 0.18,
                    g: 0.13,
                    b: 0.09,
                    icc_profile: None,
                }),
            },
        ];
        for line in chunk {
            ops.push(Op::ShowText {
                items: vec![TextItem::Text(line.clone())],
            });
            ops.push(Op::AddLineBreak);
        }
        ops.push(Op::EndTextSection);
        ops.push(Op::RestoreGraphicsState);
        pages.push(PdfPage::new(Mm(210.0), Mm(297.0), ops));
    }
    pages
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let chars: Vec<char> = paragraph.chars().collect();
        for chunk in chars.chunks(width) {
            lines.push(chunk.iter().collect());
        }
    }
    lines
}

fn load_chinese_font() -> Result<Vec<u8>, String> {
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for candidate in candidates {
        if let Ok(bytes) = fs::read(candidate) {
            return Ok(bytes);
        }
    }
    Err("未找到可用中文字体（尝试了微软雅黑、黑体、宋体）".to_string())
}

fn path_to_string(path: &PathBuf) -> String {
    path.to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::{render_json, render_markdown, wrap_text};
    use crate::models::{AppSettings, Capture, DailySummary, DashboardData, Entry, EntryImage};

    #[test]
    fn wraps_chinese_text_by_chars() {
        assert_eq!(wrap_text("一二三四五", 2), vec!["一二", "三四", "五"]);
    }

    #[test]
    fn exports_only_summaries_and_schedule_entries() {
        let data = DashboardData {
            date: "2026-07-26".to_string(),
            captures: vec![Capture {
                id: "capture-1".to_string(),
                file_path: r"C:\private\screenshot.jpg".to_string(),
                created_at: "2026-07-26 09:00:00".to_string(),
                local_date: "2026-07-26".to_string(),
                app_name: None,
                process_name: None,
                window_title: None,
                status: "done".to_string(),
                error_message: None,
                raw_ai_output: None,
            }],
            entries: vec![Entry {
                id: "entry-1".to_string(),
                capture_id: Some("capture-1".to_string()),
                date: "2026-07-26".to_string(),
                fuzzy_time: "09:00".to_string(),
                title: "阅读资料".to_string(),
                description: "整理项目需求。".to_string(),
                location: None,
                people: None,
                task: None,
                confidence: Some(0.9),
                source_type: "ai".to_string(),
                user_locked: false,
                created_at: "2026-07-26 09:00:00".to_string(),
                updated_at: "2026-07-26 09:00:00".to_string(),
                start_time: None,
                end_time: None,
                duration_minutes: None,
                images: vec![EntryImage {
                    id: "image-1".to_string(),
                    entry_id: "entry-1".to_string(),
                    file_path: r"C:\private\entry-image.jpg".to_string(),
                    thumbnail_path: Some(r"C:\private\entry-thumbnail.jpg".to_string()),
                    thumbnail_version: 2,
                    created_at: "2026-07-26 09:00:00".to_string(),
                }],
            }],
            summary: Some(DailySummary {
                date: "2026-07-26".to_string(),
                body: "上午整理了项目需求。".to_string(),
                generated_at: "2026-07-26 09:30:00".to_string(),
                model: "test".to_string(),
                user_edited: false,
            }),
            settings: AppSettings {
                base_url: "https://example.test".to_string(),
                model: "test".to_string(),
                api_mode: "chat_completions".to_string(),
                shortcut: "Ctrl+Alt+R".to_string(),
                daily_start_time: "00:00".to_string(),
                screenshot_dir: r"C:\private".to_string(),
                export_dir: r"C:\exports".to_string(),
                language: "zh-CN".to_string(),
                release_url: "https://example.test/releases".to_string(),
            },
            has_api_key: true,
        };

        let markdown = render_markdown(&data);
        assert!(!markdown.contains("截图证据"));
        assert!(!markdown.contains(r"C:\private"));

        let json = render_json(&data).unwrap();
        assert!(!json.contains(r"C:\private"));
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["summary"], "上午整理了项目需求。");
        assert_eq!(value["entries"][0]["time"], "09:00");
        assert_eq!(value["entries"][0]["content"], "整理项目需求。");
        assert!(value["entries"][0].get("images").is_none());
    }
}
