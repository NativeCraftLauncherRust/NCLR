use crate::baseline_rules;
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

pub fn check_preflight(dir: &Path, selected: i32, abi: i32) {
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
    let metadata = serde_json::json!({"apis":apis, "requires":requires});
    let check = |value: &serde_json::Value| {
        let json = CString::new(value.to_string()).unwrap();
        RUN_BASELINE_catalog(filename.as_ptr(), selected, json.as_ptr())
    };
    assert_eq!(check(&metadata), 0);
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
}

pub fn check(dir: &Path) {
    let root = std::env::temp_dir().join(format!("nclr-bridge-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("runtime-v12.nclr");
    let name = CString::new(path.to_str().unwrap()).unwrap();
    let p = name.as_ptr();
    for (version, expected) in [("26.4.1", 17), ("26.3", 4), ("26.4.1", 17)] {
        std::fs::copy(dir.join(version).join("new.nclr"), &path).unwrap();
        let selected = if version == "26.3" { 777 } else { 779 };
        assert_eq!(RUN_BASELINE_preflight(p, selected), 0);
        let contract = c"{\"apis\":[],\"requires\":[\"food-wasm-v1\",\"engine-rules-v12\",\"regeneration-wasm-v1\"]}";
        assert_eq!(RUN_BASELINE_catalog(p, selected, contract.as_ptr()), 0);
        assert_eq!(baseline_rules::network_session().0, 0);
        assert_eq!(RUN_BASELINE_selected(p, p, p, 777), 4);
        assert_eq!(RUN_BASELINE_selected(p, p, p, 779), expected);
        assert!(baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2).is_none());
        assert_eq!(RUN_BASELINE(p, p, p), expected);
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
    println!("PASS native bridge with simulated game entry");
}
