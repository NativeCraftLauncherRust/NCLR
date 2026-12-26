from pathlib import Path
import runpy,sys,tempfile,shutil
install=runpy.run_path("install-baselines.py")["install_registry"]
for modern,arg in enumerate(sys.argv[1:]):
    src=Path(arg)/"crates/horizon-client/src"
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as d:
        dst=Path(d)
        (dst/"net").mkdir()
        for file in ("net.rs","net/known_packs.rs"):
            shutil.copyfile(src/file,dst/file)
        for _ in range(2):
            install(dst,bool(modern))
        assert (dst/"net/known_packs.rs").read_bytes().count(b"negotiated_core()")==1
        print("PASS",arg)
import subprocess
if len(sys.argv)!=3:
    raise SystemExit("provide 26.3 and 26.4.1 Horizon roots")
src=Path("baseline_rules.rs").read_text(encoding="utf8")
with tempfile.TemporaryDirectory(dir=Path.cwd()) as d:
    code=src[src.index("fn default_known_core"):src.index("pub fn game_identity")]
    Path(d,"test.rs").write_text("""
struct Rules { known_core: Vec<i32>, protocol: i32 }
static ACTIVE: std::sync::RwLock<Option<(Rules,)>> = std::sync::RwLock::new(None);
fn native_protocol() -> i32 { 779 }
""" + code + """
#[no_mangle]
pub extern "C" fn check() {
    assert_eq!(negotiated_core(),Some("26.4.1"));
    for (protocol, name) in [(777,"26.3"),(779,"26.4.1"),(777,"26.3")] {
        for known_core in [default_known_core(), vec![protocol], vec![], vec![1556-protocol]] {
            let expected = known_core.contains(&protocol).then_some(name);
            *ACTIVE.write().unwrap() = Some((Rules { protocol, known_core },));
            assert_eq!(negotiated_core(), expected);
        }
    }
}
""",encoding="utf8")
    subprocess.run(["rustc","test.rs","--target","wasm32-unknown-unknown","--crate-type","cdylib"],cwd=d,check=True)
    subprocess.run(["node","-e","new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync('test.wasm'))).exports.check()"],cwd=d,check=True)
    print("PASS session negotiation")
