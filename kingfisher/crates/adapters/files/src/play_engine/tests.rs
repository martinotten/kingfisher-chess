use std::fs;
use std::path::Path;

use kingfisher_app::play_engine::{BookError, OpeningBookFiles};
use tempfile::tempdir;

use super::{FileOpeningBook, map_io};

#[test]
fn reads_utf8_text_and_measures_polyglot_files() {
    let dir = tempdir().unwrap();
    let text_path = dir.path().join("book.pgn");
    fs::write(&text_path, "[Event \"x\"]\n\n1. e4 *\n").unwrap();
    let book = FileOpeningBook;
    assert_eq!(
        book.read_text(&text_path).unwrap(),
        "[Event \"x\"]\n\n1. e4 *\n"
    );
    let bin_path = dir.path().join("book.bin");
    fs::write(&bin_path, [1_u8, 2, 3, 4, 5, 6, 7, 8, 9, 10]).unwrap();
    assert_eq!(book.polyglot_len(&bin_path).unwrap(), 10);
    assert_eq!(
        book.read_polyglot_chunk(&bin_path, 2, 4).unwrap(),
        vec![3, 4, 5, 6]
    );
    assert_eq!(
        book.read_polyglot_chunk(&bin_path, 8, 2).unwrap(),
        vec![9, 10]
    );
    assert!(
        book.read_polyglot_chunk(&bin_path, 0, 0)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn missing_paths_report_not_found_for_every_operation() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.pgn");
    let book = FileOpeningBook;
    assert!(matches!(
        book.read_text(&missing),
        Err(BookError::NotFound(_))
    ));
    assert!(matches!(
        book.polyglot_len(&missing),
        Err(BookError::NotFound(_))
    ));
    assert!(matches!(
        book.read_polyglot_chunk(&missing, 0, 16),
        Err(BookError::NotFound(_))
    ));
}

#[test]
fn directories_are_not_books() {
    let dir = tempdir().unwrap();
    let book = FileOpeningBook;
    assert!(matches!(
        book.read_text(dir.path()),
        Err(BookError::IsDirectory(_))
    ));
    assert!(matches!(
        book.polyglot_len(dir.path()),
        Err(BookError::IsDirectory(_))
    ));
    assert!(matches!(
        book.read_polyglot_chunk(dir.path(), 0, 16),
        Err(BookError::IsDirectory(_))
    ));
}

#[test]
fn invalid_utf8_is_reported_as_not_utf8() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bad.epd");
    fs::write(&path, [0xff_u8, 0xfe, 0xfd]).unwrap();
    assert!(matches!(
        FileOpeningBook.read_text(&path),
        Err(BookError::NotUtf8(_))
    ));
}

#[test]
fn reading_past_the_end_is_an_io_error() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("short.bin");
    fs::write(&path, [1_u8; 16]).unwrap();
    let error = FileOpeningBook
        .read_polyglot_chunk(&path, 0, 17)
        .unwrap_err();
    assert!(matches!(error, BookError::Io { .. }));
    let error = FileOpeningBook
        .read_polyglot_chunk(&path, 100, 16)
        .unwrap_err();
    assert!(matches!(error, BookError::Io { .. }));
}

#[cfg(unix)]
#[test]
fn a_socket_is_not_a_regular_file() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("book.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let error = FileOpeningBook.polyglot_len(&path).unwrap_err();
    assert!(matches!(error, BookError::NotAFile(_)));
    assert!(matches!(
        map_io(
            Path::new("x"),
            std::io::Error::from(std::io::ErrorKind::NotFound)
        ),
        BookError::NotFound(_)
    ));
    assert!(matches!(
        map_io(
            Path::new("x"),
            std::io::Error::from(std::io::ErrorKind::PermissionDenied)
        ),
        BookError::PermissionDenied(_)
    ));
}

#[test]
fn seeking_beyond_the_supported_range_reports_io_error() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("book.bin");
    fs::write(&path, [1_u8; 16]).unwrap();
    let error = FileOpeningBook
        .read_polyglot_chunk(&path, u64::MAX, 1)
        .unwrap_err();
    assert!(matches!(error, BookError::Io { .. }));
}

#[cfg(target_os = "linux")]
#[test]
fn a_readable_metadata_file_whose_read_fails_reports_io_error() {
    let error = FileOpeningBook
        .read_text(Path::new("/proc/self/mem"))
        .unwrap_err();
    assert!(matches!(error, BookError::Io { .. }));
}
