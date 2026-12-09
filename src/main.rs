//! Lecoo Control: a window, a ring watcher and diagnostics for Lecoo Control Center.
//!
//! The first argument picks the mode:
//!
//! | argument           | what the program does                                                     |
//! |--------------------|---------------------------------------------------------------------------|
//! | *(none)*           | opens the window                                                           |
//! | `--watcher`        | quiet ring breathing on AC, off on battery                              |
//! | `--sync-ring`      | applies the current power rule once (`--greeting` is a legacy alias)    |
//! | `--diagnose [file]`| reads the laptop's state and prints what the window would show             |
//! | `--shots <dir>`    | renders every page of the window into PNG files without opening a window  |
//! | `--smoke <file>`   | opens the window invisibly for a few seconds and writes down whether it worked |
//! | `--windowtest <file>` | opens the window far outside every screen — it is real but invisible and unclickable — and writes down whether it read the laptop by itself |

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod diagnose;
#[cfg(feature = "gui")]
mod gui;
mod journal;
mod logic;
mod power;
#[cfg(feature = "gui")]
mod shots;
mod snapshot;
mod state;
mod tasks;
mod watcher;
mod win;

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let mode = arguments
        .first()
        .map_or(String::new(), |argument| argument.to_lowercase());
    let value = arguments.get(1).map(String::as_str);
    let code = match mode.as_str() {
        "" => open_window(),
        "--watcher" => watcher::run(),
        "--sync-ring" | "--greeting" => match watcher::sync_ring() {
            Ok(_) => 0,
            Err(reason) => {
                eprintln!("{reason}");
                1
            }
        },
        "--diagnose" => match diagnose::run(value.map(Path::new)) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("diagnose: {error:#}");
                1
            }
        },
        "--shots" => match render_shots(value) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("shots: {error:#}");
                1
            }
        },
        #[cfg(feature = "gui")]
        "--smoke" => match value {
            Some(report) => gui::smoke(Path::new(report)),
            None => {
                eprintln!("укажите файл отчёта: --smoke <файл>");
                2
            }
        },
        #[cfg(not(feature = "gui"))]
        "--smoke" => {
            eprintln!("эта сборка собрана без окна");
            2
        }
        #[cfg(feature = "gui")]
        "--windowtest" => match value {
            Some(report) => gui::smoke_offscreen(Path::new(report)),
            None => {
                eprintln!("укажите файл отчёта: --windowtest <файл>");
                2
            }
        },
        #[cfg(not(feature = "gui"))]
        "--windowtest" => {
            eprintln!("эта сборка собрана без окна");
            2
        }
        other => {
            eprintln!("Неизвестный режим: {other}");
            2
        }
    };
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

#[cfg(feature = "gui")]
fn open_window() -> i32 {
    gui::run()
}

#[cfg(not(feature = "gui"))]
fn open_window() -> i32 {
    eprintln!("Эта сборка собрана без окна.");
    2
}

#[cfg(feature = "gui")]
fn render_shots(folder: Option<&str>) -> anyhow::Result<()> {
    let Some(folder) = folder else {
        anyhow::bail!("укажите папку для снимков: --shots <папка>");
    };
    shots::render_all(Path::new(folder))
}

#[cfg(not(feature = "gui"))]
fn render_shots(_folder: Option<&str>) -> anyhow::Result<()> {
    anyhow::bail!("эта сборка собрана без окна");
}
