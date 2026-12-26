"""Exercise the prepared hook gate against successive synthetic subscriber tables."""
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(sys.argv[1]).resolve()
src = (root / "crates/horizon-mod-vocab/src/runtime.rs").read_text()
start = src.index("pub(crate) fn listened(hook:")
gate = src[start:src.index("\n}", start)+2]
with tempfile.TemporaryDirectory(dir=root.parent) as folder:
    test = Path(folder) / "hooks.rs"
    test.write_text(gate + """
mod generated { pub type HookId = usize; }
struct Subscribers(u8);
impl Subscribers {
    fn contains_any(&self, hook: usize) -> bool { self.0 & (1 << hook) != 0 }
}
struct Table { subscribers: Subscribers }
static ACTIVE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
fn installed() -> Option<Table> {
    let mask = ACTIVE.load(std::sync::atomic::Ordering::Acquire);
    (mask != 0).then_some(Table { subscribers: Subscribers(mask) })
}
fn patched(hook: usize) -> bool { hook == 2 }
fn main() {
    for mask in [0, 1, 2, 1, 0] {
        ACTIVE.store(mask, std::sync::atomic::Ordering::Release);
        assert_eq!(listened(0), mask == 1);
        assert_eq!(listened(1), mask == 2);
        assert!(listened(2));
    }
}
""")
    exe = test.with_suffix(".exe")
    subprocess.run(["rustc", "--edition=2024", str(test), "-o", str(exe)], check=True)
    subprocess.run([str(exe)], check=True)
print("PASS listener removal, replacement, rollback and native patch retention")
