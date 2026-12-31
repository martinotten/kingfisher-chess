//! Piece pictures with exactly as many pixels as the screen shows.
//!
//! GPUI draws an SVG image once, at twice the size written in its file, and stretches that. On a
//! HiDPI screen small files turn blurry and large ones rough.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use gpui::{
    App, DevicePixels, Global, ImageCacheError, ImageSource, Img, RenderImage, Styled, SvgSize,
    Window, img, px, size,
};
use shakmaty::Piece;

use super::choose_pieces::PieceSet;
use super::load_pieces::piece_image;

/// Sizes kept at once: boards, the piece palette and captured pieces, also on a second screen.
const KEPT_SIZES: usize = 8;

/// A piece as one set draws it.
type Figure = (PieceSet, Piece);

type Pictures = HashMap<Figure, Arc<RenderImage>>;

/// Drawn pictures by their side in device pixels, the size used last at the end.
#[derive(Default)]
struct DrawnPieces(VecDeque<(i32, Pictures)>);

impl Global for DrawnPieces {}

/// A piece in a square of `side` pixels.
pub fn piece_picture(set: PieceSet, piece: Piece, side: f32) -> Img {
    let source =
        move |window: &mut Window, cx: &mut App| Some(draw_piece((set, piece), side, window, cx));
    img(ImageSource::Custom(Arc::new(source))).size(px(side))
}

/// The largest length up to `side` that covers whole device pixels.
pub(super) fn fit_pixels(side: f32, scale: f32) -> f32 {
    (side * scale).floor() / scale
}

fn draw_piece(
    figure: Figure,
    side: f32,
    window: &mut Window,
    cx: &mut App,
) -> Result<Arc<RenderImage>, ImageCacheError> {
    let pixels = ((side * window.scale_factor()).round() as i32).max(1);
    let drawn = cx.default_global::<DrawnPieces>();
    drawn.use_size(pixels);
    if let Some(picture) = drawn.find(pixels, figure) {
        return Ok(picture);
    }
    let renderer = cx.svg_renderer();
    let parsed = renderer.parse_svg(piece_image(figure.0, figure.1).bytes())?;
    let exact = SvgSize::ExactSize(size(DevicePixels(pixels), DevicePixels(pixels)));
    let picture = renderer.render_parsed(&parsed, exact)?;
    let unused = cx
        .default_global::<DrawnPieces>()
        .keep(pixels, figure, Arc::clone(&picture));
    for old in unused {
        cx.drop_image(old, Some(window));
    }
    Ok(picture)
}

impl DrawnPieces {
    fn use_size(&mut self, pixels: i32) {
        if let Some(place) = self.0.iter().position(|(size, _)| *size == pixels)
            && let Some(used) = self.0.remove(place)
        {
            self.0.push_back(used);
        }
    }

    fn find(&self, pixels: i32, figure: Figure) -> Option<Arc<RenderImage>> {
        let (size, pictures) = self.0.back()?;
        (*size == pixels)
            .then(|| pictures.get(&figure).cloned())
            .flatten()
    }

    /// Stores a picture and returns those of a size that is no longer kept.
    fn keep(
        &mut self,
        pixels: i32,
        figure: Figure,
        picture: Arc<RenderImage>,
    ) -> Vec<Arc<RenderImage>> {
        match self.0.back_mut() {
            Some((size, pictures)) if *size == pixels => {
                pictures.insert(figure, picture);
            }
            _ => self
                .0
                .push_back((pixels, HashMap::from([(figure, picture)]))),
        }
        if self.0.len() <= KEPT_SIZES {
            return Vec::new();
        }
        let oldest = self.0.pop_front();
        oldest.map_or_else(Vec::new, |(_, pictures)| pictures.into_values().collect())
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use shakmaty::{Color, Role};

    use super::*;

    const KING: Piece = Piece {
        color: Color::White,
        role: Role::King,
    };

    fn sizes(cx: &App) -> Vec<i32> {
        let drawn = cx.global::<DrawnPieces>();
        drawn.0.iter().map(|(size, _)| *size).collect()
    }

    #[gpui::test]
    fn every_set_is_drawn_in_the_pixels_of_the_screen(cx: &mut TestAppContext) {
        let visual = cx.add_empty_window();
        visual.update(|window, cx| {
            let scale = window.scale_factor();
            assert_eq!(scale, 2.0);
            for set in PieceSet::ALL {
                let picture = draw_piece((set, KING), 66.5, window, cx).unwrap();
                let drawn = picture.size(0);
                assert_eq!((drawn.width.0, drawn.height.0), (133, 133), "{set:?}");
                let again = draw_piece((set, KING), 66.5, window, cx).unwrap();
                assert!(Arc::ptr_eq(&picture, &again));
            }
            assert_eq!(sizes(cx), [133]);
            let tiny = draw_piece((PieceSet::Cburnett, KING), 0.0, window, cx).unwrap();
            assert_eq!(tiny.size(0).width.0, 1);
        });
    }

    #[gpui::test]
    fn only_the_sizes_used_last_are_kept(cx: &mut TestAppContext) {
        let visual = cx.add_empty_window();
        visual.update(|window, cx| {
            let mut draw = |side: f32, cx: &mut App| {
                draw_piece((PieceSet::Cburnett, KING), side, window, cx).unwrap()
            };
            let first = draw(10.0, cx);
            for side in 11..18_u8 {
                draw(f32::from(side), cx);
            }
            assert!(Arc::ptr_eq(&first, &draw(10.0, cx)));
            draw(18.0, cx);
            assert_eq!(sizes(cx), [24, 26, 28, 30, 32, 34, 20, 36]);
            assert!(Arc::ptr_eq(&first, &draw(10.0, cx)));
        });
    }

    #[test]
    fn a_piece_covers_whole_device_pixels() {
        assert_eq!(fit_pixels(66.3, 2.0), 66.0);
        assert_eq!(fit_pixels(66.6, 2.0), 66.5);
        assert_eq!(fit_pixels(66.6, 1.0), 66.0);
        assert_eq!(fit_pixels(66.0, 1.5), 66.0);
    }
}
