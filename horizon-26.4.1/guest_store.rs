// Retained callback handles must not pin a retired Wasmtime store.
// A nested call borrows the outer guard, so only that guard can release it.
struct GuestStore<T> {
    slot: std::sync::Mutex<Option<T>>,
    retired: std::sync::atomic::AtomicBool,
}

impl<T> GuestStore<T> {
    fn new(value: T) -> Self {
        Self {
            slot: std::sync::Mutex::new(Some(value)),
            retired: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn retire(&self) {
        self.retired.store(true, std::sync::atomic::Ordering::SeqCst);
        self.collect();
    }

    fn collect(&self) {
        let mut slot = match self.slot.try_lock() {
            Ok(slot) => slot,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        let old = slot.take();
        drop(slot);
        drop(old);
    }

    fn try_lock(&self) -> Result<GuestLoan<'_, T>, std::sync::TryLockError<GuestLoan<'_, T>>> {
        let slot = match self.slot.try_lock() {
            Ok(slot) => slot,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return Err(std::sync::TryLockError::WouldBlock),
        };
        Ok(GuestLoan { owner: self, slot: Some(slot) })
    }

    fn lock(&self) -> std::sync::LockResult<GuestLoan<'_, T>> {
        let slot = self.slot.lock().map_err(|e| std::sync::PoisonError::new(
            GuestLoan { owner: self, slot: Some(e.into_inner()) }
        ))?;
        Ok(GuestLoan { owner: self, slot: Some(slot) })
    }
}

struct GuestLoan<'a, T> {
    owner: &'a GuestStore<T>,
    slot: Option<std::sync::MutexGuard<'a, Option<T>>>,
}

impl<T> GuestLoan<'_, T> {
    fn retired(&self) -> bool {
        self.owner.retired.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl<T> std::ops::Deref for GuestLoan<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.slot.as_deref().unwrap().as_ref().expect("live guest")
    }
}

impl<T> std::ops::DerefMut for GuestLoan<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.slot.as_deref_mut().unwrap().as_mut().expect("live guest")
    }
}

impl<T> Drop for GuestLoan<'_, T> {
    fn drop(&mut self) {
        drop(self.slot.take());
        if self.retired() { self.owner.collect(); }
    }
}

#[cfg(test)]
mod guest_store_tests {
    use super::GuestStore;
    use std::sync::Arc;

    #[test]
    fn retained_handles_release_idle_store_once() {
        let data = Arc::new(777);
        let store = Arc::new(GuestStore::new(data.clone()));
        let stale = store.clone();
        store.retire();
        stale.retire();
        assert_eq!(Arc::strong_count(&data), 1);
        assert!(stale.try_lock().ok().unwrap().retired());
    }

    #[test]
    fn retirement_waits_for_outer_callback_without_blocking() {
        let data = Arc::new(779);
        let store = GuestStore::new(data.clone());
        let loan = store.lock().unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| store.retire()).join().unwrap();
        });
        assert!(loan.retired());
        assert_eq!(**loan, 779);
        assert_eq!(Arc::strong_count(&data), 2);
        drop(loan);
        assert_eq!(Arc::strong_count(&data), 1);
    }

    #[test]
    fn retirement_after_unwind_reclaims_poisoned_store() {
        let data = Arc::new(777);
        let store = GuestStore::new(data.clone());
        let result = std::panic::catch_unwind(|| {
            let _loan = store.lock().unwrap();
            panic!("guest failed");
        });
        assert!(result.is_err());
        store.retire();
        assert_eq!(Arc::strong_count(&data), 1);
    }
}
