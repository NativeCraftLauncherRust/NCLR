// A mismatch confirmation belongs to one instance, even if two instances
// resolve to the same world directory. Keep it only if the switch rolls back.
pub struct PendingWorldAnswer(Option<Option<Answer>>);

pub fn stage_world_answer() -> PendingWorldAnswer {
    PendingWorldAnswer(Some(answered().take()))
}

impl PendingWorldAnswer {
    pub fn commit(mut self) {
        self.0.take();
    }
}

impl Drop for PendingWorldAnswer {
    fn drop(&mut self) {
        if let Some(old) = self.0.take() {
            *answered() = old;
        }
    }
}
