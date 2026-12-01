#![cfg_attr(not(test), windows_subsystem = "windows")]

use omnia_native::{run_desktop_app, show_startup_error};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = run_desktop_app(&args) {
        show_startup_error(&err.message);
        std::process::exit(1);
    }
}
