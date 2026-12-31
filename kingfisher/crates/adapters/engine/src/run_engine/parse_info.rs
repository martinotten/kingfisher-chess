//! Parses UCI `info` lines into typed scores and principal variations.

use std::iter::Peekable;
use std::str::FromStr;
use std::time::Duration;

use kingfisher_app::run_engine::{MultiPv, ScoreBound, SearchLine};
use kingfisher_domain::position_score::{Score, Wdl};
use shakmaty::{Chess, Color, Move, Position};

use super::parse_bestmove::parse_move_token;

struct Info {
    multipv: MultiPv,
    depth: u32,
    seldepth: u32,
    nodes: u64,
    nps: u64,
    hashfull: u32,
    tbhits: u64,
    time: Duration,
    score: Score,
    bound: ScoreBound,
    wdl: Option<Wdl>,
    pv: Vec<Move>,
    has_pv: bool,
    has_score: bool,
}

impl Default for Info {
    fn default() -> Self {
        Self {
            multipv: MultiPv::default(),
            depth: 0,
            seldepth: 0,
            nodes: 0,
            nps: 0,
            hashfull: 0,
            tbhits: 0,
            time: Duration::ZERO,
            score: Score::Centipawns(0),
            bound: ScoreBound::Exact,
            wdl: None,
            pv: Vec::new(),
            has_pv: false,
            has_score: false,
        }
    }
}

struct Scored {
    score: Score,
    bound: ScoreBound,
    wdl: Option<Wdl>,
}

/// Parses the part of an `info` line after the `info` keyword.
pub(super) fn parse_info_line(rest: &str, position: &Chess) -> Option<SearchLine> {
    let mut info = Info::default();
    let mut tokens = rest.split_ascii_whitespace().peekable();
    while let Some(token) = tokens.next() {
        if token == "string" {
            return None;
        }
        if token == "pv" {
            info.pv = parse_pv(&mut tokens, position);
            info.has_pv = true;
            break;
        }
        parse_field(token, &mut tokens, &mut info);
    }
    (info.has_pv && info.has_score).then(|| info.build(position))
}

fn parse_field<'a>(
    token: &str,
    tokens: &mut Peekable<impl Iterator<Item = &'a str>>,
    info: &mut Info,
) {
    match token {
        "depth" => update(&mut info.depth, tokens),
        "seldepth" => update(&mut info.seldepth, tokens),
        "nodes" => update(&mut info.nodes, tokens),
        "nps" => update(&mut info.nps, tokens),
        "hashfull" => update(&mut info.hashfull, tokens),
        "tbhits" => update(&mut info.tbhits, tokens),
        "multipv" => {
            if let Some(lines) = parse_next::<u16>(tokens)
                && let Some(multipv) = MultiPv::new(lines)
            {
                info.multipv = multipv;
            }
        }
        "time" => {
            if let Some(millis) = parse_next::<u64>(tokens) {
                info.time = Duration::from_millis(millis);
            }
        }
        "score" => {
            if let Some(scored) = parse_score(tokens) {
                info.score = scored.score;
                info.bound = scored.bound;
                info.wdl = scored.wdl;
                info.has_score = true;
            }
        }
        _ => {}
    }
}

fn update<'a, T: FromStr + Copy>(
    slot: &mut T,
    tokens: &mut Peekable<impl Iterator<Item = &'a str>>,
) {
    if let Some(value) = parse_next(tokens) {
        *slot = value;
    }
}

fn parse_next<'a, T: FromStr>(tokens: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<T> {
    tokens.next()?.parse().ok()
}

fn parse_score<'a>(tokens: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<Scored> {
    let kind = tokens.next()?;
    let value = parse_next::<i32>(tokens)?;
    let score = match kind {
        "cp" => Score::Centipawns(value),
        "mate" => Score::Mate(value),
        _ => return None,
    };
    let mut bound = ScoreBound::Exact;
    let mut wdl = None;
    while let Some(next) = tokens.peek().copied() {
        match next {
            "lowerbound" => {
                tokens.next();
                bound = ScoreBound::Lower;
            }
            "upperbound" => {
                tokens.next();
                bound = ScoreBound::Upper;
            }
            "wdl" => {
                tokens.next();
                if let Some(parsed) = parse_wdl(tokens) {
                    wdl = Some(parsed);
                }
            }
            _ => break,
        }
    }
    Some(Scored { score, bound, wdl })
}

fn parse_wdl<'a>(tokens: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<Wdl> {
    let win = take_number::<u16>(tokens)?;
    let draw = take_number::<u16>(tokens)?;
    let loss = take_number::<u16>(tokens)?;
    Some(Wdl {
        win: win.min(1000),
        draw: draw.min(1000),
        loss: loss.min(1000),
    })
}

fn take_number<'a, T: FromStr>(tokens: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<T> {
    let parsed = tokens.peek().copied()?.parse().ok()?;
    tokens.next();
    Some(parsed)
}

fn parse_pv<'a>(
    tokens: &mut Peekable<impl Iterator<Item = &'a str>>,
    position: &Chess,
) -> Vec<Move> {
    let mut walk = position.clone();
    let mut pv = Vec::new();
    for token in tokens.by_ref() {
        let Some(mv) = parse_move_token(Some(token), &walk) else {
            break;
        };
        pv.push(mv);
        walk.play_unchecked(mv);
    }
    pv
}

impl Info {
    fn build(self, position: &Chess) -> SearchLine {
        let black = position.turn() == Color::Black;
        let score = if black {
            invert_score(self.score)
        } else {
            self.score
        };
        let wdl = if black {
            self.wdl.map(invert_wdl)
        } else {
            self.wdl
        };
        SearchLine {
            multipv: self.multipv,
            depth: self.depth,
            seldepth: self.seldepth,
            nodes: self.nodes,
            nps: self.nps,
            hashfull: self.hashfull,
            tbhits: self.tbhits,
            time: self.time,
            score,
            bound: self.bound,
            wdl,
            pv: self.pv,
        }
    }
}

fn invert_score(score: Score) -> Score {
    match score {
        Score::Centipawns(value) => Score::Centipawns(value.saturating_neg()),
        Score::Mate(value) => Score::Mate(value.saturating_neg()),
    }
}

fn invert_wdl(wdl: Wdl) -> Wdl {
    Wdl {
        win: wdl.loss,
        draw: wdl.draw,
        loss: wdl.win,
    }
}
