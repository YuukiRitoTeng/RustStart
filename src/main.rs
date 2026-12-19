#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() { ui::run(); }

#[cfg(not(windows))]
fn main() { eprintln!("RustStart's native interface requires Windows 11."); }
