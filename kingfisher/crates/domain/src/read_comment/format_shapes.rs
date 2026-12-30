//! Shape markup and comment markup extraction.

use shakmaty::Square;

/// Colour of a highlighted square or arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShapeBrush {
    /// Green.
    Green,
    /// Red.
    Red,
    /// Yellow.
    Yellow,
    /// Blue.
    Blue,
}

impl ShapeBrush {
    /// The PGN markup letter for this brush.
    pub const fn code(self) -> char {
        match self {
            Self::Green => 'G',
            Self::Red => 'R',
            Self::Yellow => 'Y',
            Self::Blue => 'B',
        }
    }

    /// Parses a PGN markup brush letter.
    pub const fn from_code(code: char) -> Option<Self> {
        match code {
            'G' => Some(Self::Green),
            'R' => Some(Self::Red),
            'Y' => Some(Self::Yellow),
            'B' => Some(Self::Blue),
            _ => None,
        }
    }
}

/// A square highlight (circle) or arrow in a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shape {
    /// Starting square.
    pub from: Square,
    /// Target square for an arrow; `None` for a circle.
    pub to: Option<Square>,
    /// Colour of the shape.
    pub brush: ShapeBrush,
}

/// Replaces all shape commands in `comments` with one trailing markup comment.
pub fn replace_shapes(comments: &[String], shapes: &[Shape]) -> Vec<String> {
    let mut cleaned: Vec<String> = comments
        .iter()
        .map(|comment| remove_shape_markup(comment))
        .filter(|comment| !comment.is_empty())
        .collect();
    let markup = format_shapes(shapes);
    if !markup.is_empty() {
        cleaned.push(markup);
    }
    cleaned
}

fn remove_shape_markup(comment: &str) -> String {
    let mut rest = comment;
    let mut output = String::new();
    loop {
        let csl = rest.find("[%csl ");
        let cal = rest.find("[%cal ");
        let next = match (csl, cal) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        let Some(start) = next else {
            output.push_str(rest);
            break;
        };
        output.push_str(rest.get(..start).unwrap_or(""));
        let after = rest.get(start..).unwrap_or("");
        let Some(end) = after.find(']') else {
            output.push_str(after);
            break;
        };
        rest = after.get(end + 1..).unwrap_or("");
    }
    output.trim().to_string()
}

fn format_shapes(shapes: &[Shape]) -> String {
    let mut circles = Vec::new();
    let mut arrows = Vec::new();
    for shape in shapes {
        let code = shape_code(shape);
        if shape.to.is_some() {
            arrows.push(code);
        } else {
            circles.push(code);
        }
    }
    let mut parts = Vec::new();
    if !circles.is_empty() {
        parts.push(format!("[%csl {}]", circles.join(",")));
    }
    if !arrows.is_empty() {
        parts.push(format!("[%cal {}]", arrows.join(",")));
    }
    parts.join(" ")
}

fn shape_code(shape: &Shape) -> String {
    let mut code = String::new();
    code.push(shape.brush.code());
    code.push_str(&shape.from.to_string());
    if let Some(to) = shape.to {
        code.push_str(&to.to_string());
    }
    code
}

/// Collects complete `[%...]` markup tokens from a comment.
pub fn extract_markups(comment: &str) -> Vec<String> {
    let mut markups = Vec::new();
    let mut rest = comment;
    while let Some(start) = rest.find("[%") {
        let tail = rest.get(start + 2..).unwrap_or("");
        let Some((inside, after)) = tail.split_once(']') else {
            break;
        };
        markups.push(format!("[%{inside}]"));
        rest = after;
    }
    markups
}
