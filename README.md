# 🖼️ CLI Miniaturas

CLI autónoma en Rust para extraer miniaturas, crear contact sheets y procesar videos en lote con `ffmpeg`/`ffprobe` portátiles.

## 🚀 Inicio

```bash
./start.sh --mode local doctor
```

`start.sh` acepta los modos `local`, `docker` y `auto`; sin argumentos en una terminal presenta un selector. La primera compilación descarga FFmpeg estático y dependencias Rust, y valida el SHA-256 antes de extraerlo. El ejecutable empaquetado queda en `./dist/cli-miniaturas`.

## 🔒 Aislamiento

Las cachés y artefactos se guardan bajo `.local/`; `dist/` incluye el binario Rust estático, `ffmpeg`, `ffprobe`, sus licencias, documentación y `SHA256SUMS`. Local requiere Linux x86_64, Rust 1.93.1 y el target musl; no instala toolchains sin confirmación. Docker fija imagen y digest y ejecuta sin red.

## 📚 Repositorio

Se versionan los fuentes, pruebas, documentación, configuración y `Cargo.lock`. Cargo descarga las dependencias al compilar; no se incluyen bibliotecas descargadas ni binarios generados. `.local/`, `target/`, `dist/` y los medios de `input/` y `output/` están excluidos por `.gitignore`.

## 🧰 Comandos disponibles

- `doctor`: comprueba los ejecutables multimedia; código `3` si falta alguno.
- `thumb <video>`: extrae un frame por instante o porcentaje.
- `sheet <video>`: crea una cuadrícula de frames separados uniformemente.
- `batch`: aplica miniatura o mosaico a los videos de `input/`.
- `clean`: limpia `output/` y conserva `input/`.
- Sin subcomando: menú interactivo con TTY; código `2` si no hay terminal.
- `--help` y `--version`: ayuda y versión.

## 🖼️ Ejemplos

```bash
./dist/cli-miniaturas thumb "clip de prueba.mp4" --time 00:01:30 --format png
./dist/cli-miniaturas thumb "clip de prueba.mp4" --time 50% --format jpg
./dist/cli-miniaturas sheet "clip de prueba.mp4" --cols 3 --rows 2 --width 320 --format webp --yes
./dist/cli-miniaturas batch --mode thumb --time 10% --format png --yes
./dist/cli-miniaturas clean --yes
```

Los instantes aceptan `SS`, `MM:SS`, `HH:MM:SS` o porcentajes de `0%` a `100%`; sin `--time`, se usa el `10%`. Los mosaicos usan puntos medios uniformes, muestran una previsualización de dimensiones y piden confirmación (omite con `--yes`). Los límites son 256 frames, 16 filas/columnas, 4096 px por miniatura y 16384 px por imagen final. `--output` solo acepta nombres de archivo.

Las salidas PNG/JPG/WebP se escriben como temporales en `output/`, se verifican con `ffprobe` y se publican sin sobrescribir; colisiones reciben sufijo. La rotación se aplica durante la decodificación. HDR usa tone mapping cuando FFmpeg ofrece `zscale` y `tonemap`; de lo contrario avisa. `--overlay` avisa y se omite porque el build no incluye `drawtext` ni una fuente.

## 📦 Dependencias

| Crate | Uso | Documentación |
|---|---|---|
| `anyhow` | Contexto de errores | [crates.io](https://crates.io/crates/anyhow) · [docs.rs](https://docs.rs/anyhow) |
| `clap` | CLI tipada | [crates.io](https://crates.io/crates/clap) · [docs.rs](https://docs.rs/clap) |
| `dialoguer` | Menú interactivo | [crates.io](https://crates.io/crates/dialoguer) · [docs.rs](https://docs.rs/dialoguer) |
| `indicatif` | Spinner de preparación | [crates.io](https://crates.io/crates/indicatif) · [docs.rs](https://docs.rs/indicatif) |
| `serde_json` | Metadatos de `ffprobe` | [crates.io](https://crates.io/crates/serde_json) · [docs.rs](https://docs.rs/serde_json) |
| `ctrlc` | Cancelación de FFmpeg y limpieza temporal | [crates.io](https://crates.io/crates/ctrlc) · [docs.rs](https://docs.rs/ctrlc) |
| `tempfile` | Temporales de frames y salidas | [crates.io](https://crates.io/crates/tempfile) · [docs.rs](https://docs.rs/tempfile) |

`config/FFMPEG-BUILD-INFO.md` registra el build real: filtros `tile`, `concat`, `zscale` y `tonemap`; también confirma que `drawtext` y `ffplay` no están presentes en el archivo del proveedor. FFmpeg usa GPLv3-or-later y el archivo trae `GPLv3.txt`, no el código fuente correspondiente. Antes de redistribuir `dist/`, cumple las obligaciones de fuentes y avisos de la [guía legal de FFmpeg](https://ffmpeg.org/legal.html).

## 🧹 Limpieza

`./clean.sh` elimina el contenido de `output/`; `--build`, `--cache`, `--docker` y `--all` permiten seleccionar artefactos. `--dry-run` previsualiza y `--yes` confirma sin interacción. `input/` y los originales se preservan.

Los errores de argumentos devuelven `2`, la ausencia de FFmpeg/ffprobe `3`, los errores de procesamiento `1` y Ctrl+C `130`. Las pruebas crean sus medios bajo `.local/test-runs/` y avisan si no se ha preparado FFmpeg.

Consulta `README.en.md` para inglés.