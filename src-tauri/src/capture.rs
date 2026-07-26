use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{DateTime, Duration, Local, NaiveTime};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageReader, Rgba, RgbaImage};
use screenshots::Screen;
use uuid::Uuid;

use crate::models::{AppSettings, Capture};

const MAX_IMAGE_BYTES: usize = 1_000_000;
const INITIAL_MAX_DIMENSION: u32 = 1600;
const MIN_MAX_DIMENSION: u32 = 360;
const ENTRY_IMAGE_MAX_DIMENSION: u32 = 1024;
const ENTRY_IMAGE_QUALITY: u8 = 78;
const THUMBNAIL_DIMENSION: u32 = 360;
const THUMBNAIL_QUALITY: u8 = 76;

#[derive(Debug, Clone, Default)]
pub struct ForegroundInfo {
    pub app_name: Option<String>,
    pub process_name: Option<String>,
    pub window_title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImportedEntryImage {
    pub file_path: String,
    pub thumbnail_path: String,
}

pub fn create_screen_capture(settings: &AppSettings) -> Result<Capture, String> {
    let now = Local::now();
    let id = Uuid::new_v4().to_string();
    let date = business_date_string(now, &settings.daily_start_time);
    let capture_dir = PathBuf::from(&settings.screenshot_dir).join(&date);
    std::fs::create_dir_all(&capture_dir).map_err(|err| err.to_string())?;
    let temp_path = capture_dir.join(format!("{}-raw.png", id));
    let file_path = capture_dir.join(format!("{}.jpg", id));

    let screens = Screen::all().map_err(|err| err.to_string())?;
    let screen = screens
        .first()
        .ok_or_else(|| "未找到可截图的显示器".to_string())?;
    let image = screen.capture().map_err(|err| err.to_string())?;
    image.save(&temp_path).map_err(|err| err.to_string())?;
    compress_image_to_jpeg(&temp_path, &file_path)?;
    let _ = std::fs::remove_file(&temp_path);

    build_capture(id, file_path, "queued", now, date)
}

pub fn import_capture_file(source: &str, settings: &AppSettings) -> Result<Capture, String> {
    let path = PathBuf::from(source);
    if !path.exists() {
        return Err("图片文件不存在".to_string());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "png".to_string());
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
        return Err("只支持 png、jpg、jpeg、webp、bmp 图片".to_string());
    }

    let now = Local::now();
    let id = Uuid::new_v4().to_string();
    let date = business_date_string(now, &settings.daily_start_time);
    let capture_dir = PathBuf::from(&settings.screenshot_dir).join(&date);
    std::fs::create_dir_all(&capture_dir).map_err(|err| err.to_string())?;
    let file_path = capture_dir.join(format!("{}-upload.jpg", id));
    compress_image_to_jpeg(&path, &file_path)?;

    build_capture(id, file_path, "queued", now, date)
}

pub fn import_entry_image(
    source: &str,
    settings: &AppSettings,
    date: &str,
) -> Result<ImportedEntryImage, String> {
    let path = PathBuf::from(source);
    if !path.exists() {
        return Err("图片文件不存在".to_string());
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
        return Err("只支持 png、jpg、jpeg、webp、bmp 图片".to_string());
    }
    let image = read_image(&path)?;
    let image_dir = entry_image_directory(settings, date)?;
    let id = Uuid::new_v4();
    let file_path = image_dir.join(format!("{id}.jpg"));
    let thumbnail_path = image_dir.join(format!("{id}-thumbnail.jpg"));
    let downsized = downsample_entry_image(&image);
    write_entry_image(&downsized, &file_path)?;
    std::fs::write(&thumbnail_path, encode_square_thumbnail(&downsized)?)
        .map_err(|err| err.to_string())?;
    Ok(ImportedEntryImage {
        file_path: path_to_string(&file_path),
        thumbnail_path: path_to_string(&thumbnail_path),
    })
}

pub fn create_entry_thumbnail(
    source: &str,
    settings: &AppSettings,
    date: &str,
) -> Result<String, String> {
    let image = read_image(Path::new(source))?;
    let image_dir = entry_image_directory(settings, date)?;
    let thumbnail_path = image_dir.join(format!("{}-thumbnail.jpg", Uuid::new_v4()));
    std::fs::write(&thumbnail_path, encode_square_thumbnail(&image)?)
        .map_err(|err| err.to_string())?;
    Ok(path_to_string(&thumbnail_path))
}

pub fn image_data_url(path: &str) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|err| err.to_string())?;
    let mime = image_mime_type(path);
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

pub fn thumbnail_data_url(path: &str) -> Result<String, String> {
    let image = ImageReader::open(path)
        .map_err(|err| err.to_string())?
        .decode()
        .map_err(|err| err.to_string())?;
    let bytes = encode_square_thumbnail(&image)?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
}

pub fn exact_time_from_timestamp(timestamp: &str) -> String {
    timestamp
        .split_whitespace()
        .nth(1)
        .and_then(|time| time.get(0..5))
        .unwrap_or("00:00")
        .to_string()
}

fn build_capture(
    id: String,
    file_path: PathBuf,
    status: &str,
    now: DateTime<Local>,
    date: String,
) -> Result<Capture, String> {
    let foreground = foreground_info();
    Ok(Capture {
        id,
        file_path: path_to_string(&file_path),
        created_at: now.format("%Y-%m-%d %H:%M:%S").to_string(),
        local_date: date,
        app_name: foreground.app_name,
        process_name: foreground.process_name,
        window_title: foreground.window_title,
        status: status.to_string(),
        error_message: None,
        raw_ai_output: None,
    })
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn image_mime_type(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        _ => "image/jpeg",
    }
}

fn business_date_string(now: DateTime<Local>, daily_start_time: &str) -> String {
    let start = parse_daily_start(daily_start_time);
    let date = if now.time() < start {
        now.date_naive() - Duration::days(1)
    } else {
        now.date_naive()
    };
    date.format("%Y-%m-%d").to_string()
}

fn parse_daily_start(value: &str) -> NaiveTime {
    NaiveTime::parse_from_str(value, "%H:%M").unwrap_or(NaiveTime::MIN)
}

fn compress_image_to_jpeg(source: &Path, destination: &Path) -> Result<(), String> {
    let image = ImageReader::open(source)
        .map_err(|err| err.to_string())?
        .decode()
        .map_err(|err| err.to_string())?;
    let mut max_dimension = INITIAL_MAX_DIMENSION;
    while max_dimension >= MIN_MAX_DIMENSION {
        let resized = image.resize(max_dimension, max_dimension, FilterType::Lanczos3);
        for quality in [86_u8, 78, 70, 62, 54] {
            let mut bytes = Vec::new();
            {
                let mut encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
                encoder
                    .encode_image(&resized)
                    .map_err(|err| err.to_string())?;
            }
            if bytes.len() <= MAX_IMAGE_BYTES {
                std::fs::write(destination, bytes).map_err(|err| err.to_string())?;
                return Ok(());
            }
        }
        max_dimension = (max_dimension as f32 * 0.82) as u32;
    }
    Err("图片压缩失败".to_string())
}

fn read_image(source: &Path) -> Result<DynamicImage, String> {
    ImageReader::open(source)
        .map_err(|err| err.to_string())?
        .decode()
        .map_err(|err| err.to_string())
}

fn entry_image_directory(settings: &AppSettings, date: &str) -> Result<PathBuf, String> {
    let image_dir = PathBuf::from(&settings.screenshot_dir)
        .join(date)
        .join("entry-images");
    std::fs::create_dir_all(&image_dir).map_err(|err| err.to_string())?;
    Ok(image_dir)
}

fn downsample_entry_image(image: &DynamicImage) -> DynamicImage {
    image.resize(
        ENTRY_IMAGE_MAX_DIMENSION,
        ENTRY_IMAGE_MAX_DIMENSION,
        FilterType::Triangle,
    )
}

fn write_entry_image(image: &DynamicImage, destination: &Path) -> Result<(), String> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, ENTRY_IMAGE_QUALITY)
        .encode_image(image)
        .map_err(|err| err.to_string())?;
    std::fs::write(destination, bytes).map_err(|err| err.to_string())
}

fn encode_square_thumbnail(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Err("图片尺寸无效".to_string());
    }
    let resized = image.resize(
        THUMBNAIL_DIMENSION,
        THUMBNAIL_DIMENSION,
        FilterType::Triangle,
    );
    let (resized_width, resized_height) = resized.dimensions();
    let left = (THUMBNAIL_DIMENSION - resized_width) / 2;
    let top = (THUMBNAIL_DIMENSION - resized_height) / 2;
    let mut canvas = RgbaImage::from_pixel(
        THUMBNAIL_DIMENSION,
        THUMBNAIL_DIMENSION,
        Rgba([255, 250, 240, 255]),
    );
    image::imageops::overlay(
        &mut canvas,
        &resized.to_rgba8(),
        i64::from(left),
        i64::from(top),
    );
    let thumbnail = DynamicImage::ImageRgba8(canvas);
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, THUMBNAIL_QUALITY)
        .encode_image(&thumbnail)
        .map_err(|err| err.to_string())?;
    Ok(bytes)
}

#[cfg(target_os = "windows")]
pub fn foreground_info() -> ForegroundInfo {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return ForegroundInfo::default();
        }

        let mut title_buf = vec![0u16; 512];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let window_title = if title_len > 0 {
            Some(
                OsString::from_wide(&title_buf[..title_len as usize])
                    .to_string_lossy()
                    .to_string(),
            )
        } else {
            None
        };

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid as *mut u32));
        if pid == 0 {
            return ForegroundInfo {
                app_name: None,
                process_name: None,
                window_title,
            };
        }

        let handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => handle,
            Err(_) => {
                return ForegroundInfo {
                    app_name: None,
                    process_name: None,
                    window_title,
                }
            }
        };
        let mut path_buf = vec![0u16; 1024];
        let mut size = path_buf.len() as u32;
        let process_path = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path_buf.as_mut_ptr()),
            &mut size,
        )
        .ok()
        .map(|_| {
            OsString::from_wide(&path_buf[..size as usize])
                .to_string_lossy()
                .to_string()
        });
        let _ = CloseHandle(handle);
        let process_name = process_path.as_ref().and_then(|path| {
            Path::new(path)
                .file_name()
                .map(|value| value.to_string_lossy().to_string())
        });
        let app_name = process_name
            .as_ref()
            .map(|name| name.trim_end_matches(".exe").to_string());

        ForegroundInfo {
            app_name,
            process_name,
            window_title,
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn foreground_info() -> ForegroundInfo {
    ForegroundInfo::default()
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, GenericImageView};

    use super::{encode_square_thumbnail, image_mime_type, THUMBNAIL_DIMENSION};

    #[test]
    fn picks_expected_image_mime_type() {
        assert_eq!(image_mime_type("a.png"), "image/png");
        assert_eq!(image_mime_type("b.JPG"), "image/jpeg");
        assert_eq!(image_mime_type("c.webp"), "image/webp");
        assert_eq!(image_mime_type("d.bmp"), "image/bmp");
        assert_eq!(image_mime_type("e.unknown"), "image/jpeg");
    }

    #[test]
    fn letterboxes_thumbnail_without_cropping() {
        let source = DynamicImage::new_rgb8(800, 500);
        let bytes = encode_square_thumbnail(&source).unwrap();
        let thumbnail = image::load_from_memory(&bytes).unwrap();
        assert_eq!(
            thumbnail.dimensions(),
            (THUMBNAIL_DIMENSION, THUMBNAIL_DIMENSION)
        );
        let top_pixel = thumbnail.get_pixel(THUMBNAIL_DIMENSION / 2, 0);
        let center_pixel = thumbnail.get_pixel(THUMBNAIL_DIMENSION / 2, THUMBNAIL_DIMENSION / 2);
        assert!(top_pixel[0] > 240 && top_pixel[1] > 235 && top_pixel[2] > 220);
        assert!(center_pixel[0] < 10 && center_pixel[1] < 10 && center_pixel[2] < 10);
    }
}
