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
    pub mod dynamic_api {
        pub fn install(_: Vec<(String, u16, u16, String)>, _: &[u8]) -> Result<(), String> {
            Err("unexpected extension".into())
        }
        pub fn dispatch(_: &str, args: [f64; 5]) -> f64 { args[0] }
        pub fn clear() {}
    }
}
fn horizon_ios_run(_: *const c_char, _: *const c_char) -> i32 {
    if baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2).is_some() { 17 } else { 18 }
}
include!("../baseline_bridge.rs");

pub fn check(dir: &Path) {
    let root = std::env::temp_dir().join(format!("nclr-bridge-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("runtime-v12.nclr");
    let name = CString::new(path.to_str().unwrap()).unwrap();
    let p = name.as_ptr();
    for (version, expected) in [("26.4.1", 17), ("26.3", 4), ("26.4.1", 17)] {
        std::fs::copy(dir.join(version).join("new.nclr"), &path).unwrap();
        assert_eq!(RUN_BASELINE_selected(p, p, p, 777), 4);
        assert_eq!(RUN_BASELINE_selected(p, p, p, 779), expected);
        assert!(baseline_rules::food_step((20, 5., 6., 0, 20, 18), 2).is_none());
        assert_eq!(RUN_BASELINE(p, p, p), expected);
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();
    println!("PASS native bridge with simulated game entry");
}
