use std::fs;

use tempfile::tempdir;

use super::*;

/// A red page with a blue picture, itself an SVG, in its right half.
const PICTURE: &str = concat!(
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">"#,
    r##"<rect width="20" height="10" fill="#ff0000"/>"##,
    r#"<image x="10" width="10" height="10" href="data:image/svg+xml;base64,"#,
    // <svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><rect width="1" height="1" fill="#00f"/></svg>
    "PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxIiBoZWlnaHQ9IjEiPjxyZWN0IHdpZHRoPSIxIiBoZWlnaHQ9IjEiIGZpbGw9IiMwMGYiLz48L3N2Zz4=",
    r#""/></svg>"#,
);

#[test]
fn png_shows_the_picture_and_svg_keeps_its_text() {
    let folder = tempdir().unwrap();
    let png = folder.path().join("board.png");
    fs::write(&png, "an older file").unwrap();
    ImageFiles
        .write_image(&png, PICTURE, ImageKind::Png)
        .unwrap();
    let pixels = tiny_skia::Pixmap::load_png(&png).unwrap();
    assert_eq!((pixels.width(), pixels.height()), (20, 10));
    let colour = |x| {
        let pixel = pixels.pixel(x, 5).unwrap();
        (pixel.red(), pixel.green(), pixel.blue(), pixel.alpha())
    };
    assert_eq!(colour(4), (255, 0, 0, 255));
    assert_eq!(colour(15), (0, 0, 255, 255));

    let svg = folder.path().join("board.svg");
    ImageFiles
        .write_image(&svg, PICTURE, ImageKind::Svg)
        .unwrap();
    assert_eq!(fs::read_to_string(&svg).unwrap(), PICTURE);
}

#[test]
fn a_broken_picture_leaves_the_older_file_alone() {
    let folder = tempdir().unwrap();
    let png = folder.path().join("board.png");
    fs::write(&png, "an older file").unwrap();
    let result = ImageFiles.write_image(&png, "no picture", ImageKind::Png);
    assert!(matches!(result, Err(SaveImageError::Failed(_))));
    assert_eq!(fs::read_to_string(&png).unwrap(), "an older file");
}

#[test]
fn write_errors_say_what_is_wrong_with_the_place() {
    let path = Path::new("/a/board.png");
    let system = |kind| write_error(path, &WriteError::Io(io::Error::from(kind)));
    let read_only = SaveImageError::ReadOnly(path.to_path_buf());
    assert_eq!(write_error(path, &WriteError::ReadOnly), read_only);
    assert_eq!(system(io::ErrorKind::PermissionDenied), read_only);
    assert_eq!(system(io::ErrorKind::ReadOnlyFilesystem), read_only);
    let full = SaveImageError::DiskFull(path.to_path_buf());
    assert_eq!(system(io::ErrorKind::StorageFull), full);
    assert_eq!(system(io::ErrorKind::QuotaExceeded), full);
    let missing = system(io::ErrorKind::NotFound);
    assert!(matches!(missing, SaveImageError::Failed(_)));
}
