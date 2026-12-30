use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

#[test]
fn poisoned_control_and_notifier_locks_recover() {
    let control = ActorControl::new();
    let poisoned = catch_unwind(AssertUnwindSafe(|| {
        let _guard = control.state.lock().unwrap();
        panic!("poison control");
    }));
    assert!(poisoned.is_err());
    control.set_desired(SearchToken(1));
    assert!(control.is_desired(SearchToken(1)));
    let notifier = Notifier::new();
    let poisoned = catch_unwind(AssertUnwindSafe(|| {
        let _guard = notifier.seen.lock().unwrap();
        panic!("poison notifier");
    }));
    assert!(poisoned.is_err());
    notifier.notify();
    assert!(notifier.consume_version());
    assert!(!notifier.consume_version());
}
