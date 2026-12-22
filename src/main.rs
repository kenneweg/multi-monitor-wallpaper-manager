#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod win;
fn main() {
    #[cfg(windows)]
    if let Err(error) = win::run() {
        win::fatal(&error);
        std::process::exit(1);
    }
    #[cfg(not(windows))]
    eprintln!("Stillshift runs on Windows 11. Platform-independent tests run with cargo test.");
}
