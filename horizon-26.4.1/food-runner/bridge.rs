use crate::baseline_rules;
use sha2::{Digest, Sha256};
use std::ffi::{CStr, CString, c_char};
use std::path::Path;
mod horizon_client {
    pub mod hunger {
        pub(crate) use crate::baseline_rules;
    }
}
mod horizon_mod_wasm {
    pub(crate) use crate::pack_logic;
    pub(crate) use crate::dynamic_api;
}
fn horizon_ios_run(_: *const c_char, _: *const c_char) -> i32 {
    if baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2).is_some() { 17 } else { 18 }
}
include!("../baseline_bridge.rs");

pub fn check_preflight(dir: &Path, selected: i32, abi: i32) -> impl FnOnce() + use<> {
    let session = baseline_rules::network_session();
    let name = format!("runtime-v{abi}.nclr");
    let verify = |path: &Path, protocol| {
        let filename = CString::new(path.join(&name).to_str().unwrap()).unwrap();
        RUN_BASELINE_preflight(filename.as_ptr(), protocol)
    };
    assert_eq!(verify(dir, selected), 0);
    let path = dir.join(&name);
    let filename = CString::new(path.to_str().unwrap()).unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let manifest: serde_json::Value = serde_json::from_reader(archive.by_name("nclr-engine.json").unwrap()).unwrap();
    let apis: Vec<_> = manifest["apis"].as_array().unwrap().iter().rev().map(|row|
        serde_json::json!({"name":row[0],"major":row[1],"minor":row[2],"event":row[3]})).collect();
    let mut requires = vec!["food-wasm-v1","chunk-ingress-v1","clock-wasm-v1","registry-aliases-v1",
        "frame-pacing-v1","session-nbt-v1","numeric-api-v1","regeneration-wasm-v1","engine-rules-v12"];
    if abi == 14 { requires.push("text-api-v1"); }
    let bytes = std::fs::read(&path).unwrap();
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    let metadata = serde_json::json!({"sha256":sha256,"size":bytes.len(),"protocol":selected,
        "apis":apis, "requires":requires});
    let check = |value: &serde_json::Value| {
        let json = CString::new(value.to_string()).unwrap();
        RUN_BASELINE_catalog(filename.as_ptr(), selected, json.as_ptr())
    };
    assert_eq!(check(&metadata), 0);
    for (field, value) in [("sha256", serde_json::json!("00".repeat(32))),
        ("size", serde_json::json!(bytes.len() + 1)),
        ("protocol", serde_json::json!(if selected == 777 { 779 } else { 777 }))] {
        let mut changed = metadata.clone();
        changed[field] = value;
        assert_eq!(check(&changed), 4, "wrong {field}");
    }
    for field in ["sha256", "size", "protocol"] {
        let mut changed = metadata.clone();
        changed.as_object_mut().unwrap().remove(field);
        assert_eq!(check(&changed), 4, "missing {field}");
    }
    for (field, value) in [("major", serde_json::json!(2)), ("minor", serde_json::json!(8)),
        ("event", serde_json::json!("exhaustion")), ("name", serde_json::json!("ext_missing"))] {
        let mut changed = metadata.clone();
        changed["apis"][0][field] = value;
        assert_eq!(check(&changed), 4);
    }
    for key in ["apis","requires"] {
        let mut changed = metadata.clone();
        changed[key][0] = changed[key][1].clone();
        assert_eq!(check(&changed), 4);
        changed[key].as_array_mut().unwrap().pop();
        assert_eq!(check(&changed), 4);
    }
    assert_eq!(RUN_BASELINE_catalog(filename.as_ptr(), selected, std::ptr::null()), 4);
    assert_eq!(verify(dir, if selected == 777 { 779 } else { 777 }), 4);
    for invalid in ["invalid", "logic.wasm", "api.wasm", "clock.wasm", "food_guest.wasm", "pacing.wasm"] {
        assert_eq!(verify(&dir.join(invalid), selected), 4);
    }
    assert_eq!(baseline_rules::network_session(), session);
    let cap = crate::dynamic_api::bind("ext_cap@1.0").unwrap();
    let old_item = crate::dynamic_api::bind_text("ext_item@1.0");
    let mut discarded = None;
    assert!(ParkedPack::stage(filename.as_ptr(), selected, b"{}").is_err());
    assert_eq!(baseline_rules::network_session().1, session.1);
    assert_eq!(cap(8., 3., 0., 0., 0.), 3.);
    {
        let _pending = ParkedPack::stage(filename.as_ptr(), selected, metadata.to_string().as_bytes()).unwrap();
        assert_eq!(baseline_rules::network_session().1, selected);
        assert!(crate::dynamic_api::bind("ext_cap@1.0").is_some());
        if abi == 14 {
            assert_eq!(old_item.as_ref().unwrap()(""), Err(-1));
            let read = crate::dynamic_api::bind_text("ext_item@1.0").unwrap();
            assert_eq!(read(""), Err(-3));
            baseline_rules::observe("item.use", [11,22,33]);
            let event: serde_json::Value = serde_json::from_str(&read("").unwrap()).unwrap();
            assert_eq!(event["protocol"], selected);
            assert_eq!(event["sequence"], 1);
            discarded = Some(read);
        }
        // Simulate a failed surface acquisition after successful admission.
    }
    assert_eq!(baseline_rules::network_session().1, session.1);
    assert_eq!(cap(8., 3., 0., 0., 0.), 3.);
    if let Some(read) = discarded {
        assert_eq!(read(""), Err(-1));
        assert_eq!(old_item.as_ref().unwrap()(""), Err(-3));
    }
    assert_ne!(baseline_rules::network_session().0, session.0);
    move || {
        ParkedPack::stage(filename.as_ptr(), selected, metadata.to_string().as_bytes()).unwrap().commit();
        assert_eq!(baseline_rules::network_session().1, selected);
        assert_eq!(cap(8., 3., 0., 0., 0.), 8.);
        if let Some(read) = old_item {
            assert_eq!(read(""), Err(-1));
            let fresh = crate::dynamic_api::bind_text("ext_item@1.0").unwrap();
            assert_eq!(fresh(""), Err(-3));
            baseline_rules::observe("item.use", [7,8,9]);
            let event: serde_json::Value = serde_json::from_str(&fresh("").unwrap()).unwrap();
            assert_eq!(event, serde_json::json!({"event":"item.use","protocol":selected,"sequence":1,"data":[7,8,9]}));
        }
        let fresh = crate::dynamic_api::bind("ext_cap@1.0").unwrap();
        assert_eq!(fresh(8., 3., 0., 0., 0.), 3.);
        println!("PASS parked rollback and commit {} -> {selected}", session.1);
    }
}

pub fn check(dir: &Path) {
    let root = std::env::temp_dir().join(format!("nclr-bridge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir(&root).unwrap();
    let path = root.join("runtime-v12.nclr");
    let name = CString::new(path.to_str().unwrap()).unwrap();
    let p = name.as_ptr();
    for (version, selected, expected) in
        [("26.4.1", 779, 17), ("26.3", 777, 17), ("26.4.1", 779, 17), ("26.3", 777, 17)]
    {
        let source = dir.join(version).join("new.nclr");
        let bytes = std::fs::read(&source).unwrap();
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        std::fs::copy(&source, &path).unwrap();
        assert_eq!(RUN_BASELINE_preflight(p, selected), 0);
        let legacy = CString::new(r#"{"apis":[],"requires":["food-wasm-v1","engine-rules-v12","regeneration-wasm-v1"]}"#).unwrap();
        assert_eq!(RUN_BASELINE_catalog(p, selected, legacy.as_ptr()), 0);
        let contract = serde_json::json!({
            "sha256": sha256, "size": bytes.len(), "protocol": selected,
            "apis": [], "requires": ["food-wasm-v1", "engine-rules-v12", "regeneration-wasm-v1"]
        });
        let contract_text = CString::new(contract.to_string()).unwrap();
        let c = contract_text.as_ptr();
        assert_eq!(RUN_BASELINE_catalog(p, selected, c), 0);
        assert_eq!(baseline_rules::network_session().0, 0);
        // The legacy unbound entry remains pinned to this binary's native core.
        assert_eq!(RUN_BASELINE_selected(p, p, p, 777), 4);
        assert_eq!(RUN_BASELINE_selected(p, p, p, 779), if version == "26.4.1" { expected } else { 4 });
        assert!(baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2).is_none());
        assert_eq!(RUN_BASELINE(p, p, p), if version == "26.4.1" { expected } else { 4 });

        // A verified launch binds protocol and bytes to the authenticated release.
        let resources = fixture_resources(&root, selected);
        let verify = |wire, metadata: *const c_char| RUN_BASELINE_verified(resources.as_ptr(), p, p, wire, metadata);
        assert_eq!(RUN_BASELINE_verified(p, p, p, selected, std::ptr::null()), 4);
        assert_eq!(RUN_BASELINE_verified(std::ptr::null(), p, p, selected, c), 4);
        assert_eq!(RUN_BASELINE_verified(p, std::ptr::null(), p, selected, c), 4);
        assert_eq!(RUN_BASELINE_verified(p, p, std::ptr::null(), selected, c), 4);
        for bad_wire in [0, 778, 780, if selected == 777 { 779 } else { 777 }] {
            assert_eq!(RUN_BASELINE_verified(p, p, p, bad_wire, c), 4, "wire {bad_wire}");
        }
        for field in ["sha256", "size", "protocol"] {
            let mut changed = contract.clone();
            changed.as_object_mut().unwrap().remove(field);
            let json = CString::new(changed.to_string()).unwrap();
            assert_eq!(verify(selected, json.as_ptr()), 4, "missing {field}");
        }
        for (field, value) in [("sha256", serde_json::json!("00".repeat(32))),
            ("size", serde_json::json!(bytes.len() + 1)),
            ("protocol", serde_json::json!(if selected == 777 { 779 } else { 777 })),
            ("extra", serde_json::json!(true))] {
            let mut changed = contract.clone();
            changed[field] = value;
            let json = CString::new(changed.to_string()).unwrap();
            assert_eq!(verify(selected, json.as_ptr()), 4, "changed {field}");
        }
        let manifest = std::path::Path::new(resources.to_str().unwrap()).join("horizon-resources.json");
        let saved = std::fs::read(&manifest).unwrap();
        for (schema, tables) in [(7, None), (7, Some(1)), (8, Some(2)), (7, Some(3))] {
            let mut doc: serde_json::Value = serde_json::from_slice(&saved).unwrap();
            doc["schema"] = schema.into();
            if let Some(value) = tables {
                doc["nclr_table_schema"] = value.into();
            } else {
                doc.as_object_mut().unwrap().remove("nclr_table_schema");
            }
            std::fs::write(&manifest, doc.to_string()).unwrap();
            assert_eq!(verify(selected, c), 4, "stale resource tables");
            assert_eq!(baseline_rules::network_session().0, 0);
        }
        std::fs::write(&manifest, saved).unwrap();
        // Valid modern/legacy selection reaches the engine and releases its state.
        assert_eq!(verify(selected, c), expected);
        assert!(baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2).is_none());
        assert_eq!(baseline_rules::network_session().0, 0);
    }
    assert!(baseline_rules::verified_target(779, 777));
    assert!(baseline_rules::verified_target(779, 779));
    assert!(baseline_rules::verified_target(777, 777));
    assert!(!baseline_rules::verified_target(777, 779));
    assert!(!baseline_rules::verified_target(779, 778));
    std::fs::remove_file(path).unwrap();
    for game in ["26.3", "26.4.1"] {
        let dir = root.join(format!("resources-{game}"));
        std::fs::remove_file(dir.join("horizon-resources.json")).unwrap();
        std::fs::remove_file(dir.join("damage-catalog.json")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
    println!("PASS native bridge with simulated game entry");
}

// Contracts come from the CLI after verification with disposable signing trust.
pub fn check_catalog_launches(plan: &Path) {
    let rows: Vec<(String, serde_json::Value)> =
        serde_json::from_slice(&std::fs::read(plan).unwrap()).unwrap();
    assert_eq!(rows.len(), 6);
    for (file, contract) in &rows {
        let name = CString::new(file.as_str()).unwrap();
        let p = name.as_ptr();
        let wire = contract["protocol"].as_i64().unwrap() as i32;
        let json = CString::new(contract.to_string()).unwrap();
        let wrong = if wire == 777 { 779 } else { 777 };
        assert_eq!(RUN_BASELINE_verified(p,p,p,wrong,json.as_ptr()),4);
        assert_eq!(RUN_BASELINE_catalog(p,wire,json.as_ptr()),0);
        let mut registry_contract = contract.clone();
        let features = registry_contract["requires"].as_array_mut().unwrap();
        if features.iter().any(|v| v == "fluid-registry-v1") {
            features.retain(|v| v != "fluid-registry-v1");
        } else {
            features.push("fluid-registry-v1".into());
        }
        let bad = CString::new(registry_contract.to_string()).unwrap();
        assert_ne!(RUN_BASELINE_catalog(p,wire,bad.as_ptr()),0);
        let mut fluid_contract = contract.clone();
        let features = fluid_contract["requires"].as_array_mut().unwrap();
        if features.iter().any(|v| v == "fluid-ticks-v1") {
            features.retain(|v| v != "fluid-ticks-v1");
        } else {
            features.push("fluid-ticks-v1".into());
        }
        let bad = CString::new(fluid_contract.to_string()).unwrap();
        assert_ne!(RUN_BASELINE_catalog(p,wire,bad.as_ptr()),0);
        let mut changed = contract.clone();
        let features = changed["requires"].as_array_mut().unwrap();
        if features.iter().any(|v| v == "weather-wasm-v1") {
            features.retain(|v| v != "weather-wasm-v1");
        } else {
            features.push("weather-wasm-v1".into());
        }
        let bad = CString::new(changed.to_string()).unwrap();
        assert_ne!(RUN_BASELINE_catalog(p,wire,bad.as_ptr()),0);
        let root = plan.parent().unwrap();
        let resources = fixture_resources(root, wire);
        let mismatch = fixture_resources(root, wrong);
        assert_eq!(RUN_BASELINE_verified(mismatch.as_ptr(),p,p,wire,json.as_ptr()),4);
        assert_eq!(baseline_rules::network_session().0,0);
        assert_eq!(RUN_BASELINE_verified(resources.as_ptr(),p,p,wire,json.as_ptr()),17);
        assert_eq!(baseline_rules::network_session().0,0);
        assert!(crate::dynamic_api::bind("ext_protocol@1.0").is_none());
        println!("PASS verified catalog launch {wire} with simulated game entry");
    }

    // Keep one active host across original, reconstructed and restored catalogs.
    let mut previous = None;
    // Exercise each same-core upgrade and rollback before alternating cores.
    for i in [0usize, 2, 4, 1, 3, 5, 0, 1, 2, 3, 4, 5] {
        let (file, contract) = &rows[i];
        let path = CString::new(file.as_str()).unwrap();
        let wire = contract["protocol"].as_i64().unwrap() as i32;
        let metadata = contract.to_string();
        let age = if (2..4).contains(&i) { 51 } else { 50 };
        let has_ticks = contract["requires"].as_array().unwrap().iter().any(|v| v == "fluid-ticks-v1");
        let delays = if has_ticks && age == 51 {
            if wire == 777 { [3,11,6] } else { [7,15,8] }
        } else { [5,30,10] };
        let check_delays = |values: [u16; 3]| {
            assert_eq!(baseline_rules::fluid_ticks(), values);
            #[cfg(feature = "wire")]
            for (idx, (lava, fast)) in [(false,false), (true,false), (true,true)].into_iter().enumerate() {
                assert_eq!(horizon_world::save_session::fluid_delay(lava, fast), i32::from(values[idx]));
            }
        };
        let prior_delays = baseline_rules::fluid_ticks();
        let weather = || baseline_rules::weather_levels(0.1, true, 0.9, false);
        let before = weather();
        let expected_weather = contract["requires"].as_array().unwrap().iter()
            .any(|v| v == "weather-wasm-v1").then(|| {
                let speed = if age == 51 { 0.025_f32 } else { 0.01_f32 };
                (0.1 + speed, 0.9 - speed)
            });
        let fresh_budget = || baseline_rules::ingress_turn(std::time::Duration::ZERO, 8, true).unwrap().1;
        let inverted = age == 51 && contract["requires"].as_array().unwrap().iter()
            .any(|feature| feature == "ingress-wasm-v1");
        let expected = std::time::Duration::from_micros(if inverted {4000} else if wire == 777 {1000} else {1250});
        if let Some((prior_wire, prior_age, prior_budget)) = previous {
            let old = crate::dynamic_api::bind("ext_protocol@1.0").unwrap();
            let stage = || ParkedPack::stage(path.as_ptr(), wire, metadata.as_bytes()).unwrap();
            {
                let _failed = stage();
                check_delays(delays);
                assert_eq!(weather(), expected_weather);
                assert_eq!(fresh_budget(), expected);
                assert_eq!(baseline_rules::network_session().1, wire);
                assert_eq!(old(0.,0.,0.,0.,0.), 0.);
            }
            check_delays(prior_delays);
            assert_eq!(weather(), before);
            assert_eq!(baseline_rules::network_session().1, prior_wire);
            assert_eq!(fresh_budget(), prior_budget);
            assert_eq!(baseline_rules::ingress_budget().unwrap().0.as_millis(), prior_age);
            assert_eq!(old(0.,0.,0.,0.,0.), f64::from(prior_wire));
            stage().commit();
            assert_eq!(old(0.,0.,0.,0.,0.), 0.);
        } else {
            assert_eq!(RUN_BASELINE_load(path.as_ptr(),wire,false,Some(metadata.as_bytes())),0);
        }
        assert_eq!(baseline_rules::network_session().1, wire);
        assert_eq!(weather(), expected_weather);
        if expected_weather.is_some() {
            assert_eq!(baseline_rules::weather_levels(0., false, 1., true), Some((0., 1.)));
            println!("PASS signed weather step {wire} revision age {age}");
        }
        assert_eq!(baseline_rules::ingress_budget().unwrap().0.as_millis(), age);
        let api = crate::dynamic_api::bind("ext_protocol@1.0").unwrap();
        assert_eq!(api(0.,0.,0.,0.,0.), f64::from(wire));
        assert_eq!(fresh_budget(), expected);
        let (_, normal, _) = baseline_rules::ingress_budget().unwrap();
        assert_eq!(baseline_rules::ingress_turn(std::time::Duration::ZERO, 0, true).unwrap().1, normal);
        assert_eq!(baseline_rules::ingress_turn(std::time::Duration::ZERO, 8, false).unwrap().1, normal);
        check_delays(delays);
        if has_ticks { println!("PASS signed fluid schedule {wire} {delays:?}"); }
        previous = Some((wire, age, expected));
    }
    baseline_rules::clear();
    crate::dynamic_api::clear();
    assert_eq!(baseline_rules::fluid_ticks(), [5,30,10]);
    println!("PASS continuous catalog switch, failed restart, delta and rollback");
}

fn fixture_resources(root: &Path, wire: i32) -> CString {
    let (game, data) = match wire {
        777 => ("26.3", 5023),
        779 => ("26.4.1", 5141),
        _ => panic!("unexpected protocol"),
    };
    let path = root.join(format!("resources-{game}"));
    std::fs::create_dir_all(&path).unwrap();
    let doc = serde_json::json!({"minecraft":game, "data_version":data,
        "schema":7, "nclr_table_schema":2});
    std::fs::write(path.join("horizon-resources.json"), doc.to_string()).unwrap();
    std::fs::write(path.join("damage-catalog.json"), doc.to_string()).unwrap();
    CString::new(path.to_str().unwrap()).unwrap()
}
