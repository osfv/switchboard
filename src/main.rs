#![windows_subsystem = "windows"]
mod desktop;
mod ui;

fn main() {
    if let Some(code) = switchboard::runtime::run_helper() {
        std::process::exit(code);
    }
    if let Err(error) = desktop::run() {
        desktop::fatal(&error);
        std::process::exit(1);
    }
}
