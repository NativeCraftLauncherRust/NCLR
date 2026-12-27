"""Exercise the prepared Winit launcher state machine with a desktop renderer stand-in."""
import subprocess, tempfile, sys
from pathlib import Path
root = Path(sys.argv[1]).resolve() / "crates/horizon-client/src"
entry = (root/"entry.rs").read_text(encoding="utf8")
machine = entry[entry.index("pub mod ios_launcher {"):].split("/// Validated startup state", 1)[0]
machine = machine.replace('include!("parked_restart.rs");', (root/"parked_restart.rs").read_text(encoding="utf8"))
with tempfile.TemporaryDirectory(dir=root.parents[3]) as tmp:
    path = Path(tmp)/"src/main.rs"
    path.parent.mkdir()
    (Path(tmp)/"Cargo.toml").write_text("""
[package]
name = "nclr-parked-test"
version = "0.1.0"
edition = "2024"
[dependencies]
serde = {version = "1", features = ["derive"]}
serde_json = "1"
[workspace]
""")
    rules = Path(__file__).with_name("baseline_rules.rs").read_text(encoding="utf8")
    start = rules.index("pub fn resources_match(")
    match_resources = rules[start:rules.index("\n}", start)+2]
    path.write_text("""
extern crate self as mod_api;
pub type PackageInfo = i32;
pub mod __private {
    use std::sync::Arc;
    pub type RegistrationData = i32;
    type PackageInfo = i32;
""" + Path(__file__).with_name("mod_inventory.rs").read_text(encoding="utf8") + """
    pub fn initialize() {
        assert!(set_packages(Arc::from([777])));
        assert!(set_registration(777));
    }
    pub fn package() -> i32 { INVENTORY.read().unwrap().packages.as_ref().unwrap()[0] }
    pub fn registered() -> i32 { INVENTORY.read().unwrap().registration.unwrap() }
}
mod game { pub type Options = i32; }
#[derive(Clone)]
pub struct Startup { options: game::Options, context: Context }
#[derive(Clone)]
struct Context { game_dir: std::path::PathBuf, dev_mods: Vec<String> }
impl Startup { fn launch(&self) -> &Self { self } }
""" + machine + Path(__file__).with_name("resume_bridge.rs").read_text(encoding="utf8").replace('#[cfg(target_os = "ios")]', '') + """
use std::ffi::{CStr, CString, c_char};
static TARGET: AtomicI32 = AtomicI32::new(779);
mod horizon_client {
    pub mod hunger { pub mod baseline_rules {
        use std::io::Read;
        fn native_protocol() -> i32 { 779 }
""" + match_resources + """
    }}
    pub mod entry {
        pub use crate::ios_launcher;
        pub fn prepare_ios(_: std::path::PathBuf, _: std::path::PathBuf) -> Result<crate::Startup, ()> {
            Ok(crate::Startup { options: crate::TARGET.load(crate::Ordering::Acquire), context: crate::Context { game_dir: std::env::current_dir().unwrap(), dev_mods: vec![] } })
        }
    }
}
static CALLBACK: AtomicI32 = AtomicI32::new(777);
fn stage_mobile_callbacks(_: &Startup, packages: &[i32]) -> Option<Box<dyn FnOnce()>> {
    if MODS.load(Ordering::Acquire) == 2 { return None; }
    let version = packages[0] - 1000;
    Some(Box::new(move || CALLBACK.store(version, Ordering::Release)))
}
static MODS: AtomicI32 = AtomicI32::new(0);
fn mobile_session_can_resume(_: &std::path::Path) -> bool { MODS.load(Ordering::Acquire) == 0 }
static STAGES: AtomicI32 = AtomicI32::new(0);
static DROPS: AtomicI32 = AtomicI32::new(0);
struct ParkedPack(i32);
impl Drop for ParkedPack {
    fn drop(&mut self) {
        if self.0 != 0 { DROPS.fetch_add(1, Ordering::Relaxed); }
    }
}
impl ParkedPack {
    fn stage(_: *const c_char, wire: i32, contract: &[u8]) -> Result<Self, ()> {
        STAGES.fetch_add(1, Ordering::Relaxed);
        if wire == TARGET.load(Ordering::Acquire) && contract == b"valid" { Ok(Self(wire)) } else { Err(()) }
    }
    fn commit(mut self) { ACTIVE.store(self.0, Ordering::Release); self.0 = 0; }
}
use ios_launcher::*;
use std::sync::atomic::{AtomicI32, Ordering};
static ACTIVE: AtomicI32 = AtomicI32::new(777);
struct Renderer(bool);
impl Host for Renderer {
    fn park(&mut self) -> bool { true }
    fn wake(&mut self) -> bool {
        let (wire, root, commit) = restart_inputs().unwrap();
        // A slow renderer already owns the request. No queue timeout applies.
        assert_eq!(poll_restart(std::time::Instant::now() + std::time::Duration::from_secs(60)), 0);
        assert_eq!(root, std::env::current_dir().unwrap());
        assert_eq!(wire, TARGET.load(Ordering::Acquire));
        assert!(restart_inputs().is_none());
        let Some(commit) = commit(wire, vec![wire + 1000]) else { return false; };
        assert_eq!(__private::registered(), wire);
        assert_eq!(__private::package(), wire + 1000);
        if !self.0 { return false; }
        commit();
        true
    }
}
fn submit() -> bool {
    let dir = CString::new(std::env::current_dir().unwrap().to_str().unwrap()).unwrap();
    let p = dir.as_ptr();
    let wire = TARGET.load(Ordering::Acquire);
    assert_eq!(nclr_run_baseline_264_resume(p, c".".as_ptr(), p, wire, c"valid".as_ptr()), 4);
    if MODS.load(Ordering::Acquire) != 0 {
        assert_eq!(nclr_run_baseline_264_resume(p, p, p, wire, c"valid".as_ptr()), 7);
        return false;
    }
    assert_eq!(nclr_run_baseline_264_resume(p, p, p, wire, c"bad".as_ptr()), 4);
    nclr_run_baseline_264_resume(p, p, p, wire, c"valid".as_ptr()) == 0
}
fn main() {
    __private::initialize();
    attach();
    assert!(!submit());
    request_return();
    assert!(wait_in_launcher(&mut Renderer(false)));
    let identity = "horizon-resources.json";
    let legacy = r#"{"minecraft":"26.3","data_version":5023,"schema":7,"nclr_table_schema":2}"#;
    let modern = r#"{"minecraft":"26.4.1","data_version":5141,"schema":7,"nclr_table_schema":2}"#;
    for wrong in [legacy, "{}", r#"{"minecraft":"26.4.1","data_version":5141,"schema":7}"#] {
        std::fs::write(identity, wrong).unwrap();
        assert!(!submit() && parked() && restart_inputs().is_none());
        assert_eq!(STAGES.load(Ordering::Relaxed), 0);
    }
    std::fs::write(identity, modern).unwrap();
    let catalog = "damage-catalog.json";
    for wrong in [legacy, "{}", "invalid"] {
        std::fs::write(catalog, wrong).unwrap();
        assert!(!submit() && parked() && restart_inputs().is_none());
        assert_eq!(STAGES.load(Ordering::Relaxed), 0);
    }
    std::fs::write(catalog, modern).unwrap();
    MODS.store(1, Ordering::Release);
    assert!(!submit() && parked() && restart_inputs().is_none());
    assert_eq!(STAGES.load(Ordering::Relaxed), 0);
    MODS.store(0, Ordering::Release);
    assert!(submit());
    let later = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let count = DROPS.load(Ordering::Relaxed);
    assert_eq!(std::thread::spawn(move || poll_restart(later)).join().unwrap(), 0);
    assert_eq!(nclr_run_baseline_264_resume_status(), 0);
    assert_eq!(poll_restart(later), -8);
    assert_eq!(poll_restart(later), -1);
    assert_eq!(DROPS.load(Ordering::Relaxed), count + 1);
    assert!(parked() && restart_inputs().is_none());
    assert!(wait_in_launcher(&mut Renderer(true)));
    assert_eq!(ACTIVE.load(Ordering::Acquire), 777);
    assert_eq!(CALLBACK.load(Ordering::Acquire), 777);
    assert_eq!(__private::registered(), 777);
    assert!(submit());
    // Guest initializes after the initial filesystem check and requests a persistent hook.
    MODS.store(2, Ordering::Release);
    assert!(wait_in_launcher(&mut Renderer(true)));
    assert_eq!(nclr_run_baseline_264_resume_status(), -7);
    assert_eq!(ACTIVE.load(Ordering::Acquire), 777);
    assert_eq!(CALLBACK.load(Ordering::Acquire), 777);
    assert_eq!(__private::registered(), 777);
    assert_eq!(__private::package(), 777);
    MODS.store(0, Ordering::Release);
    assert!(submit() && !submit());
    assert_eq!(nclr_run_baseline_264_resume_status(), 0);
    assert!(wait_in_launcher(&mut Renderer(false)));
    assert!(parked() && restart_inputs().is_none());
    assert_eq!(nclr_run_baseline_264_resume_status(), -1);
    assert_eq!(ACTIVE.load(Ordering::Acquire), 777);
    assert_eq!(CALLBACK.load(Ordering::Acquire), 777);
    assert_eq!(__private::registered(), 777);
    assert_eq!(__private::package(), 777);
    let busy = __private::stage_registration(777).unwrap();
    assert!(submit());
    assert!(wait_in_launcher(&mut Renderer(true)));
    assert_eq!(__private::registered(), 777);
    assert_eq!(__private::package(), 777);
    assert_eq!(ACTIVE.load(Ordering::Acquire), 777);
    assert_eq!(CALLBACK.load(Ordering::Acquire), 777);
    drop(busy);
    assert!(submit());
    assert!(!wait_in_launcher(&mut Renderer(true)));
    assert!(playing() && !submit());
    assert_eq!(nclr_run_baseline_264_resume_status(), 1);
    assert_eq!(ACTIVE.load(Ordering::Acquire), 779);
    assert_eq!(CALLBACK.load(Ordering::Acquire), 779);
    assert_eq!(__private::registered(), 779);
    assert_eq!(__private::package(), 1779);
    request_return();
    assert!(wait_in_launcher(&mut Renderer(false)));
    TARGET.store(777, Ordering::Release);
    let stages = STAGES.load(Ordering::Relaxed);
    assert!(!submit() && parked());
    assert_eq!(STAGES.load(Ordering::Relaxed), stages);
    std::fs::write(identity, legacy).unwrap();
    assert!(!submit() && parked());
    assert_eq!(STAGES.load(Ordering::Relaxed), stages);
    std::fs::write(catalog, legacy).unwrap();
    assert!(submit());
    assert!(!wait_in_launcher(&mut Renderer(true)));
    assert!(playing());
    assert_eq!(ACTIVE.load(Ordering::Acquire), 777);
    assert_eq!(CALLBACK.load(Ordering::Acquire), 777);
    assert_eq!(__private::registered(), 777);
    assert_eq!(__private::package(), 1777);
}
""", encoding="utf8")
    subprocess.run(["cargo","run","--offline","--quiet"], cwd=tmp, check=True)
print("PASS resource isolation, 777 -> 779 -> 777, queued timeout, late wake, duplicate refusal, inventory contention, renderer rollback and retry")
