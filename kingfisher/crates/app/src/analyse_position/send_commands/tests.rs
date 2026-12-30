use std::panic::{AssertUnwindSafe, catch_unwind};

use futures_util::FutureExt;

use super::*;

#[test]
fn poisoned_control_and_watch_notifier_behave() {
    let control = ActorControl::new();
    let poisoned = catch_unwind(AssertUnwindSafe(|| {
        let _guard = control.state.lock().unwrap();
        panic!("poison control");
    }));
    assert!(poisoned.is_err());
    control.set_desired(SearchToken(1));
    assert!(control.is_desired(SearchToken(1)));
    let first_cancel = Cancel::new();
    assert!(control.begin(SearchToken(1), first_cancel));
    assert!(control.lock().current.is_some());
    control.finish(SearchToken(1));
    assert!(control.lock().current.is_none());
    let notifier = Notifier::new();
    let mut pending = Box::pin(notifier.changed());
    assert!(pending.as_mut().now_or_never().is_none());
    drop(pending);
    notifier.notify();
    notifier.notify();
    assert!(Box::pin(notifier.changed()).now_or_never().is_some());
    assert!(Box::pin(notifier.changed()).now_or_never().is_none());
}
