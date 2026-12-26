"""Exercise the prepared Winit launcher state machine with a desktop renderer stand-in."""
import subprocess, tempfile, sys
from pathlib import Path
root = Path(sys.argv[1]).resolve() / "crates/horizon-client/src"
entry = (root/"entry.rs").read_text()
machine = entry[entry.index("pub mod ios_launcher {"):].split("/// Validated startup state", 1)[0]
machine = machine.replace('include!("parked_restart.rs");', (root/"parked_restart.rs").read_text())
with tempfile.TemporaryDirectory(dir=root.parents[3]) as tmp:
    path = Path(tmp)/"restart.rs"
    path.write_text("""
mod game { pub type Options = i32; }
pub struct Startup { options: game::Options }
""" + machine + """
use ios_launcher::*;
use std::sync::atomic::{AtomicI32, Ordering};
static ACTIVE: AtomicI32 = AtomicI32::new(777);
struct Renderer(bool);
impl Host for Renderer {
    fn park(&mut self) -> bool { true }
    fn wake(&mut self) -> bool {
        let (wire, root, commit) = restart_inputs().unwrap();
        assert_eq!(root, std::env::current_dir().unwrap());
        assert_eq!(wire, 779);
        assert!(restart_inputs().is_none());
        if !self.0 { return false; }
        commit();
        true
    }
}
fn submit() -> bool {
    resume_pack(Startup { options: 779 }, std::env::current_dir().unwrap(),
        Box::new(|| ACTIVE.store(779, Ordering::Release)))
}
fn main() {
    attach();
    assert!(!submit());
    request_return();
    assert!(wait_in_launcher(&mut Renderer(false)));
    assert!(submit() && !submit());
    assert!(wait_in_launcher(&mut Renderer(false)));
    assert!(parked() && restart_inputs().is_none());
    assert_eq!(ACTIVE.load(Ordering::Acquire), 777);
    assert!(submit());
    assert!(!wait_in_launcher(&mut Renderer(true)));
    assert!(playing() && !submit());
    assert_eq!(ACTIVE.load(Ordering::Acquire), 779);
}
""")
    exe = path.with_suffix(".exe")
    subprocess.run(["rustc","--edition=2024",str(path),"-o",str(exe)],check=True)
    subprocess.run([str(exe)], check=True)
print("PASS dormant restart, duplicate refusal, failed renderer and retry")
