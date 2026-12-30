//! A small scripted UCI engine used by the adapter tests.

use std::collections::HashMap;
use std::env;
use std::io::{self, BufRead, Write};
use std::process::{self, Command, Stdio};
use std::time::Duration;

struct Directive {
    trigger: String,
    occurrence: Option<u32>,
    actions: Vec<String>,
}

#[derive(Default)]
struct EngineState {
    child_pid: Option<u32>,
    counts: HashMap<String, u32>,
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|arg| arg == "--sleep") {
        sleep_forever();
    }
    let script = args.get(1).map_or("", String::as_str);
    let directives = parse_script(script);
    let mut state = EngineState::default();
    run_trigger(&directives, &mut state, "@startup");
    run_commands(&directives, &mut state);
}

fn sleep_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn parse_script(script: &str) -> Vec<Directive> {
    script.lines().filter_map(parse_directive).collect()
}

fn parse_directive(line: &str) -> Option<Directive> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (when, actions) = trimmed.split_once("=>")?;
    let (trigger, occurrence) = parse_trigger(when.trim());
    let actions = actions
        .split('|')
        .map(str::trim)
        .filter(|action| !action.is_empty())
        .map(str::to_string)
        .collect();
    Some(Directive {
        trigger,
        occurrence,
        actions,
    })
}

fn parse_trigger(text: &str) -> (String, Option<u32>) {
    match text.split_once('#') {
        Some((base, count)) => (base.trim().to_string(), count.trim().parse::<u32>().ok()),
        None => (text.trim().to_string(), None),
    }
}

fn run_trigger(directives: &[Directive], state: &mut EngineState, name: &str) {
    for directive in directives {
        if directive.trigger == name && directive.occurrence.is_none_or(|wanted| wanted == 1) {
            run_actions(&directive.actions, state);
        }
    }
}

fn run_commands(directives: &[Directive], state: &mut EngineState) {
    let has_quit = directives
        .iter()
        .any(|directive| directive.trigger == "quit");
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            run_trigger(directives, state, "@closed");
            break;
        };
        let command = line.trim_end_matches('\r').trim().to_string();
        if !go_waits_for_stop(&command) {
            let matched = matching_triggers(&command, directives);
            for trigger in &matched {
                let count = state.counts.entry(trigger.clone()).or_insert(0);
                *count = count.saturating_add(1);
            }
            run_matching(&command, directives, state);
        }
        if command == "quit" && !has_quit {
            break;
        }
    }
}

fn go_waits_for_stop(command: &str) -> bool {
    let mut tokens = command.split_whitespace();
    if tokens.next() != Some("go") {
        return false;
    }
    let mut has_finite_limit = false;
    for token in tokens {
        if token == "searchmoves" {
            return !has_finite_limit;
        }
        if matches!(
            token,
            "depth"
                | "nodes"
                | "mate"
                | "movetime"
                | "wtime"
                | "btime"
                | "winc"
                | "binc"
                | "movestogo"
        ) {
            has_finite_limit = true;
        }
    }
    false
}

fn matching_triggers(command: &str, directives: &[Directive]) -> Vec<String> {
    let mut matched = Vec::new();
    for directive in directives {
        if directive.trigger == "@startup"
            || !matches_command(command, &directive.trigger)
            || matched.contains(&directive.trigger)
        {
            continue;
        }
        matched.push(directive.trigger.clone());
    }
    matched
}

fn run_matching(command: &str, directives: &[Directive], state: &mut EngineState) {
    for directive in directives {
        if directive.trigger == "@startup" || !matches_command(command, &directive.trigger) {
            continue;
        }
        let count = state.counts.get(&directive.trigger).copied().unwrap_or(0);
        if directive.occurrence.is_none_or(|wanted| wanted == count) {
            run_actions(&directive.actions, state);
        }
    }
}

fn matches_command(command: &str, trigger: &str) -> bool {
    if command == trigger {
        return true;
    }
    command
        .strip_prefix(trigger)
        .and_then(|rest| rest.chars().next())
        .is_some_and(char::is_whitespace)
}

fn run_actions(actions: &[String], state: &mut EngineState) {
    for action in actions {
        run_action(action, state);
    }
}

fn run_action(action: &str, state: &mut EngineState) {
    if action == "spawn_child" {
        spawn_child(state);
        return;
    }
    if action == "sleep" {
        sleep_forever();
    }
    let Some((kind, rest)) = action.split_once(':') else {
        return;
    };
    match kind {
        "send" => {
            write_line(&expand(&decode_escapes(rest), state));
        }
        "raw" => {
            write_raw(&expand(&decode_escapes(rest), state));
        }
        "stderr" => {
            write_stderr(&expand(&decode_escapes(rest), state));
        }
        "repeat" => repeat_action(rest, state),
        "forever" => forever_action(rest, state),
        "pause" => pause_action(rest),
        "exit" => exit_action(rest),
        _ => {}
    }
}

fn repeat_action(rest: &str, state: &mut EngineState) {
    let Some((count, text)) = rest.split_once(':') else {
        return;
    };
    let count = count.parse::<u32>().unwrap_or(1);
    let text = expand(&decode_escapes(text), state);
    for _ in 0..count {
        if !write_raw(&text) {
            break;
        }
    }
}

fn forever_action(rest: &str, state: &mut EngineState) {
    let text = expand(&decode_escapes(rest), state);
    loop {
        if !write_raw(&text) {
            break;
        }
    }
}

fn pause_action(rest: &str) {
    let millis = rest.trim().parse::<u64>().unwrap_or(0);
    std::thread::sleep(Duration::from_millis(millis));
}

fn exit_action(rest: &str) -> ! {
    let code = rest.trim().parse::<i32>().unwrap_or(0);
    process::exit(code);
}

fn spawn_child(state: &mut EngineState) {
    if state.child_pid.is_some() {
        return;
    }
    let Ok(executable) = env::current_exe() else {
        return;
    };
    let child = Command::new(executable)
        .arg("--sleep")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(child) = child {
        state.child_pid = Some(child.id());
    }
}

fn expand(text: &str, state: &EngineState) -> String {
    let with_engine = text.replace("{pid}", &process::id().to_string());
    match state.child_pid {
        Some(pid) => with_engine.replace("{child}", &pid.to_string()),
        None => with_engine,
    }
}

fn decode_escapes(text: &str) -> String {
    let mut decoded = String::new();
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            decoded.push(character);
            continue;
        }
        match chars.next() {
            Some('n') => decoded.push('\n'),
            Some('r') => decoded.push('\r'),
            Some('t') => decoded.push('\t'),
            Some('\\') => decoded.push('\\'),
            Some(other) => {
                decoded.push('\\');
                decoded.push(other);
            }
            None => decoded.push('\\'),
        }
    }
    decoded
}

fn write_raw(text: &str) -> bool {
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
        .is_ok()
}

fn write_line(text: &str) -> bool {
    let mut line = text.to_string();
    line.push('\n');
    write_raw(&line)
}

fn write_stderr(text: &str) -> bool {
    let mut stderr = io::stderr().lock();
    let mut line = text.to_string();
    line.push('\n');
    stderr
        .write_all(line.as_bytes())
        .and_then(|()| stderr.flush())
        .is_ok()
}
