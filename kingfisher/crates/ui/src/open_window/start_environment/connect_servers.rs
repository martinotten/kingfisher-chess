//! The ports that reach servers.

use std::sync::Arc;

use kingfisher_app::check_update::UpdateChecker;
use kingfisher_app::connect_account::{AccountFlow, GameInbox};
use kingfisher_app::explore_online::Explorer;
use kingfisher_app::find_fide_player::FideList;
use kingfisher_app::paste_game::GameFetcher;
use kingfisher_app::probe_tablebase::Tablebase;

/// Ports used by the accounts page.
pub struct AccountPorts {
    /// Signs in, finds players and downloads their games.
    pub flow: Arc<AccountFlow>,
    /// Keeps received games until they are in a database.
    pub inbox: Arc<dyn GameInbox>,
}

/// Ports used by the search for newer releases.
pub struct UpdatePorts {
    /// Knows the published releases.
    pub checker: Arc<UpdateChecker>,
    /// The running version.
    pub current: &'static str,
}

/// Ports that answer questions about positions, games and players.
pub struct OnlinePorts {
    /// Asks Lichess what was played in a position.
    pub explorer: Arc<Explorer>,
    /// Asks the endgame tablebase.
    pub tablebase: Arc<Tablebase>,
    /// Searches the rating list of FIDE.
    pub fide: Arc<FideList>,
    /// Fetches the game behind a link.
    pub games: Arc<GameFetcher>,
}
