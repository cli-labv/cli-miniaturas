# 🖼️ CLI Miniaturas

An autonomous Rust CLI for thumbnails, contact sheets, and batch processing with portable `ffmpeg`/`ffprobe`.

## 🚀 Quick start

```bash
./start.sh --mode local doctor
```

`start.sh` supports `local`, `docker`, and `auto`; without arguments in a terminal it presents a selector. The first build downloads static FFmpeg and Rust dependencies and validates SHA-256 before extraction. The packaged executable is `./dist/cli-miniaturas`.

## 🔒 Isolation

Caches and build artifacts stay under `.local/`; `dist/` includes the static Rust executable, `ffmpeg`, `ffprobe`, licenses, docs, and `SHA256SUMS`. Local builds require Linux x86_64, Rust 1.93.1, and the musl target; toolchains are not installed without consent. Docker pins its image and digest and runs without network access.

## 📚 Repository contents

The repository keeps source, tests, documentation, build configuration, and `Cargo.lock`. Cargo downloads dependencies when building; downloaded libraries and generated binaries are not committed. `.local/`, `target/`, `dist/`, and media in `input/` and `output/` are excluded by `.gitignore`.

## 🧰 Available commands

- `doctor`: checks the media executables; exits with `3` if one is missing.
- `thumb <video>`: extracts one frame by timestamp or percentage.
- `sheet <video>`: builds a grid of evenly spaced frames.
- `batch`: applies thumbnails or sheets to videos in `input/`.
- `clean`: clears `output/` and preserves `input/`.
- No subcommand: interactive menu with a TTY; exits with `2` without one.
- `--help` and `--version`: help and version.

## 🖼️ Examples

```bash
./dist/cli-miniaturas thumb "sample clip.mp4" --time 00:01:30 --format png
./dist/cli-miniaturas thumb "sample clip.mp4" --time 50% --format jpg
./dist/cli-miniaturas sheet "sample clip.mp4" --cols 3 --rows 2 --width 320 --format webp --yes
./dist/cli-miniaturas batch --mode thumb --time 10% --format png --yes
./dist/cli-miniaturas clean --yes
```

Instants accept `SS`, `MM:SS`, `HH:MM:SS`, or percentages from `0%` to `100%`; without `--time`, the default is `10%`. Sheets sample evenly spaced midpoints, preview output dimensions, and request confirmation (skip with `--yes`). Limits are 256 frames, 16 rows/columns, 4096 px per thumbnail, and 16384 px for the final image. `--output` accepts filenames only.

PNG/JPG/WebP files are written to temporary files in `output/`, verified with `ffprobe`, and published without overwriting; collisions get a suffix. Rotation is applied during decoding. HDR is tone-mapped when FFmpeg supports `zscale` and `tonemap`; otherwise a warning is shown. `--overlay` is warned and skipped because this build lacks `drawtext` and a font.

## 📦 Dependencies

| Crate | Purpose | Documentation |
|---|---|---|
| `anyhow` | Error context | [crates.io](https://crates.io/crates/anyhow) · [docs.rs](https://docs.rs/anyhow) |
| `clap` | Typed CLI | [crates.io](https://crates.io/crates/clap) · [docs.rs](https://docs.rs/clap) |
| `dialoguer` | Interactive menu | [crates.io](https://crates.io/crates/dialoguer) · [docs.rs](https://docs.rs/dialoguer) |
| `indicatif` | Setup spinner | [crates.io](https://crates.io/crates/indicatif) · [docs.rs](https://docs.rs/indicatif) |
| `serde_json` | `ffprobe` metadata | [crates.io](https://crates.io/crates/serde_json) · [docs.rs](https://docs.rs/serde_json) |
| `ctrlc` | FFmpeg cancellation and temp cleanup | [crates.io](https://crates.io/crates/ctrlc) · [docs.rs](https://docs.rs/ctrlc) |
| `tempfile` | Frame and output temporaries | [crates.io](https://crates.io/crates/tempfile) · [docs.rs](https://docs.rs/tempfile) |

`config/FFMPEG-BUILD-INFO.md` records the actual build: `tile`, `concat`, `zscale`, and `tonemap` filters are present, while `drawtext` and `ffplay` are not present in the provider archive. FFmpeg is GPLv3-or-later; the archive includes `GPLv3.txt`, not the corresponding source. Meet source and notice obligations before redistributing `dist/`, as described in the [FFmpeg legal guide](https://ffmpeg.org/legal.html).

## 🧹 Cleanup

`./clean.sh` removes `output/` contents; `--build`, `--cache`, `--docker`, and `--all` select other artifacts. `--dry-run` previews and `--yes` confirms without interaction. `input/` and original files are preserved.

Invalid arguments exit with `2`, missing FFmpeg/ffprobe with `3`, processing errors with `1`, and Ctrl+C with `130`. Tests generate media under `.local/test-runs/` and report a skip if bundled FFmpeg has not been prepared.

See `README.md` for Spanish.