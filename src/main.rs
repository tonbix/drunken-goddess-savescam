#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

mod gvas;
mod platform;
mod storage;
mod tui;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let config = match parse_args() {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("Error: {msg}");
            print_help();
            return ExitCode::FAILURE;
        }
    };

    match tui::run(config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Fatal error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args() -> Result<Option<tui::Config>, String> {
    let mut args = env::args().skip(1);
    let mut save_dir_override = None;
    let mut data_dir_override = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Ok(None);
            }
            "--save-dir" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--save-dir requires a directory path".to_owned())?;
                save_dir_override = Some(PathBuf::from(val));
            }
            "--data-dir" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--data-dir requires a directory path".to_owned())?;
                data_dir_override = Some(PathBuf::from(val));
            }
            other => {
                return Err(format!("Unknown argument: {other}"));
            }
        }
    }

    Ok(Some(tui::Config {
        save_dir_override,
        data_dir_override,
    }))
}

fn print_help() {
    println!("Drunken Goddess Reflux — External Save Manager");
    println!();
    println!("Usage: drunken-goddess-savescam [OPTIONS]");
    println!();
    println!("Options:");
    println!("  --save-dir <PATH>   Override the game's live save directory");
    println!("  --data-dir <PATH>   Override where saves/ and savescam.db are stored");
    println!("  -h, --help          Show this help message");
}
