//! Save the shown board as an image file.

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Kind of image file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    /// Shapes that stay sharp at any size.
    Svg,
    /// Pixels, which every program can show.
    Png,
}

/// Why an image could not be saved.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SaveImageError {
    /// The file or its folder is read-only.
    #[error("the place is read-only: {}", .0.display())]
    ReadOnly(PathBuf),
    /// No space is left.
    #[error("the disk is full: {}", .0.display())]
    DiskFull(PathBuf),
    /// Anything else, in the words of the system.
    #[error("the image could not be saved: {0}")]
    Failed(String),
}

/// Writes image files.
pub trait SaveImagePort: Send + Sync {
    /// Writes the picture in `svg` to `path`, replacing an older file.
    fn write_image(&self, path: &Path, svg: &str, kind: ImageKind) -> Result<(), SaveImageError>;
}

/// One image to save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveImageRequest {
    /// The file the user named.
    pub path: PathBuf,
    /// The picture as an SVG document.
    pub svg: String,
}

impl SaveImageRequest {
    /// Saves the picture as what the file name says, and as PNG when it says nothing.
    ///
    /// # Errors
    ///
    /// Returns the failure of the port.
    pub fn run(&self, port: &Arc<dyn SaveImagePort>) -> Result<(), SaveImageError> {
        match image_kind(&self.path) {
            Some(kind) => port.write_image(&self.path, &self.svg, kind),
            None => {
                let mut name = self.path.clone().into_os_string();
                name.push(".png");
                port.write_image(Path::new(&name), &self.svg, ImageKind::Png)
            }
        }
    }
}

fn image_kind(path: &Path) -> Option<ImageKind> {
    let extension = path.extension()?.to_str()?;
    if extension.eq_ignore_ascii_case("svg") {
        Some(ImageKind::Svg)
    } else if extension.eq_ignore_ascii_case("png") {
        Some(ImageKind::Png)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Album(Mutex<Vec<(PathBuf, String, ImageKind)>>);

    impl SaveImagePort for Album {
        fn write_image(
            &self,
            path: &Path,
            svg: &str,
            kind: ImageKind,
        ) -> Result<(), SaveImageError> {
            let mut images = self.0.lock().unwrap();
            images.push((path.to_path_buf(), svg.to_owned(), kind));
            if images.len() > 1 {
                return Err(SaveImageError::DiskFull(path.to_path_buf()));
            }
            Ok(())
        }
    }

    #[test]
    fn the_name_decides_the_kind_and_png_is_the_default() {
        for (chosen, written, kind) in [
            ("/a/board.svg", "/a/board.svg", ImageKind::Svg),
            ("/a/board.SVG", "/a/board.SVG", ImageKind::Svg),
            ("/a/board.Png", "/a/board.Png", ImageKind::Png),
            ("/a/board", "/a/board.png", ImageKind::Png),
            ("/a/round 1.5", "/a/round 1.5.png", ImageKind::Png),
        ] {
            let album = Arc::new(Album::default());
            let port: Arc<dyn SaveImagePort> = album.clone();
            let request = SaveImageRequest {
                path: PathBuf::from(chosen),
                svg: "<svg/>".to_owned(),
            };
            assert_eq!(request.run(&port), Ok(()));
            let expected = (PathBuf::from(written), "<svg/>".to_owned(), kind);
            assert_eq!(*album.0.lock().unwrap(), [expected]);
            let full = SaveImageError::DiskFull(PathBuf::from(written));
            assert_eq!(request.run(&port), Err(full));
        }
    }
}
