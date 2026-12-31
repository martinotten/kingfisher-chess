# What the old app can do and this one cannot yet

Compared with `docs/gpui/parity-checklist.md`, in the order of use. A line leaves this list when a
journey or a window test uses the feature.

## Databases and training
- Export, copy or delete all games a search found.
- Player profile: results, ratings over time, openings.
- Download puzzle databases from a catalogue.

## Occasional use
- Snap drawn arrows to possible moves; clear drawings with a click; preview of an engine line on hover.
- Save the board as an image (SVG, PNG).
- FIDE profile of a player; rating history of accounts.
- Open the log, about dialog and help menu, clear saved data, welcome screen.
- French and Spanish, once the texts no longer change.
- Links from the browser, one running instance, opening `.pgn` files from the file manager.

## Decided against
- Reading databases of En Croissant: games come in as PGN.
- Telemetry, 3D boards, spell checking (GPUI has none), installing updates from inside the app.

## Left out on purpose
- Automatic saving into databases: trying moves in a reference game must not change it. “Save” does.
- Recognising a position in a picture, and cloud evaluations: not needed (decided 2026-12-31).
- The other languages of the old app: English, German, French and Spanish are enough to start.
- Deleting duplicate games: importing already skips a game the database has.
- Pictures as board background: the four colour pairs replace them.
- Piece sets with a non-commercial licence, which does not fit the GPL of this program.
