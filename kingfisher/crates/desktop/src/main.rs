//! Desktop entry point.

// A program with windows must not open a console. Debug builds keep it for their messages.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    kingfisher_desktop::run_window::run_app();
}
