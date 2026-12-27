// Run in a separate test process because the production report is process-wide.
#[test]
#[ignore = "run alone with release-verifier and --ignored"]
fn nclr_pulley_session() {
    crate::test_stack::on_guest_stack(|| {
        fn guest_for(version: u32) -> WasmMod {
            module(&format!("i32.const 512 i32.const {version} i32.store i64.const 2199023255556"))
        }
        fn publish(guest: &WasmMod, version: u32) {
            let manifest = horizon_mod_package::Manifest::parse(&format!(
                "id='test'\nname='Test'\nversion='{version}'\napi='0.2'\nside='client'\ncapabilities=['registries']"
            )).unwrap();
            crate::publish_report(crate::SessionReport {
                modules: vec![(manifest, guest.clone())],
                ..Default::default()
            });
        }
        let mut active = guest_for(777);
        publish(&active, 777);
        for (old, next) in [(777, 779), (779, 777)] {
            assert_eq!(call(&active), Some(old));
            let cancelled = guest_for(next);
            let pending = crate::PendingGuests(vec![cancelled.clone()]);
            assert_eq!(call(&cancelled), Some(next));
            drop(pending);
            assert!(cancelled.is_stopped());
            assert_eq!(call(&cancelled), None);
            assert_eq!(call(&active), Some(old));
            let replacement = guest_for(next);
            let pending = crate::PendingGuests(vec![replacement.clone()]);
            publish(&replacement, next);
            drop(pending);
            assert!(active.is_stopped());
            assert_eq!(call(&active), None);
            assert_eq!(call(&replacement), Some(next));
            active = replacement;
        }
        crate::publish_report(Default::default());
        assert_eq!(call(&active), None);
    });
}

#[cfg(feature = "release-verifier")]
#[test]
#[ignore = "requires the NCLR ABI1 fixture directory"]
fn nclr_pulley_session_legacy_guests() {
    crate::test_stack::on_guest_stack(|| {
        let root = std::path::PathBuf::from(std::env::var_os("NCLR_FIXTURE_ROOT").unwrap());
        let mut inventory = crate::standard_library::Inventory::read(
            &root.join("ios/wasm-std"), &root.join("ios/horizon-wasm-std.wasm"));
        let mut previous: Option<WasmMod> = None;
        let packs = std::env::var_os("NCLR_SESSION_COMPONENTS").map(std::path::PathBuf::from);
        for (game, protocol, version) in [
            ("26.3", 777, "0.1.0"),
            ("26.4.1", 779, "0.1.0"),
            ("26.4.1", 779, "0.2.0"),
            ("26.3", 777, "0.2.0"),
            ("26.3", 777, "0.1.0"),
        ] {
            if let Some(dir) = &packs {
                stage_session_components(&dir.join(game), protocol);
            }
            let path = root.join(format!("fixtures/compat/nclr_legacy_listener-{version}-87f37a.hmod"));
            let package = horizon_mod_package::Package::read(&path).unwrap();
            let content = horizon_mod_package::Content::read(&path, &package.manifest).unwrap();
            assert!(horizon_mod_package::selection::session_assets(&package.manifest, &content.files));
            let module = package.wasm(&path).unwrap();
            let manifest = package.manifest;
            assert_eq!(manifest.version, version);
            let info = mod_api::PackageInfo::new(
                manifest.id.clone(), manifest.version.clone(), mod_api::PackageKind::Code,
                manifest.side, vec![manifest.id.clone()], Vec::new());
            let loaded = inventory.load_packages(vec![crate::WasmPackage { manifest, module }]);
            assert!(loaded.refused.is_empty(), "{:?}", loaded.refused);
            assert_eq!(loaded.modules.len(), 1);
            let staged = loaded.pending_guests();
            loaded.initialize(&[info]).unwrap();
            assert!(loaded.stopped_modules().is_empty());
            assert_eq!(loaded.mods.len(), 1);
            // The second guest also registers persistent renderers. Direct ABI
            // compatibility does not authorize a callback-only hot switch.
            assert_eq!(mod_api::runtime::ParkedModSwitch::accepts_callbacks(&loaded.mods),
                       version == "0.1.0", "restart eligibility for {version}");
            if let Some(old) = &previous { assert!(!old.is_stopped()); }
            loaded.publish();
            drop(staged);
            if let Some(old) = previous.take() { assert!(old.is_stopped()); }
            let report = crate::current_report();
            assert_eq!(report.modules[0].0.version, version);
            assert!(!report.modules[0].1.is_stopped());
            if version == "0.1.0" {
                use mod_api::Hooks as _;
                let host = mod_api::testing::FakeHost::new();
                let mut title = mod_api::Text::literal("session");
                let mut description = None;
                let mut event = mod_api::ToastAddEvent {
                    kind: mod_api::ToastKind::Mod,
                    title: &mut title,
                    description: &mut description,
                    cancelled: false,
                };
                assert_eq!(report.modules[0].1.toast_add(&host, &mut event), mod_api::Flow::Cancel);
                assert!(event.title.plain().contains("NCLR87-TOAST"));
            }
            if packs.is_some() {
                let api = crate::dynamic_api::bind("ext_protocol@1.0").unwrap();
                assert_eq!(api(0.,0.,0.,0.,0.), f64::from(protocol));
            }
            previous = Some(loaded.modules[0].clone());
        }
        crate::publish_report(Default::default());
        assert!(previous.unwrap().is_stopped());
        crate::dynamic_api::clear();
    });
}

#[cfg(feature = "release-verifier")]
fn stage_session_components(dir: &std::path::Path, protocol: i32) {
    use crate::{dynamic_api, pack_logic::{Logic, food_host::FoodModule}};
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&read("nclr-engine.json")).unwrap();
    let rows: Vec<dynamic_api::Binding> = serde_json::from_value(manifest["apis"].clone()).unwrap();
    let bytes = read("api.wasm");
    let previous = dynamic_api::bind("ext_protocol@1.0");
    if let Some(old) = &previous {
        let prior = old(0.,0.,0.,0.,0.);
        let rollback = dynamic_api::detach_parked().unwrap();
        dynamic_api::install(rows.clone(), &bytes).unwrap();
        assert_eq!(old(0.,0.,0.,0.,0.), 0.);
        rollback();
        assert_eq!(old(0.,0.,0.,0.,0.), prior);
    }
    let retired = dynamic_api::detach_parked().unwrap();
    dynamic_api::install(rows, &bytes).unwrap();
    drop(retired);
    let api = dynamic_api::bind("ext_protocol@1.0").unwrap();
    assert_eq!(api(0.,0.,0.,0.,0.), f64::from(protocol));
    let logic = Logic::load(&read("logic.wasm"), &["regeneration".into()]).unwrap();
    assert_eq!(logic.checked("regeneration", [3.,20.,20.,10.,0.], 0., 3.), Some(3.));
    let (clock, weather) = Logic::clock(&read("clock.wasm")).unwrap();
    if weather {
        assert_eq!(clock([0., 1., 0., 0., 2.]), Some(f64::from(0.01_f32)));
    }
    assert!(clock([0.,1.,1.,1.,0.]).is_some());
    if dir.join("ingress.wasm").exists() {
        let ingress = Logic::ingress(&read("ingress.wasm")).unwrap();
        let normal = if protocol == 777 { 1000. } else { 1250. };
        for age in [0., 49999., 50000., 50001.] {
            assert_eq!(ingress([age, 50000., normal, 4000., 8.]),
                Some(if age >= 50000. { 4000. } else { normal }));
        }
    }
    let bytes = read("pacing.wasm");
    let (pacing, frames) = Logic::pacing(&bytes).unwrap();
    assert_eq!(frames, [30, 180, 120]);
    let marker = b"nclr.streak.v1";
    if let Some(i) = bytes.windows(marker.len()).position(|w| w == marker) {
        let mut changed = bytes.clone();
        changed[i + marker.len()] = 7;
        assert_eq!(Logic::pacing(&changed).unwrap().1, [7, 180, 120]);
        changed[i + marker.len()] = 0;
        assert!(Logic::pacing(&changed).is_err());
        assert_eq!(Logic::pacing(&bytes[..i-3]).unwrap().1, [30, 180, 120]);
    }
    assert!(pacing([3.,1.,16.,20.,22.]).is_some());
    let food = FoodModule::load(&read("food_guest.wasm")).unwrap();
    assert!(food.step((20,5.,0.,0,20,18), (2,1,1,16.)).is_some());
}
