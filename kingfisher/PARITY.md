# What the old app can do and this one cannot yet

Compared with `docs/gpui/parity-checklist.md`, in the order of use. A line leaves this list when a
journey or a window test uses the feature.

## Daily use
- Native menu on macOS (application, file, edit, view, help).
- Premoves while the engine thinks: the board can queue one, the engine game does not use it yet.
- Board settings: piece sets, board images, moving pieces by click or drag, promotion without a
  question, animation, going through moves with the wheel, turning the board to the own colour.
- Notation with piece symbols or letters.
- Change keyboard shortcuts.

## Databases and training
- Delete single games, duplicates and empty games; reclaim space; edit title and description.
- Save a game into a database; collections.
- Player profile: results, ratings over time, openings.
- Download puzzle databases from a catalogue.

## Occasional use
- Save the board as an image (SVG, PNG).
- Cloud evaluations (Lichess, ChessDB) as engines.
- FIDE profile of a player; rating history of accounts.
- Recognise a position in a picture.
- Open the log, about dialog, clear saved data, welcome screen.
- Languages other than English and German.
- Links from the browser, one running instance, opening `.pgn` files from the file manager.

## Decided against
- Reading databases of En Croissant: games come in as PGN.
- Telemetry, 3D boards, spell checking (GPUI has none), installing updates from inside the app.
