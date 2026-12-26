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
type WasmMod = u32;
type Refusal = u32;
fn main() {
    assert!(current_report().modules.is_empty());
    for version in [777, 779, 777] {
        let prior = current_report();
        publish_report(SessionReport {
            modules: vec![(version, version)],
            refused: vec![(version.to_string(), version)].into(),
        });
        let active = current_report();
        assert_eq!(active.modules, [(version, version)]);
        assert_eq!(active.refused[0].1, version);
        assert_ne!(prior.modules, active.modules);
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
