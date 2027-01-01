# Kingfisher design

Which modules exist, what each one owns, and the contracts between them. The rules they follow are in
[ARCHITECTURE.md](ARCHITECTURE.md). Change a contract here before changing it in code.

## Conventions

- **Chess vocabulary.** `shakmaty` types (`Chess`, `Move`, `Square`, `Role`, `Color`) are the shared
  language of all layers. Every other wrapped library stays inside its adapter.
- **State lives in `app`.** A flow in `app` holds state and decisions in plain structs that are tested
  without GPUI. A view in `ui` holds focus, scroll position and other presentation state, forwards
  what the user does and draws what the flow says.
- **Ports** are traits in `app/<flow>/port.rs`, `Send + Sync`, implemented by the adapter flow of the
  same name. File and database ports are blocking and are called inside a job. Engine and network
  ports return `futures::future::BoxFuture`.
- **Errors** are one `thiserror` enum per flow. A variant exists only if someone reacts to it
  differently or the user reads a different message. Messages shown to users are translated in `ui`
  from the variant, never from the text.
- **Cancelling** has one type, `kingfisher_app::run_jobs::Cancel`.
- **Colours** of scores are always White's point of view inside the app; the engine adapter converts.
- **Time** enters through a parameter (`now: Timestamp`, `elapsed: Duration`), never through a clock
  call in `domain` or `app`.

## Domain

| Module | Owns |
| --- | --- |
| `game_tree` (shared) | `GameTree`: nodes with stable `NodeId`, moves and null moves, comments, glyphs, tags, outcome. Every node is reachable from its parent. |
| `parse_pgn` | Text to games. Splits files into games, never loses text. |
| `write_pgn` | A tree to text, complete or reduced by `PgnOptions`. |
| `edit_tree` | `Editor`: tree, selection, history, revision. Every change is one `Edit` command. |
| `read_comment` | Commands inside comments: `[%eval]`, `[%clk]`, `[%emt]`, `[%csl]`, `[%cal]`, and the text without them. |
| `rate_moves` | Win chance, accuracy, centipawn loss, move quality, game phases, chart series. |
| `count_material` | Material difference and captured pieces. |
| `name_opening` | ECO code and opening name for a position. |
| `compare_position` (shared) | One key that says when two positions are the same. |
| `position_score` (shared) | A score is always meant from White's point of view. |
| `practice_openings` | FSRS schedule of a training card (`schedule_review`). |
| `set_up_position` | An editable, not necessarily legal position: pieces, turn, castling incl. Chess960, en passant, clocks, FEN and precise validation. |

### `game_tree`

```rust
pub struct NodeId(/* private */);            // never reused inside one tree
pub enum Step { Move(shakmaty::Move), Null }
pub struct Glyph(pub u8);                     // numeric annotation glyph
pub struct Tag { pub name: String, pub value: String }
pub enum Outcome { WhiteWins, BlackWins, Draw, Unknown }

impl GameTree {
    pub fn new(start: StartPosition) -> Self;  // standard, or a FEN with its castling mode
    pub fn root(&self) -> NodeId;
    pub fn node(&self, id: NodeId) -> Option<&Node>;
    pub fn main_line(&self) -> impl Iterator<Item = NodeId>;
    // Mutations check everything first and leave the tree unchanged on error.
    pub fn add_step(&mut self, parent: NodeId, step: Step) -> Result<NodeId, TreeError>;
    pub fn remove(&mut self, id: NodeId) -> Result<RemovedBranch, TreeError>; // can be put back
    ...
}
impl Node { parent, children, step, position() -> &Chess, comments, starting_comments, glyphs, unread }
```

A step that already exists as a child returns that child. `unread` is text of the line after this
node that could not be understood; `write_pgn` writes it back unchanged.

### PGN is lossless

- `split_games(&str)` yields the byte range of every game. Saving replaces only the range of a
  changed game; all other bytes stay.
- Parsing never fails because of the content. An illegal or unknown move ends its line, and the rest
  of that line is kept in `unread` and reported as a `ParseNote` with its byte offset.
- Kept: tag order, unknown tags, duplicate tags, `;` and `%` lines, comments before moves, glyphs in
  both notations, null moves (`--`, `Z0`), variations without moves, Chess960.
- `parse(write(tree)) == tree` for every tree.

### `edit_tree`

```rust
pub enum Edit { Play(Step), SetComment{..}, ToggleGlyph{..}, SetShapes{..}, Promote(..), MakeMain(..),
                Delete(..), SetTag{..}, RemoveTag(..), SetOutcome(..), ReplaceStart(..), Attach{..} }
impl Editor {
    pub fn new(tree: GameTree) -> Self;
    pub fn apply(&mut self, edit: Edit) -> Result<Applied, EditError>;  // one undo step
    pub fn apply_all(&mut self, edits: Vec<Edit>) -> Result<Applied, EditError>; // all or nothing, one undo step
    pub fn undo(&mut self) -> bool;  pub fn redo(&mut self) -> bool;
    pub fn select(&mut self, id: NodeId) -> bool;   // never changes the revision
    pub fn revision(&self) -> Revision;             // names a content: undo returns to the old one
}
```

## App

| Module | Kind | Owns |
| --- | --- | --- |
| `run_jobs` | shared | A result counts only for the run that asked for it. |
| `remember_choice` | shared | A stored value is valid or replaced by its default. |
| `run_engine` | shared | The engine port: launch, options, search, stop. |
| `allow_network` | shared | Without permission no request leaves the computer. |
| `open_game` | flow | Read a PGN file, choose a game, recent files. |
| `paste_game` | flow | A text that is PGN, a FEN or a link becomes a game; only a link asks its server. |
| `edit_game` | flow | The editor of one tab, navigation, board setup. |
| `set_up_position` | flow | Editing a starting position for a new game or for the shown position of a game, validation and loss confirmation. |
| `save_game` | flow | Save, save as, auto-save, detect foreign changes. |
| `locate_game` | shared | A game in a file is found again by its content, not only by its number. |
| `name_file` | shared | A file name is accepted only when it is safe on every supported platform. |
| `save_image` | flow | The shown board as a picture. |
| `browse_files` | flow | Folder tree of PGN files, create, rename, delete. |
| `arrange_tabs` | composer | `TabContent`, order, active tab, closing. |
| `restore_session` | composer | Tabs after a restart. |
| `remember_window` | flow | Place and size of the window. |
| `analyse_position` | flow | Live analysis per tab, several engines and lines. |
| `review_game` | flow | Whole-game report. |
| `install_engine` | flow | Engine list, detection of options, catalogue download. |
| `browse_databases`, `create_database`, `import_games`, `insert_game`, `find_games`, `explore_position`, `export_games`, `clean_database` | flows | Game databases. |
| `filter_games` | shared | A typed game filter and board condition mean the same in every search. |
| `summarize_player` | flow | Results, ratings and openings of one player. |
| `find_fide_player` | flow | The entry of a player in the rating list of FIDE, asked for only on request. |
| `practice_openings` | flow | Repertoire training. |
| `import_puzzles` | flow | A puzzle list becomes a puzzle database. |
| `solve_puzzles` | flow | Puzzle databases and sessions. |
| `play_engine` | flow | Games against engines or on one board, clocks, takeback, opening book. |
| `connect_account` | flow | Lichess and Chess.com accounts, sign-in, game download. |
| `query_position` | shared | Only the newest question about a position is answered; the old answer stays visible, marked as old. |
| `explore_online` | flow | Master games and Lichess games played from a position. |
| `probe_tablebase` | flow | Endgame tablebase. |
| `check_update` | flow | Newer release available. |

`show_settings` is not a settings store. It is a composer that draws sections and hands changes back.
The module that owns a setting describes its rows (`rows(language)`) and the change each control asks
for (`ThemeChange`, `BoardChange`, `SoundChange`, …); `ui::describe_settings` holds the shared shape.
`collect_sections` tags the changes with their owner (`SettingChange`), so a new setting needs one row
at its owner and no text identifiers. The window applies a change at once and writes it through the
ordered writer, one key per value; there is no central settings struct. Resetting a section sends the
default of every owner in it. Search covers everything visible in a row. The key list reads the command
tables of the views; `ui::assign_keys` holds the changed keys.

### `review_game` in the window

Each game tab owns one review; it is created with the first start, goes on while another tab is
shown and ends with its tab. The Report panel (`R`) shows it, `F12` starts it with the remembered
settings. `ReviewSnapshot::report_fit` decides whether a report can be applied: only to the
revision that was reviewed. Applying is one undo step, and undoing it makes the report fit again.
Quitting waits until the engine processes of all reviews have ended (`GameReview::shutdown`).

### `run_jobs`

```rust
pub struct Cancel;                 // cheap to clone; is_cancelled(), cancelled().await
pub struct JobSlot<T>;             // owned by the state the job works for; dropping it cancels
impl<T: Send + 'static> JobSlot<T> {
    pub fn start<F, Fut>(&mut self, runtime: &Handle, work: F) -> Updates<T>
        where F: FnOnce(Cancel, Reporter<T>) -> Fut;         // cancels the previous run
    pub fn start_blocking(..same.., work: FnOnce(Cancel, Reporter<T>));
    pub fn cancel(&mut self);
    pub fn is_running(&self) -> bool;
}
impl<T> Updates<T> { pub async fn next(&mut self) -> Option<T>; } // None once superseded, cancelled or done
```

`Reporter::report` of an outdated run is dropped. A panic in `work` ends the run and is reported as
`JobEnd::Failed`, never as success. Nobody else compares run numbers.

### `remember_choice`

Every flow owns its values as plain structs with `Default`. Each value is stored under its own key as
JSON. An unreadable value yields its default and is reported once; the other keys stay as they are.

```rust
pub trait ChoiceStore: Send + Sync { fn read(&self, key: &str) -> Option<String>; fn write(&self, key: &str, json: &str) -> Result<(), StoreError>; }
pub struct Choice<T>;  // key + validation: Choice::new("save_game.auto_save", |v: &T| bool)
```

### Opening, editing and saving a game

- A file on disk is `FileText`: decoded text plus what is needed to write it back byte for byte
  (encoding, byte order mark, line ending, `FileStamp`). Only the bytes of the changed game change.
- A tab holds an `EditedGame`: the `Editor`, where the game came from (`GameOrigin`: nothing yet, a
  file and the game's place in it, a database game) and the `Revision` that was last saved. "Unsaved"
  is `editor.revision() != saved revision` and nothing else.
- `save_game` decides (what to write, whether to ask) and gives a finished `SavePlan` to its port. The
  port never decides. A foreign change, a read-only file or a character the encoding cannot hold is an
  answer the user can react to, never a silent overwrite.
- Auto-save and manual save run through the same queue per file, so that two tabs with games of one
  file never overwrite each other.
- "Overwrite" replaces our game even when the other program rewrote it: the only game of the file, or
  the one at the same place that still names the same players. Otherwise the user is asked again.
- One question is open at a time. It stays until it is answered: auto-save pauses, and a question that
  comes up meanwhile waits for its turn.
- `arrange_tabs` owns `TabContent` and never looks into it. `restore_session` stores for every tab what
  is needed to continue, including unsaved changes as PGN, and writes atomically.

### `set_up_position`

- `SetupPosition` is the pure position state: a board that may be illegal, side to move, castling rights limited to kings and rooks on their backranks (Chess960 included), en passant only on possible squares, halfmove clock and fullmove number. It formats and parses FEN; parse failures and illegal positions are distinct typed reasons.
- `SetupPositionFlow` owns one editing session in `NewGame` or `EditGame { has_moves }` mode. Its snapshot carries the position, field drafts and errors, palette brush, orientation, castling and en passant choices, issues and whether Apply is enabled.
- Actions edit the position, load an opening, flip, apply, confirm, dismiss or cancel. A valid apply yields a `StartPosition`; in `EditGame` mode with moves the first Apply only asks once, and ConfirmApply yields the result. Invalid positions never apply. The composer applies the result with `edit_game`'s `ReplaceStart` edit as one undo step, or starts a new unsaved game with it; Cancel yields nothing.

### `run_engine`

```rust
pub trait EngineLauncher { fn launch(&self, engine: EngineBinary, cancel: Cancel) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>>; }
pub trait EngineSession: Send {
    fn description(&self) -> &EngineDescription;                     // name, author, options
    fn configure<'a>(&'a mut self, options: &'a [OptionValue]) -> BoxFuture<'a, Result<(), EngineError>>;
    fn search<'a>(&'a mut self, request: SearchRequest, cancel: Cancel, on_line: LineSink) -> BoxFuture<'a, Result<SearchEnd, EngineError>>;
    fn close(self: Box<Self>) -> BoxFuture<'static, ()>;
}
```

A cancelled search ends within a bounded time. An engine that does not answer in time is killed and
yields `EngineError::Silent`. Dropping a session kills the process and its children on every platform.

## Adapters

| Crate | Modules |
| --- | --- |
| `engine` | `run_engine` |
| `files` | `write_atomically` (shared), `connect_account` (received games on their way into a database), `remember_choice`, `open_game`, `save_game`, `save_image`, `export_games`, `browse_files`, `restore_session`, `practice_openings`, `solve_puzzles` (sessions), `play_engine` (opening books), `install_engine`, `record_panics` |
| `duckdb` | `open_database` (shared), `store_game` (shared: a game read back equals the game written), then one module per database flow and `solve_puzzles` |
| `network` | `allow_network` (the only HTTP client), `connect_account`, `explore_online`, `probe_tablebase`, `find_fide_player`, `paste_game`, `import_puzzles`, `install_engine`, `check_update`, `forward_launch` (between two starts on this computer) |
| `sound` | `play_sound` |

### Database format

One DuckDB file per database, without any loadable extension. The format has a version number; a newer
one opens read-only with a message, it is never rewritten.

- `games`: one row per game. Columns for what people filter and sort by (players, ratings, titles,
  event, site, round, date, result, time control, ply count), `start_fen` for non-standard starts,
  `moves` (main line, one byte per move: index into the ordered legal moves), `tag_names` (names of all
  tags in order, the same few texts for a whole file) and `tag_values` (only the values that have no
  column of their own), `movetext` only if the game has more than a plain main line. PGN -> database ->
  PGN keeps everything `parse_pgn` keeps. Partial dates such as `2024.??.??` stay as written and sort
  sensibly.
- `positions` is an index and holds nothing that `games` does not: one row per game and distinct
  position, truncated Zobrist hash, next move, game, sorted by hash inside each run. `db_info` says up
  to which game it reaches. An import writes only `games`; at its end, and after a crash or cancel at the
  next opportunity, the missing part of the index is built once by replaying the new games in parallel
  and written sorted. Nothing is written first and rewritten later. A search answers games behind the
  index by replay, so a result is complete at any time.
- Exact positions are answered from the index; partial positions and material patterns replay `moves`.
- No DuckDB index (ART): ids rise, so block statistics find them; fingerprints of existing games are
  read into memory at the start of an import. ART indexes cost 35 bytes per game each and slow down
  every insert.
- Imports are one transaction per batch, cancellable; after a crash the database is as after the last
  finished batch and a repeated import does not duplicate the games of finished batches.
- Targets, measured with real Lichess months (`standard_rated_2013-01`, `2014-01`), not with random
  moves: at least 20,000 games/s on five cores including the index, at most 550 bytes per game including
  the index (about 200 without; the position index alone needs 360), exact position in under 20 ms.

#### Searching

- `find_games` owns the question "which games": one typed `GameFilter` (players with colour or either
  colour, rating ranges, result, dates, event, site, time control, minimum and maximum length, text)
  and at most one `BoardCondition`. All parts are combined with "and".
- `BoardCondition` is `Exact(position)`, `Pieces` (squares that must hold a piece, squares that must be
  empty), or a list of `Step`s made of rules (material, material difference, pieces on squares, move
  played, piece moved, piece captured, side to move) that hold together, one after another, or without
  a gap. It is a typed value; no query text reaches the adapter.
- A page is asked by "after this game" in the chosen order, not by offset, so page 10,000 is as fast
  as page 1. The number of hits arrives later and separately. Rows hold what the list shows, moves are
  read when a game is opened or previewed.
- Every match says at which ply the condition holds first, so that opening it shows that position.
- Truncated hashes are candidates: a hit is confirmed by replay. Games behind the index are replayed.
- `explore_position` answers "what was played here": per move games, results, average rating, last
  year, and the total, honouring the same `GameFilter`. Its transposition-safe source is the index.
- The explorer panel beside a game shows one source at a time: a database (default), master games or
  Lichess. The choice and the filter are remembered. The tablebase appears above it by itself when it
  covers the position and the network is allowed. A server is asked only about a position that stayed
  on a visible board for 300 ms; answers are kept for some hours, a failure is asked again only on
  request or on return.
- Targets for 700,000 games: filter page < 100 ms, exact position with statistics < 300 ms for the
  start position and < 50 ms after ten moves, conditions over all games < 5 s on five cores with first
  hits < 300 ms and progress. Memory below 500 MB. Every search can be cancelled within 100 ms.

#### Puzzles

- `import_puzzles` turns the free Lichess puzzle list (`.csv`, `.csv.zst`) into a puzzle database, with
  progress, cancel and a report of skipped lines. A cancelled import leaves no half database.
- `solve_puzzles` owns one session: which puzzle comes next, whether a move is right, hints, result.
  The first move of a puzzle belongs to the opponent and is played by the program. Any move that mates
  is right, even if the list names another one; otherwise only the listed move counts.
- One puzzle gives exactly one result. Wrong move, shown hint or shown solution decide it: solved, solved
  with help, failed. Going on, repeating or restarting never changes a recorded result.
- Filter: rating range and themes (all of the chosen ones). Puzzles come in random order without
  repeats until all matching ones were shown; progressive mode raises or lowers the range with the results.
- A session survives a restart, per database. Rating and themes may stay hidden until the puzzle ends.
- Targets for 5 million puzzles: next puzzle < 50 ms, filter change < 200 ms, import < 90 s on five
  cores, memory < 500 MB. Puzzle databases of the old app are opened read-only without conversion.

Games enter a database only as PGN. Databases of En Croissant and of unreleased Kingfisher builds are
not read; such a file is refused unchanged, and the message names the way over PGN.

`write_atomically`: a file is completely old or completely new. Writes to a temporary file in the same
folder, syncs, keeps the permissions, follows symbolic links, renames. A `FileStamp` (size, time,
content hash) detects foreign changes before the rename.

## UI

| Module | Kind | Owns |
| --- | --- | --- |
| `apply_theme` | shared | Same meaning, same look: colours, spacing, text sizes, buttons, fields. |
| `translate_text` | shared | Every visible text has a translation or the English fallback. |
| `draw_board` | shared | A position with pieces, highlights, arrows and coordinates. |
| `enter_move` | shared | Click, drag, keyboard entry, promotion, premove. |
| `enter_text` | shared | Text input with IME, selection, clipboard. |
| `assign_keys` | shared | A command names its default key once; labels, menus and changed keys follow from it. |
| `report_problem` | shared | Every failure says what happened and what to do next. |
| `write_moves` | shared | Every list of moves writes the pieces the way the person chose. |
| `search_opening` | shared | Opening-name field with suggestions, keyboard navigation and choice. |
| `open_window` | composer | The window and what it shows. |
| one view module per app flow | flow | – |

### Who owns what on screen

- `open_window` owns one `Workspace` entity: the `Tabs` of `arrange_tabs`, the running jobs of each tab
  and the services `desktop` passes in. It is the only place where flows meet: it routes a decision of
  one flow (a tab wants to close) to another (ask, save, close).
- A flow's view never owns the game or the tab. It gets an **access**: a small struct of closures made
  by the composer, `read(&App) -> Option<R>` and `update(&mut App) -> Option<R>`, that finds the state
  of its tab or returns `None` when the tab is gone. The view observes the owner and redraws on notify.
- What a view needs from outside its flow it reports as an event of its own enum
  (`EditGameEvent::PositionChanged`). It never calls another flow's view.
- I/O runs in three steps: take a request from the state (UI thread, no I/O), run it as a job, put the
  result back (UI thread, checked against the revision). No view and no composer waits for a job.
- A long list (moves of a long game, games of a database) builds elements only for visible rows.
- Every command has a name, a default key and one `Command` entry in the module that runs it; menus,
  buttons, tooltips and the key list read the same entry.
- Default keys are those of the old app, so nobody has to relearn: Left/Right move, Up/Down start/end of
  the variation, Shift+Up/Down start/end of the game, Shift+Left/Right branching points, `c`/`x`
  next/previous variation, `f` flip, `1`-`6` move marks, Delete, `z` evaluation bar, `d` comment,
  Ctrl/Cmd+T/W/O/S tabs and files, Ctrl+Tab next tab, F12 report. Home/End work too.
- While a text field has the focus or a move is being typed, plain keys belong to it alone.

### Settings and sound

- A view reports a sound as an event of its own flow (`EditGameEvent::MovePlayed`,
  `PlayEvent::MovePlayed`, `SolvePuzzlesEvent::MovePlayed`, `PracticeOpeningsEvent::MovePlayed`, and
  game start/end where a game has them). It never plays a sound and never knows the sound port.
- `ui::open_window` is the only composer that knows the sound port: it turns reported events into a
  `play_sound::SoundChoice`, applies the remembered `PlaySound` settings and hands the request to the
  `SoundPlayer` port. Playback runs off the UI thread; the adapter keeps only the newest pending
  request so fast navigation cannot pile up sounds, and a missing audio device stays silent without
  an error.
- `app::play_sound` owns sound settings (enabled, volume, collection), one key per value. The sound
  adapter embeds all bundled collections and picks the best matching clip with its fallback. A test
  button requests one move through the same port and settings.

### The workspace

`ui::open_window` composes; it holds no chess, file or engine logic of its own.

- `Workspace` (one per window) owns `Tabs`, the per-tab jobs (`HashMap<TabId, TabJobs>`: analysis, save,
  open) and `Services`. `Services` is a plain struct of `Arc<dyn Port>`s and the job runtime, built by
  `desktop`; the workspace never names an adapter.
- One file per route between flows below `open_window/`: open a file, save a tab, close a tab, restore
  the session, run the analysis of the active tab, quit. Each route reads as *event -> request -> job ->
  result* and is tested with in-memory ports and real key events.
- Views are created when a tab becomes active and dropped with the tab. What must survive (selection,
  orientation) lives in the tab, not in the view. Before save, switch, close and quit the workspace asks
  the active view to finish a text that is being typed.
- Only the active tab's engines run; a tab that is left stops its search, coming back starts it again.
- Quit: finish typing, ask once for all tabs that need a decision, write the session, stop the engines.
  Nothing is written after the window is gone and no engine process survives it.
- A failed route shows a notice with what happened and what to do next; it never only logs.

### Layout of a game tab

Tab bar on top; below it the board on the left with the evaluation bar and both players' names, and one
panel on the right with the moves and, under it, the live analysis. The board takes the height that is
left and stays square. In a narrow window the panel moves below the board when the
board stays larger that way. All parts are reachable by
F6 / Shift+F6, every control by Tab.

### One program for each profile

Two programs on one profile would overwrite each other's session. The first start locks
`running.lock` in the data folder and listens on the loopback address; port and a random token
lie in `running.json`, which only the user can read (`network::forward_launch`). A later start
sends its arguments there and ends. If the first program is closing, the later start waits until
the profile is free and opens a window of its own. `desktop::forward_launch` puts every launch,
also files and links from macOS, into one queue; `ui::open_window::open_launch` follows it.
Links have the form `kingfisher-chess://import?url=<address of the game>` and use the dialog for
pasted games, so its rules for allowed servers and for the network permission hold here too.

### Pages, tabs and side panels

The window has three places for a flow, and each flow has exactly one of them:

| Place | Flows | Lives as long as |
| --- | --- | --- |
| **Tab** (`TabContent`) | a game being edited, a game being played, a practice session, a puzzle session | the tab; restored after a restart |
| **Side panel** of a game tab | moves with analysis, report, position in the database | the active tab |
| **Page**, chosen in the bar on the left | files, databases, engines, accounts, settings | the page is shown; its state is kept until quit |

- The bar on the left shows "Board" (the tabs) and the pages, each with icon, name and key. Showing a page
  hides the tabs, it does not close or stop anything except the analysis of the active tab.
- One practice tab belongs to one repertoire, and no two tabs practise the same file: they would
  overwrite each other's progress. The overview reads the file again whenever it is shown; a running
  session keeps its cards. Progress is written after every answer, one write at a time.
- A tab for playing, practising or puzzles is opened from the start page or from a page, never by turning
  an existing game tab into something else. A finished game is opened as a new game tab ("Analyse").
- `ui::<flow>` holds the view of one flow and knows only its app flow, `domain` and shared `ui` modules. It
  offers `<Flow>View::new(access, …)`, one event enum for what leaves the flow, and one `Command` list.
- `open_window/<route>.rs` connects it: make the access, run the jobs, handle the events. Ports a flow needs
  are grouped in one struct per flow inside `Services` (`Services::play: PlayPorts`), so that a new flow
  adds one field and touches no other.
- Every view shows four states on purpose: nothing yet (with the action that changes that), working (with
  progress and cancel when it takes over 300 ms), result, failure (what happened, what to do next).

| View module | Shows | Events that leave the flow |
| --- | --- | --- |
| `play_engine` | setup form; board, clocks, moves, takeback, resign, draw reason, engine failure choice | open the finished game for analysis |
| `set_up_position` | position editor: drawing board, palette, side, castling, en passant, clocks, FEN and opening search, validation and loss question | apply the position; cancel |
| `review_game` | start form; progress; accuracy, average loss, phases, chart, list of mistakes, opening exit | show a node; open the Engines page |
| `practice_openings` | choice of the repertoire; overview with due cards, gaps and difficult lines; training board with hints | show a position in the repertoire file; choose another repertoire |
| `find_games` | game, player and tournament lists with filters, sorting and endless scrolling | open a game |
| `explore_position` | moves played in the shown position in a database, with counts and results | play a move |
| `explore_online` | the same from master games or Lichess, with a filter and notable games | play a move; open a game; ask again |
| `probe_tablebase` | who wins an endgame with up to seven pieces, and where each move leads | play a move; ask again |
| `browse_databases` | databases with size and counts; create, import, export, remove, each with progress | show the games of a database |
| `insert_game` | dialog that asks for the database a game is saved into | save; cancel |
| `summarize_player` | results, ratings and openings of a player, beside the list of players | show the games; choose a speed |
| `find_fide_player` | entries of the rating list with the name of that player | ask; open the page at FIDE |
| `solve_puzzles` | filter; board, hints, solution, session result | open the puzzle's game position |
| `browse_files` | folder tree, search, create, rename, remove | open a file |
| `install_engine` | installed engines with options; add from file or catalogue | – |
| `paste_game` | dialog for PGN text, a FEN or a link, with the reason if nothing can be opened | open the text; cancel |
| `find_help` | rows on the settings page: where the data lies and where questions are answered | open the folder or the page |
| `check_update` | a row on the settings page: the running version and a newer one, asked for only on request | open the release page |
| `connect_account` | accounts, ratings, sign-in, download with progress | open the browser; load games into the database of the account; show them |

## Look

Kingfisher looks like the bird over the water. The rules behind the tokens in
`ui::apply_theme`:

- **Orange means "you are here".** `palette.current` marks the move the board shows, in the
  move list and in the review chart. Nothing else is orange.
- **One filled button per surface.** `ButtonKind::Primary` is the main action. The chosen one
  of several options is `ButtonKind::Chosen`, which is only tinted.
- **Blue text uses `accent_foreground`.** `accent` is a ground for light text and too dark as
  text in the dark theme.
- **The board and the moves come first.** Actions on a game are one row of icons below the
  moves; every icon names itself and its key in a hint.
- **Focus rings belong to the keyboard** (`focus_visible`), pressing answers at once
  (`active`), and controls never move because another one appears.
- **Everything grows with the chosen text size.** Text takes its size from `theme.text`; a height or
  width that holds text goes through `theme.grow`. Controls move below their text when there is no
  room beside it.
- **Failures speak the language of the window.** They name the cause and what helps, never the text
  of a system error alone.
- **Bars wrap, names are cut, numbers are not.** Paths are cut at their start, because they
  differ at their end.
