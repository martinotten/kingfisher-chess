//! Resolving colours and holding the validated setup used by the game core.

use kingfisher_domain::game_tree::StartPosition;
use shakmaty::Move;

use super::choose_random::RandomSource;
use super::describe_setup::{BookSetup, ColourChoice, GameSetup, SideSetup, StartChoice};

/// The position and moves a game starts with, before the clocks run.
#[derive(Debug)]
pub(super) struct StartContent {
    pub(super) start: StartPosition,
    pub(super) moves: Vec<Move>,
}

/// A setup with the two sides assigned to White and Black.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ResolvedSetup {
    pub(super) white: SideSetup,
    pub(super) black: SideSetup,
    pub(super) date: String,
    pub(super) start: StartChoice,
    pub(super) book: Option<BookSetup>,
    pub(super) colours: ColourChoice,
    pub(super) first_was_white: bool,
    pub(super) turns_board: bool,
}

/// Assigns the configured sides to White and Black.
pub(super) fn resolve_setup(setup: GameSetup, random: &mut RandomSource) -> ResolvedSetup {
    let first_is_white = match setup.colours {
        ColourChoice::FirstWhite => true,
        ColourChoice::FirstBlack => false,
        ColourChoice::Random => random.below(2) == 0,
    };
    let (white, black) = if first_is_white {
        (setup.first, setup.second)
    } else {
        (setup.second, setup.first)
    };
    ResolvedSetup {
        white,
        black,
        date: setup.date,
        start: setup.start,
        book: setup.book,
        colours: setup.colours,
        first_was_white: first_is_white,
        turns_board: setup.turns_board,
    }
}
