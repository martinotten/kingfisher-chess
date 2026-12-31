//! Filters of the Database panel: their text fields, validation and the file
//! that keeps the explorer options.

use super::panel_state::{
    LocalPanelOptions, PANEL_OPTIONS_FILE, PANEL_OPTIONS_VERSION, StoredPanelOptions,
};
use super::text_field;
use crate::Workspace;
use crate::i18n::text as t;
use crate::text_input::TextField;
use chrono::{Datelike, NaiveDate};
use ec_accounts::{LichessExplorerOptions, LichessGameSpeed, LichessRating, PlayerColor};
use gpui::{App, Context, Entity};
use std::path::Path;

const MIN_EXPLORER_YEAR: i32 = 1952;

pub(super) struct PanelOptionFields {
    pub(super) local_player1: Entity<TextField>,
    pub(super) local_player2: Entity<TextField>,
    pub(super) local_elo1_min: Entity<TextField>,
    pub(super) local_elo1_max: Entity<TextField>,
    pub(super) local_elo2_min: Entity<TextField>,
    pub(super) local_elo2_max: Entity<TextField>,
    pub(super) local_event: Entity<TextField>,
    pub(super) local_from: Entity<TextField>,
    pub(super) local_to: Entity<TextField>,
    pub(super) lichess_since: Entity<TextField>,
    pub(super) lichess_until: Entity<TextField>,
    pub(super) lichess_player: Entity<TextField>,
    pub(super) masters_since: Entity<TextField>,
    pub(super) masters_until: Entity<TextField>,
}

impl PanelOptionFields {
    /// The local filters as typed, with the choices that have no text field
    /// taken from `current`.
    fn local(&self, current: &LocalPanelOptions, cx: &App) -> LocalPanelOptions {
        LocalPanelOptions {
            player1: trimmed(&self.local_player1, cx),
            player2: trimmed(&self.local_player2, cx),
            elo1_min: trimmed(&self.local_elo1_min, cx),
            elo1_max: trimmed(&self.local_elo1_max, cx),
            elo2_min: trimmed(&self.local_elo2_min, cx),
            elo2_max: trimmed(&self.local_elo2_max, cx),
            tournament: trimmed(&self.local_event, cx),
            start_date: trimmed(&self.local_from, cx),
            end_date: trimmed(&self.local_to, cx),
            sides: current.sides.clone(),
            outcome: current.outcome.clone(),
        }
    }

    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let mut field = |debug: &'static str, aria: &'static str, placeholder: &'static str| {
            text_field(cx, debug, aria, placeholder, "")
        };
        Self {
            local_player1: field("db-panel-local-player1", "Player 1", "Player 1"),
            local_player2: field("db-panel-local-player2", "Player 2", "Player 2"),
            local_elo1_min: field("db-panel-local-elo1-min", "Min ELO", "Min ELO"),
            local_elo1_max: field("db-panel-local-elo1-max", "Max ELO", "Max ELO"),
            local_elo2_min: field("db-panel-local-elo2-min", "Min ELO", "Min ELO"),
            local_elo2_max: field("db-panel-local-elo2-max", "Max ELO", "Max ELO"),
            local_event: field(
                "db-panel-local-event",
                "Tournament / Event",
                "Tournament / Event",
            ),
            local_from: field("db-panel-local-from", "From", "YYYY-MM-DD"),
            local_to: field("db-panel-local-to", "To", "YYYY-MM-DD"),
            lichess_since: field("db-panel-lichess-since", "Since", "YYYY-MM"),
            lichess_until: field("db-panel-lichess-until", "Until", "YYYY-MM"),
            lichess_player: field("db-panel-lichess-player", "Player", "Player's username"),
            masters_since: field("db-panel-masters-since", "Since", "YYYY"),
            masters_until: field("db-panel-masters-until", "Until", "YYYY"),
        }
    }

    fn all(&self) -> Vec<Entity<TextField>> {
        vec![
            self.local_player1.clone(),
            self.local_player2.clone(),
            self.local_elo1_min.clone(),
            self.local_elo1_max.clone(),
            self.local_elo2_min.clone(),
            self.local_elo2_max.clone(),
            self.local_event.clone(),
            self.local_from.clone(),
            self.local_to.clone(),
            self.lichess_since.clone(),
            self.lichess_until.clone(),
            self.lichess_player.clone(),
            self.masters_since.clone(),
            self.masters_until.clone(),
        ]
    }
}

impl Workspace {
    pub(super) fn load_panel_local_fields(&mut self, cx: &mut Context<Self>) {
        let local = self.databases.panel.local.clone();
        let fields = &self.databases.panel_fields;
        for (field, value) in [
            (&fields.local_player1, local.player1),
            (&fields.local_player2, local.player2),
            (&fields.local_elo1_min, local.elo1_min),
            (&fields.local_elo1_max, local.elo1_max),
            (&fields.local_elo2_min, local.elo2_min),
            (&fields.local_elo2_max, local.elo2_max),
            (&fields.local_event, local.tournament),
            (&fields.local_from, local.start_date),
            (&fields.local_to, local.end_date),
        ] {
            load_field(field, value, cx);
        }
    }

    fn load_panel_option_fields(&mut self, cx: &mut Context<Self>) {
        self.load_panel_local_fields(cx);
        let StoredPanelOptions {
            lichess, masters, ..
        } = self.databases.panel_options.clone();
        let fields = &self.databases.panel_fields;
        for (field, value) in [
            (&fields.lichess_since, format_month_value(lichess.since)),
            (&fields.lichess_until, format_month_value(lichess.until)),
            (&fields.lichess_player, lichess.player.unwrap_or_default()),
            (&fields.masters_since, format_year_value(masters.since)),
            (&fields.masters_until, format_year_value(masters.until)),
        ] {
            load_field(field, value, cx);
        }
    }

    pub(crate) fn panel_option_fields(&self) -> Vec<Entity<TextField>> {
        self.databases.panel_fields.all()
    }

    pub(super) fn load_database_panel_options_from_dir(
        &mut self,
        dir: &Path,
        cx: &mut Context<Self>,
    ) {
        self.databases.panel_options = match read_panel_options(&dir.join(PANEL_OPTIONS_FILE)) {
            Ok(options) => options,
            Err(error) => {
                self.databases.error = error;
                StoredPanelOptions::default()
            }
        };
        self.load_panel_option_fields(cx);
    }

    pub(crate) fn persist_database_panel_options(&mut self) {
        let Some(dir) = &self.databases.profile_dir else {
            return;
        };
        let mut stored = self.databases.panel_options.clone();
        stored.version = PANEL_OPTIONS_VERSION;
        if let Err(error) = write_panel_options(dir, &stored) {
            self.databases.error = format!("{}: {error}", t("Database storage error"));
        }
    }

    /// Applies the text fields. Unfinished dates keep the previous value.
    pub(crate) fn database_panel_option_fields_changed(&mut self, cx: &mut Context<Self>) {
        let fields = &self.databases.panel_fields;
        let local = fields.local(&self.databases.panel.local, cx);
        let mut options = self.databases.panel_options.clone();
        let (lichess, masters) = (&mut options.lichess, &mut options.masters);
        let player = trimmed(&fields.lichess_player, cx);
        let month = parse_month_input;
        lichess.since = edited_date(&trimmed(&fields.lichess_since, cx), month, lichess.since);
        lichess.until = edited_date(&trimmed(&fields.lichess_until, cx), month, lichess.until);
        lichess.player = (!player.is_empty()).then_some(player);
        let year = parse_year_input;
        masters.since = edited_date(&trimmed(&fields.masters_since, cx), year, masters.since);
        masters.until = edited_date(&trimmed(&fields.masters_until, cx), year, masters.until);

        let local_changed = local != self.databases.panel.local;
        let explorer_changed = options != self.databases.panel_options;
        self.databases.panel_options = options;
        if local_changed {
            self.store_panel_local(local, cx);
            self.databases.panel.reset_local();
            self.sync_database_panel(cx);
            cx.notify();
        }
        if explorer_changed {
            self.explorer_options_changed(cx);
        }
    }

    fn store_panel_local(&mut self, local: LocalPanelOptions, cx: &mut Context<Self>) {
        self.databases.panel.local = local.clone();
        if let Some(doc) = self.documents.get(self.game) {
            doc.update(cx, |doc, _| doc.database_local = local);
        }
    }

    fn explorer_options_changed(&mut self, cx: &mut Context<Self>) {
        self.persist_database_panel_options();
        self.databases.panel.reset_explorer();
        self.sync_database_panel(cx);
        cx.notify();
    }

    pub(crate) fn database_panel_set_local_options(
        &mut self,
        update: impl FnOnce(&mut LocalPanelOptions),
        cx: &mut Context<Self>,
    ) {
        let mut local = self.databases.panel.local.clone();
        update(&mut local);
        if local == self.databases.panel.local {
            return;
        }
        self.store_panel_local(local, cx);
        self.load_panel_local_fields(cx);
        self.databases.panel.reset_local();
        self.sync_database_panel(cx);
        cx.notify();
    }

    pub(crate) fn database_panel_set_outcome(
        &mut self,
        outcome: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.database_panel_set_local_options(|local| local.outcome = outcome, cx);
    }

    pub(crate) fn database_panel_toggle_speed(
        &mut self,
        speed: LichessGameSpeed,
        cx: &mut Context<Self>,
    ) {
        let LichessExplorerOptions { speeds, .. } = &mut self.databases.panel_options.lichess;
        toggle_item(speeds.get_or_insert_default(), speed);
        self.explorer_options_changed(cx);
    }

    pub(crate) fn database_panel_toggle_rating(
        &mut self,
        rating: LichessRating,
        cx: &mut Context<Self>,
    ) {
        let LichessExplorerOptions { ratings, .. } = &mut self.databases.panel_options.lichess;
        toggle_item(ratings.get_or_insert_default(), rating);
        self.explorer_options_changed(cx);
    }

    pub(crate) fn database_panel_set_color(&mut self, color: PlayerColor, cx: &mut Context<Self>) {
        let options = &mut self.databases.panel_options.lichess;
        if options.color != Some(color) {
            options.color = Some(color);
            self.explorer_options_changed(cx);
        }
    }
}

fn load_field(field: &Entity<TextField>, value: String, cx: &mut Context<Workspace>) {
    if field.read(cx).text() != value {
        field.update(cx, |field, cx| field.set_text(value, cx));
    }
}

fn trimmed(field: &Entity<TextField>, cx: &App) -> String {
    field.read(cx).text().trim().to_string()
}

/// Adds or removes `item`, but never removes the last one.
fn toggle_item<T: PartialEq>(items: &mut Vec<T>, item: T) {
    let Some(index) = items.iter().position(|other| *other == item) else {
        items.push(item);
        return;
    };
    if items.len() > 1 {
        items.remove(index);
    }
}

/// The date in `text`, `None` if it is empty, or else `current`.
fn edited_date(
    text: &str,
    parse: impl Fn(&str) -> Option<NaiveDate>,
    current: Option<NaiveDate>,
) -> Option<NaiveDate> {
    if text.is_empty() {
        return None;
    }
    parse(text).or(current)
}

/// The stored options, or the defaults if there is no file yet.
fn read_panel_options(path: &Path) -> Result<StoredPanelOptions, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(StoredPanelOptions::default());
        }
        Err(error) => return Err(format!("{}: {error}", t("Database storage error"))),
    };
    parse_panel_options(&bytes)
        .map_err(|error| format!("{}: {error}", t("Database settings invalid")))
}

fn parse_panel_options(bytes: &[u8]) -> Result<StoredPanelOptions, String> {
    let mut stored: StoredPanelOptions =
        serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if stored.version != 0 && stored.version != PANEL_OPTIONS_VERSION {
        return Err("unsupported version".into());
    }
    stored.version = PANEL_OPTIONS_VERSION;
    stored.lichess.color.get_or_insert(PlayerColor::White);
    if stored.lichess.validate().is_err() || stored.masters.validate().is_err() {
        return Err("invalid explorer options".into());
    }
    Ok(stored)
}

/// Replaces the options file in one step, so a crash can't truncate it.
fn write_panel_options(dir: &Path, stored: &StoredPanelOptions) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("failed to create profile directory: {error}"))?;
    let mut bytes = serde_json::to_vec_pretty(stored)
        .map_err(|error| format!("failed to serialize explorer options: {error}"))?;
    bytes.push(b'\n');
    let mut temporary = tempfile::Builder::new()
        .prefix(".ec-gpui-database-panel-")
        .suffix(".tmp")
        .tempfile_in(dir)
        .map_err(|error| format!("failed to create temporary file: {error}"))?;
    std::io::Write::write_all(temporary.as_file_mut(), &bytes)
        .map_err(|error| format!("failed to write explorer options: {error}"))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| format!("failed to flush explorer options: {error}"))?;
    temporary
        .persist(dir.join(PANEL_OPTIONS_FILE))
        .map_err(|error| format!("failed to replace explorer options: {}", error.error))?;
    Ok(())
}

fn parse_month_input(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let normalized = value.replace('/', "-");
    let parts: Vec<&str> = normalized.split('-').collect();
    let (year, month, day) = match parts.as_slice() {
        [year, month] => (year, month, 1),
        [year, month, day] => (year, month, day.parse().ok()?),
        _ => return None,
    };
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    if year < MIN_EXPLORER_YEAR {
        return None;
    }
    NaiveDate::from_ymd_opt(year, month, day)
}

fn parse_year_input(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    if value.len() != 4 {
        return None;
    }
    let year: i32 = value.parse().ok()?;
    if year < MIN_EXPLORER_YEAR {
        return None;
    }
    NaiveDate::from_ymd_opt(year, 1, 1)
}

fn format_month_value(date: Option<NaiveDate>) -> String {
    date.map(|date| format!("{:04}-{:02}", date.year(), date.month()))
        .unwrap_or_default()
}

fn format_year_value(date: Option<NaiveDate>) -> String {
    date.map(|date| date.year().to_string()).unwrap_or_default()
}
