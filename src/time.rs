pub fn parse_timestamp(value: &str) -> Result<f64, String> {
    let value = value.trim();
    let parts = value.split(':').collect::<Vec<_>>();
    if !(1..=3).contains(&parts.len()) || parts.iter().any(|part| part.is_empty()) {
        return Err(format!("marca de tiempo no válida: {value}"));
    }
    let seconds = match parts.as_slice() {
        [seconds] => parse_seconds(seconds)?,
        [minutes, seconds] => {
            let minutes = parse_integer(minutes)?;
            let seconds = parse_seconds(seconds)?;
            if seconds >= 60.0 {
                return Err("los segundos de MM:SS deben ser menores que 60".to_owned());
            }
            minutes as f64 * 60.0 + seconds
        }
        [hours, minutes, seconds] => {
            let hours = parse_integer(hours)?;
            let minutes = parse_integer(minutes)?;
            let seconds = parse_seconds(seconds)?;
            if minutes >= 60 || seconds >= 60.0 {
                return Err("los minutos/segundos de HH:MM:SS deben ser menores que 60".to_owned());
            }
            hours as f64 * 3600.0 + minutes as f64 * 60.0 + seconds
        }
        _ => return Err(format!("marca de tiempo no válida: {value}")),
    };
    if seconds.is_finite() {
        Ok(seconds)
    } else {
        Err(format!("marca de tiempo fuera de rango: {value}"))
    }
}

pub fn parse_position(value: Option<&str>, duration: f64) -> Result<f64, String> {
    if !duration.is_finite() || duration <= 0.0 {
        return Err("duración de video no válida".to_owned());
    }
    let Some(value) = value else {
        return Ok(duration * 0.1);
    };
    let value = value.trim();
    let seconds = if let Some(percent) = value.strip_suffix('%') {
        let percent = parse_seconds(percent)?;
        if percent > 100.0 {
            return Err("el porcentaje debe estar entre 0% y 100%".to_owned());
        }
        if percent == 100.0 {
            duration - 0.001_f64.min(duration / 2.0)
        } else {
            duration * percent / 100.0
        }
    } else {
        parse_timestamp(value)?
    };
    if seconds < 0.0 || seconds >= duration {
        return Err(format!(
            "el instante debe estar dentro de la duración ({duration:.3}s)"
        ));
    }
    Ok(seconds)
}

pub fn sample_instants(duration: f64, count: usize) -> Result<Vec<f64>, String> {
    if !duration.is_finite() || duration <= 0.0 || count == 0 {
        return Err("se requiere una duración y una cantidad de frames positivas".to_owned());
    }
    Ok((0..count)
        .map(|index| (index as f64 + 0.5) * duration / count as f64)
        .map(|time| time.min(duration - 0.001_f64.min(duration / 2.0)))
        .collect())
}

pub fn time_token(seconds: f64) -> String {
    let total_millis = (seconds * 1000.0).round().max(0.0) as u64;
    let hours = total_millis / 3_600_000;
    let minutes = total_millis / 60_000 % 60;
    let whole_seconds = total_millis / 1000 % 60;
    format!("{hours:02}-{minutes:02}-{whole_seconds:02}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridDimensions {
    pub columns: u32,
    pub rows: u32,
    pub thumbnail_width: u32,
    pub padding: u32,
    pub margin: u32,
}

pub fn sheet_dimensions(
    source_width: u32,
    source_height: u32,
    rotation: i32,
    grid: GridDimensions,
) -> Result<(u32, u32), String> {
    let GridDimensions {
        columns,
        rows,
        thumbnail_width,
        padding,
        margin,
    } = grid;
    if source_width == 0 || source_height == 0 || columns == 0 || rows == 0 || thumbnail_width == 0
    {
        return Err("dimensiones y filas/columnas deben ser mayores que cero".to_owned());
    }
    let (source_width, source_height) = if rotation.rem_euclid(180) == 90 {
        (source_height, source_width)
    } else {
        (source_width, source_height)
    };
    let height = (thumbnail_width as f64 * source_height as f64 / source_width as f64).round();
    let cell_height = (height as u32 + height as u32 % 2).max(2);
    let final_width = thumbnail_width as u64 * columns as u64
        + padding as u64 * columns.saturating_sub(1) as u64
        + margin as u64 * 2;
    let final_height = cell_height as u64 * rows as u64
        + padding as u64 * rows.saturating_sub(1) as u64
        + margin as u64 * 2;
    if final_width > 16_384 || final_height > 16_384 {
        return Err(format!(
            "la previsualización {final_width}x{final_height} supera el límite 16384px; reduce filas, columnas o ancho"
        ));
    }
    Ok((final_width as u32, final_height as u32))
}

fn parse_integer(value: &str) -> Result<u64, String> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("componente de tiempo no válido: {value}"));
    }
    value
        .parse::<u64>()
        .map_err(|_| format!("componente de tiempo fuera de rango: {value}"))
}

fn parse_seconds(value: &str) -> Result<f64, String> {
    if value.starts_with(['-', '+']) {
        return Err(format!("los tiempos deben ser no negativos: {value}"));
    }
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
        || value.bytes().filter(|byte| *byte == b'.').count() > 1
        || !value.bytes().any(|byte| byte.is_ascii_digit())
    {
        return Err(format!("segundos no válidos: {value}"));
    }
    let seconds = value
        .parse::<f64>()
        .map_err(|_| format!("segundos no válidos: {value}"))?;
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(format!("segundos fuera de rango: {value}"));
    }
    Ok(seconds)
}

#[cfg(test)]
mod tests {
    use super::{
        GridDimensions, parse_position, parse_timestamp, sample_instants, sheet_dimensions,
        time_token,
    };

    #[test]
    fn parses_time_shapes_and_percentages() {
        assert_eq!(parse_timestamp("90").unwrap(), 90.0);
        assert_eq!(parse_timestamp("1:30").unwrap(), 90.0);
        assert_eq!(parse_timestamp("01:01:30.5").unwrap(), 3690.5);
        assert_eq!(parse_position(Some("10%"), 100.0).unwrap(), 10.0);
        assert_eq!(parse_position(None, 100.0).unwrap(), 10.0);
        assert!(parse_position(Some("120%"), 100.0).is_err());
        assert!(parse_position(Some("100"), 100.0).is_err());
        assert_eq!(time_token(90.0), "00-01-30");
    }

    #[test]
    fn samples_are_centered_and_dimensions_include_tile_spacing() {
        assert_eq!(sample_instants(4.0, 4).unwrap(), vec![0.5, 1.5, 2.5, 3.5]);
        assert_eq!(
            sheet_dimensions(
                320,
                180,
                0,
                GridDimensions {
                    columns: 2,
                    rows: 2,
                    thumbnail_width: 100,
                    padding: 10,
                    margin: 10,
                },
            )
            .unwrap(),
            (230, 142)
        );
        assert_eq!(
            sheet_dimensions(
                320,
                180,
                90,
                GridDimensions {
                    columns: 2,
                    rows: 2,
                    thumbnail_width: 100,
                    padding: 10,
                    margin: 10,
                },
            )
            .unwrap(),
            (230, 386)
        );
    }

    #[test]
    fn rejects_invalid_time_and_unreasonable_contact_sheet_size() {
        for value in ["-1", "1:60", "not time"] {
            assert!(parse_timestamp(value).is_err(), "accepted {value}");
        }
        assert!(
            sheet_dimensions(
                320,
                180,
                0,
                GridDimensions {
                    columns: 16,
                    rows: 16,
                    thumbnail_width: 4096,
                    padding: 32,
                    margin: 32,
                },
            )
            .is_err()
        );
    }
}
