use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use tempfile::tempdir_in;

fn tools() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".local/ffmpeg")
}

fn binary(root: &Path) -> PathBuf {
    let packaged = root.join("dist/cli-miniaturas");
    if std::env::var_os("MINIATURAS_TEST_PACKAGED").is_some() && packaged.is_file() {
        packaged
    } else {
        PathBuf::from(env!("CARGO_BIN_EXE_cli-miniaturas"))
    }
}

fn run(bin: &Path, workdir: &Path, tools: &Path, args: &[&str]) -> Output {
    Command::new(bin)
        .current_dir(workdir)
        .env("MINIATURAS_FFMPEG_DIR", tools)
        .args(args)
        .output()
        .expect("application should start")
}

fn probe(ffprobe: &Path, image: &Path) -> Value {
    let result = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ])
        .arg(image)
        .output()
        .expect("packaged ffprobe should start");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).expect("ffprobe output should parse")
}

fn files_in(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .expect("output directory should exist")
        .map(|entry| entry.expect("entry should be readable").path())
        .filter(|path| path.is_file())
        .collect()
}

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).expect("test executable should be written");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .expect("test executable should be executable");
}

#[test]
fn extracts_frames_builds_contact_sheet_and_preserves_input_on_clean() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let tools = tools();
    let ffmpeg = tools.join("ffmpeg");
    let ffprobe = tools.join("ffprobe");
    if !ffmpeg.is_file() || !ffprobe.is_file() {
        eprintln!("media integration skipped: run start.sh once to prepare packaged FFmpeg");
        return;
    }

    let test_root = root.join(".local/test-runs");
    fs::create_dir_all(&test_root).expect("test directory should be writable");
    let workspace = tempdir_in(&test_root).expect("workspace should be created");
    let input = workspace.path().join("input");
    let output = workspace.path().join("output");
    fs::create_dir_all(&input).expect("input directory should be created");
    fs::create_dir_all(&output).expect("output directory should be created");
    let video = input.join("sample clip.mp4");
    let generated = Command::new(&ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=24",
            "-t",
            "4",
            "-c:v",
            "libx264",
            "-g",
            "24",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&video)
        .output()
        .expect("packaged ffmpeg should start");
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );

    let bin = binary(&root);
    let thumb = run(
        &bin,
        workspace.path(),
        &tools,
        &[
            "thumb",
            "sample clip.mp4",
            "--time",
            "50%",
            "--format",
            "png",
        ],
    );
    assert!(
        thumb.status.success(),
        "{}",
        String::from_utf8_lossy(&thumb.stderr)
    );
    let thumb_file = files_in(&output).into_iter().next().unwrap();
    let thumb_meta = probe(&ffprobe, &thumb_file);
    assert_eq!(thumb_meta["streams"][0]["width"].as_u64(), Some(320));
    assert_eq!(thumb_meta["streams"][0]["height"].as_u64(), Some(180));
    assert!(fs::metadata(&thumb_file).unwrap().len() > 0);

    let repeated = run(
        &bin,
        workspace.path(),
        &tools,
        &[
            "thumb",
            "sample clip.mp4",
            "--time",
            "50%",
            "--format",
            "png",
        ],
    );
    assert!(
        repeated.status.success(),
        "{}",
        String::from_utf8_lossy(&repeated.stderr)
    );
    assert_eq!(files_in(&output).len(), 2);

    let sheet = run(
        &bin,
        workspace.path(),
        &tools,
        &[
            "sheet",
            "sample clip.mp4",
            "--cols",
            "2",
            "--rows",
            "2",
            "--width",
            "100",
            "--format",
            "png",
            "--yes",
        ],
    );
    assert!(
        sheet.status.success(),
        "{}",
        String::from_utf8_lossy(&sheet.stderr)
    );
    assert!(String::from_utf8_lossy(&sheet.stdout).contains("230x142"));
    let sheet_file = files_in(&output)
        .into_iter()
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .contains("sheet_2x2")
        })
        .unwrap();
    let sheet_meta = probe(&ffprobe, &sheet_file);
    assert_eq!(sheet_meta["streams"][0]["width"].as_u64(), Some(230));
    assert_eq!(sheet_meta["streams"][0]["height"].as_u64(), Some(142));

    let invalid_time = run(
        &bin,
        workspace.path(),
        &tools,
        &[
            "thumb",
            "sample clip.mp4",
            "--time",
            "120%",
            "--format",
            "jpg",
        ],
    );
    assert_eq!(invalid_time.status.code(), Some(2));
    assert_eq!(files_in(&output).len(), 3);

    let batch = run(
        &bin,
        workspace.path(),
        &tools,
        &[
            "batch", "--mode", "thumb", "--time", "10%", "--format", "jpg", "--yes",
        ],
    );
    assert!(
        batch.status.success(),
        "{}",
        String::from_utf8_lossy(&batch.stderr)
    );
    assert_eq!(files_in(&output).len(), 4);

    let webp = run(
        &bin,
        workspace.path(),
        &tools,
        &[
            "thumb",
            "sample clip.mp4",
            "--time",
            "25%",
            "--format",
            "webp",
        ],
    );
    assert!(
        webp.status.success(),
        "{}",
        String::from_utf8_lossy(&webp.stderr)
    );
    let webp_file = files_in(&output)
        .into_iter()
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "webp")
        })
        .unwrap();
    assert!(fs::metadata(&webp_file).unwrap().len() > 0);
    let webp_meta = probe(&ffprobe, &webp_file);
    assert_eq!(webp_meta["streams"][0]["width"].as_u64(), Some(320));

    fs::write(input.join("corrupt.mp4"), b"not a video")
        .expect("corrupt fixture should be written");
    let corrupt = run(
        &bin,
        workspace.path(),
        &tools,
        &["thumb", "corrupt.mp4", "--time", "10%", "--format", "png"],
    );
    assert_eq!(corrupt.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&corrupt.stderr).contains("ffprobe no pudo leer"));
    assert_eq!(files_in(&output).len(), 5);

    let cleaned = run(&bin, workspace.path(), &tools, &["clean", "--yes"]);
    assert!(
        cleaned.status.success(),
        "{}",
        String::from_utf8_lossy(&cleaned.stderr)
    );
    assert!(files_in(&output).is_empty());
    assert!(video.is_file());
}

fn interrupt_thumb(bin: &Path, workdir: &Path, tools: &Path, marker: &Path) -> Output {
    let child = Command::new(bin)
        .current_dir(workdir)
        .env("MINIATURAS_FFMPEG_DIR", tools)
        .env("THUMB_MARKER", marker)
        .args(["thumb", "cancel.mp4", "--time", "1", "--format", "png"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("application should start");
    for _ in 0..200 {
        if marker.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if !marker.exists() {
        let pid = child.id().to_string();
        let _ = Command::new("bash")
            .args(["-c", "kill -KILL \"$1\"", "signal-test", &pid])
            .status();
        panic!("FFmpeg process should have started");
    }
    let pid = child.id().to_string();
    let signal = Command::new("bash")
        .args(["-c", "kill -INT \"$1\"", "signal-test", &pid])
        .status()
        .expect("signal command should start");
    assert!(signal.success());
    child.wait_with_output().expect("application should exit")
}

#[test]
fn ctrl_c_removes_an_unpublished_thumbnail() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let test_root = root.join(".local/test-runs");
    fs::create_dir_all(&test_root).expect("test directory should be writable");
    let workspace = tempdir_in(&test_root).expect("workspace should be created");
    let input = workspace.path().join("input");
    let output = workspace.path().join("output");
    let tools = workspace.path().join("tools");
    fs::create_dir_all(&input).expect("input directory should be created");
    fs::create_dir_all(&output).expect("output directory should be created");
    fs::create_dir_all(&tools).expect("tool directory should be created");
    fs::write(input.join("cancel.mp4"), b"test input").expect("placeholder should be created");
    write_executable(
        &tools.join("ffprobe"),
        "#!/bin/sh\nprintf '%s\\n' '{\"format\":{\"duration\":\"5\"},\"streams\":[{\"codec_type\":\"video\",\"codec_name\":\"h264\",\"width\":320,\"height\":180}]}'\n",
    );
    write_executable(
        &tools.join("ffmpeg"),
        "#!/bin/sh\nprintf started > \"$THUMB_MARKER\"\nexec sleep 30\n",
    );
    let marker = workspace.path().join("ffmpeg-started");
    let result = interrupt_thumb(
        Path::new(env!("CARGO_BIN_EXE_cli-miniaturas")),
        workspace.path(),
        &tools,
        &marker,
    );
    assert_eq!(result.status.code(), Some(130));
    assert!(files_in(&output).is_empty());
}

#[test]
fn batch_reports_failures_and_keeps_completed_thumbnails() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let test_root = root.join(".local/test-runs");
    fs::create_dir_all(&test_root).expect("test directory should be writable");
    let workspace = tempdir_in(&test_root).expect("workspace should be created");
    let input = workspace.path().join("input");
    let output = workspace.path().join("output");
    let tools = workspace.path().join("tools");
    fs::create_dir_all(&input).expect("input directory should be created");
    fs::create_dir_all(&output).expect("output directory should be created");
    fs::create_dir_all(&tools).expect("tool directory should be created");
    for name in ["a.mp4", "b.mp4"] {
        fs::write(input.join(name), b"test input").expect("placeholder should be created");
    }
    write_executable(
        &tools.join("ffprobe"),
        "#!/bin/sh\nprintf '%s\\n' '{\"format\":{\"duration\":\"5\"},\"streams\":[{\"codec_type\":\"video\",\"codec_name\":\"h264\",\"width\":320,\"height\":180}]}'\n",
    );
    write_executable(
        &tools.join("ffmpeg"),
        "#!/bin/sh\ncount=0\nif [ -f \"$THUMB_COUNT\" ]; then read -r count < \"$THUMB_COUNT\"; fi\ncount=$((count + 1))\nprintf '%s' \"$count\" > \"$THUMB_COUNT\"\nfor output do :; done\nif [ \"$count\" -eq 1 ]; then printf image > \"$output\"; exit 0; fi\nprintf 'simulated failure\\n' >&2\nexit 1\n",
    );
    let result = Command::new(env!("CARGO_BIN_EXE_cli-miniaturas"))
        .current_dir(workspace.path())
        .env("MINIATURAS_FFMPEG_DIR", &tools)
        .env("THUMB_COUNT", workspace.path().join("ffmpeg-count"))
        .args([
            "batch", "--mode", "thumb", "--time", "10%", "--format", "png", "--yes",
        ])
        .output()
        .expect("application should start");
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 correcto(s), 1 fallo(s)"));
    assert_eq!(files_in(&output).len(), 1);
    assert!(!fs::read_dir(&output).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".miniaturas-part-")
    }));
}
