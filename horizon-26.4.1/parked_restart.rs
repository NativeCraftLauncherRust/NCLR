// UIKit stages a replacement on the same main thread as the dormant Winit
// loop. Dropping the completion closure drops the uncommitted pack guard.
pub type StageRestart = Box<dyn FnOnce(mod_api::__private::RegistrationData, Vec<mod_api::PackageInfo>) -> Option<Box<dyn FnOnce()>>>;

struct Pending {
    options: super::game::Options,
    root: std::path::PathBuf,
    commit: StageRestart,
}
thread_local! {
    static REJECTED_CALLBACKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PENDING: std::cell::RefCell<Option<Pending>> = const { std::cell::RefCell::new(None) };
}

pub fn resume_pack(startup: super::Startup, root: std::path::PathBuf, commit: StageRestart) -> bool {
    if !parked() || !root.is_absolute() || !root.is_dir() { return false; }
    PENDING.with(|cell| {
        if cell.borrow().is_some() { return false; }
        REJECTED_CALLBACKS.set(false);
        cell.replace(Some(Pending { options: startup.options, root, commit }));
        if resume() { return true; }
        cell.take();
        false
    })
}

pub(crate) fn restart_inputs() -> Option<(super::game::Options, std::path::PathBuf, StageRestart)> {
    PENDING.with(|cell| cell.take().map(|p| (p.options, p.root, p.commit)))
}

pub fn reject_restart_callbacks() {
    REJECTED_CALLBACKS.set(true);
}

pub fn restart_status() -> i32 {
    if parked() {
        if REJECTED_CALLBACKS.get() { -7 } else { -1 }
    } else if playing() { 1 } else { 0 }
}
