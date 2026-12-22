#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::process::ExitCode;

use cmp_unlock::cli::{execute_cli, format_cli_error, parse_cli, CliAction, RealCliBackend};
use cmp_unlock::i18n::detect_lang;
use cmp_unlock::platform::PathConfig;
use tracing_subscriber::EnvFilter;

#[cfg(windows)]
fn is_std_handle_unredirected(std_id: windows::Win32::System::Console::STD_HANDLE) -> bool {
    use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_UNKNOWN};
    use windows::Win32::System::Console::GetStdHandle;

    match unsafe { GetStdHandle(std_id) } {
        Ok(handle) if !handle.is_invalid() && !handle.0.is_null() => unsafe {
            GetFileType(handle) == FILE_TYPE_UNKNOWN
        },
        _ => true,
    }
}

/// Attaches to the parent terminal only when neither stdout nor stderr is redirected,
/// keeping piped/CI output intact and avoiding any console flash on GUI double-click.
#[cfg(windows)]
fn attach_parent_console_if_needed() {
    use windows::Win32::System::Console::{
        AttachConsole, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };

    if is_std_handle_unredirected(STD_OUTPUT_HANDLE) && is_std_handle_unredirected(STD_ERROR_HANDLE)
    {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console_if_needed() {}

fn init_tracing(silent: bool) {
    let filter = if silent {
        EnvFilter::new("error")
    } else {
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

fn write_stream(mut stream: impl Write, text: &str) {
    if text.is_empty() {
        return;
    }
    let _ = stream.write_all(text.as_bytes());
    let _ = stream.flush();
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let wants_json = raw_args
        .iter()
        .any(|a| a.eq_ignore_ascii_case("--json") || a.eq_ignore_ascii_case("-json-status"));

    let action = match parse_cli(&raw_args) {
        Ok(action) => action,
        Err(err) => {
            attach_parent_console_if_needed();
            if err.use_stderr() {
                write_stream(std::io::stderr(), &err.to_string());
                return ExitCode::from(err.exit_code().clamp(1, 255) as u8);
            }
            write_stream(std::io::stdout(), &err.to_string());
            return ExitCode::SUCCESS;
        }
    };

    match action {
        CliAction::Gui { lang } => {
            let paths = PathConfig::from_env();
            let resolved_lang = detect_lang(
                lang.as_deref(),
                Some(&paths.cmp_data_dir().join("lang.txt")),
            );
            init_tracing(false);
            match cmp_unlock::ui::run_gui(resolved_lang, paths) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    attach_parent_console_if_needed();
                    write_stream(std::io::stderr(), &format!("{err}\n"));
                    ExitCode::FAILURE
                }
            }
        }
        CliAction::Command(cli) => {
            attach_parent_console_if_needed();
            init_tracing(cli.silent);
            let mut backend = RealCliBackend::new(PathConfig::from_env());
            let out = match execute_cli(&cli, &mut backend) {
                Ok(out) => out,
                Err(err) => format_cli_error(cli.json || wants_json, &err),
            };
            write_stream(std::io::stdout(), &out.stdout);
            write_stream(std::io::stderr(), &out.stderr);
            ExitCode::from(out.exit_code.clamp(0, 255) as u8)
        }
    }
}
