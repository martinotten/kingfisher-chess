//! Parses one UCI `option` declaration.

use kingfisher_app::run_engine::EngineOption;

use super::encode_command::is_safe_text;
use super::parse_bestmove::split_word;

/// Parses the part of an `option` line after the `option` keyword.
pub(super) fn parse_option_line(rest: &str) -> Option<EngineOption> {
    let after_name = rest.strip_prefix("name ")?;
    let (name, declaration) = after_name.split_once(" type ")?;
    let name = name.trim();
    if name.is_empty() || !is_safe_text(name) {
        return None;
    }
    parse_declaration(name, declaration)
}

fn parse_declaration(name: &str, declaration: &str) -> Option<EngineOption> {
    let (kind, tail) = split_word(declaration);
    match kind {
        "check" => Some(EngineOption::Check {
            name: name.to_string(),
            default: parse_check_default(tail),
        }),
        "spin" => Some(EngineOption::Spin {
            name: name.to_string(),
            default: parse_int(keyword_token(tail, "default")).unwrap_or(0),
            min: parse_int(keyword_token(tail, "min")).unwrap_or(i64::MIN),
            max: parse_int(keyword_token(tail, "max")).unwrap_or(i64::MAX),
        }),
        "combo" => Some(parse_combo(name, tail)),
        "button" => Some(EngineOption::Button {
            name: name.to_string(),
        }),
        "string" => Some(EngineOption::String {
            name: name.to_string(),
            default: parse_string_default(tail),
        }),
        _ => None,
    }
}

fn keyword_token<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
    let mut tokens = text.split_ascii_whitespace();
    while let Some(token) = tokens.next() {
        if token == keyword {
            return tokens.next();
        }
    }
    None
}

fn parse_int(token: Option<&str>) -> Option<i64> {
    token?.parse().ok()
}

fn parse_check_default(tail: &str) -> bool {
    keyword_token(tail, "default").is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn parse_combo(name: &str, tail: &str) -> EngineOption {
    let mut parts = tail.split(" var ");
    let first = parts.next().unwrap_or("").trim();
    let default = match first.strip_prefix("default") {
        Some(value) => value.trim().to_string(),
        None => first.to_string(),
    };
    let choices = parts
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect();
    EngineOption::Combo {
        name: name.to_string(),
        default,
        choices,
    }
}

fn parse_string_default(tail: &str) -> String {
    match tail.strip_prefix("default") {
        Some(value) => value.strip_prefix(' ').unwrap_or(value).to_string(),
        None => String::new(),
    }
}
