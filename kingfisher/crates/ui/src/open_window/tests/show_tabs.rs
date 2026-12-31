//! Which tabs are in sight when there are more than fit.

use super::*;

fn is_in_sight(visual: &mut VisualTestContext, tab: u64) -> bool {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    let id: &'static str = Box::leak(format!("tab-{tab}").into_boxed_str());
    let tab = visual.debug_bounds(id).expect("tab");
    let strip = visual.debug_bounds("tab-strip").expect("strip");
    tab.left() >= strip.left() && tab.right() <= strip.right()
}

#[gpui::test]
async fn a_tab_that_becomes_active_comes_into_sight(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    visual.simulate_resize(gpui::size(gpui::px(700.0), gpui::px(600.0)));
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let active = |cx: &mut TestAppContext| {
        root.read_with(cx, |ws, _| ws.tabs.active().map(|id| id.get()))
            .expect("active tab")
    };
    let first = active(cx);
    for _ in 0..6 {
        visual.simulate_keystrokes("ctrl-n");
        settle(&mut visual, &harness);
    }
    let last = active(cx);
    draw(&mut visual);
    assert!(is_in_sight(&mut visual, last));
    assert!(!is_in_sight(&mut visual, first));
}
