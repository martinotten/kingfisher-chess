//! Loading the games of an account into its database.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AppContext as _, Context};
use kingfisher_app::connect_account::{
    AccountError, AccountFlow, AccountGames, AccountKey, AccountProfile, AccountSession,
    CountedGames, DownloadCursor, DownloadOptions, GameFilter, GameInbox, Provider, Received,
};
use kingfisher_app::create_database::{CreateDatabaseFlow, CreateDatabaseRequest};
use kingfisher_app::import_games::{ImportGamesFlow, ImportRequest};
use kingfisher_app::run_jobs::Cancel;

use super::super::show_databases::forward_updates;
use super::super::{Page, Workspace};
use crate::connect_account::provider_name;

/// What ends a download: the games in a file and why no more came.
struct Arrival {
    file: Option<PathBuf>,
    received: Received,
    profile: Option<AccountProfile>,
    error: Option<AccountError>,
}

/// Receives the games of `session` that are newer than `since`.
struct Receive {
    flow: Arc<AccountFlow>,
    inbox: Arc<dyn GameInbox>,
    session: AccountSession,
    since: Option<DownloadCursor>,
    cancel: Cancel,
}

impl Receive {
    async fn run(self, on_game: impl Fn(usize) + Send + Sync + 'static) -> Arrival {
        let mut arrival = Arrival {
            file: None,
            received: Received::default(),
            profile: None,
            error: None,
        };
        let result = self.fill(&mut arrival, on_game).await;
        arrival.error = result.err();
        arrival
    }

    async fn fill(
        &self,
        arrival: &mut Arrival,
        on_game: impl Fn(usize) + Send + Sync + 'static,
    ) -> Result<(), AccountError> {
        let AccountKey { provider, username } = self.session.key();
        let current = self.flow.look_up(provider, &username, &self.cancel).await?;
        arrival.profile = Some(current.profile().clone());
        let (file, sink) = self.inbox.open(&self.session.key())?;
        arrival.file = Some(file);
        let sink = Arc::new(CountedGames::new(sink, on_game));
        let options = DownloadOptions {
            since: self.since.clone(),
            sink: Arc::clone(&sink) as _,
            cancel: &self.cancel,
            filter: GameFilter::default(),
        };
        let result = self.flow.download_games(&self.session, options).await;
        arrival.received = sink.received();
        result.map(|_| ())
    }
}

/// Puts received games into the database of their account.
struct Store {
    create: Arc<CreateDatabaseFlow>,
    import: Arc<ImportGamesFlow>,
    inbox: Arc<dyn GameInbox>,
    database: PathBuf,
    title: String,
    file: PathBuf,
}

impl Store {
    /// Returns how many games are new.
    fn run(self, exists: bool) -> Result<u64, AccountError> {
        let result = self.store(exists);
        self.inbox.remove(&self.file);
        result
    }

    fn store(&self, exists: bool) -> Result<u64, AccountError> {
        if !exists {
            let request = CreateDatabaseRequest {
                target: self.database.clone(),
                title: self.title.clone(),
                description: String::new(),
            };
            let created = self.create.run(&request, &Cancel::new());
            created.map_err(|_| AccountError::Storage)?;
        }
        let request = ImportRequest {
            database: self.database.clone(),
            sources: vec![self.file.clone()],
        };
        let imported = self.import.run(&request, &Cancel::new(), &mut |_| {});
        let summary = imported.map_err(|_| AccountError::Storage)?;
        Ok(summary.games)
    }
}

/// The file name keeps accounts of both servers apart.
fn database_name(account: &AccountKey) -> String {
    format!("{}-{}.duckdb", account.provider.as_str(), account.username)
}

fn database_title(account: &AccountKey) -> String {
    let server = provider_name(account.provider);
    format!("{} ({server})", account.username)
}

impl Workspace {
    /// Where the games of `account` are or will be, and up to which game.
    fn account_games(&self, account: &AccountKey) -> AccountGames {
        let known = self.accounts.state.known().find(account);
        let games = known.and_then(|known| known.games());
        let games = games.filter(|games| self.database_exists(&games.database));
        games.cloned().unwrap_or_else(|| AccountGames {
            database: self.services.databases.folder.join(database_name(account)),
            until: None,
        })
    }

    fn database_exists(&self, database: &Path) -> bool {
        self.services.game.reader.is_file(database)
    }

    pub(super) fn load_account_games(&mut self, account: &AccountKey, cx: &mut Context<Self>) {
        let Some(session) = self.accounts.state.begin_download(account) else {
            return;
        };
        let games = self.account_games(&session.key());
        self.accounts.receiving = Cancel::new();
        let receive = Receive {
            flow: Arc::clone(&self.services.accounts.flow),
            inbox: Arc::clone(&self.services.accounts.inbox),
            session,
            since: games.until.clone(),
            cancel: self.accounts.receiving.clone(),
        };
        let (sender, receiver) = futures_channel::mpsc::unbounded();
        forward_updates(cx, receiver, |workspace, count, cx| {
            workspace.accounts.state.count_received(count);
            workspace.publish_accounts(cx);
        });
        let receiving = cx.background_spawn(receive.run(move |count| {
            let _closed = sender.unbounded_send(count);
        }));
        cx.spawn(async move |workspace, cx| {
            let arrival = receiving.await;
            let _closed = workspace.update(cx, |workspace, cx| {
                workspace.store_account_games(games, arrival, cx);
            });
        })
        .detach();
        self.publish_accounts(cx);
    }

    /// Everything that arrived is kept, also when the download broke off.
    fn store_account_games(
        &mut self,
        games: AccountGames,
        arrival: Arrival,
        cx: &mut Context<Self>,
    ) {
        let Arrival {
            file,
            received,
            profile,
            error,
        } = arrival;
        let Some(download) = self.accounts.state.download() else {
            return;
        };
        let account = download.account.clone();
        if let Some(profile) = profile {
            self.renew_account(account.provider, profile);
        }
        let Some(file) = file else {
            self.finish_account_games(None, error, cx);
            return;
        };
        if received.games == 0 {
            self.services.accounts.inbox.remove(&file);
            self.finish_account_games(None, error, cx);
            return;
        }
        self.accounts.state.count_received(received.games);
        self.accounts.state.begin_storing();
        self.publish_accounts(cx);
        let games = self.grown_games(&account, received.until, games.until);
        let exists = self.database_exists(&games.database);
        let store = Store {
            create: Arc::clone(&self.databases.create.flow),
            import: Arc::clone(&self.databases.import.flow),
            inbox: Arc::clone(&self.services.accounts.inbox),
            database: games.database.clone(),
            title: database_title(&account),
            file,
        };
        self.spawn_job(
            cx,
            move || store.run(exists),
            move |workspace, result, cx| {
                let result = workspace.finished_job(result, AccountError::Storage, cx);
                match result {
                    Ok(new_games) => {
                        workspace.finish_account_games(Some((games, new_games)), error, cx);
                    }
                    Err(error) => workspace.finish_account_games(None, Some(error), cx),
                }
            },
        );
    }

    /// The database `account` has once games up to `newest` are added to those up to `before`.
    fn grown_games(
        &self,
        account: &AccountKey,
        newest: Option<DownloadCursor>,
        before: Option<DownloadCursor>,
    ) -> AccountGames {
        let target = self.account_games(account);
        // A database removed meanwhile lacks older games: the next download starts anew.
        let complete = target.until == before;
        let until = newest.or(before).filter(|_| complete);
        AccountGames { until, ..target }
    }

    fn renew_account(&mut self, provider: Provider, profile: AccountProfile) {
        let key = AccountKey::new(provider, profile.username.clone());
        // The account may have been removed while its games arrived.
        if self.accounts.state.known().find(&key).is_some() {
            self.accounts.state.renew_profile(provider, profile);
        }
    }

    /// `stored` is the database that changed and its number of new games.
    fn finish_account_games(
        &mut self,
        stored: Option<(AccountGames, u64)>,
        error: Option<AccountError>,
        cx: &mut Context<Self>,
    ) {
        let database = stored.as_ref().map(|(games, _)| games.database.clone());
        let (games, new_games) = stored.unzip();
        self.accounts
            .state
            .finish_download(new_games.unwrap_or_default(), games, error);
        self.accounts_changed(cx);
        if let Some(database) = database {
            self.database_changed(&database, cx);
            self.refresh_catalogue(cx);
        }
        self.database_job_ended(cx);
    }

    pub(super) fn show_account_games(&mut self, account: &AccountKey, cx: &mut Context<Self>) {
        let database = self.account_games(account).database;
        self.show_page(Page::Databases, cx);
        self.open_catalogue_database(database, cx);
    }

    /// The games name the player as the server does.
    pub(super) fn show_account_profile(&mut self, account: &AccountKey, cx: &mut Context<Self>) {
        self.show_account_games(account, cx);
        self.describe_find_player(&account.username, cx);
    }
}
