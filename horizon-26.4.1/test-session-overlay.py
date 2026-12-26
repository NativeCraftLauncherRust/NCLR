"""Exercise the prepared protocol list with concurrent retired resource workers."""
from pathlib import Path
import subprocess, sys, tempfile

root = Path(sys.argv[1]).resolve()
src = (root / "crates/horizon-protocol/src/mod_list.rs").read_text()
src = src[src.index("use std::sync::RwLock;"):src.index("/// Both-side ids")]
overlay = (root / "crates/horizon-client/src/game/modding/mods/session_overlay.rs").read_text()
save = (root / "crates/horizon-client/src/save/level_mods.rs").read_text()
excluded = save[save.index("static LEFT_OUT:"):save.index("/// The block namespaces registered now")]
with tempfile.TemporaryDirectory(dir=root.parent) as tmp:
    test = Path(tmp) / "overlay.rs"
    test.write_text("""
extern crate self as horizon_protocol;
extern crate self as horizon_client;
pub mod mod_list {
""" + src + """
}
pub mod save {
    pub mod level_mods {
        use std::sync::RwLock;
""" + excluded + """
        pub fn excluded() -> Vec<String> { LEFT_OUT.read().unwrap().clone() }
        pub type ModRecord = u32;
        pub static CONTENT: std::sync::Mutex<Option<Vec<u32>>> = std::sync::Mutex::new(None);
        pub fn set_content_mods(next: Option<Vec<u32>>) -> Option<Vec<u32>> {
            std::mem::replace(&mut *CONTENT.lock().unwrap(), next)
        }
    }
}
mod mods {
""" + overlay + """
    pub fn admit(session: u64, assets_only: bool) -> bool {
        admit_overlay_content(session, assets_only)
    }
    pub fn publish(session: u64, version: u32) -> bool {
        if !record_excluded(session, [version.to_string()]) { return false; }
        publish_overlay(session, true, vec![mod_list_entry(version)], vec![version])
    }
    fn mod_list_entry(version: u32) -> crate::mod_list::Entry {
        crate::mod_list::Entry { id: "legacy".into(), version: version.to_string(), side: crate::mod_list::Side::Both }
    }
}
fn check(version: u32) {
    assert_eq!(save::level_mods::excluded(), vec![version.to_string()]);
    assert_eq!(mod_list::local()[0].version, version.to_string());
    assert_eq!(*save::level_mods::CONTENT.lock().unwrap(), Some(vec![version]));
}
fn main() {
    if std::env::args().len() > 1 {
        assert!(mods::admit(0, false));
        assert!(mods::stage_overlay(&mut 0).is_none());
        return;
    }
    assert!(mods::admit(0, true));
    assert!(mods::publish(0, 777));
    assert!(!mod_list::set_local(vec![]));
    let mut failed = 0;
    let trial = mods::stage_overlay(&mut failed).unwrap();
    assert!(!mod_list::is_set());
    assert!(mods::stage_overlay(&mut 0).is_none());
    assert!(mods::publish(failed, 779));
    drop(trial);
    check(777);
    let mut live = 0;
    let trial = mods::stage_overlay(&mut live).unwrap();
    assert_ne!(failed, live);
    assert!(!mods::admit(failed, true));
    assert!(!mods::admit(live, false));
    assert!(mods::admit(live, true));
    trial.commit();
    assert!(mods::publish(live, 779));
    for retired in [failed, 0] {
        assert!(!std::thread::spawn(move || mods::publish(retired, 777)).join().unwrap());
    }
    check(779);
    mods::stage_overlay(&mut live).unwrap().commit();
    assert!(mods::publish(live, 777));
    check(777);
}
""")
    exe = test.with_suffix(".exe")
    subprocess.run(["rustc", "--edition=2024", str(test), "-o", str(exe)], check=True)
    subprocess.run([str(exe)], check=True)
    subprocess.run([str(exe), "persistent"], check=True)
print("PASS handshake and save mod list rollback, stale workers and 777/779/777")
