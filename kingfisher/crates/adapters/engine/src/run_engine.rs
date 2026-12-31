//! The UCI engine adapter: processes, options, searches and process trees.

mod apply_options;
mod close_session;
mod encode_command;
mod launch_engine;
mod parse_bestmove;
mod parse_description;
mod parse_info;
mod parse_option;
mod publish_lines;
mod read_output;
mod run_search;
mod run_session;
mod spawn_engine;
mod start_session;
mod wait_ready;

#[cfg(test)]
mod tests;

pub use launch_engine::{EngineTimeouts, UciEngineLauncher};
