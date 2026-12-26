"""Replace process-wide mod reports with one coherent, replaceable snapshot."""
from pathlib import Path

GUARD = """/// Retire unpublished guests on dependency retries or cancelled startup.
#[must_use]
pub struct PendingGuests(Vec<WasmMod>);

impl Drop for PendingGuests {
    fn drop(&mut self) {
        let active = current_report();
        for guest in &self.0 {
            if !active.modules.iter().any(|(_, live)| guest.shares_guest_group(live)) {
                guest.retire();
            }
        }
    }
}

impl Loaded {
    pub fn pending_guests(&self) -> PendingGuests {
        PendingGuests(self.modules.clone())
    }
}

"""

PUBLISH = """fn publish_report(report: SessionReport) {
    let next = std::sync::Arc::new(report);
    let retired = NCLR_REPORT.write().unwrap_or_else(|e| e.into_inner()).replace(next.clone());
    // Only retire after publication. Native callbacks can retain old guest handles.
    // Shared group members must stay alive while any member is still active.
    if let Some(old) = retired {
        for (_, guest) in &old.modules {
            if !next.modules.iter().any(|(_, live)| guest.shares_guest_group(live)) {
                guest.retire();
            }
        }
    }
}"""

def install(wasm):
    path = Path(wasm) / "lib.rs"
    src = path.read_text(encoding="utf8")
    runtime = path.with_name("runtime.rs")
    body = runtime.read_text(encoding="utf8")
    marker = "    pub(crate) fn is_stopped(&self) -> bool {"
    if "fn shares_guest_group(" not in body:
        if body.count(marker) != 1:
            raise ValueError("review changed WASM group ownership")
        runtime.write_bytes(body.replace(marker, """    pub(crate) fn shares_guest_group(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.running, &other.running)
    }
""" + marker).encode())
    body = runtime.read_text(encoding="utf8")
    runtime.with_name("guest_store.rs").write_bytes(Path(__file__).with_name("guest_store.rs").read_bytes())
    if "group: GuestStore<Group<State>>" not in body:
        def change(old, new):
            nonlocal body
            if body.count(old) != 1:
                raise ValueError("review WASM store ownership: " + old)
            body = body.replace(old, new)
        change("struct Running {", 'include!("guest_store.rs");\nstruct Running {')
        change("group: Mutex<Group<State>>", "group: GuestStore<Group<State>>")
        change("group: Mutex::new(group)", "group: GuestStore::new(group)")
        change(marker, """    pub(crate) fn retire(&self) {
        self.running.poisoned.store(true, Ordering::Release);
        self.running.group.retire();
    }
""" + marker)
        change("} else if let Ok(mut group) = self.running.group.try_lock() {",
               """} else if let Ok(mut group) = self.running.group.try_lock() {
            if group.retired() { return; }""")
        change("                if locked.is_some() {", """                if locked.as_ref().is_some_and(|group| group.retired()) {
                    drop(holder);
                    return Ok(CallOutcome::Failed("guest session retired".into()));
                }
                if locked.is_some() {""")
        runtime.write_bytes(body.encode())
    if "static NCLR_REPORT:" in src:
        start = src.index("fn publish_report(")
        end = src.index("\n}", start)+2
        prefix = src[:start]
        if "pub struct PendingGuests(" in prefix:
            prefix = prefix[:prefix.index("/// Retire unpublished guests")]
        prefix += GUARD
        updated = prefix + PUBLISH + src[end:]
        if updated != src:
            path.write_bytes(updated.encode())
        return
    def edit(old, new):
        nonlocal src
        if src.count(old) != 1:
            raise ValueError("review changed WASM report: " + old)
        src = src.replace(old, new)
    edit("use std::sync::OnceLock;", "")
    edit("static REFUSED: OnceLock<Vec<(String, Refusal)>> = OnceLock::new();", """
#[derive(Default)]
struct SessionReport {
    refused: std::sync::Arc<[(String, Refusal)]>,
    modules: Vec<(Manifest, WasmMod)>,
}

static NCLR_REPORT: std::sync::RwLock<Option<std::sync::Arc<SessionReport>>> =
    std::sync::RwLock::new(None);

fn current_report() -> std::sync::Arc<SessionReport> {
    NCLR_REPORT.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

""" + GUARD + PUBLISH + """
""")
    edit("""pub fn refused() -> &'static [(String, Refusal)] {
    REFUSED.get().map_or(&[], Vec::as_slice)""", """pub fn refused() -> std::sync::Arc<[(String, Refusal)]> {
    current_report().refused.clone()""")
    edit("""    MODULES.get().is_some_and(|modules| {
        modules.iter().any(|(manifest, module)| {""", """    current_report().modules.iter().any(|(manifest, module)| {""")
    edit("""        })
    })
}

/// The current startup refusal""", """    })
}

/// The current startup refusal""")
    edit("    refused()\n        .iter()", "    let report = current_report();\n    report.refused.iter()")
    edit("            MODULES\n                .get()?", "            report.modules")
    edit("""        let _ = REFUSED.set(self.refused.clone());
        let modules = self.manifests.iter().cloned();
        let _ = MODULES.set(modules.zip(self.modules.iter().cloned()).collect());""", """        publish_report(SessionReport {
            refused: self.refused.clone().into(),
            modules: self.manifests.iter().cloned().zip(self.modules.iter().cloned()).collect(),
        });""")
    edit("static MODULES: OnceLock<Vec<(Manifest, WasmMod)>> = OnceLock::new();", "")
    path.write_bytes(src.encode())
