use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow};
use dialoguer::Confirm;
use tempfile::Builder as TempFileBuilder;

use crate::error::{AppError, AppResult};

pub struct OutputTransaction {
    path: PathBuf,
    published: bool,
}

impl OutputTransaction {
    pub fn new(directory: &Path, extension: &str) -> AppResult<Self> {
        let temporary = TempFileBuilder::new()
            .prefix(&format!(".miniaturas-part-{}-", std::process::id()))
            .suffix(&format!(".{extension}"))
            .tempfile_in(directory)
            .with_context(|| format!("no se pudo reservar temporal en {}", directory.display()))?;
        let path = temporary.path().to_path_buf();
        drop(temporary);
        Ok(Self {
            path,
            published: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn publish(mut self, directory: &Path, output_name: &str) -> AppResult<PathBuf> {
        let output = Path::new(output_name);
        let stem = output
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("video");
        let extension = output
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("png");
        for suffix in 1..=10_000 {
            let name = if suffix == 1 {
                output_name.to_owned()
            } else {
                format!("{stem}_{suffix}.{extension}")
            };
            let destination = directory.join(name);
            match std::fs::hard_link(&self.path, &destination) {
                Ok(()) => {
                    self.published = true;
                    std::fs::remove_file(&self.path).with_context(|| {
                        format!("no se pudo retirar el temporal {}", self.path.display())
                    })?;
                    return Ok(destination);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(AppError::Failure(anyhow!(
                        "no se pudo publicar {} sin sobrescribir: {error}",
                        destination.display()
                    )));
                }
            }
        }
        Err(AppError::Failure(anyhow!(
            "no se encontró un nombre de salida libre"
        )))
    }
}

impl Drop for OutputTransaction {
    fn drop(&mut self) {
        if !self.published {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

pub fn clean_orphaned_partials() -> anyhow::Result<()> {
    for entry in std::fs::read_dir("output").context("no se pudo revisar output/")? {
        let entry = entry.context("no se pudo leer una entrada de output/")?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix(".miniaturas-part-"))
            .and_then(|name| name.split('-').next())
            .and_then(|pid| pid.parse::<u32>().ok())
        else {
            continue;
        };
        if pid != std::process::id() && !Path::new("/proc").join(pid.to_string()).exists() {
            std::fs::remove_file(entry.path())
                .context("no se pudo retirar un temporal huérfano")?;
        }
    }
    Ok(())
}

pub fn clean_outputs(yes: bool) -> AppResult<()> {
    if !yes {
        if !std::io::stdin().is_terminal() {
            return Err(AppError::Usage(
                "limpiar output/ requiere confirmación; usa --yes sin TTY".to_owned(),
            ));
        }
        let confirmed = Confirm::new()
            .with_prompt("¿Eliminar todos los resultados de output/?")
            .default(false)
            .interact()
            .map_err(anyhow::Error::from)?;
        if !confirmed {
            return Err(AppError::Cancelled);
        }
    }
    for entry in std::fs::read_dir("output").context("no se pudo leer output/")? {
        let entry = entry.context("no se pudo leer una entrada de output/")?;
        if entry
            .file_type()
            .context("no se pudo inspeccionar output/")?
            .is_dir()
        {
            std::fs::remove_dir_all(entry.path())
                .context("no se pudo eliminar una carpeta de output/")?;
        } else {
            std::fs::remove_file(entry.path())
                .context("no se pudo eliminar un resultado de output/")?;
        }
    }
    println!("Se limpiaron los resultados de output/; input/ no se modificó.");
    Ok(())
}

pub fn output_name(input: &Path, time: f64, format: &str) -> String {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let safe_stem = stem
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!(
        "{}_t{}.{}",
        if safe_stem.is_empty() {
            "video"
        } else {
            &safe_stem
        },
        crate::time::time_token(time),
        format
    )
}

pub fn sheet_name(input: &Path, columns: u32, rows: u32, format: &str) -> String {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let safe_stem = stem
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!(
        "{}_sheet_{}x{}.{}",
        if safe_stem.is_empty() {
            "video"
        } else {
            &safe_stem
        },
        columns,
        rows,
        format
    )
}
