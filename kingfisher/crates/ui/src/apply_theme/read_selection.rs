//! What a screen reader is told about the drawn window, for tests.

use gpui::VisualTestContext;
use serde_json::Value;

/// The names of everything that is marked as chosen, sorted.
pub(crate) fn selected_labels(visual: &mut VisualTestContext) -> Vec<String> {
    visual.simulate_accessibility_activation();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
    let tree = visual.update(|window, _| window.debug_a11y_tree_json());
    let tree: Value = serde_json::from_str(&tree.expect("accessibility")).expect("JSON");
    let nodes = tree.get("nodes").and_then(Value::as_object).expect("nodes");
    let selected = nodes.values().filter_map(|node| {
        let aria = node.get("aria")?;
        let selected = aria.get("selected").and_then(Value::as_bool)?;
        let label = aria.get("label").and_then(Value::as_str)?;
        selected.then(|| label.to_owned())
    });
    let mut labels: Vec<_> = selected.collect();
    labels.sort();
    labels
}
