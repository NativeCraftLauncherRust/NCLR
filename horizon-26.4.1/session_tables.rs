// Legacy mod APIs lend static references. Never overwrite a published slot.
pub(crate) mod session_tables {
    use std::sync::{Mutex, MutexGuard, OnceLock, atomic::{AtomicUsize, Ordering}};

    pub(crate) struct Tables {
        pub(crate) hooks: OnceLock<super::Installed>,
        pub(crate) parts: OnceLock<crate::parts::Installed>,
    }

    static TABLES: [Tables; 8] = [const {
        Tables { hooks: OnceLock::new(), parts: OnceLock::new() }
    }; 8];
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    static NEXT: Mutex<usize> = Mutex::new(1);

    thread_local! {
        static STAGED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    }

    pub(crate) fn active() -> &'static Tables {
        &TABLES[STAGED.get().unwrap_or_else(|| ACTIVE.load(Ordering::Acquire))]
    }

    /// Thread-bound registration transaction for a parked host. Drop cancels publication.
    pub struct Switch {
        index: usize,
        _writer: MutexGuard<'static, usize>,
    }

    impl Switch {
        /// Stage on the registration thread only. Refuse nested or exhausted sessions.
        pub fn begin() -> Option<Self> {
            let mut writer = NEXT.try_lock().ok()?;
            let index = *writer;
            TABLES.get(index)?;
            *writer += 1;
            STAGED.set(Some(index));
            Some(Self { index, _writer: writer })
        }

        /// Publish both tables together after dispatch is quiescent and registration succeeds.
        pub fn commit(self) -> bool {
            if active().hooks.get().is_none() || active().parts.get().is_none() {
                return false;
            }
            ACTIVE.store(self.index, Ordering::Release);
            true
        }
    }

    impl Drop for Switch {
        fn drop(&mut self) {
            STAGED.set(None);
            let index = self.index;
            let slot = &TABLES[index];
            if slot.hooks.get().is_none() && slot.parts.get().is_none() {
                *self._writer = index;
            }
        }
    }
}

#[doc(hidden)]
pub use session_tables::Switch as ParkedModSwitch;
