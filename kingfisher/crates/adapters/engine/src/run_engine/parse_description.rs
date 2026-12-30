//! Collects `id` and `option` lines into an engine description.

use kingfisher_app::run_engine::EngineDescription;

use super::parse_bestmove::split_word;
use super::parse_option::parse_option_line;

/// Applies one handshake line to the description when it is `id` or `option`.
pub(super) fn apply_description_line(line: &str, description: &mut EngineDescription) {
    let (word, rest) = split_word(line);
    match word {
        "id" => apply_id(rest, description),
        "option" => {
            if let Some(option) = parse_option_line(rest) {
                description.options.push(option);
            }
        }
        _ => {}
    }
}

fn apply_id(rest: &str, description: &mut EngineDescription) {
    let (field, value) = split_word(rest);
    let value = value.trim();
    match field {
        "name" => description.name = value.to_string(),
        "author" => description.author = value.to_string(),
        _ => {}
    }
}
