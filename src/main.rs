#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod hooks;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod shell_port;
#[cfg(windows)]
mod jump_port;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    let replace_start = std::env::args_os().skip(1).any(|arg| arg == "--replace-start");
    ui::run(replace_start);
}

#[cfg(not(windows))]
fn main() { eprintln!("RustStart's native interface requires Windows 11."); }
