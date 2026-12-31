//! Journeys through the whole program: real window code, files, jobs and engine processes.
//!
//! Each journey starts the program on its own profile, acts through keys and clicks, and checks
//! what a person would find afterwards: the window and the files. A flow counts as built in only
//! when a journey uses it.

#![allow(
    clippy::disallowed_methods,
    clippy::expect_used,
    clippy::panic,
    reason = "journeys seed and read real files and stop at the first broken step"
)]

mod change_settings;
mod connect_account;
mod drive_program;
mod explore_online;
mod files_and_engines;
mod find_games;
mod go_through_file;
mod paste_game;
mod play_games;
mod play_uci_engine;
mod practice_openings;

mod keep_changes_from_outside;
mod keep_work_when_saving_fails;
mod resume_after_restart;
mod review_games;
mod set_up_position;
mod solve_puzzles;
