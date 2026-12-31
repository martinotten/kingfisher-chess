//! The places in the window and left-bar visibility.

/// A place in the window chosen from the left bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// The tabs, including the board and start page.
    Board,
    /// The Files page.
    Files,
    /// The databases page with catalogue and game search.
    Databases,
    /// The accounts on chess servers.
    Accounts,
    /// The Engines page.
    Engines,
    /// The Settings page.
    Settings,
}

impl Page {
    /// All places shown in the left bar in display order.
    pub const ALL: [Self; 6] = [
        Self::Board,
        Self::Files,
        Self::Databases,
        Self::Accounts,
        Self::Engines,
        Self::Settings,
    ];
}

/// Which page is shown and whether the left bar is visible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pages {
    page: Page,
    sidebar_visible: bool,
}

impl Default for Pages {
    fn default() -> Self {
        Self::new()
    }
}

impl Pages {
    /// Starts on the board with the left bar shown.
    pub fn new() -> Self {
        Self {
            page: Page::Board,
            sidebar_visible: true,
        }
    }

    /// The page currently shown.
    pub fn page(&self) -> Page {
        self.page
    }

    /// Whether the left bar is visible.
    pub fn sidebar_visible(&self) -> bool {
        self.sidebar_visible
    }

    /// Switches to `page`, returning whether the page changed.
    pub fn show(&mut self, page: Page) -> bool {
        let changed = self.page != page;
        self.page = page;
        changed
    }

    /// Shows or hides the left bar.
    pub fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
    }

    /// Sets the left-bar visibility after restoring it.
    pub fn set_sidebar_visible(&mut self, visible: bool) {
        self.sidebar_visible = visible;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_switch_and_sidebar_toggles() {
        let mut pages = Pages::new();
        assert_eq!(Pages::default(), pages);
        assert_eq!(pages.page(), Page::Board);
        assert!(pages.sidebar_visible());
        assert!(!pages.show(Page::Board));
        assert!(pages.show(Page::Files));
        assert_eq!(pages.page(), Page::Files);
        pages.toggle_sidebar();
        assert!(!pages.sidebar_visible());
        pages.set_sidebar_visible(true);
        assert!(pages.sidebar_visible());
    }

    #[test]
    fn every_page_can_be_shown() {
        let mut pages = Pages::new();
        for page in Page::ALL.into_iter().rev() {
            assert!(pages.show(page), "{page:?}");
            assert_eq!(pages.page(), page);
        }
        assert_eq!(Page::ALL.len(), 6);
    }
}
