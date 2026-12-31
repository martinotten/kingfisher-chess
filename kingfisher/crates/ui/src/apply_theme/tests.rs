use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Entity, Focusable, Modifiers, Render, TestAppContext, Window, div,
    prelude::*,
};

use super::render_button::Button;
use super::render_select::SelectOption;
use super::*;
use kingfisher_app::remember_choice::ChoiceStore;

fn assert_contrast(fg: gpui::Rgba, bg: gpui::Rgba, minimum: f32, label: &str) {
    let ratio = contrast_ratio(fg, bg);
    assert!(
        ratio >= minimum,
        "{label}: contrast {ratio:.2} below {minimum}"
    );
}

#[test]
fn settings_validate_the_base_font_size() {
    assert_eq!(
        ThemeSettings::try_new(ThemeMode::Light, Accent::Teal, MIN_FONT_SIZE),
        Ok(ThemeSettings {
            mode: ThemeMode::Light,
            accent: Accent::Teal,
            base_font_size: MIN_FONT_SIZE,
            board_colours: BoardColours::Walnut,
        })
    );
    assert!(ThemeSettings::try_new(ThemeMode::Dark, Accent::Blue, MAX_FONT_SIZE).is_ok());
    assert_eq!(
        ThemeSettings::try_new(ThemeMode::Dark, Accent::Blue, MIN_FONT_SIZE - 0.1),
        Err(ThemeError::FontSizeOutOfRange)
    );
    assert_eq!(
        ThemeSettings::try_new(ThemeMode::Dark, Accent::Blue, MAX_FONT_SIZE + 0.1),
        Err(ThemeError::FontSizeOutOfRange)
    );
    assert_eq!(
        ThemeError::FontSizeOutOfRange.to_string(),
        "font size out of range"
    );
    let defaults = ThemeSettings::default();
    assert_eq!(defaults.mode, ThemeMode::System);
    assert_eq!(defaults.accent, Accent::Blue);
    assert_eq!(defaults.base_font_size, DEFAULT_FONT_SIZE);
}

fn resolve(mode: ThemeMode, system_dark: bool) -> Theme {
    Theme::from_settings(
        ThemeSettings {
            mode,
            ..Default::default()
        },
        system_dark,
    )
}

#[test]
fn explicit_modes_ignore_the_system_preference() {
    let light = resolve(ThemeMode::Light, true);
    let dark = resolve(ThemeMode::Dark, false);
    assert_eq!(light.resolved, ResolvedTheme::Light);
    assert!(!light.is_dark());
    assert_eq!(dark.resolved, ResolvedTheme::Dark);
    assert!(dark.is_dark());
    assert_eq!(light.mode, ThemeMode::Light);
    assert_eq!(dark.mode, ThemeMode::Dark);
}

#[test]
fn system_mode_follows_the_system_preference() {
    assert_eq!(
        resolve(ThemeMode::System, true).resolved,
        ResolvedTheme::Dark
    );
    assert_eq!(
        resolve(ThemeMode::System, false).resolved,
        ResolvedTheme::Light
    );
    assert_eq!(Theme::default().resolved, ResolvedTheme::Light);
    assert_ne!(
        resolve(ThemeMode::Light, false).palette.background,
        resolve(ThemeMode::Dark, false).palette.background
    );
}

#[test]
fn spacing_and_radius_scales_are_stable() {
    let theme = resolve(ThemeMode::Light, false);
    assert_eq!(
        theme.spacing,
        Spacing {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 24.0
        }
    );
    assert_eq!(
        theme.radius,
        Radius {
            xs: 2.0,
            sm: 4.0,
            md: 8.0,
            lg: 12.0,
            full: 999.0
        }
    );
}

#[test]
fn text_scale_follows_the_base_font_size() {
    let theme = Theme::from_settings(
        ThemeSettings {
            base_font_size: 20.0,
            ..Default::default()
        },
        false,
    );
    assert_eq!(
        theme.text,
        TextSizes {
            xs: 18.0,
            sm: 19.0,
            md: 20.0,
            lg: 22.0,
            xl: 26.0
        }
    );
    let tiny = Theme::from_settings(
        ThemeSettings {
            base_font_size: MIN_FONT_SIZE,
            ..Default::default()
        },
        false,
    );
    assert_eq!(
        tiny.text,
        TextSizes {
            xs: 8.0,
            sm: 9.0,
            md: 10.0,
            lg: 12.0,
            xl: 16.0
        }
    );
    assert_eq!(theme.base_font_size, 20.0);
    assert_eq!(theme.accent, Accent::Blue);
}

#[test]
fn accent_choice_changes_only_accent_tokens() {
    let blue = palette_for(ResolvedTheme::Dark, Accent::Blue);
    let teal = palette_for(ResolvedTheme::Dark, Accent::Teal);
    let violet = palette_for(ResolvedTheme::Dark, Accent::Violet);
    assert_ne!(blue.accent, teal.accent);
    assert_ne!(teal.accent, violet.accent);
    assert_ne!(blue.accent_foreground, teal.accent_foreground);
    assert_eq!(blue.background, teal.background);
    let light_teal = palette_for(ResolvedTheme::Light, Accent::Teal);
    assert_ne!(light_teal.accent, teal.accent);
}

fn theme_for(resolved: ResolvedTheme, accent: Accent) -> Theme {
    let mode = match resolved {
        ResolvedTheme::Light => ThemeMode::Light,
        ResolvedTheme::Dark => ThemeMode::Dark,
    };
    Theme::from_settings(
        ThemeSettings {
            mode,
            accent,
            base_font_size: 14.0,
            ..Default::default()
        },
        false,
    )
}

fn assert_text_pairs(p: &Palette, resolved: ResolvedTheme) {
    for (name, background) in [
        ("background", p.background),
        ("panel", p.panel),
        ("panel_hover", p.panel_hover),
        ("danger_surface", p.danger_surface),
        ("success_surface", p.success_surface),
    ] {
        assert_contrast(
            p.text,
            background,
            4.5,
            &format!("{resolved:?} text/{name}"),
        );
    }
    for (name, background) in [
        ("background", p.background),
        ("panel", p.panel),
        ("panel_hover", p.panel_hover),
    ] {
        assert_contrast(
            p.muted_text,
            background,
            4.5,
            &format!("{resolved:?} muted/{name}"),
        );
        assert_contrast(
            p.accent_foreground,
            background,
            4.5,
            &format!("{resolved:?} accent/{name}"),
        );
        assert_contrast(
            p.danger,
            background,
            4.5,
            &format!("{resolved:?} danger/{name}"),
        );
        assert_contrast(
            p.success,
            background,
            4.5,
            &format!("{resolved:?} success/{name}"),
        );
    }
}

fn assert_status_pairs(p: &Palette) {
    assert_contrast(p.accent_text, p.accent, 4.5, "accent_text/accent");
    assert_contrast(
        p.accent_text,
        p.accent_hover,
        4.5,
        "accent_text/accent_hover",
    );
    assert_contrast(p.danger_text, p.danger, 4.5, "danger_text/danger");
    assert_contrast(
        p.danger_text,
        p.danger_hover,
        4.5,
        "danger_text/danger_hover",
    );
    assert_contrast(p.success_text, p.success, 4.5, "success_text/success");
    assert_contrast(
        p.selection_text,
        p.selection,
        4.5,
        "selection_text/selection",
    );
    assert_contrast(p.danger, p.danger_surface, 4.5, "danger/danger_surface");
    assert_contrast(p.success, p.success_surface, 4.5, "success/success_surface");
}

fn assert_focus_and_board_pairs(p: &Palette) {
    assert_contrast(p.focus_ring, p.background, 3.0, "focus_ring/background");
    assert_contrast(p.focus_ring, p.panel, 3.0, "focus_ring/panel");
    assert_contrast(
        p.board_coordinate_on_light,
        p.board_light,
        4.5,
        "board coord light",
    );
    assert_contrast(
        p.board_coordinate_on_dark,
        p.board_dark,
        4.5,
        "board coord dark",
    );
}

#[test]
fn every_semantic_text_pair_meets_wcag_aa_in_both_themes() {
    for resolved in [ResolvedTheme::Light, ResolvedTheme::Dark] {
        for accent in [Accent::Blue, Accent::Teal, Accent::Violet] {
            let p = theme_for(resolved, accent).palette;
            assert_text_pairs(&p, resolved);
            assert_status_pairs(&p);
            assert_focus_and_board_pairs(&p);
        }
    }
}

#[test]
fn contrast_math_matches_wcag_reference_values() {
    let black = gpui::rgb(0x000000);
    let white = gpui::rgb(0xFFFFFF);
    assert_eq!(relative_luminance(black), 0.0);
    assert!((relative_luminance(white) - 1.0).abs() < 1e-6);
    assert!((contrast_ratio(black, white) - 21.0).abs() < 1e-4);
    assert!((contrast_ratio(white, black) - 21.0).abs() < 1e-4);
    assert!((contrast_ratio(white, white) - 1.0).abs() < 1e-6);
}

#[test]
fn board_highlights_are_translucent_and_shapes_are_distinct() {
    for resolved in [ResolvedTheme::Light, ResolvedTheme::Dark] {
        let p = palette_for(resolved, Accent::Blue);
        for overlay in [
            p.board_last_move,
            p.board_selected,
            p.board_check,
            p.board_destination,
        ] {
            assert!(overlay.a > 0.0 && overlay.a < 1.0);
        }
        let shapes = [
            p.shape_green,
            p.shape_red,
            p.shape_yellow,
            p.shape_blue,
            p.shape_engine,
        ];
        for (index, left) in shapes.iter().enumerate() {
            for right in shapes.iter().skip(index + 1) {
                assert_ne!(left, right);
            }
        }
    }
}

#[gpui::test]
fn applying_a_theme_installs_the_global(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert_eq!(Theme::current(cx), Theme::default());
        let settings = ThemeSettings {
            mode: ThemeMode::Dark,
            accent: Accent::Violet,
            base_font_size: 18.0,
            ..Default::default()
        };
        apply_theme(cx, settings, false);
        let current = Theme::current(cx);
        assert_eq!(current.mode, ThemeMode::Dark);
        assert_eq!(current.accent, Accent::Violet);
        assert_eq!(current.base_font_size, 18.0);
        assert!(current.is_dark());
        assert_eq!(current.text.md, 18.0);
    });
}

#[derive(Default)]
struct Log {
    events: Vec<String>,
}

fn record(log: &Rc<RefCell<Log>>, event: &str) {
    log.borrow_mut().events.push(event.to_owned());
}

struct DemoView {
    log: Rc<RefCell<Log>>,
    select: Entity<Select>,
}

impl DemoView {
    fn new(cx: &mut Context<Self>) -> Self {
        let log = Rc::new(RefCell::new(Log::default()));
        let select_log = Rc::clone(&log);
        let select = cx.new(|cx| {
            Select::new(
                cx,
                "select",
                "Pick one",
                vec![
                    SelectOption::new("a", "Alpha"),
                    SelectOption::new("b", "Beta"),
                ],
            )
            .selected(Some(0))
            .on_select(move |index, _, _| {
                record(&select_log, &format!("select-{index}"));
            })
        });
        Self { log, select }
    }

    fn render_buttons(&self, cx: &mut Context<Self>) -> gpui::Div {
        let log = Rc::clone(&self.log);
        let click = move |name: &'static str, log: Rc<RefCell<Log>>| {
            move |_: &gpui::ClickEvent, _: &mut Window, _: &mut App| record(&log, name)
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                button(
                    "btn-primary",
                    "Save",
                    ButtonKind::Primary,
                    click("primary", Rc::clone(&log)),
                )
                .render(cx),
            )
            .child(
                button(
                    "btn-secondary",
                    "Cancel",
                    ButtonKind::Secondary,
                    click("secondary", Rc::clone(&log)),
                )
                .render(cx),
            )
            .child(
                button(
                    "btn-quiet",
                    "More",
                    ButtonKind::Quiet,
                    click("quiet", Rc::clone(&log)),
                )
                .render(cx),
            )
            .child(
                button(
                    "btn-danger",
                    "Delete",
                    ButtonKind::Danger,
                    click("danger", Rc::clone(&log)),
                )
                .render(cx),
            )
    }

    fn render_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let toggle_log = Rc::clone(&self.log);
        let icon_log = Rc::clone(&self.log);
        let checkbox = checkbox("checkbox", "Enable option", true, move |value, _, _| {
            record(&toggle_log, if value { "checked" } else { "unchecked" });
        })
        .render(cx);
        let icon = icon_button("btn-icon", "×", "Close panel", move |_, _, _| {
            record(&icon_log, "icon");
        })
        .render(cx);
        div().flex().flex_col().gap_2().child(checkbox).child(icon)
    }

    fn render_choices(&self, cx: &mut Context<Self>) -> gpui::Div {
        let tab_log = Rc::clone(&self.log);
        let row_log = Rc::clone(&self.log);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(panel_header(cx, "panel-header", "Panel"))
            .child(
                tab_strip_item("tab-one", "First", true, move |_, _| {
                    record(&tab_log, "tab");
                })
                .render(cx),
            )
            .child(
                list_row("row-one", "Row", false, move |_, _, _| {
                    record(&row_log, "row");
                })
                .render(cx),
            )
            .child(self.select.clone())
    }

    fn render_feedback(&self, cx: &mut Context<Self>) -> gpui::Div {
        let log = Rc::clone(&self.log);
        let dismiss_log = Rc::clone(&self.log);
        let click = move |name: &'static str, log: Rc<RefCell<Log>>| {
            move |_: &gpui::ClickEvent, _: &mut Window, _: &mut App| record(&log, name)
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(progress_bar(cx, "progress", "Loading", 0.5))
            .child(
                EmptyState::new("empty", "Nothing here", "Add an item to start")
                    .action(
                        button(
                            "empty-action",
                            "Add",
                            ButtonKind::Primary,
                            click("add", Rc::clone(&log)),
                        )
                        .render(cx),
                    )
                    .render(cx),
            )
            .child(error_notice(
                cx,
                "error",
                "Something failed",
                Some(
                    Rc::new(move |_: &mut Window, _: &mut App| record(&dismiss_log, "dismiss"))
                        as DismissHandler,
                ),
            ))
    }
}

impl Render for DemoView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons = self.render_buttons(cx);
        let controls = self.render_controls(cx);
        let choices = self.render_choices(cx);
        let feedback = self.render_feedback(cx);
        div()
            .id("demo-root")
            .flex()
            .flex_col()
            .gap_2()
            .bg(Theme::current(cx).palette.background)
            .child(buttons)
            .child(controls)
            .child(choices)
            .child(feedback)
    }
}

fn install_theme(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
}

fn draw(visual: &mut gpui::VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

#[gpui::test]
async fn controls_expose_roles_labels_and_minimum_hit_sizes(cx: &mut TestAppContext) {
    install_theme(cx);
    let (_view, visual) = cx.add_window_view(|_, cx| DemoView::new(cx));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("a11y tree");
    for expected in [
        "\"role\": \"Heading\"",
        "\"role\": \"Button\"",
        "\"role\": \"CheckBox\"",
        "\"role\": \"Tab\"",
        "\"role\": \"ListItem\"",
        "\"role\": \"ComboBox\"",
        "\"role\": \"ProgressIndicator\"",
        "\"role\": \"Alert\"",
        "\"label\": \"Save\"",
        "\"label\": \"Close panel\"",
        "\"label\": \"Pick one\"",
        "\"label\": \"Something failed\"",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    for id in [
        "btn-primary",
        "btn-secondary",
        "btn-quiet",
        "btn-danger",
        "btn-icon",
        "checkbox",
        "tab-one",
        "row-one",
        "select",
    ] {
        let bounds = visual
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("{id} has bounds"));
        assert!(f32::from(bounds.size.width) >= 24.0, "{id} width");
        assert!(f32::from(bounds.size.height) >= 24.0, "{id} height");
    }
}

struct ButtonView {
    log: Rc<RefCell<Log>>,
}

impl Render for ButtonView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = Rc::clone(&self.log);
        div().id("button-root").size_full().child(
            button(
                "only-button",
                "Press",
                ButtonKind::Primary,
                move |_, _, _| {
                    record(&log, "clicked");
                },
            )
            .render(cx),
        )
    }
}

#[gpui::test]
async fn clicking_a_button_runs_the_handler(cx: &mut TestAppContext) {
    install_theme(cx);
    let log = Rc::new(RefCell::new(Log::default()));
    let (_view, visual) = cx.add_window_view(|_, _| ButtonView {
        log: Rc::clone(&log),
    });
    let bounds = visual.debug_bounds("only-button").expect("button bounds");
    visual.simulate_click(bounds.center(), Modifiers::default());
    assert_eq!(log.borrow().events, vec!["clicked"]);
}

#[gpui::test]
async fn enter_and_space_activate_a_focused_button(cx: &mut TestAppContext) {
    install_theme(cx);
    let log = Rc::new(RefCell::new(Log::default()));
    let (_view, visual) = cx.add_window_view(|_, _| ButtonView {
        log: Rc::clone(&log),
    });
    visual.update(|window, cx| {
        window.focus_next(cx);
        assert!(window.focused(cx).is_some());
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("enter");
    assert_eq!(log.borrow().events, vec!["clicked"]);
    log.borrow_mut().events.clear();
    visual.simulate_keystrokes("space");
    assert_eq!(log.borrow().events, vec!["clicked"]);
}

#[gpui::test]
async fn icon_button_shows_symbol_but_announces_its_label(cx: &mut TestAppContext) {
    install_theme(cx);
    struct IconView {
        log: Rc<RefCell<Log>>,
    }
    impl Render for IconView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let log = Rc::clone(&self.log);
            div().id("icon-root").size_full().child(
                icon_button("icon", "×", "Remove item", move |_, _, _| {
                    record(&log, "icon")
                })
                .render(cx),
            )
        }
    }
    let log = Rc::new(RefCell::new(Log::default()));
    let (_view, visual) = cx.add_window_view(|_, _| IconView {
        log: Rc::clone(&log),
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("\"label\": \"Remove item\""), "{tree}");
    assert!(tree.contains("\"role\": \"Button\""), "{tree}");
    let bounds = visual.debug_bounds("icon").expect("icon bounds");
    visual.simulate_click(bounds.center(), Modifiers::default());
    assert_eq!(log.borrow().events, vec!["icon"]);
}

#[gpui::test]
async fn checkbox_and_rows_and_tabs_run_handlers(cx: &mut TestAppContext) {
    install_theme(cx);
    let log = Rc::new(RefCell::new(Log::default()));
    struct RowView {
        log: Rc<RefCell<Log>>,
    }
    impl Render for RowView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let toggle = Rc::clone(&self.log);
            let tab = Rc::clone(&self.log);
            let row = Rc::clone(&self.log);
            div()
                .id("row-root")
                .flex()
                .flex_col()
                .size_full()
                .child(
                    checkbox("check", "Check", false, move |value, _, _| {
                        record(&toggle, if value { "on" } else { "off" });
                    })
                    .render(cx),
                )
                .child(
                    tab_strip_item("tab", "Tab", false, move |_, _| record(&tab, "tab")).render(cx),
                )
                .child(list_row("row", "Row", true, move |_, _, _| record(&row, "row")).render(cx))
        }
    }
    let (_view, visual) = cx.add_window_view(|_, _| RowView {
        log: Rc::clone(&log),
    });
    for (id, expected) in [("check", "on"), ("tab", "tab"), ("row", "row")] {
        let bounds = visual
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("{id} bounds"));
        visual.simulate_click(bounds.center(), Modifiers::default());
        assert_eq!(
            log.borrow().events.last().map(String::as_str),
            Some(expected)
        );
    }
    log.borrow_mut().events.clear();
    visual.update(|window, cx| {
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("space");
    assert_eq!(log.borrow().events, vec!["on"]);
}

struct SelectView {
    select: Entity<Select>,
}

impl Render for SelectView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("select-root")
            .size_full()
            .child(self.select.clone())
    }
}

fn select_fixture(
    cx: &mut TestAppContext,
    chosen: Rc<RefCell<Vec<usize>>>,
) -> (Entity<SelectView>, &mut gpui::VisualTestContext) {
    install_theme(cx);
    cx.add_window_view(|_, cx| {
        let select = cx.new(|cx| {
            Select::new(
                cx,
                "select",
                "Pick one",
                vec![
                    SelectOption::new("a", "Alpha"),
                    SelectOption::new("b", "Beta"),
                    SelectOption::new("c", "Gamma"),
                ],
            )
            .selected(Some(0))
            .on_select(move |index, _, _| chosen.borrow_mut().push(index))
        });
        SelectView { select }
    })
}

fn focus_select(view: &Entity<SelectView>, visual: &mut gpui::VisualTestContext) {
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.select.update(cx, |select, cx| {
                select.focus(window, cx);
            });
        });
    });
}

#[gpui::test]
async fn select_keyboard_navigation_opens_and_chooses(cx: &mut TestAppContext) {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let (view, visual) = select_fixture(cx, Rc::clone(&chosen));
    assert!(!visual.read(|cx| view.read(cx).select.read(cx).is_open()));
    focus_select(&view, visual);
    visual.simulate_keystrokes("down");
    assert!(visual.read(|cx| view.read(cx).select.read(cx).is_open()));
    visual.simulate_keystrokes("down");
    visual.simulate_keystrokes("enter");
    assert_eq!(*chosen.borrow(), vec![1]);
    assert!(!visual.read(|cx| view.read(cx).select.read(cx).is_open()));
    visual.simulate_keystrokes("down up up enter");
    assert_eq!(*chosen.borrow(), vec![1, 2]);
}

#[gpui::test]
async fn select_mouse_click_opens_chooses_and_escape_closes(cx: &mut TestAppContext) {
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let (view, visual) = select_fixture(cx, Rc::clone(&chosen));
    let bounds = visual.debug_bounds("select").expect("select bounds");
    visual.simulate_click(bounds.center(), Modifiers::default());
    assert!(visual.read(|cx| view.read(cx).select.read(cx).is_open()));
    visual.simulate_keystrokes("escape");
    assert!(!visual.read(|cx| view.read(cx).select.read(cx).is_open()));
    visual.simulate_click(bounds.center(), Modifiers::default());
    let option = visual
        .debug_bounds("select-option-0")
        .expect("option bounds");
    visual.simulate_click(option.center(), Modifiers::default());
    assert_eq!(*chosen.borrow(), vec![0]);
    assert!(!visual.read(|cx| view.read(cx).select.read(cx).is_open()));
}

#[gpui::test]
async fn checkbox_updates_its_state_and_reports_checked(cx: &mut TestAppContext) {
    install_theme(cx);
    struct ToggleView {
        checked: bool,
    }
    impl Render for ToggleView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().id("toggle-root").size_full().child(
                Checkbox::new("toggle", "Toggle", self.checked)
                    .on_toggle(cx.processor(|this, value, _window, cx| {
                        this.checked = value;
                        cx.notify();
                    }))
                    .render(cx),
            )
        }
    }
    let (view, visual) = cx.add_window_view(|_, _| ToggleView { checked: false });
    let bounds = visual.debug_bounds("toggle").expect("bounds");
    visual.simulate_click(bounds.center(), Modifiers::default());
    assert!(visual.read(|cx| view.read(cx).checked));
    visual.update(|window, cx| {
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("space");
    assert!(!visual.read(|cx| view.read(cx).checked));
}

struct DialogView {
    dialog: Entity<Dialog>,
}

impl Render for DialogView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("dialog-root")
            .size_full()
            .child(self.dialog.clone())
    }
}

fn dialog_fixture(
    cx: &mut TestAppContext,
    closed: Rc<RefCell<usize>>,
) -> (Entity<DialogView>, &mut gpui::VisualTestContext) {
    install_theme(cx);
    let (view, visual) = cx.add_window_view(|_, cx| {
        let dialog = cx.new(|cx| {
            Dialog::new(cx, "dialog", "Confirm")
                .on_close(move |_, _| *closed.borrow_mut() += 1)
                .content(|_, cx| {
                    Button::new("dialog-action", "Apply", ButtonKind::Primary)
                        .render(cx)
                        .into_any_element()
                })
        });
        DialogView { dialog }
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.dialog
                .update(cx, |dialog, cx| dialog.focus(window, cx));
        });
    });
    (view, visual)
}

fn focus_inside_dialog(view: &Entity<DialogView>, visual: &mut gpui::VisualTestContext) -> bool {
    visual.update(|window, cx| {
        let handle = view.read(cx).dialog.read(cx).focus_handle(cx);
        window
            .focused(cx)
            .is_some_and(|focused| handle.contains(&focused, window))
    })
}

#[gpui::test]
async fn dialog_traps_focus_on_tab_and_shift_tab(cx: &mut TestAppContext) {
    let closed = Rc::new(RefCell::new(0usize));
    let (view, visual) = dialog_fixture(cx, closed);
    for _ in 0..5 {
        visual.simulate_keystrokes("tab");
        assert!(focus_inside_dialog(&view, visual), "tab stayed inside");
    }
    for _ in 0..4 {
        visual.simulate_keystrokes("shift-tab");
        assert!(
            focus_inside_dialog(&view, visual),
            "shift-tab stayed inside"
        );
    }
}

fn focus_inside_opener_dialog(
    view: &Entity<OpenerDialogView>,
    visual: &mut gpui::VisualTestContext,
) -> bool {
    visual.update(|window, cx| {
        let handle = view.read(cx).dialog.read(cx).focus_handle(cx);
        window
            .focused(cx)
            .is_some_and(|focused| handle.contains(&focused, window))
    })
}

#[gpui::test]
async fn dialog_wraps_focus_at_both_ends_with_an_opener_present(cx: &mut TestAppContext) {
    install_theme(cx);
    let closed = Rc::new(RefCell::new(0usize));
    let closed_log = Rc::clone(&closed);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let dialog = cx.new(|cx| {
            Dialog::new(cx, "wrap-dialog", "Confirm")
                .on_close(move |_, _| *closed_log.borrow_mut() += 1)
                .content(|_, cx| {
                    Button::new("wrap-action", "Apply", ButtonKind::Primary)
                        .render(cx)
                        .into_any_element()
                })
        });
        OpenerDialogView { dialog }
    });
    let opener = visual.debug_bounds("opener").expect("opener");
    visual.simulate_click(opener.center(), Modifiers::default());
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.dialog
                .update(cx, |dialog, cx| dialog.focus(window, cx));
        });
    });
    for _ in 0..6 {
        visual.simulate_keystrokes("tab");
        assert!(focus_inside_opener_dialog(&view, visual));
    }
    for _ in 0..6 {
        visual.simulate_keystrokes("shift-tab");
        assert!(focus_inside_opener_dialog(&view, visual));
    }
    visual.simulate_keystrokes("escape");
    assert_eq!(*closed.borrow(), 1);
}

fn many_dialog_actions(log: &Rc<RefCell<Option<usize>>>, cx: &mut App) -> AnyElement {
    let mut column = div().id("many-actions").flex().flex_col();
    for index in 0..66 {
        let log = Rc::clone(log);
        let action = Button::new(
            format!("many-{index}"),
            format!("Action {index}"),
            ButtonKind::Secondary,
        )
        .on_click(move |_, _, _| *log.borrow_mut() = Some(index))
        .render(cx);
        column = column.child(action);
    }
    column.into_any_element()
}

#[gpui::test]
async fn dialog_focus_returns_to_start_after_more_than_64_controls(cx: &mut TestAppContext) {
    install_theme(cx);
    let clicked = Rc::new(RefCell::new(None));
    let clicked_log = Rc::clone(&clicked);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let dialog = cx.new(|cx| {
            let content_log = Rc::clone(&clicked_log);
            Dialog::new(cx, "deep-dialog", "Deep")
                .content(move |_, cx| many_dialog_actions(&content_log, cx))
        });
        OpenerDialogView { dialog }
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.dialog
                .update(cx, |dialog, cx| dialog.focus(window, cx));
        });
    });
    visual.simulate_keystrokes("shift-tab");
    assert!(focus_inside_opener_dialog(&view, visual));
    visual.simulate_keystrokes("enter");
    assert_eq!(*clicked.borrow(), Some(65));
}

#[gpui::test]
async fn dialog_has_role_closes_on_escape_and_close_button(cx: &mut TestAppContext) {
    let closed = Rc::new(RefCell::new(0usize));
    let (_view, visual) = dialog_fixture(cx, Rc::clone(&closed));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("\"role\": \"Dialog\""), "{tree}");
    assert!(tree.contains("\"label\": \"Confirm\""), "{tree}");
    visual.simulate_keystrokes("escape");
    assert_eq!(*closed.borrow(), 1);
    let close = visual.debug_bounds("dialog-close").expect("close bounds");
    visual.simulate_click(close.center(), Modifiers::default());
    assert_eq!(*closed.borrow(), 2);
}

#[gpui::test]
async fn tooltip_reveals_its_text_on_hover(cx: &mut TestAppContext) {
    install_theme(cx);
    struct TipView {
        tooltip: Entity<Tooltip>,
    }
    impl Render for TipView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().id("tip-root").size_full().child(self.tooltip.clone())
        }
    }
    let (view, visual) = cx.add_window_view(|_, cx| {
        let tooltip = cx.new(|cx| {
            Tooltip::new(cx, "tip", "Helpful hint").child(|_, cx| {
                Button::new("tip-button", "Hover me", ButtonKind::Secondary)
                    .render(cx)
                    .into_any_element()
            })
        });
        TipView { tooltip }
    });
    visual.update(|window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(1000.0), gpui::px(1000.0)), cx)
    });
    draw(visual);
    assert!(!visual.read(|cx| view.read(cx).tooltip.read(cx).is_shown()));
    let bounds = visual.debug_bounds("tip").expect("tooltip bounds");
    assert!(f32::from(bounds.size.width) > 0.0 && f32::from(bounds.size.height) > 0.0);
    visual.update(|window, cx| window.simulate_mouse_move(bounds.center(), cx));
    draw(visual);
    assert!(visual.read(|cx| view.read(cx).tooltip.read(cx).is_shown()));
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("\"role\": \"Tooltip\""), "{tree}");
    assert!(tree.contains("\"label\": \"Helpful hint\""), "{tree}");
    visual.update(|window, cx| {
        window.simulate_mouse_move(gpui::point(gpui::px(1000.0), gpui::px(1000.0)), cx)
    });
    draw(visual);
    assert!(!visual.read(|cx| view.read(cx).tooltip.read(cx).is_shown()));
}

#[gpui::test]
async fn error_notice_dismisses_and_progress_and_empty_state_render(cx: &mut TestAppContext) {
    install_theme(cx);
    let dismissed = Rc::new(RefCell::new(false));
    let dismissed_for_notice = Rc::clone(&dismissed);
    struct NoticeView {
        dismissed: Rc<RefCell<bool>>,
    }
    impl Render for NoticeView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let flag = Rc::clone(&self.dismissed);
            div()
                .id("notice-root")
                .flex()
                .flex_col()
                .size_full()
                .child(error_notice(
                    cx,
                    "notice",
                    "Failed to load",
                    Some(
                        Rc::new(move |_: &mut Window, _: &mut App| *flag.borrow_mut() = true)
                            as DismissHandler,
                    ),
                ))
                .child(progress_bar(cx, "progress", "Working", 2.0))
                .child(EmptyState::new("empty", "No games", "Open a PGN file").render(cx))
        }
    }
    let (_view, visual) = cx.add_window_view(|_, _| NoticeView {
        dismissed: Rc::clone(&dismissed_for_notice),
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("\"role\": \"Alert\""), "{tree}");
    assert!(tree.contains("\"label\": \"Failed to load\""), "{tree}");
    assert!(tree.contains("\"role\": \"ProgressIndicator\""), "{tree}");
    assert!(tree.contains("\"label\": \"Working\""), "{tree}");
    assert!(tree.contains("\"label\": \"No games\""), "{tree}");
    let dismiss = visual
        .debug_bounds("notice-dismiss")
        .expect("dismiss bounds");
    visual.simulate_click(dismiss.center(), Modifiers::default());
    assert!(*dismissed.borrow());
}

#[gpui::test]
async fn error_notice_without_dismiss_handler_has_no_button(cx: &mut TestAppContext) {
    install_theme(cx);
    struct PlainView;
    impl Render for PlainView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().id("plain-root").size_full().child(error_notice(
                cx,
                "plain-error",
                "Broken",
                None,
            ))
        }
    }
    let (_view, visual) = cx.add_window_view(|_, _| PlainView);
    assert!(visual.debug_bounds("plain-error-dismiss").is_none());
}

#[gpui::test]
async fn buttons_without_handlers_render_safely(cx: &mut TestAppContext) {
    install_theme(cx);
    struct BareView;
    impl Render for BareView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            let theme = Theme::current(_cx);
            div()
                .id("bare-root")
                .size_full()
                .bg(theme.palette.background)
                .child(Button::new("bare-primary", "Bare", ButtonKind::Primary).render(_cx))
        }
    }
    let (_view, visual) = cx.add_window_view(|_, _| BareView);
    let bounds = visual.debug_bounds("bare-primary").expect("bounds");
    visual.simulate_click(bounds.center(), Modifiers::default());
}

struct RowKeyboardView {
    log: Rc<RefCell<Log>>,
}

impl Render for RowKeyboardView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row_log = Rc::clone(&self.log);
        let tab_log = Rc::clone(&self.log);
        div()
            .id("row-keyboard-root")
            .flex()
            .flex_col()
            .size_full()
            .child(
                list_row("kb-row", "Row", false, move |_, _, _| {
                    record(&row_log, "row")
                })
                .render(cx),
            )
            .child(
                tab_strip_item("kb-tab", "Tab", false, move |_, _| record(&tab_log, "tab"))
                    .render(cx),
            )
            .child(ListRow::new("bare-row", "Bare row", false).render(cx))
            .child(TabStripItem::new("bare-tab", "Bare tab", false).render(cx))
    }
}

#[gpui::test]
async fn list_rows_and_tabs_activate_with_keyboard_and_ignore_other_keys(cx: &mut TestAppContext) {
    install_theme(cx);
    let log = Rc::new(RefCell::new(Log::default()));
    let (_view, visual) = cx.add_window_view(|_, _| RowKeyboardView {
        log: Rc::clone(&log),
    });
    visual.update(|window, cx| {
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("x");
    assert!(log.borrow().events.is_empty());
    visual.simulate_keystrokes("space");
    assert_eq!(log.borrow().events, vec!["row"]);
    visual.update(|window, cx| {
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("space");
    assert_eq!(log.borrow().events, vec!["row", "tab"]);
    visual.update(|window, cx| {
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("space");
    assert_eq!(log.borrow().events.len(), 2);
}

#[gpui::test]
async fn bare_tab_ignores_keys_and_clicks_without_a_handler(cx: &mut TestAppContext) {
    install_theme(cx);
    let (_view, visual) = cx.add_window_view(|_, _| BareControlsView);
    visual.update(|window, cx| {
        window.focus_next(cx);
        window.focus_next(cx);
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("x space");
    let tab = visual.debug_bounds("bare-tab").expect("tab bounds");
    visual.simulate_click(tab.center(), Modifiers::default());
}

struct BareControlsView;

impl Render for BareControlsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("bare-controls-root")
            .flex()
            .flex_col()
            .size_full()
            .child(Checkbox::new("bare-check", "Check", true).render(cx))
            .child(Button::new("bare-button", "Button", ButtonKind::Quiet).render(cx))
            .child(TabStripItem::new("bare-tab", "Bare tab", false).render(cx))
    }
}

#[gpui::test]
async fn bare_checkbox_and_button_accept_input_without_handlers(cx: &mut TestAppContext) {
    install_theme(cx);
    let (_view, visual) = cx.add_window_view(|_, _| BareControlsView);
    visual.update(|window, cx| {
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("x space");
    let checkbox = visual.debug_bounds("bare-check").expect("checkbox bounds");
    visual.simulate_click(checkbox.center(), Modifiers::default());
    visual.update(|window, cx| {
        window.focus_next(cx);
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_keystrokes("space");
    let button = visual.debug_bounds("bare-button").expect("button bounds");
    visual.simulate_click(button.center(), Modifiers::default());
}

#[gpui::test]
async fn dialog_without_close_handler_ignores_other_keys_and_exposes_focus(
    cx: &mut TestAppContext,
) {
    install_theme(cx);
    struct BareDialogView {
        dialog: Entity<Dialog>,
    }
    impl Render for BareDialogView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("bare-dialog-root")
                .size_full()
                .child(self.dialog.clone())
        }
    }
    let (view, visual) = cx.add_window_view(|_, cx| BareDialogView {
        dialog: cx.new(|cx| Dialog::new(cx, "bare-dialog", "Bare")),
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.dialog
                .update(cx, |dialog, cx| dialog.focus(window, cx));
        });
    });
    visual.simulate_keystrokes("a escape");
    let handle = visual.read(|cx| view.read(cx).dialog.read(cx).focus_handle(cx));
    assert!(visual.update(|window, _| handle.is_rendered(window)));
}

#[gpui::test]
async fn select_edge_cases_ignore_empty_options(cx: &mut TestAppContext) {
    install_theme(cx);
    struct EdgeSelectView {
        select: Entity<Select>,
    }
    impl Render for EdgeSelectView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("edge-select-root")
                .size_full()
                .child(self.select.clone())
        }
    }
    let (view, visual) = cx.add_window_view(|_, cx| EdgeSelectView {
        select: cx.new(|cx| Select::new(cx, "empty-select", "Empty", Vec::new()).selected(Some(3))),
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.select
                .update(cx, |select, cx| select.focus(window, cx));
        });
    });
    visual.simulate_keystrokes("down");
    visual.simulate_keystrokes("escape");
    assert!(!visual.read(|cx| view.read(cx).select.read(cx).is_open()));
}

#[gpui::test]
async fn select_without_callback_chooses_and_exposes_focus(cx: &mut TestAppContext) {
    install_theme(cx);
    struct CallbacklessSelectView {
        select: Entity<Select>,
    }
    impl Render for CallbacklessSelectView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("callbackless-root")
                .size_full()
                .child(self.select.clone())
        }
    }
    let (view, visual) = cx.add_window_view(|_, cx| CallbacklessSelectView {
        select: cx.new(|cx| {
            Select::new(
                cx,
                "no-handler-select",
                "Pick",
                vec![
                    SelectOption::new("a", "Alpha"),
                    SelectOption::new("b", "Beta"),
                ],
            )
        }),
    });
    let bounds = visual
        .debug_bounds("no-handler-select")
        .expect("select bounds");
    visual.simulate_click(bounds.center(), Modifiers::default());
    assert!(visual.read(|cx| view.read(cx).select.read(cx).is_open()));
    let option = visual
        .debug_bounds("no-handler-select-option-0")
        .expect("option");
    visual.simulate_click(option.center(), Modifiers::default());
    assert!(!visual.read(|cx| view.read(cx).select.read(cx).is_open()));
    let handle = visual.read(|cx| view.read(cx).select.read(cx).focus_handle(cx));
    assert!(visual.update(|window, _| handle.is_rendered(window)));
}

#[gpui::test]
async fn tooltip_stays_shown_when_hover_repeats(cx: &mut TestAppContext) {
    install_theme(cx);
    struct RepeatTipView {
        tooltip: Entity<Tooltip>,
    }
    impl Render for RepeatTipView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("repeat-tip-root")
                .size_full()
                .child(self.tooltip.clone())
        }
    }
    let (view, visual) = cx.add_window_view(|_, cx| RepeatTipView {
        tooltip: cx.new(|cx| {
            Tooltip::new(cx, "repeat-tip", "Hint").child(|_, cx| {
                Button::new("repeat-tip-button", "Hover", ButtonKind::Secondary)
                    .render(cx)
                    .into_any_element()
            })
        }),
    });
    let bounds = visual.debug_bounds("repeat-tip").expect("bounds");
    visual.update(|window, cx| window.simulate_mouse_move(bounds.center(), cx));
    draw(visual);
    visual.update(|window, cx| window.simulate_mouse_move(bounds.center(), cx));
    draw(visual);
    assert!(view.read_with(visual, |view, cx| view.tooltip.read(cx).is_shown()));
}

#[gpui::test]
async fn progress_bar_handles_non_finite_fraction(cx: &mut TestAppContext) {
    install_theme(cx);
    struct ProgressView;
    impl Render for ProgressView {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().id("progress-root").size_full().child(progress_bar(
                cx,
                "nan-progress",
                "Working",
                f32::NAN,
            ))
        }
    }
    let (_view, _visual) = cx.add_window_view(|_, _| ProgressView);
}

#[gpui::test]
async fn dialog_content_survives_repainting(cx: &mut TestAppContext) {
    install_theme(cx);
    struct PersistentDialogView {
        dialog: Entity<Dialog>,
    }
    impl Render for PersistentDialogView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("persistent-root")
                .size_full()
                .child(self.dialog.clone())
        }
    }
    let (_view, visual) = cx.add_window_view(|_, cx| PersistentDialogView {
        dialog: cx.new(|cx| {
            Dialog::new(cx, "persistent", "Confirm").content(|_, cx| {
                Button::new("dialog-action", "Apply", ButtonKind::Primary)
                    .on_click(|_, _, _| {})
                    .render(cx)
                    .into_any_element()
            })
        }),
    });
    assert!(visual.debug_bounds("dialog-action").is_some());
    draw(visual);
    draw(visual);
    assert!(visual.debug_bounds("dialog-action").is_some());
}

#[test]
fn theme_settings_serialise_with_defaults() {
    let settings = ThemeSettings {
        mode: ThemeMode::Dark,
        accent: Accent::Teal,
        base_font_size: 18.0,
        board_colours: BoardColours::Blue,
    };
    let json = serde_json::to_string(&settings).expect("serialises");
    assert!(json.contains("dark"));
    assert!(json.contains("teal"));
    assert!(json.contains("blue"));
    let decoded: ThemeSettings = serde_json::from_str(&json).expect("deserialises");
    assert_eq!(decoded, settings);
    let defaults: ThemeSettings = serde_json::from_str("{}").expect("defaults");
    assert_eq!(defaults, ThemeSettings::default());
    let mode: ThemeMode = serde_json::from_str("\"system\"").expect("mode");
    assert_eq!(mode, ThemeMode::System);
    let accent: Accent = serde_json::from_str("\"violet\"").expect("accent");
    assert_eq!(accent, Accent::Violet);
}

#[test]
fn danger_button_has_a_distinct_hover_token_with_contrast() {
    for resolved in [ResolvedTheme::Light, ResolvedTheme::Dark] {
        let palette = palette_for(resolved, Accent::Blue);
        assert_ne!(palette.danger_hover, palette.danger);
        assert!(contrast_ratio(palette.danger_text, palette.danger_hover) >= 4.5);
    }
}

#[gpui::test]
async fn select_shows_default_and_custom_placeholders(cx: &mut TestAppContext) {
    install_theme(cx);
    struct PlaceholderSelectView {
        select: Entity<Select>,
        custom: Entity<Select>,
    }
    impl Render for PlaceholderSelectView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("placeholder-select-root")
                .flex()
                .flex_col()
                .size_full()
                .child(self.select.clone())
                .child(self.custom.clone())
        }
    }
    let (_view, visual) = cx.add_window_view(|_, cx| PlaceholderSelectView {
        select: cx.new(|cx| Select::new(cx, "placeholder-select", "Engine", Vec::new())),
        custom: cx.new(|cx| {
            Select::new(cx, "placeholder-select-2", "Engine two", Vec::new())
                .placeholder("Choose engine")
        }),
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    let tree = visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Select…"), "{tree}");
    assert!(tree.contains("Choose engine"), "{tree}");
}

struct OpenerDialogView {
    dialog: Entity<Dialog>,
}

impl Render for OpenerDialogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let opener = button("opener", "Open", ButtonKind::Primary, |_, _, _| {}).render(cx);
        div()
            .id("opener-dialog-root")
            .flex()
            .flex_col()
            .size_full()
            .child(opener)
            .child(self.dialog.clone())
    }
}

#[gpui::test]
async fn dialog_returns_focus_to_opener_and_primary_action_works_with_enter(
    cx: &mut TestAppContext,
) {
    install_theme(cx);
    let applied = Rc::new(RefCell::new(0usize));
    let closed = Rc::new(RefCell::new(0usize));
    let closed_log = Rc::clone(&closed);
    let applied_for_closure = Rc::clone(&applied);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        let applied_button = Rc::clone(&applied_for_closure);
        let dialog = cx.new(|cx| {
            Dialog::new(cx, "opener-dialog", "Confirm")
                .on_close(move |_, _| *closed_log.borrow_mut() += 1)
                .content(move |_, cx| {
                    let applied = Rc::clone(&applied_button);
                    Button::new("dialog-action", "Apply", ButtonKind::Primary)
                        .on_click(move |_, _, _| *applied.borrow_mut() += 1)
                        .render(cx)
                        .into_any_element()
                })
        });
        OpenerDialogView { dialog }
    });
    let opener_bounds = visual.debug_bounds("opener").expect("opener bounds");
    visual.simulate_click(opener_bounds.center(), Modifiers::default());
    let opener_focus = visual
        .update(|window, cx| window.focused(cx))
        .expect("opener focused");
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.dialog
                .update(cx, |dialog, cx| dialog.focus(window, cx));
        });
    });
    assert!(visual.update(|window, cx| {
        let handle = view.read(cx).dialog.read(cx).focus_handle(cx);
        handle.contains_focused(window, cx)
    }));
    visual.simulate_keystrokes("tab tab enter");
    assert_eq!(*applied.borrow(), 1);
    visual.simulate_keystrokes("escape");
    assert_eq!(*closed.borrow(), 1);
    let restored = visual
        .update(|window, cx| window.focused(cx))
        .expect("focus restored");
    assert_eq!(restored, opener_focus);
}

#[gpui::test]
async fn dialog_body_scrolls_when_content_exceeds_the_window(cx: &mut TestAppContext) {
    install_theme(cx);
    struct TallDialogView {
        dialog: Entity<Dialog>,
    }
    impl Render for TallDialogView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("tall-dialog-root")
                .size_full()
                .child(self.dialog.clone())
        }
    }
    let (_view, visual) = cx.add_window_view(|_, cx| TallDialogView {
        dialog: cx.new(|cx| {
            Dialog::new(cx, "tall-dialog", "Tall").content(|_, _| {
                div()
                    .flex()
                    .flex_col()
                    .gap(gpui::px(8.0))
                    .children(
                        (0..80).map(|index| div().h(gpui::px(24.0)).child(format!("row {index}"))),
                    )
                    .into_any_element()
            })
        }),
    });
    let body = visual.debug_bounds("dialog-body").expect("body bounds");
    assert!(f32::from(body.size.height) < 1080.0);
    assert!(f32::from(body.size.height) > 100.0);
}


#[test]
fn board_colour_schemes_keep_coordinates_readable_and_change_board() {
    for resolved in [ResolvedTheme::Light, ResolvedTheme::Dark] {
        let walnut = palette_with_board(resolved, Accent::Blue, BoardColours::Walnut);
        for scheme in BoardColours::ALL {
            assert_eq!(scheme.id().len(), scheme.id().trim().len());
            let palette = palette_with_board(resolved, Accent::Blue, scheme);
            assert_contrast(
                palette.board_coordinate_on_light,
                palette.board_light,
                4.5,
                "board coord light",
            );
            assert_contrast(
                palette.board_coordinate_on_dark,
                palette.board_dark,
                4.5,
                "board coord dark",
            );
            if scheme != BoardColours::Walnut {
                assert_ne!(palette.board_light, walnut.board_light);
                assert_ne!(palette.board_dark, walnut.board_dark);
            }
        }
    }
    let theme = Theme::from_settings(
        ThemeSettings {
            board_colours: BoardColours::Sage,
            ..Default::default()
        },
        false,
    );
    assert_eq!(theme.board_colours, BoardColours::Sage);
    assert_eq!(theme.palette.board_dark, gpui::rgb(0x79968C));
}

#[test]
fn theme_settings_load_and_save_each_key_with_defaults_on_invalid_values() {
    use kingfisher_app::remember_choice::{MemoryStore, StoreError};

    let store = MemoryStore::new();
    let (loaded, replaced) = ThemeSettings::load(&store);
    assert!(!replaced);
    assert_eq!(loaded, ThemeSettings::default());
    assert!(!ThemeSettings::is_stored(&store));

    let custom = ThemeSettings {
        mode: ThemeMode::Dark,
        accent: Accent::Teal,
        base_font_size: 18.0,
        board_colours: BoardColours::Blue,
    };
    custom.save(&store).unwrap();
    assert!(ThemeSettings::is_stored(&store));
    assert_eq!(store.read(MODE_KEY).as_deref(), Some("\"dark\""));
    assert_eq!(store.read(ACCENT_KEY).as_deref(), Some("\"teal\""));
    assert_eq!(store.read(FONT_SIZE_KEY).as_deref(), Some("18.0"));
    assert_eq!(
        store.read(BOARD_COLOURS_KEY).as_deref(),
        Some("\"blue\"")
    );
    let (loaded, replaced) = ThemeSettings::load(&store);
    assert!(!replaced);
    assert_eq!(loaded, custom);
    assert_eq!(ThemeSettings::load(&store).0, custom);

    store.write(FONT_SIZE_KEY, "99.0").unwrap();
    let (loaded, replaced) = ThemeSettings::load(&store);
    assert!(replaced);
    assert_eq!(loaded.base_font_size, DEFAULT_FONT_SIZE);
    assert_eq!(loaded.mode, ThemeMode::Dark);
    store.write(BOARD_COLOURS_KEY, "\"unknown\"").unwrap();
    let (_, replaced) = ThemeSettings::load(&store);
    assert!(replaced);
    assert_eq!(
        ThemeSettings::try_new(ThemeMode::Dark, Accent::Blue, 4.0)
            .err()
            .map(|error| error.to_string()),
        Some("font size out of range".to_owned())
    );

    struct Failing;
    impl kingfisher_app::remember_choice::ChoiceStore for Failing {
        fn read(&self, _: &str) -> Option<String> {
            None
        }
        fn write(&self, _: &str, _: &str) -> Result<(), StoreError> {
            Err(StoreError::ReadOnly)
        }
    }
    assert!(matches!(
        custom.save(&Failing),
        Err(StoreError::ReadOnly)
    ));
    let invalid = ThemeSettings {
        base_font_size: 99.0,
        ..Default::default()
    };
    assert!(matches!(invalid.save(&store), Err(StoreError::Invalid)));
}
