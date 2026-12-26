// Resource workers can outlive a failed renderer boot. Never reuse their IDs.
static OVERLAY_SESSION: std::sync::Mutex<(u64, u64, bool, bool)> =
    std::sync::Mutex::new((0, 0, false, false));

struct OverlaySnapshot {
    id: u64,
    excluded: Vec<String>,
    network: Option<Vec<horizon_protocol::mod_list::Entry>>,
    content: Option<Vec<horizon_client::save::level_mods::ModRecord>>,
}

pub(super) struct PendingOverlay(Option<OverlaySnapshot>);

pub(super) fn stage_overlay(session: &mut u64) -> Option<PendingOverlay> {
    let mut state = OVERLAY_SESSION.lock().ok()?;
    if state.2 || state.3 { return None; }
    let next = state.1.checked_add(1)?;
    let old = OverlaySnapshot {
        id: state.0,
        excluded: horizon_client::save::level_mods::replace_excluded(Vec::new()),
        network: horizon_protocol::mod_list::replace_parked(None),
        content: horizon_client::save::level_mods::set_content_mods(None),
    };
    *state = (next, next, true, false);
    *session = next;
    Some(PendingOverlay(Some(old)))
}

impl PendingOverlay {
    pub(super) fn commit(mut self) {
        OVERLAY_SESSION.lock().unwrap_or_else(|e| e.into_inner()).2 = false;
        self.0.take();
    }
}

impl Drop for PendingOverlay {
    fn drop(&mut self) {
        if let Some(old) = self.0.take() {
            let mut state = OVERLAY_SESSION.lock().unwrap_or_else(|e| e.into_inner());
            horizon_client::save::level_mods::replace_excluded(old.excluded);
            horizon_protocol::mod_list::replace_parked(old.network);
            horizon_client::save::level_mods::set_content_mods(old.content);
            state.0 = old.id;
            state.2 = false;
            state.3 = false;
        }
    }
}

fn publish_overlay(session: u64, announce: bool, entries: Vec<horizon_protocol::mod_list::Entry>,
                   content: Vec<horizon_client::save::level_mods::ModRecord>) -> bool {
    let state = OVERLAY_SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if state.0 != session { return false; }
    if announce { horizon_protocol::mod_list::set_local(entries); }
    horizon_client::save::level_mods::set_content_mods(Some(content));
    true
}

fn record_excluded(session: u64, ids: impl IntoIterator<Item = String>) -> bool {
    let state = OVERLAY_SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if state.0 != session { return false; }
    horizon_client::save::level_mods::leave_out(ids);
    true
}

// A cold launch may install persistent registrations. Remember that decision
// even when its package is removed from disk while the game is running.
fn admit_overlay_content(session: u64, assets_only: bool) -> bool {
    let mut state = OVERLAY_SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if state.0 != session { return false; }
    if !assets_only {
        if session != 0 { return false; }
        state.3 = true;
    }
    true
}
