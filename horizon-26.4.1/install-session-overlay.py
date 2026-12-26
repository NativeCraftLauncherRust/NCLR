from pathlib import Path
import shutil


def install(client):
    protocol = client.parents[1] / "horizon-protocol/src/mod_list.rs"
    mods = client / "game/modding/mods/mod.rs"
    loading = client / "game/runtime/loading_screen.rs"

    def patch(path, changes):
        src = path.read_text(encoding="utf8")
        for old, new in changes:
            if new in src:
                continue
            if src.count(old) != 1:
                raise ValueError(f"review overlay lifetime in {path}: {old}")
            src = src.replace(old, new)
        path.write_bytes(src.encode())

    patch(protocol, [
        ("use std::sync::OnceLock;", "use std::sync::RwLock;"),
        ("static LOCAL: OnceLock<Vec<Entry>> = OnceLock::new();", """static LOCAL: RwLock<Option<Vec<Entry>>> = RwLock::new(None);

/// Swap the local handshake list only while the launcher owns the parked game.
#[doc(hidden)]
pub fn replace_parked(next: Option<Vec<Entry>>) -> Option<Vec<Entry>> {
    std::mem::replace(&mut *LOCAL.write().unwrap_or_else(|e| e.into_inner()), next)
}"""),
        ("LOCAL.set(entries).is_ok()", """let mut slot = LOCAL.write().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() { return false; }
    *slot = Some(entries);
    true"""),
        ("LOCAL.get().is_some()", "LOCAL.read().unwrap_or_else(|e| e.into_inner()).is_some()"),
        ("LOCAL.get().cloned().unwrap_or_default()", "LOCAL.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()"),
    ])
    shutil.copyfile(Path(__file__).with_name("session_overlay.rs"), mods.with_name("session_overlay.rs"))
    patch(mods, [
        ("pub(super) struct ModsState {", "pub(super) struct ModsState {\n    pub(super) overlay_session: u64,"),
        ("pub(super) struct ContentOverlay {", "pub(super) struct ContentOverlay {\n    overlay_session: u64,"),
        ("Ok(ContentOverlay {", "Ok(ContentOverlay {\n        overlay_session: sources.overlay_session,"),
        ("""    if overlay.announce {
        horizon_protocol::mod_list::set_local(overlay.announced);
    }
    // What every level.dat saved from here on records, and what a world is checked against
    // before it opens (`level_mods`).
    horizon_client::save::level_mods::set_content_mods(Some(overlay.content_mods));""",
         """    if !publish_overlay(overlay.overlay_session, overlay.announce, overlay.announced, overlay.content_mods) {
        return Err("retired resource loader".into());
    }"""),
        ("""    horizon_client::save::level_mods::leave_out(
        (jarless.into_iter().flat_map(|missing| missing.owners))
            .chain(refused.into_iter().map(|(id, _)| id)),
    );""", """    if !record_excluded(overlay.overlay_session,
        (jarless.into_iter().flat_map(|missing| missing.owners))
            .chain(refused.into_iter().map(|(id, _)| id)),
    ) { return Err("retired resource loader".into()); }"""),
    ])
    if 'include!("session_overlay.rs");' not in mods.read_text(encoding="utf8"):
        with mods.open("ab") as out:
            out.write(b'\ninclude!("session_overlay.rs");\n')
    patch(loading, [
        ("            let pending_answer = commit.as_ref()", """            let pending_overlay = if commit.is_some() {
                let Some(overlay) = crate::game::mods::stage_overlay(&mut options.mods.overlay_session) else {
                    return false;
                };
                Some(overlay)
            } else { None };
            let pending_answer = commit.as_ref()"""),
        ("            if let Some(answer) = pending_answer", """            if let Some(overlay) = pending_overlay { overlay.commit(); }
            if let Some(answer) = pending_answer"""),
    ])

    patch(client / "save/level_mods.rs", [
        ("static LEFT_OUT: RwLock<Vec<String>> = RwLock::new(Vec::new());",
         """static LEFT_OUT: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Replace missing-mod warnings only while the game is parked.
#[doc(hidden)]
pub fn replace_excluded(next: Vec<String>) -> Vec<String> {
    std::mem::replace(&mut *LEFT_OUT.write().unwrap_or_else(|e| e.into_inner()), next)
}"""),
    ])

    selection = client.parents[1] / "horizon-mod-package/src/selection.rs"
    shutil.copyfile(Path(__file__).with_name("session_assets.rs"), selection.with_name("session_assets.rs"))
    if 'include!("session_assets.rs");' not in selection.read_text(encoding="utf8"):
        with selection.open("ab") as out:
            out.write(b'\ninclude!("session_assets.rs");\n')
    previous = "selection::session_selection(&settings.mods.enabled,"
    if previous in mods.read_text(encoding="utf8"):
        patch(mods, [(previous, "selection::session_selection(&home, &settings.mods.enabled,")])
    patch(mods, [
        ("        // What every client must have refuses a server package outright, code or content alone.",
         """        if !admit_overlay_content(sources.overlay_session,
            horizon_mod_package::selection::session_assets(m, &content.files)) {
            return Err("retired session or incompatible resource package".into());
        }
        // What every client must have refuses a server package outright, code or content alone."""),
        ("if !settings.mods.enabled.is_empty() || !mods.selected.is_empty() ||",
         "if !horizon_mod_package::selection::session_selection(&home, &settings.mods.enabled, &mods.selected) ||"),
    ])
    # A hot restart has already promised the full dependency set. A late
    # refusal must fail the load instead of admitting an incomplete overlay.
    patch(mods, [
        ('                log::warn!("Horizon: mod {} content not loaded: {e}", m.id);',
         """                if sources.overlay_session != 0 {
                    return Err(format!("NCLR: cannot read selected mod {}: {e}", m.id).into());
                }
                log::warn!("Horizon: mod {} content not loaded: {e}", m.id);"""),
        ('            Err(e) => log::warn!("Horizon: mod {} content not loaded: {e}", m.id),',
         """            Err(e) if sources.overlay_session != 0 =>
                return Err(format!("NCLR: cannot admit selected mod {}: {e}", m.id).into()),
            Err(e) => log::warn!("Horizon: mod {} content not loaded: {e}", m.id),"""),
        ("Some(refused) if sources.refuse_content(refused) =>",
         "Some(refused) if sources.overlay_session == 0 && sources.refuse_content(refused) =>"),
    ])

    patch(mods, [("!mod_api::__private::mods().is_empty() {\n        return Err(\"mod selection changed during restart",
                  "!mod_api::runtime::ParkedModSwitch::can_replace_callbacks() {\n        return Err(\"mod selection changed during restart")])
