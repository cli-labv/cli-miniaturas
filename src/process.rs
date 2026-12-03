use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, IsTerminal};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use anyhow::anyhow;
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};

use crate::error::{AppError, AppResult};
use crate::media;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
static ACTIVE_CHILD: OnceLock<Arc<Mutex<Option<Child>>>> = OnceLock::new();
static INTERRUPT_HANDLER: OnceLock<Result<(), String>> = OnceLock::new();

pub fn run_ffmpeg(
    arguments: &[OsString],
    duration: Option<f64>,
    label: &str,
    progress: &MultiProgress,
) -> AppResult<String> {
    let ffmpeg = media::require_tool("ffmpeg")?;
    let active_child = install_interrupt_handler()?;
    let progress_bar = create_progress(progress, duration, label);
    let mut child = Command::new(&ffmpeg)
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            AppError::MissingTools(vec![format!("ffmpeg ({}: {error})", ffmpeg.display())])
        })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::Failure(anyhow!("no se pudo leer el progreso de FFmpeg")))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::Failure(anyhow!("no se pudo leer stderr de FFmpeg")))?;
    {
        let mut active = active_child
            .lock()
            .map_err(|_| AppError::Failure(anyhow!("no se pudo registrar el proceso FFmpeg")))?;
        *active = Some(child);
        if INTERRUPTED.load(Ordering::SeqCst) {
            if let Some(child) = active.as_mut() {
                let _ = child.kill();
            }
        }
    }

    let stderr_reader = thread::spawn(move || {
        let mut lines = VecDeque::with_capacity(150);
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if lines.len() == 150 {
                lines.pop_front();
            }
            lines.push_back(line);
        }
        lines.into_iter().collect::<Vec<_>>().join("\n")
    });
    let mut stdout_error = None;
    for line in BufReader::new(stdout).lines() {
        match line {
            Ok(line) => {
                if let Some(value) = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="))
                {
                    if let Ok(position) = value.parse::<u64>() {
                        progress_bar
                            .set_position(position.min(progress_bar.length().unwrap_or(u64::MAX)));
                    }
                } else if let Some(speed) = line.strip_prefix("speed=") {
                    progress_bar.set_message(format!("{label} · {speed}"));
                }
            }
            Err(error) => {
                stdout_error = Some(error);
                if let Ok(mut active) = active_child.lock() {
                    if let Some(child) = active.as_mut() {
                        let _ = child.kill();
                    }
                }
                break;
            }
        }
    }
    let status = {
        let mut active = active_child
            .lock()
            .map_err(|_| AppError::Failure(anyhow!("no se pudo esperar el proceso FFmpeg")))?;
        let mut child = active
            .take()
            .ok_or_else(|| AppError::Failure(anyhow!("el proceso FFmpeg ya no está disponible")))?;
        child
            .wait()
            .map_err(|error| AppError::Failure(anyhow!("no se pudo esperar a FFmpeg: {error}")))?
    };
    let stderr = stderr_reader
        .join()
        .map_err(|_| AppError::Failure(anyhow!("falló la lectura de stderr de FFmpeg")))?;
    progress_bar.finish_and_clear();

    if INTERRUPTED.load(Ordering::SeqCst) {
        return Err(AppError::Cancelled);
    }
    if let Some(error) = stdout_error {
        return Err(AppError::Failure(anyhow!(
            "no se pudo leer el progreso de FFmpeg: {error}"
        )));
    }
    if !status.success() {
        return Err(AppError::Failure(anyhow!(
            "FFmpeg terminó con {status}: {}",
            if stderr.is_empty() {
                "sin detalle de error"
            } else {
                &stderr
            }
        )));
    }
    Ok(stderr)
}

fn create_progress(progress: &MultiProgress, duration: Option<f64>, label: &str) -> ProgressBar {
    let bar = if let Some(duration) =
        duration.filter(|duration| duration.is_finite() && *duration > 0.0)
    {
        ProgressBar::new((duration * 1_000_000.0).ceil().max(1.0) as u64)
    } else {
        ProgressBar::new_spinner()
    };
    bar.set_style(
        ProgressStyle::with_template(
            "{spinner:.green} {msg} [{wide_bar}] {percent}% elapsed {elapsed_precise} ETA {eta}",
        )
        .expect("progress template should be valid")
        .progress_chars("=>-"),
    );
    bar.set_message(label.to_owned());
    if bar.length().is_none() {
        bar.enable_steady_tick(Duration::from_millis(100));
    }
    if !std::io::stderr().is_terminal() {
        bar.set_draw_target(ProgressDrawTarget::hidden());
    }
    progress.add(bar)
}

fn install_interrupt_handler() -> AppResult<Arc<Mutex<Option<Child>>>> {
    let active_child = ACTIVE_CHILD
        .get_or_init(|| Arc::new(Mutex::new(None)))
        .clone();
    let result = INTERRUPT_HANDLER.get_or_init(|| {
        let active_child = Arc::clone(&active_child);
        ctrlc::set_handler(move || {
            INTERRUPTED.store(true, Ordering::SeqCst);
            if let Ok(mut active) = active_child.lock() {
                if let Some(child) = active.as_mut() {
                    let _ = child.kill();
                }
            }
        })
        .map_err(|error| error.to_string())
    });
    if let Err(error) = result {
        return Err(AppError::Failure(anyhow!(
            "no se pudo instalar el manejador Ctrl+C: {error}"
        )));
    }
    Ok(active_child)
}
