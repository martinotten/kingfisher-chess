//! Opening files: the start page and the game chooser.

mod choose_game;
mod start_page;

pub use choose_game::{ChooserEvent, ChooserRow, GameChooserView};
pub use start_page::{StartEvent, StartPageView, StartRecent, StartState};
