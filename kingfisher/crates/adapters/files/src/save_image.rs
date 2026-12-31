//! Writes a picture of the board as SVG text or as PNG pixels.

use std::io;
use std::path::Path;

use kingfisher_app::save_image::{ImageKind, SaveImageError, SaveImagePort};
use resvg::{tiny_skia, usvg};

use crate::write_atomically::{Expected, WriteError, write_atomically};

#[cfg(test)]
mod tests;

/// Saves pictures on the local disk.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImageFiles;

impl SaveImagePort for ImageFiles {
    fn write_image(&self, path: &Path, svg: &str, kind: ImageKind) -> Result<(), SaveImageError> {
        let bytes = match kind {
            ImageKind::Svg => svg.as_bytes().to_vec(),
            ImageKind::Png => render_png(svg).map_err(SaveImageError::Failed)?,
        };
        write_atomically(path, &bytes, Expected::Any)
            .map(|_| ())
            .map_err(|error| write_error(path, &error))
    }
}

/// Paints the picture in its own size.
fn render_png(svg: &str) -> Result<Vec<u8>, String> {
    let tree =
        usvg::Tree::from_str(svg, &usvg::Options::default()).map_err(|error| error.to_string())?;
    let size = tree.size().to_int_size();
    let mut pixels = tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or_else(|| "the picture is too large".to_owned())?;
    resvg::render(
        &tree,
        tiny_skia::Transform::identity(),
        &mut pixels.as_mut(),
    );
    pixels.encode_png().map_err(|error| error.to_string())
}

fn write_error(path: &Path, error: &WriteError) -> SaveImageError {
    let kind = match error {
        WriteError::ReadOnly => io::ErrorKind::PermissionDenied,
        WriteError::Io(error) => error.kind(),
        _ => io::ErrorKind::Other,
    };
    match kind {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            SaveImageError::ReadOnly(path.to_path_buf())
        }
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            SaveImageError::DiskFull(path.to_path_buf())
        }
        _ => SaveImageError::Failed(error.to_string()),
    }
}
