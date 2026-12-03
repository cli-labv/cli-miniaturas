use std::process::{Command, Stdio};

#[test]
fn help_documents_the_doctor_command() {
    let output = Command::new(env!("CARGO_BIN_EXE_cli-miniaturas"))
        .arg("--help")
        .output()
        .expect("application should start");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("doctor"));
}

#[test]
fn missing_interactive_arguments_return_usage_code() {
    let output = Command::new(env!("CARGO_BIN_EXE_cli-miniaturas"))
        .stdin(Stdio::null())
        .output()
        .expect("application should start");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("terminal interactiva"));
}

#[test]
fn missing_media_tools_return_tool_error_code() {
    let output = Command::new(env!("CARGO_BIN_EXE_cli-miniaturas"))
        .env("MINIATURAS_FFMPEG_DIR", "/nonexistent/cli-miniaturas-tools")
        .arg("doctor")
        .output()
        .expect("application should start");
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("ffmpeg"));
}
