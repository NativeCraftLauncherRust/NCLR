"""Desktop test for the prepared Rust session report with synthetic module identities."""
from pathlib import Path
import subprocess, sys, tempfile
root = Path(sys.argv[1]).resolve()
src = (root/"crates/horizon-mod-wasm/src/lib.rs").read_text()
start = src.index("#[derive(Default)]\nstruct SessionReport")
report = src[start:src.index("/// Report through", start)]
with tempfile.TemporaryDirectory(dir=root.parent) as folder:
    test = Path(folder)/"report.rs"
    test.write_text(report + """
type Manifest = u32;
struct Loaded { modules: Vec<WasmMod> }
#[derive(Clone, Debug)]
struct WasmMod(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl WasmMod {
    fn shares_guest_group(&self, other: &Self) -> bool { std::sync::Arc::ptr_eq(&self.0, &other.0) }
    fn disable(&self) { self.0.store(true, std::sync::atomic::Ordering::Release); }
    fn is_stopped(&self) -> bool { self.0.load(std::sync::atomic::Ordering::Acquire) }
}
type Refusal = u32;
fn main() {
    assert!(current_report().modules.is_empty());
    for version in [777, 779, 777] {
        let prior = current_report();
        let guest = WasmMod(Default::default());
        publish_report(SessionReport {
            modules: vec![(version, guest.clone())],
            refused: vec![(version.to_string(), version)].into(),
        });
        let cancelled = WasmMod(Default::default());
        let staged = Loaded { modules: vec![guest.clone(), cancelled.clone(), cancelled.clone()] };
        drop(staged.pending_guests());
        assert!(cancelled.is_stopped());
        assert!(!guest.is_stopped());
        let active = current_report();
        assert_eq!(active.modules[0].0, version);
        assert_eq!(active.refused[0].1, version);
        assert!(prior.modules.iter().all(|(_, m)| m.is_stopped()));
        publish_report(SessionReport { modules: vec![(version, guest.clone())], ..Default::default() });
        assert!(!guest.is_stopped());
    }
    publish_report(SessionReport::default());
    assert!(current_report().modules.is_empty());
    assert!(current_report().refused.is_empty());
}
""")
    exe = test.with_suffix(".exe")
    subprocess.run(["rustc", "--edition=2024", str(test), "-o", str(exe)], check=True)
    subprocess.run([str(exe)], check=True)
print("PASS report replacement 777 -> 779 -> 777 and empty session")
