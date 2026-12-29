//! Opens the empty Kingfisher window and provides its root view.

use std::fmt;

use gpui::{
    AppContext as _, AsyncApp, Bounds, Context, Render, Role, SharedString, TitlebarOptions,
    Window, WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, rgb, size,
};

const WINDOW_TITLE: &str = "Kingfisher";
const DEFAULT_WIDTH: f32 = 960.0;
const DEFAULT_HEIGHT: f32 = 640.0;
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 480.0;

/// The root view of the Kingfisher window.
pub struct KingfisherView;

impl Render for KingfisherView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("kingfisher")
            .role(Role::Application)
            .aria_label(WINDOW_TITLE)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xffffff))
            .child(
                div()
                    .text_xl()
                    .text_color(rgb(0x111111))
                    .child(WINDOW_TITLE),
            )
    }
}

/// The reason the Kingfisher window could not be opened.
#[derive(Debug)]
pub struct OpenWindowError {
    source: Box<dyn std::error::Error + Send + Sync + 'static>,
}

impl OpenWindowError {
    fn new(source: Box<dyn std::error::Error + Send + Sync + 'static>) -> Self {
        Self { source }
    }
}

impl fmt::Display for OpenWindowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "could not open the Kingfisher window: {}",
            self.source
        )
    }
}

impl std::error::Error for OpenWindowError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.source.as_ref())
    }
}

/// Opens the Kingfisher window with its title, initial size and minimum size.
///
/// # Errors
///
/// Returns [`OpenWindowError`] when GPUI cannot create the window.
pub async fn open_window(cx: &AsyncApp) -> Result<WindowHandle<KingfisherView>, OpenWindowError> {
    let bounds =
        cx.update(|cx| Bounds::centered(None, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)), cx));
    let mut options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    options.window_min_size = Some(size(px(MIN_WIDTH), px(MIN_HEIGHT)));
    options.titlebar = Some(TitlebarOptions {
        title: Some(SharedString::from(WINDOW_TITLE)),
        ..Default::default()
    });
    let opening = cx.open_window(options, |_, cx| cx.new(|_| KingfisherView));
    opening
        .await
        .map_err(|error| OpenWindowError::new(error.into()))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    use gpui::{
        Bounds, HeadlessAppContext, NoopTextSystem, TestAppContext, VisualTestContext, point, px,
        size,
    };

    use super::*;

    #[gpui::test]
    async fn opens_a_centred_window_with_the_kingfisher_root_view(cx: &mut TestAppContext) {
        let async_app = cx.to_async();
        let handle = open_window(&async_app).await.expect("the window opens");
        assert_eq!(cx.windows().len(), 1);
        assert!(handle.root(cx).is_ok(), "the root view is KingfisherView");

        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        let expected = Bounds::new(point(px(480.0), px(220.0)), size(px(960.0), px(640.0)));
        let actual = visual.update(|window, _| window.bounds());
        assert_eq!(actual, expected);
    }

    #[gpui::test]
    async fn renders_the_accessible_kingfisher_name_on_a_plain_background(cx: &mut TestAppContext) {
        let async_app = cx.to_async();
        let handle = open_window(&async_app).await.expect("the window opens");
        let mut visual = VisualTestContext::from_window(handle.into(), cx);
        visual.simulate_accessibility_activation();
        visual.update(|window, _| window.refresh());

        let tree = visual
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("the rendered frame exposes an accessibility tree");
        assert!(tree.contains("\"window_title\": \"Kingfisher\""), "{tree}");
        assert!(tree.contains("\"role\": \"Application\""), "{tree}");
        assert!(tree.contains("\"label\": \"Kingfisher\""), "{tree}");
    }

    #[gpui::test]
    fn reports_gpui_errors_when_the_window_cannot_open() {
        let mut app = HeadlessAppContext::with_platform(
            Arc::new(NoopTextSystem::new()),
            Arc::new(()),
            || Err(std::io::Error::other("renderer unavailable").into()),
        );
        let async_app = app.update(|cx| cx.to_async());
        let result = Rc::new(RefCell::new(None));
        let slot = Rc::clone(&result);
        app.foreground_executor()
            .spawn(async move {
                *slot.borrow_mut() = Some(open_window(&async_app).await);
            })
            .detach();
        app.run_until_parked();

        let error = result
            .borrow_mut()
            .take()
            .expect("open_window completed")
            .expect_err("the window fails to open");
        assert_eq!(
            error.to_string(),
            "could not open the Kingfisher window: renderer unavailable"
        );
        let source = std::error::Error::source(&error).expect("the GPUI error is kept as source");
        assert_eq!(source.to_string(), "renderer unavailable");
    }
}
