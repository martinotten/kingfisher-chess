//! Texts that views keep and that still follow the language.

use std::rc::Rc;

use gpui::{App, SharedString};

use super::Language;

/// A text a view keeps, translated each time it is drawn.
///
/// A view outlives a change of the language. A finished string it kept would stay in the
/// old one.
#[derive(Clone)]
pub struct Words(Rc<dyn Fn(Language) -> SharedString>);

impl Words {
    /// Words written by `translate` for the language they are drawn in.
    pub fn new<T: Into<SharedString>>(translate: impl Fn(Language) -> T + 'static) -> Self {
        Self(Rc::new(move |language| translate(language).into()))
    }

    /// The text in the current language.
    pub fn text(&self, cx: &App) -> SharedString {
        (self.0)(Language::current(cx))
    }
}

/// The same text in every language, such as a number or a name.
impl From<&'static str> for Words {
    fn from(text: &'static str) -> Self {
        Self::new(move |_| text)
    }
}
