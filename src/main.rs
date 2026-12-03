#![forbid(unsafe_code)]

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;

use anyhow::Context;
use clap::{Args, Parser, Subcommand};
use dialoguer::{Input, Select, theme::ColorfulTheme};
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget};

mod error;
mod generator;
mod media;
mod output;
mod process;
mod time;

use error::{AppError, AppResult};
use generator::{BatchMode, BatchRequest, ImageFormat, SheetColor, SheetRequest, ThumbRequest};

const APP_NAME: &str = "cli-miniaturas";

#[derive(Debug, Parser)]
#[command(name = APP_NAME, version, about = "Genera miniaturas y contact sheets")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Args)]
struct GridOptions {
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u32).range(1..=16))]
    cols: u32,
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u32).range(1..=16))]
    rows: u32,
    #[arg(long, default_value_t = 320, value_parser = clap::value_parser!(u32).range(32..=4096))]
    width: u32,
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(0..=256))]
    padding: u32,
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(0..=256))]
    margin: u32,
    #[arg(long, value_enum, default_value_t = SheetColor::Black)]
    color: SheetColor,
}

#[derive(Debug, Subcommand)]
enum Commands {
    #[command(about = "Comprueba los binarios multimedia empaquetados")]
    Doctor,
    #[command(about = "Extrae un frame en un instante o porcentaje")]
    Thumb {
        input: PathBuf,
        #[arg(long)]
        time: Option<String>,
        #[arg(long, value_enum, default_value_t = ImageFormat::Png)]
        format: ImageFormat,
        #[arg(long, value_parser = clap::value_parser!(u32).range(32..=16384))]
        width: Option<u32>,
        #[arg(long)]
        output: Option<String>,
        #[arg(long)]
        overlay: bool,
    },
    #[command(about = "Crea una contact sheet con frames espaciados")]
    Sheet {
        input: PathBuf,
        #[command(flatten)]
        grid: GridOptions,
        #[arg(long, value_enum, default_value_t = ImageFormat::Png)]
        format: ImageFormat,
        #[arg(long)]
        output: Option<String>,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        overlay: bool,
    },
    #[command(about = "Procesa todos los videos de input/ como miniaturas o mosaicos")]
    Batch {
        #[arg(long, value_enum, default_value_t = BatchMode::Thumb)]
        mode: BatchMode,
        #[arg(long)]
        time: Option<String>,
        #[command(flatten)]
        grid: GridOptions,
        #[arg(long, value_enum, default_value_t = ImageFormat::Png)]
        format: ImageFormat,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        overlay: bool,
    },
    #[command(about = "Limpia resultados de output/ sin tocar input/")]
    Clean {
        #[arg(long)]
        yes: bool,
    },
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = error.exit_code().clamp(0, u8::MAX as i32) as u8;
            let _ = error.print();
            return ExitCode::from(code);
        }
    };

    match execute(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error}");
            let code = match error {
                AppError::Usage(_) => 2,
                AppError::MissingTools(_) => 3,
                AppError::Cancelled => 130,
                AppError::Failure(_) => 1,
            };
            ExitCode::from(code)
        }
    }
}

fn execute(cli: Cli) -> AppResult<()> {
    ensure_workdirs()?;
    output::clean_orphaned_partials()?;
    match cli.command {
        Some(Commands::Doctor) => doctor(),
        Some(Commands::Thumb {
            input,
            time,
            format,
            width,
            output,
            overlay,
        }) => generator::thumb(
            ThumbRequest {
                input: &input,
                time: time.as_deref(),
                format,
                width,
                output: output.as_deref(),
                overlay,
            },
            &MultiProgress::new(),
        )
        .map(|_| ()),
        Some(Commands::Sheet {
            input,
            grid,
            format,
            output,
            yes,
            overlay,
        }) => generator::sheet(
            SheetRequest {
                input: &input,
                columns: grid.cols,
                rows: grid.rows,
                width: grid.width,
                padding: grid.padding,
                margin: grid.margin,
                color: grid.color,
                format,
                output: output.as_deref(),
                yes,
                overlay,
            },
            &MultiProgress::new(),
        )
        .map(|_| ()),
        Some(Commands::Batch {
            mode,
            time,
            grid,
            format,
            yes,
            overlay,
        }) => generator::batch(BatchRequest {
            mode,
            time: time.as_deref(),
            columns: grid.cols,
            rows: grid.rows,
            width: grid.width,
            padding: grid.padding,
            margin: grid.margin,
            color: grid.color,
            format,
            yes,
            overlay,
        })
        .map(|_| ()),
        Some(Commands::Clean { yes }) => output::clean_outputs(yes),
        None if io::stdin().is_terminal() => menu(),
        None => Err(AppError::Usage(
            "sin argumentos se necesita una terminal interactiva; ejecuta `--help` o `doctor`"
                .to_owned(),
        )),
    }
}

fn ensure_workdirs() -> AppResult<()> {
    for directory in ["input", "output", ".local"] {
        match std::fs::symlink_metadata(directory) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(AppError::Usage(format!(
                    "{directory}/ no puede ser un enlace simbólico"
                )));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(AppError::Usage(format!(
                    "{directory}/ debe ser un directorio"
                )));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(directory)
                    .with_context(|| format!("no se pudo crear {directory}/"))?;
            }
            Err(error) => {
                return Err(AppError::Failure(error.into()));
            }
        }
    }
    Ok(())
}

fn menu() -> AppResult<()> {
    println!("🖼️ CLI Miniaturas — frames y contact sheets");
    loop {
        let selection = Select::with_theme(&ColorfulTheme::default())
            .with_prompt("CLI Miniaturas — selecciona una opción")
            .items(&[
                "Extraer una miniatura",
                "Crear una contact sheet",
                "Procesar lote",
                "Limpiar output/",
                "Comprobar FFmpeg y ffprobe",
                "Salir",
            ])
            .default(0)
            .interact_opt()
            .map_err(anyhow::Error::from)?;
        match selection {
            Some(0) => interactive_thumb()?,
            Some(1) => interactive_sheet()?,
            Some(2) => interactive_batch()?,
            Some(3) => output::clean_outputs(false)?,
            Some(4) => doctor()?,
            Some(_) | None => return Ok(()),
        }
    }
}

fn choose_video() -> AppResult<Option<PathBuf>> {
    let files = media::list_videos()?;
    if files.is_empty() {
        eprintln!("No hay videos compatibles directamente en input/.");
        return Ok(None);
    }
    let labels = files
        .iter()
        .map(|path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<Vec<_>>();
    let selected = Select::with_theme(&ColorfulTheme::default())
        .with_prompt("Selecciona un video")
        .items(&labels)
        .default(0)
        .interact_opt()
        .map_err(anyhow::Error::from)?;
    Ok(selected.map(|index| files[index].clone()))
}

fn select_image_format() -> AppResult<Option<ImageFormat>> {
    let selected = Select::with_theme(&ColorfulTheme::default())
        .with_prompt("Formato de imagen")
        .items(&["PNG", "JPG", "WebP"])
        .default(0)
        .interact_opt()
        .map_err(anyhow::Error::from)?;
    Ok(selected.map(|index| match index {
        1 => ImageFormat::Jpg,
        2 => ImageFormat::Webp,
        _ => ImageFormat::Png,
    }))
}

fn interactive_thumb() -> AppResult<()> {
    let Some(input) = choose_video()? else {
        return Ok(());
    };
    let time = Input::<String>::new()
        .with_prompt("Instante (SS, MM:SS, HH:MM:SS o porcentaje)")
        .default("10%".to_owned())
        .interact_text()
        .map_err(anyhow::Error::from)?;
    let Some(format) = select_image_format()? else {
        return Ok(());
    };
    generator::thumb(
        ThumbRequest {
            input: &input,
            time: Some(&time),
            format,
            width: None,
            output: None,
            overlay: false,
        },
        &MultiProgress::new(),
    )?;
    Ok(())
}

fn interactive_sheet() -> AppResult<()> {
    let Some(input) = choose_video()? else {
        return Ok(());
    };
    let Some(format) = select_image_format()? else {
        return Ok(());
    };
    generator::sheet(
        SheetRequest {
            input: &input,
            columns: 4,
            rows: 4,
            width: 320,
            padding: 10,
            margin: 10,
            color: SheetColor::Black,
            format,
            output: None,
            yes: false,
            overlay: false,
        },
        &MultiProgress::new(),
    )?;
    Ok(())
}

fn interactive_batch() -> AppResult<()> {
    let mode = Select::with_theme(&ColorfulTheme::default())
        .with_prompt("Modo de lote")
        .items(&["Miniatura por video", "Contact sheet por video"])
        .default(0)
        .interact_opt()
        .map_err(anyhow::Error::from)?;
    let Some(mode) = mode else {
        return Ok(());
    };
    let Some(format) = select_image_format()? else {
        return Ok(());
    };
    generator::batch(BatchRequest {
        mode: if mode == 0 {
            BatchMode::Thumb
        } else {
            BatchMode::Sheet
        },
        time: None,
        columns: 4,
        rows: 4,
        width: 320,
        padding: 10,
        margin: 10,
        color: SheetColor::Black,
        format,
        yes: false,
        overlay: false,
    })?;
    Ok(())
}

fn doctor() -> AppResult<()> {
    let progress = if io::stderr().is_terminal() {
        ProgressBar::new_spinner()
    } else {
        ProgressBar::with_draw_target(None, ProgressDrawTarget::hidden())
    };
    progress.set_message("Comprobando FFmpeg y ffprobe");
    progress.enable_steady_tick(Duration::from_millis(100));

    let mut missing = Vec::new();
    for tool in ["ffmpeg", "ffprobe"] {
        let Some(path) = media::resolve_tool(tool) else {
            missing.push(format!(
                "{tool} (junto al ejecutable o en {})",
                media::FFMPEG_DIR_ENV
            ));
            continue;
        };
        match Command::new(&path).arg("-version").output() {
            Ok(output) if output.status.success() => {
                let version = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .next()
                    .unwrap_or("versión desconocida")
                    .to_owned();
                println!("{tool}: {version}");
            }
            Ok(_) => missing.push(format!("{tool} ({})", path.display())),
            Err(error) => missing.push(format!("{tool} ({}: {error})", path.display())),
        }
    }
    progress.finish_and_clear();

    if missing.is_empty() {
        Ok(())
    } else {
        Err(AppError::MissingTools(missing))
    }
}

#[cfg(test)]
mod tests {
    use super::{APP_NAME, Cli, Commands};
    use clap::Parser;

    #[test]
    fn doctor_is_a_non_interactive_command() {
        let cli = Cli::try_parse_from([APP_NAME, "doctor"]).expect("doctor should parse");
        assert!(matches!(cli.command, Some(Commands::Doctor)));
    }

    #[test]
    fn help_is_available_without_a_menu() {
        assert!(Cli::try_parse_from([APP_NAME, "--help"]).is_err());
    }

    #[test]
    fn parses_thumb_sheet_batch_and_clean_commands() {
        assert!(Cli::try_parse_from([APP_NAME, "thumb", "video.mp4", "--time", "50%"]).is_ok());
        assert!(
            Cli::try_parse_from([APP_NAME, "sheet", "video.mp4", "--cols", "2", "--rows", "2"])
                .is_ok()
        );
        assert!(Cli::try_parse_from([APP_NAME, "batch", "--mode", "sheet"]).is_ok());
        assert!(Cli::try_parse_from([APP_NAME, "clean", "--yes"]).is_ok());
    }
}
