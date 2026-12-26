import runpy,tempfile,sys,subprocess
from pathlib import Path
install=runpy.run_path("install-baselines.py")["install_autosave"]
src=Path("baseline_rules.rs").read_text(encoding="utf8")
with tempfile.TemporaryDirectory(dir=Path.cwd()) as tmp:
    root=Path(tmp)
    path=root/"game.rs"
    for arg in sys.argv[1:]:
        path.write_bytes((Path(arg)/"crates/horizon-client/src/game.rs").read_bytes())
        install(root)
        install(root)
        assert path.read_bytes().count(b"baseline_rules::autosave_ticks(rate)")==1
    test=root/"test.rs"
    test.write_text(src[src.index("fn default_autosave"):src.index("pub fn autosave_ticks")]+"""
#[no_mangle]
pub extern "C" fn check(){
    let old = default_autosave();
    let new = [[0,300],[20,120]];
    assert!(valid_autosave(&new));
    assert!(!valid_autosave(&[]));
    assert!(!valid_autosave(&[[0,300],[0,120]]));
    assert_eq!(scheduled_ticks(&new,19.5),Some(5850));
    assert_eq!(scheduled_ticks(&new,20.),Some(2400));
    assert_eq!(scheduled_ticks(&old,20.),Some(6000));
    assert_eq!(scheduled_ticks(&old,0.),Some(100));
    assert_eq!(scheduled_ticks(&old,f32::NAN),None);
}
""",encoding="utf8")
    subprocess.run(["rustc",test,"--target","wasm32-unknown-unknown","--crate-type","cdylib","-o","test.wasm"],check=True,cwd=root)
    subprocess.run(["node","-e","new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync('test.wasm'))).exports.check()"],check=True,cwd=root)
    print("PASS autosave")
