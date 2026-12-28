#![cfg_attr(
    all(not(debug_assertions), feature = "desktop"),
    windows_subsystem = "windows"
)]
mod bank;
mod changes;
mod combined;
mod duplicates;
mod engine;
mod export;
mod forms;
mod intake;
#[cfg(feature = "lite")]
mod lite;
mod manual;
mod matching;
mod memory;
mod model;
mod monthly;
mod ocr;
mod pairing;
mod pdf;
mod project;
mod projects;
#[cfg(test)]
mod regression;
mod report;
mod scope;
mod storage;
mod tracking;
mod withdraw;
mod workspace;
pub use model::*;
use std::path::PathBuf;
#[cfg(feature = "desktop")]
mod desktop;
fn main() {
    let mut args = std::env::args_os().skip(1);
    match args.next().and_then(|v| v.into_string().ok()).as_deref() {
        Some("--worker") => engine::worker(
            cfg!(feature = "lite") && args.next().is_some_and(|arg| arg == "--progress"),
        ),
        #[cfg(not(feature = "desktop"))]
        Some("--restore-original") => {
            if let Err(message) = changes::restore_original(args.collect()) {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        #[cfg(not(feature = "desktop"))]
        Some("--audit") => {
            let dir = PathBuf::from(args.next().expect("project directory"));
            let m = args.next().unwrap().into_string().unwrap();
            engine::audit(&dir, &m).unwrap();
        }
        _ => {
            #[cfg(all(feature = "desktop", not(feature = "lite")))]
            desktop::run();
            #[cfg(all(feature = "desktop", feature = "lite"))]
            desktop::lite_app::run();
        }
    }
}
