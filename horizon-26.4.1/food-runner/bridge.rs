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
