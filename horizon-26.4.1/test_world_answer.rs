use std::sync::{Mutex, MutexGuard};
type Answer = u32;
static ANSWERED: Mutex<Option<Answer>> = Mutex::new(None);
fn answered() -> MutexGuard<'static, Option<Answer>> { ANSWERED.lock().unwrap() }
include!("pending_world_answer.rs");

#[test]
fn isolate_confirmations() {
    for (old, new) in [(777, 779), (779, 777)] {
        *answered() = Some(old);
        {
            let _pending = stage_world_answer();
            assert_eq!(*answered(), None);
            *answered() = Some(new);
        }
        assert_eq!(*answered(), Some(old));
        stage_world_answer().commit();
        assert_eq!(*answered(), None);
        let pending = stage_world_answer();
        *answered() = Some(new);
        drop(pending);
        assert_eq!(*answered(), None);
    }
}
