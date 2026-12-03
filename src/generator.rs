use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, anyhow};
use clap::ValueEnum;
use dialoguer::Confirm;
use indicatif::{MultiProgress, ProgressBar};
use tempfile::tempdir_in;

use crate::error::{AppError, AppResult};
use crate::media::{self, VideoInfo};
use crate::output::{OutputTransaction, output_name, sheet_name};
use crate::process::run_ffmpeg;
use crate::time::{GridDimensions, parse_position, sample_instants, sheet_dimensions};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum ImageFormat {
    #[default]
    Png,
    Jpg,
    Webp,
}

impl ImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum SheetColor {
    #[default]
    Black,
    White,
    Gray,
}

impl SheetColor {
    fn value(self) -> &'static str {
        match self {
            Self::Black => "black",
            Self::White => "white",
            Self::Gray => "gray",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum BatchMode {
    #[default]
    Thumb,
    Sheet,
}

pub struct ThumbRequest<'a> {
    pub input: &'a Path,
    pub time: Option<&'a str>,
    pub format: ImageFormat,
    pub width: Option<u32>,
    pub output: Option<&'a str>,
    pub overlay: bool,
}

pub struct SheetRequest<'a> {
    pub input: &'a Path,
    pub columns: u32,
    pub rows: u32,
    pub width: u32,
    pub padding: u32,
    pub margin: u32,
    pub color: SheetColor,
    pub format: ImageFormat,
    pub output: Option<&'a str>,
    pub yes: bool,
    pub overlay: bool,
}

pub struct BatchRequest<'a> {
    pub mode: BatchMode,
    pub time: Option<&'a str>,
    pub columns: u32,
    pub rows: u32,
    pub width: u32,
    pub padding: u32,
    pub margin: u32,
    pub color: SheetColor,
    pub format: ImageFormat,
    pub yes: bool,
    pub overlay: bool,
}

pub fn thumb(request: ThumbRequest<'_>, progress: &MultiProgress) -> AppResult<PathBuf> {
    let input = media::resolve_input(request.input)?;
    let info = media::probe(&input)?;
    let time = parse_position(request.time, info.duration).map_err(AppError::Usage)?;
    let (width, height) = thumb_dimensions(&info, request.width)?;
    ensure_format(request.format)?;
    if request.overlay {
        warn_overlay();
    }
    let hdr_filter = hdr_filter(&info)?;
    let output_name = if let Some(output) = request.output {
        validate_output_name(output, request.format)?;
        output.to_owned()
    } else {
        output_name(&input, time, request.format.extension())
    };
    std::fs::create_dir_all("output").context("no se pudo crear output/")?;
    let transaction = OutputTransaction::new(Path::new("output"), request.format.extension())?;
    let filters = frame_filters(width, height, hdr_filter, None);
    let mut arguments = ffmpeg_prefix();
    arguments.extend([
        "-ss".into(),
        format!("{time:.6}").into(),
        "-i".into(),
        input.as_os_str().to_owned(),
        "-map".into(),
        "0:v:0".into(),
        "-an".into(),
        "-sn".into(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        filters.into(),
    ]);
    arguments.extend(image_encode_args(request.format));
    arguments.extend(["-update".into(), "1".into()]);
    arguments.push(transaction.path().as_os_str().to_owned());
    run_ffmpeg(&arguments, None, "Extrayendo frame", progress)?;
    validate_image(transaction.path(), width, height)?;
    let output = transaction.publish(Path::new("output"), &output_name)?;
    print_output(&output);
    Ok(output)
}

pub fn sheet(request: SheetRequest<'_>, progress: &MultiProgress) -> AppResult<PathBuf> {
    let input = media::resolve_input(request.input)?;
    let info = media::probe(&input)?;
    validate_grid(request.columns, request.rows, request.width)?;
    let count = request
        .columns
        .checked_mul(request.rows)
        .ok_or_else(|| AppError::Usage("la cuadrícula es demasiado grande".to_owned()))?;
    if count > 256 {
        return Err(AppError::Usage(
            "la cuadrícula admite como máximo 256 frames".to_owned(),
        ));
    }
    let (display_width, display_height) = info.display_dimensions();
    let (final_width, final_height) = sheet_dimensions(
        display_width,
        display_height,
        0,
        GridDimensions {
            columns: request.columns,
            rows: request.rows,
            thumbnail_width: request.width,
            padding: request.padding,
            margin: request.margin,
        },
    )
    .map_err(AppError::Usage)?;
    let instants = sample_instants(info.duration, count as usize).map_err(AppError::Usage)?;
    ensure_format(request.format)?;
    let output_name = if let Some(output) = request.output {
        validate_output_name(output, request.format)?;
        output.to_owned()
    } else {
        sheet_name(
            &input,
            request.columns,
            request.rows,
            request.format.extension(),
        )
    };
    println!(
        "Previsualización: {}x{} px · {} frames · cuadrícula {}x{} · fuente {}x{} @{} · {}",
        final_width,
        final_height,
        count,
        request.columns,
        request.rows,
        info.display_dimensions().0,
        info.display_dimensions().1,
        info.frame_rate.as_deref().unwrap_or("?"),
        info.codec_name.as_deref().unwrap_or("video")
    );
    confirm_sheet(request.yes)?;
    if request.overlay {
        warn_overlay();
    }
    let hdr_filter = hdr_filter(&info)?;
    std::fs::create_dir_all("output").context("no se pudo crear output/")?;
    std::fs::create_dir_all(".local").context("no se pudo crear .local/")?;
    let frames =
        tempdir_in(".local").context("no se pudo reservar el directorio temporal de frames")?;
    let (display_width, display_height) = info.display_dimensions();
    let cell_height =
        ((request.width as f64 * display_height as f64 / display_width as f64).round() as u32 + 1)
            & !1;

    for (index, time) in instants.iter().copied().enumerate() {
        let frame = frames.path().join(format!("frame_{index:04}.png"));
        let filters = frame_filters(
            request.width,
            cell_height.max(2),
            hdr_filter,
            Some(request.color.value()),
        );
        let mut arguments = ffmpeg_prefix();
        arguments.extend([
            "-ss".into(),
            format!("{time:.6}").into(),
            "-i".into(),
            input.as_os_str().to_owned(),
            "-map".into(),
            "0:v:0".into(),
            "-an".into(),
            "-sn".into(),
            "-frames:v".into(),
            "1".into(),
            "-vf".into(),
            filters.into(),
            "-compression_level".into(),
            "6".into(),
            "-update".into(),
            "1".into(),
        ]);
        arguments.push(frame.as_os_str().to_owned());
        run_ffmpeg(
            &arguments,
            None,
            &format!("Extrayendo frame {}/{}", index + 1, count),
            progress,
        )?;
        validate_image(&frame, request.width, cell_height.max(2))?;
    }

    let transaction = OutputTransaction::new(Path::new("output"), request.format.extension())?;
    let sequence = frames.path().join("frame_%04d.png");
    let filter = format!(
        "tile=layout={}x{}:nb_frames={}:padding={}:margin={}:color={}",
        request.columns,
        request.rows,
        count,
        request.padding,
        request.margin,
        request.color.value()
    );
    let mut arguments = ffmpeg_prefix();
    arguments.extend([
        "-framerate".into(),
        "1".into(),
        "-start_number".into(),
        "0".into(),
        "-i".into(),
        sequence.as_os_str().to_owned(),
        "-vf".into(),
        filter.into(),
        "-frames:v".into(),
        "1".into(),
    ]);
    arguments.extend(image_encode_args(request.format));
    arguments.extend(["-update".into(), "1".into()]);
    arguments.push(transaction.path().as_os_str().to_owned());
    run_ffmpeg(
        &arguments,
        Some(count as f64),
        "Componiendo contact sheet",
        progress,
    )?;
    validate_image(transaction.path(), final_width, final_height)?;
    let output = transaction.publish(Path::new("output"), &output_name)?;
    print_output(&output);
    Ok(output)
}

pub fn batch(request: BatchRequest<'_>) -> AppResult<Vec<PathBuf>> {
    if !request.yes {
        if !std::io::stdin().is_terminal() {
            return Err(AppError::Usage(
                "batch requiere confirmación; usa --yes sin TTY".to_owned(),
            ));
        }
        let confirmed = Confirm::new()
            .with_prompt("¿Procesar todos los videos de input/?")
            .default(false)
            .interact()
            .map_err(anyhow::Error::from)?;
        if !confirmed {
            return Err(AppError::Cancelled);
        }
    }
    let files = media::list_videos()?;
    if files.is_empty() {
        return Err(AppError::Usage(
            "no hay videos compatibles en input/".to_owned(),
        ));
    }
    let progress = MultiProgress::new();
    let overall = progress.add(ProgressBar::new(files.len() as u64));
    overall.set_message("Lote de miniaturas");
    let mut outputs = Vec::new();
    let mut failures = Vec::new();
    for (index, input) in files.iter().enumerate() {
        overall.set_position(index as u64);
        overall.set_message(format!(
            "Archivo {}/{} · {}",
            index + 1,
            files.len(),
            input.display()
        ));
        let result = match request.mode {
            BatchMode::Thumb => thumb(
                ThumbRequest {
                    input,
                    time: request.time,
                    format: request.format,
                    width: None,
                    output: None,
                    overlay: request.overlay,
                },
                &progress,
            ),
            BatchMode::Sheet => sheet(
                SheetRequest {
                    input,
                    columns: request.columns,
                    rows: request.rows,
                    width: request.width,
                    padding: request.padding,
                    margin: request.margin,
                    color: request.color,
                    format: request.format,
                    output: None,
                    yes: true,
                    overlay: request.overlay,
                },
                &progress,
            ),
        };
        match result {
            Ok(output) => outputs.push(output),
            Err(AppError::Cancelled) => return Err(AppError::Cancelled),
            Err(error) => failures.push(format!("{}: {error}", input.display())),
        }
    }
    overall.finish_and_clear();
    println!(
        "Resumen del lote: {} correcto(s), {} fallo(s).",
        outputs.len(),
        failures.len()
    );
    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("Fallo: {failure}");
        }
        return Err(AppError::Failure(anyhow!(
            "batch terminó con {} fallo(s)",
            failures.len()
        )));
    }
    Ok(outputs)
}

fn validate_grid(columns: u32, rows: u32, width: u32) -> AppResult<()> {
    if !(1..=16).contains(&columns) || !(1..=16).contains(&rows) || !(32..=4096).contains(&width) {
        return Err(AppError::Usage(
            "cols/rows deben estar entre 1 y 16; width entre 32 y 4096".to_owned(),
        ));
    }
    Ok(())
}

fn thumb_dimensions(info: &VideoInfo, width: Option<u32>) -> AppResult<(u32, u32)> {
    let (source_width, source_height) = info.display_dimensions();
    let width = width.unwrap_or(source_width);
    if width == 0 || width > 16_384 {
        return Err(AppError::Usage(
            "--width debe estar entre 1 y 16384".to_owned(),
        ));
    }
    let height =
        ((width as f64 * source_height as f64 / source_width as f64).round() as u32 + 1) & !1;
    if height > 16_384 {
        return Err(AppError::Usage(
            "la miniatura superaría 16384px de alto".to_owned(),
        ));
    }
    Ok((width, height.max(2)))
}

fn hdr_filter(info: &VideoInfo) -> AppResult<bool> {
    if !info.is_hdr() {
        return Ok(false);
    }
    if media::has_filter("zscale")? && media::has_filter("tonemap")? {
        eprintln!("HDR detectado; aplicando tone mapping a SDR.");
        Ok(true)
    } else {
        eprintln!(
            "Aviso: HDR detectado, pero FFmpeg no incluye zscale/tonemap; los colores pueden verse apagados."
        );
        Ok(false)
    }
}

fn ensure_format(format: ImageFormat) -> AppResult<()> {
    if format == ImageFormat::Webp && !media::has_encoder("libwebp")? {
        return Err(AppError::Failure(anyhow!(
            "el FFmpeg empaquetado no incluye el encoder libwebp"
        )));
    }
    Ok(())
}

fn frame_filters(width: u32, height: u32, tone_map: bool, color: Option<&str>) -> String {
    let mut filters = Vec::new();
    if tone_map {
        filters.push(
            "zscale=transfer=linear:npl=100,tonemap=tonemap=hable:desat=0,zscale=primaries=bt709:transfer=bt709:matrix=bt709"
                .to_owned(),
        );
    }
    filters.push(format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color={},setsar=1",
        color.unwrap_or("black")
    ));
    filters.join(",")
}

fn warn_overlay() {
    eprintln!(
        "Aviso: --overlay se omitió; el FFmpeg empaquetado no incluye drawtext ni una fuente para superponer texto."
    );
}

fn confirm_sheet(yes: bool) -> AppResult<()> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(AppError::Usage(
            "sheet requiere confirmación tras la vista previa; usa --yes sin TTY".to_owned(),
        ));
    }
    let confirmed = Confirm::new()
        .with_prompt("¿Generar esta contact sheet?")
        .default(false)
        .interact()
        .map_err(anyhow::Error::from)?;
    if confirmed {
        Ok(())
    } else {
        Err(AppError::Cancelled)
    }
}

fn validate_output_name(output: &str, format: ImageFormat) -> AppResult<()> {
    let path = Path::new(output);
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err(AppError::Usage(
            "--output debe ser un nombre de archivo, no una ruta".to_owned(),
        ));
    }
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let valid = match format {
        ImageFormat::Jpg => matches!(extension.to_ascii_lowercase().as_str(), "jpg" | "jpeg"),
        _ => extension.eq_ignore_ascii_case(format.extension()),
    };
    if !valid {
        return Err(AppError::Usage(format!(
            "--output debe tener extensión .{}",
            format.extension()
        )));
    }
    Ok(())
}

fn ffmpeg_prefix() -> Vec<OsString> {
    [
        "-hide_banner",
        "-nostats",
        "-loglevel",
        "error",
        "-progress",
        "pipe:1",
        "-n",
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

fn image_encode_args(format: ImageFormat) -> Vec<OsString> {
    match format {
        ImageFormat::Png => ["-c:v", "png", "-compression_level", "6"]
            .into_iter()
            .map(OsString::from)
            .collect(),
        ImageFormat::Jpg => ["-c:v", "mjpeg", "-q:v", "3"]
            .into_iter()
            .map(OsString::from)
            .collect(),
        ImageFormat::Webp => ["-c:v", "libwebp", "-quality", "80"]
            .into_iter()
            .map(OsString::from)
            .collect(),
    }
}

fn validate_image(path: &Path, width: u32, height: u32) -> AppResult<()> {
    let metadata =
        std::fs::metadata(path).with_context(|| format!("FFmpeg no produjo {}", path.display()))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(AppError::Failure(anyhow!(
            "FFmpeg produjo una imagen vacía"
        )));
    }
    let ffprobe = media::require_tool("ffprobe")?;
    let result = Command::new(&ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|error| {
            AppError::MissingTools(vec![format!("ffprobe ({}: {error})", ffprobe.display())])
        })?;
    if !result.status.success() {
        return Err(AppError::Failure(anyhow!(
            "ffprobe no pudo validar la imagen"
        )));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&result.stdout)
        .context("ffprobe devolvió JSON no válido para la imagen")?;
    let stream = metadata["streams"]
        .as_array()
        .and_then(|streams| streams.first())
        .ok_or_else(|| AppError::Failure(anyhow!("la salida no contiene un stream de imagen")))?;
    if stream["width"].as_u64() != Some(width as u64)
        || stream["height"].as_u64() != Some(height as u64)
    {
        return Err(AppError::Failure(anyhow!(
            "dimensiones reales inesperadas; esperadas {width}x{height}"
        )));
    }
    Ok(())
}

fn print_output(path: &Path) {
    let size = std::fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or_default();
    println!("Generado: {} ({size} bytes)", path.display());
}
