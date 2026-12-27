// Legacy mod APIs lend static references. Never overwrite a published slot.
pub(crate) mod session_tables {
    use std::sync::{Mutex, MutexGuard, OnceLock, atomic::{AtomicUsize, Ordering}};

    pub(crate) struct Tables {
        inherited: OnceLock<&'static crate::parts::Installed>,
        pub(crate) hooks: OnceLock<super::Installed>,
        pub(crate) parts: OnceLock<crate::parts::Installed>,
    }

    static TABLES: [Tables; 8] = [const {
        Tables { inherited: OnceLock::new(), hooks: OnceLock::new(), parts: OnceLock::new() }
    }; 8];
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    static NEXT: Mutex<usize> = Mutex::new(1);

    thread_local! {
        static STAGED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    }

    pub(crate) fn active() -> &'static Tables {
        &TABLES[STAGED.get().unwrap_or_else(|| ACTIVE.load(Ordering::Acquire))]
    }

    pub(crate) fn parts() -> Option<&'static crate::parts::Installed> {
        let table = active();
        table.inherited.get().copied().or_else(|| table.parts.get())
    }

    fn callback_only(mods: &[super::ModEntry]) -> bool {
        use crate::HookId::{ClientTickPost, ClientTickPre, HudStatusLayout, ToastAdd, PlaySound, GuiRenderPost, ItemTooltip, CameraPose, CameraRoll, RenderGuiPre, RenderGuiPost};
        mods.iter().all(|entry| {
            let hooks = entry.hooks.subscribed();
            entry.wasm && !hooks.is_empty() && hooks.iter().all(|hook|
                matches!(hook, Some(ClientTickPost | ClientTickPre | HudStatusLayout | ToastAdd | PlaySound | GuiRenderPost | ItemTooltip | CameraPose | CameraRoll | RenderGuiPre | RenderGuiPost)))
        })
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

        /// Verify live callbacks, including guests removed from disk since launch.
        pub fn can_replace_callbacks() -> bool {
            active().hooks.get().is_some_and(|table| callback_only(&table.mods))
        }

        /// Check initialized guest subscriptions without touching the live session.
        pub fn accepts_callbacks(mods: &[super::ModEntry]) -> bool {
            callback_only(mods)
        }

        /// Stage only client callbacks. Keep resolved vanilla keys and Parts intact.
        pub fn callbacks(mods: super::Mods) -> Option<Self> {
            if !Self::accepts_callbacks(&mods) { return None; }
            let mut writer = NEXT.try_lock().ok()?;
            if !Self::can_replace_callbacks() { return None; }
            let inherited = parts()?;
            // Empty tables have no guest state, disabled listeners or poison entries.
            // Reuse only with the identical vanilla Parts, never across registrations.
            if mods.is_empty() {
                for (index, slot) in TABLES[..*writer].iter().enumerate() {
                    let same_parts = slot.inherited.get().copied().or_else(|| slot.parts.get())
                        .is_some_and(|p| std::ptr::eq(p, inherited));
                    if same_parts && slot.hooks.get().is_some_and(|h| h.mods.is_empty()) {
                        STAGED.set(Some(index));
                        return Some(Self { index, _writer: writer });
                    }
                }
            }
            let index = *writer;
            TABLES.get(index)?;
            *writer += 1;
            STAGED.set(Some(index));
            let switch = Self { index, _writer: writer };
            active().inherited.set(inherited).ok()?;
            active().hooks.set(super::Installed::new(mods)).ok()?;
            Some(switch)
        }

        /// Publish both tables together after dispatch is quiescent and registration succeeds.
        pub fn commit(self) -> bool {
            if active().hooks.get().is_none() || parts().is_none() {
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
            if slot.hooks.get().is_none() && slot.parts.get().is_none() && slot.inherited.get().is_none() {
                *self._writer = index;
            }
        }
    }
}

#[doc(hidden)]
pub use session_tables::Switch as ParkedModSwitch;
