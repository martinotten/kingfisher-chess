//! Starts the program on a profile and drives it like a person: keys, clicks, looking, quitting.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext,
    WindowHandle,
};
use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::install_engine::InstalledEngines;
use kingfisher_app::open_game::Launch;
use kingfisher_app::run_engine::EngineBinary;
use kingfisher_desktop::build_window::build_services_with;
use kingfisher_desktop::connect_servers::Servers;
use kingfisher_desktop::forward_launch::queue_launch;
use kingfisher_desktop::start_runtime::{start_runtime, stop_runtime};
use kingfisher_ui::draw_board::{BoardGeometry, Orientation as BoardOrientation};
use kingfisher_ui::open_window::{Workspace, open_window};
use shakmaty::Square;
use tokio::runtime::{Handle, Runtime};

use crate::play_uci_engine::{ENGINE_NAME, engine_binary};

/// How long a journey waits for something a person would expect within a moment.
const PATIENCE: Duration = Duration::from_secs(20);

/// One run of the program, from its start to its end.
pub(crate) struct Program<'a> {
    cx: &'a TestAppContext,
    visual: VisualTestContext,
    runtime: Runtime,
    _window: WindowHandle<Workspace>,
}

/// Puts an engine binary at `path` on the list of installed engines of `profile`.
pub(crate) fn install_engine_at(profile: &Path, path: PathBuf, name: &str) -> String {
    let (store, _) = kingfisher_files::remember_choice::open(profile).expect("choices open");
    let mut engines = InstalledEngines::default();
    let id = engines
        .add(EngineBinary::new(path), name)
        .expect("engine is added")
        .id()
        .as_str()
        .to_owned();
    engines.save(&store).expect("engine list is stored");
    id
}

/// Puts the journey engine on the list of installed engines of `profile`.
pub(crate) fn install_engine(profile: &Path) -> String {
    let (store, _) = kingfisher_files::remember_choice::open(profile).expect("choices open");
    let mut engines = InstalledEngines::default();
    let id = engines
        .add(engine_binary(), ENGINE_NAME)
        .expect("engine is added")
        .id()
        .as_str()
        .to_owned();
    engines.save(&store).expect("engine list is stored");
    id
}

impl<'a> Program<'a> {
    /// Starts the program with the real adapters, as `kingfisher <paths>` does.
    pub(crate) async fn start(
        cx: &'a mut TestAppContext,
        profile: &Path,
        paths: &[PathBuf],
    ) -> Self {
        Self::start_with(cx, profile, paths, Servers::connect).await
    }

    /// Starts the program with the servers `connect` returns.
    pub(crate) async fn start_with(
        cx: &'a mut TestAppContext,
        profile: &Path,
        paths: &[PathBuf],
        connect: impl FnOnce(&NetworkPermission, &Handle) -> Servers,
    ) -> Self {
        cx.executor().allow_parking();
        let runtime = start_runtime().expect("runtime starts");
        let launch = Launch {
            paths: paths.to_vec(),
            ..Launch::default()
        };
        let (_, launches) = queue_launch(launch);
        let handle = runtime.handle().clone();
        let services = build_services_with(profile.to_path_buf(), launches, handle, connect);
        let window = open_window(&cx.to_async(), services)
            .await
            .expect("the window opens");
        let mut visual = VisualTestContext::from_window(window.into(), cx);
        visual.simulate_accessibility_activation();
        visual.update(|window, _| window.activate_window());
        Self {
            cx,
            visual,
            runtime,
            _window: window,
        }
    }

    /// Lets the program work for a moment and draws the window again.
    fn go_on(&mut self) {
        std::thread::sleep(Duration::from_millis(10));
        self.visual
            .executor()
            .advance_clock(Duration::from_millis(10));
        self.visual.run_until_parked();
        self.visual.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        self.visual.run_until_parked();
    }

    /// Waits until `check` holds; `what` names the missing thing in the failure.
    pub(crate) fn wait_until(&mut self, what: &str, mut check: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        while !check(self) {
            if start.elapsed() >= PATIENCE {
                panic!("waited in vain for: {what}\n{}", self.accessibility());
            }
            self.go_on();
        }
    }

    /// The page the program opened last in the browser.
    pub(crate) fn opened_url(&self) -> Option<String> {
        self.visual.opened_url()
    }

    /// Whether the element is on screen.
    pub(crate) fn shows(&mut self, element: &str) -> bool {
        self.visual.debug_bounds(name(element)).is_some()
    }

    /// Waits until the element is on screen.
    pub(crate) fn wait_for(&mut self, element: &str) {
        self.wait_until(element, |program| program.shows(element));
    }

    /// Waits for the element and clicks its middle.
    pub(crate) fn click(&mut self, element: &str) {
        self.wait_for(element);
        let bounds = self.visual.debug_bounds(name(element)).expect("just seen");
        self.visual
            .simulate_click(bounds.center(), Modifiers::none());
        self.go_on();
    }

    /// Waits for the element and clicks a button that may close the window.
    pub(crate) fn click_ending(&mut self, element: &str) {
        self.wait_for(element);
        let bounds = self.visual.debug_bounds(name(element)).expect("just seen");
        self.visual
            .simulate_click(bounds.center(), Modifiers::none());
        self.visual.run_until_parked();
    }

    /// Presses keys, separated by spaces.
    pub(crate) fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.go_on();
    }

    /// Puts something on the clipboard, as another program would.
    pub(crate) fn copy(&mut self, item: gpui::ClipboardItem) {
        self.visual.write_to_clipboard(item);
    }

    /// Types text into the focused control.
    pub(crate) fn type_text(&mut self, text: &str) {
        self.visual.simulate_input(text);
        self.go_on();
    }

    /// Presses the key that saves on this system.
    pub(crate) fn press_save(&mut self) {
        self.press(if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        });
    }

    /// Clicks an element twice, as a person opens a row.
    pub(crate) fn double_click(&mut self, element: &str) {
        self.wait_for(element);
        let bounds = self.visual.debug_bounds(name(element)).expect("just seen");
        for click_count in [1, 2] {
            self.visual.simulate_event(MouseDownEvent {
                position: bounds.center(),
                button: MouseButton::Left,
                click_count,
                ..MouseDownEvent::default()
            });
            self.visual.simulate_event(MouseUpEvent {
                position: bounds.center(),
                button: MouseButton::Left,
                click_count,
                ..MouseUpEvent::default()
            });
        }
        self.go_on();
    }

    /// Answers the open system dialog that asks for existing files.
    pub(crate) fn choose_files(&mut self, paths: Vec<PathBuf>) {
        self.wait_until("the file dialog", |program| {
            program.visual.did_prompt_for_paths()
        });
        self.visual.simulate_path_prompt_response(|_| Some(paths));
        self.go_on();
    }

    /// Answers the open system dialog that asks where to save.
    pub(crate) fn choose_new_file(&mut self, path: PathBuf) {
        self.wait_until("the save dialog", |program| {
            program.visual.did_prompt_for_new_path()
        });
        self.visual.simulate_new_path_selection(|_| Some(path));
        self.go_on();
    }

    /// Clicks one square of a board with White at the bottom.
    pub(crate) fn click_board_square(&mut self, square: &str) {
        self.click_square_seen_from(BoardOrientation::WhiteBottom, square);
    }

    /// Clicks one square of a board shown with `orientation`.
    pub(crate) fn click_square_seen_from(&mut self, orientation: BoardOrientation, square: &str) {
        self.wait_for("enter-move-hit");
        let board = self
            .visual
            .debug_bounds(name("enter-move-hit"))
            .expect("just seen");
        let geometry = BoardGeometry::new(f32::from(board.size.width), orientation);
        let square: Square = square.parse().expect("square");
        let (x, y) = geometry.square_center(square).expect("square centre");
        let point = gpui::point(board.origin.x + gpui::px(x), board.origin.y + gpui::px(y));
        self.visual.simulate_click(point, Modifiers::none());
        self.go_on();
    }

    /// Reads the accessibility tree of the window.
    pub(crate) fn accessibility(&mut self) -> String {
        self.visual.update(|window, _| window.refresh());
        self.visual
            .update(|window, _| window.debug_a11y_tree_json())
            .unwrap_or_default()
    }

    /// Ends the program abruptly without flushing the session.
    pub(crate) fn crash(self) {
        let Self {
            visual, runtime, ..
        } = self;
        let mut visual = visual;
        visual.update(|window, _| window.remove_window());
        visual.run_until_parked();
        stop_runtime(runtime);
    }

    /// Asks the window to close, as its close button does.
    pub(crate) fn ask_to_quit(&mut self) {
        self.visual.simulate_close();
        self.visual.run_until_parked();
    }

    /// Waits until the window is gone and ends the program.
    pub(crate) fn wait_for_end(self) {
        let Self {
            cx,
            visual,
            runtime,
            ..
        } = self;
        let start = Instant::now();
        while !cx.windows().is_empty() {
            assert!(start.elapsed() < PATIENCE, "the window stays open");
            std::thread::sleep(Duration::from_millis(10));
            visual.executor().advance_clock(Duration::from_millis(10));
            visual.run_until_parked();
        }
        stop_runtime(runtime);
    }
}

/// GPUI looks elements up by names that live as long as the program.
fn name(element: &str) -> &'static str {
    Box::leak(element.to_owned().into_boxed_str())
}
