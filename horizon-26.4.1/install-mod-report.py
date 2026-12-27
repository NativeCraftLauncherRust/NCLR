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

# The old SDK cannot issue these newer calls. Fail loudly on unexpected dispatch.
def update_legacy_tests(tests):
    legacy = tests.parent / "runtime_tests/legacy_exports.rs"
    src = legacy.read_text(encoding="utf8")
    methods = {
        'impl mod_api::BlockEntitiesRegistrar for CaptureRegistrar {': [
            "fn discoverable_block_entity_capability(&mut self, _: &'static str, _: &mod_api::BlockEntityTypeKey, _: bool, _: mod_api::BlockProviderOf, _: std::sync::Arc<(dyn mod_api::BlockCapabilityDiscovery + 'static)>)",
        ],
        'impl mod_api::TicketsRegistrar for CaptureRegistrar {': [
            'fn register_ticket_controller_with_footprint(&mut self, _: &str, _: bool, _: mod_api::TicketFootprint) -> mod_api::TicketController',
        ],
        'impl mod_api::MenusRegistrar for CaptureRegistrar {': [
            'fn inventory_slot(&mut self, _: &str, _: mod_api::InventorySlotDefinition) -> std::result::Result<(), mod_api::InventorySlotRefusal>',
            'fn menu_screen_extras(&mut self, _: &str, _: mod_api::ScreenExtras)',
        ],
        'impl mod_api::BiomeModifiersRegistrar for CaptureRegistrar {': [
            'fn declare_biome_modifier_selecting(&mut self, _: &str, _: mod_api::BiomeSelector, _: mod_api::BiomeModifierOperation) -> std::result::Result<(), mod_api::BiomeModifierError>',
        ],
        'impl mod_api::BlocksRegistrar for CaptureRegistrar {': [
            "fn discoverable_block_capability(&mut self, _: &'static str, _: &mod_api::BlockKey, _: bool, _: mod_api::BlockProviderOf, _: std::sync::Arc<(dyn mod_api::BlockCapabilityDiscovery + 'static)>)",
        ],
        'impl mod_api::EntityLayers for RecordingLayers {': [
            'fn stock_layers(&self, _: &mod_api::LayerTarget) -> std::vec::Vec<mod_api::StockLayer>',
            'fn hide(&mut self, _: mod_api::LayerTarget, _: mod_api::StockLayer) -> std::result::Result<(), std::string::String>',
            "fn add_with_stock(&mut self, _: mod_api::LayerTarget, _: std::sync::Arc<(dyn mod_api::StockEntityRenderLayer + 'static)>) -> std::result::Result<(), std::string::String>",
        ],
        'impl mod_api::DefaultCapabilitiesRegistrar for CaptureRegistrar {': [
            'fn block_container_facing(&mut self, _: &mod_api::BlockKey, _: &str)',
            'fn block_energy_facing(&mut self, _: &mod_api::BlockKey, _: &str)',
        ],
        'impl mod_api::DimensionsRegistrar for CaptureRegistrar {': [
            'fn dimension_fixed_time(&mut self, _: &str, _: i64)',
        ],
        'impl mod_api::GeneralTypesRegistrar for CaptureRegistrar {': [
            'fn set_general_entity_pickable(&mut self, _: &str, _: bool) -> std::result::Result<(), mod_api::GeneralEntityRegistrationError>',
        ],
    }
    for header, signatures in methods.items():
        if src.count(header) != 1:
            raise ValueError(header)
        extra = "".join("\n    " + sig + ' { panic!("unexpected new API in old SDK fixture") }'
                        for sig in signatures)
        if header + extra not in src:
            src = src.replace(header, header + extra)
    marker = "mod_api::__private::parts_installation::ControllerInfoInput {"
    field = "\n                footprint: mod_api::TicketFootprint::Vanilla,"
    if marker + field not in src:
        src = src.replace(marker, marker + field)
    legacy.write_bytes(src.encode())
    src = tests.read_text(encoding="utf8")
    if "WasmMod::instantiate_with_layout_policy(" in src:
        start = src.index("        // NclRf lets ABI-compatible")
        end = src.index("\n    })", start)
        src = src[:start] + """        let check = |bytes: &[u8]| {
            WasmMod::instantiate(&engine, DEFAULT_GROUP_MEMORY_MIB,
                &[Member { name: "test", module: bytes }], None).err().unwrap()
        };
        let incompatible = guest_with_exports(*mod_api::wire::LAYOUT, "i64.const 0",
            r#"(func (export "horizon_mod_abi") (result i32) i32.const 0)"#);
        assert!(matches!(check(&incompatible), Refusal::Runtime(reason) if reason.contains("unsupported mod ABI")));
        let unknown = guest(*mod_api::wire::LAYOUT ^ 1, "i64.const 0");
        assert!(matches!(check(&unknown), Refusal::Layout { .. }));""" + src[end:]
        tests.write_bytes(src.encode())


def install(wasm):
    # Horizon now owns the report through Loaded::members; the legacy pin does not apply.
    return
    tests = Path(wasm) / "runtime_tests.rs"
    if tests.exists():
        update_legacy_tests(tests)
        include = 'include!("pulley_session_test.rs");'
        tests.with_name("pulley_session_test.rs").write_bytes(Path(__file__).with_name("pulley_session_test.rs").read_bytes())
        if include not in tests.read_text(encoding="utf8"):
            with tests.open("ab") as out:
                out.write(("\n" + include + "\n").encode())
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
