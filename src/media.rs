use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, anyhow};
use serde_json::Value;

use crate::error::{AppError, AppResult};

pub const FFMPEG_DIR_ENV: &str = "MINIATURAS_FFMPEG_DIR";

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub rotation: i32,
    pub frame_rate: Option<String>,
    pub sample_aspect_ratio: Option<String>,
    pub codec_name: Option<String>,
    pub color_transfer: Option<String>,
}

impl VideoInfo {
    pub fn is_hdr(&self) -> bool {
        matches!(
            self.color_transfer.as_deref(),
            Some("smpte2084" | "arib-std-b67")
        )
    }

    pub fn display_dimensions(&self) -> (u32, u32) {
        let sample_aspect = self
            .sample_aspect_ratio
            .as_deref()
            .and_then(|value| value.split_once('/').or_else(|| value.split_once(':')))
            .and_then(|(numerator, denominator)| {
                Some(numerator.parse::<f64>().ok()? / denominator.parse::<f64>().ok()?)
            })
            .filter(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(1.0);
        let display_width = (self.width as f64 * sample_aspect)
            .round()
            .clamp(1.0, u32::MAX as f64) as u32;
        if self.rotation.rem_euclid(180) == 90 {
            (self.height, display_width)
        } else {
            (display_width, self.height)
        }
    }
}

pub fn resolve_tool(name: &str) -> Option<PathBuf> {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(|directory| directory.join(name)));
    if let Some(path) = sibling.filter(|path| path.is_file()) {
        return Some(path);
    }
    let directory = std::env::var_os(FFMPEG_DIR_ENV)?;
    let path = PathBuf::from(directory).join(name);
    path.is_file().then_some(path)
}

pub fn require_tool(name: &str) -> AppResult<PathBuf> {
    resolve_tool(name).ok_or_else(|| {
        AppError::MissingTools(vec![format!(
            "{name} (junto al ejecutable o en {FFMPEG_DIR_ENV})"
        )])
    })
}

pub fn resolve_input(input: &Path) -> AppResult<PathBuf> {
    let current = std::env::current_dir().context("no se pudo leer el directorio actual")?;
    let input_directory = current
        .join("input")
        .canonicalize()
        .context("no se pudo acceder a input/")?;
    let candidate = if input.is_absolute() {
        input.to_path_buf()
    } else if matches!(input.components().next(), Some(Component::Normal(name)) if name == "input")
    {
        current.join(input)
    } else {
        input_directory.join(input)
    };
    let metadata = std::fs::symlink_metadata(&candidate)
        .with_context(|| format!("no se pudo acceder al video {}", candidate.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(AppError::Usage(
            "la entrada debe ser un archivo regular, no un enlace".to_owned(),
        ));
    }
    let canonical = candidate
        .canonicalize()
        .with_context(|| format!("no se pudo resolver {}", candidate.display()))?;
    if canonical.parent() != Some(input_directory.as_path()) {
        return Err(AppError::Usage(
            "solo se admiten archivos del primer nivel de input/".to_owned(),
        ));
    }
    if !is_video_file(&canonical) {
        return Err(AppError::Usage(format!(
            "formato de video no admitido: {}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

pub fn list_videos() -> anyhow::Result<Vec<PathBuf>> {
    let mut files = std::fs::read_dir("input")
        .context("no se pudo leer input/")?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_type = entry.file_type().ok()?;
            (file_type.is_file() && is_video_file(&entry.path()))
                .then(|| PathBuf::from(entry.file_name()))
        })
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}

pub fn probe(input: &Path) -> AppResult<VideoInfo> {
    let ffprobe = require_tool("ffprobe")?;
    let result = Command::new(&ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,codec_name,width,height,r_frame_rate,sample_aspect_ratio,color_transfer:stream_tags=rotate:stream_side_data=rotation",
            "-of",
            "json",
        ])
        .arg(input)
        .output()
        .map_err(|error| AppError::MissingTools(vec![format!("ffprobe ({}: {error})", ffprobe.display())]))?;
    if !result.status.success() {
        return Err(AppError::Failure(anyhow!(
            "ffprobe no pudo leer {}: {}",
            input.display(),
            String::from_utf8_lossy(&result.stderr).trim()
        )));
    }
    let metadata: Value = serde_json::from_slice(&result.stdout)
        .with_context(|| format!("ffprobe devolvió JSON no válido para {}", input.display()))?;
    let duration = numeric(&metadata["format"]["duration"])
        .filter(|value| value.is_finite() && *value > 0.0)
        .ok_or_else(|| {
            AppError::Failure(anyhow!(
                "no se pudo determinar la duración de {}",
                input.display()
            ))
        })?;
    let streams = metadata["streams"].as_array().ok_or_else(|| {
        AppError::Failure(anyhow!(
            "ffprobe no informó streams para {}",
            input.display()
        ))
    })?;
    let stream = streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("video"))
        .ok_or_else(|| AppError::Failure(anyhow!("el archivo no contiene un stream de video")))?;
    let width = stream["width"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| AppError::Failure(anyhow!("ffprobe no informó el ancho de video")))?;
    let height = stream["height"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| AppError::Failure(anyhow!("ffprobe no informó el alto de video")))?;
    let rotation = stream["side_data_list"]
        .as_array()
        .and_then(|items| items.iter().find_map(|item| numeric(&item["rotation"])))
        .or_else(|| {
            stream["tags"]["rotate"]
                .as_str()
                .and_then(|value| value.parse::<f64>().ok())
        })
        .unwrap_or(0.0)
        .round() as i32;
    Ok(VideoInfo {
        duration,
        width,
        height,
        rotation,
        frame_rate: stream["r_frame_rate"].as_str().map(str::to_owned),
        sample_aspect_ratio: stream["sample_aspect_ratio"].as_str().map(str::to_owned),
        codec_name: stream["codec_name"].as_str().map(str::to_owned),
        color_transfer: stream["color_transfer"].as_str().map(str::to_owned),
    })
}

pub fn has_filter(name: &str) -> AppResult<bool> {
    has_capability("-filters", name)
}

pub fn has_encoder(name: &str) -> AppResult<bool> {
    has_capability("-encoders", name)
}

fn has_capability(list: &str, name: &str) -> AppResult<bool> {
    let ffmpeg = require_tool("ffmpeg")?;
    let result = Command::new(&ffmpeg)
        .args(["-hide_banner", list])
        .output()
        .map_err(|error| {
            AppError::MissingTools(vec![format!("ffmpeg ({}: {error})", ffmpeg.display())])
        })?;
    if !result.status.success() {
        return Err(AppError::Failure(anyhow!("ffmpeg no pudo listar {list}")));
    }
    let listing = format!(
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(listing
        .lines()
        .any(|line| line.split_whitespace().any(|field| field == name)))
}

pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "3gp"
                    | "avi"
                    | "flv"
                    | "m2ts"
                    | "m4v"
                    | "mkv"
                    | "mov"
                    | "mp4"
                    | "mpeg"
                    | "mpg"
                    | "mts"
                    | "mxf"
                    | "ogv"
                    | "ts"
                    | "vob"
                    | "webm"
                    | "wmv"
            )
        })
}

fn numeric(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|value| value.parse::<f64>().ok()))
}
