from pathlib import Path
import runpy,sys,tempfile,shutil
install=runpy.run_path("install-baselines.py")["install_registry"]
for modern,arg in enumerate(sys.argv[1:]):
    src=Path(arg)/"crates/horizon-client/src"
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as d:
        dst=Path(d)
        (dst/"net").mkdir()
        (dst/"lan").mkdir()
        for file in ("net.rs","net/known_packs.rs","lan/conn.rs"):
            shutil.copyfile(src/file,dst/file)
        for _ in range(2):
            install(dst,bool(modern))
        assert (dst/"net/known_packs.rs").read_bytes().count(b"negotiated_core()")==1
        server=(dst/"lan/conn.rs").read_text("utf8")
        assert server.count("let offer_core = ") == 1
        assert "packs: if offer_core { vec![core.clone()] } else { Vec::new() }" in server
        assert "break offer_core && p.packs == vec![core.clone()];" in server
        print("PASS",arg)
import subprocess
if len(sys.argv)!=3:
    raise SystemExit("provide 26.3 and 26.4.1 Horizon roots")
src=Path("baseline_rules.rs").read_text(encoding="utf8")
with tempfile.TemporaryDirectory(dir=Path.cwd()) as d:
    code=src[src.index("fn default_known_core"):src.index("pub fn game_identity")]
    offer = server.split("let offer_core = ",1)[1].split(";",1)[0].replace("crate::hunger::baseline_rules::","")
    packs = server.split("packs: if offer_core",1)[1].split(",\n",1)[0]
    accept = server.split("break offer_core",1)[1].split(";",1)[0]
    Path(d,"test.rs").write_text("""
struct Rules { known_core: Vec<i32>, protocol: i32 }
static ACTIVE: std::sync::RwLock<Option<(Rules,)>> = std::sync::RwLock::new(None);
fn native_protocol() -> i32 { 779 }
""" + code + """
struct Reply { packs: Vec<u8> }
fn check_offer(native: &str, allowed: bool) {
    let core_pack = ("minecraft","core",native);
    let core = 1u8;
    let offer_core = """ + offer.replace("CORE_PACK","core_pack") + """;
    let offered = if offer_core""" + packs + """;
    assert_eq!(offered, if allowed { vec![core] } else { vec![] });
    for packs in [vec![],vec![1],vec![2],vec![1,1]] {
        let expected = allowed && packs == [1];
        let p = Reply { packs };
        let accepted = offer_core""" + accept + """;
        assert_eq!(accepted, expected);
    }
}
#[no_mangle]
pub extern "C" fn check() {
    assert_eq!(negotiated_core(),Some("26.4.1"));
    for (protocol, name) in [(777,"26.3"),(779,"26.4.1"),(777,"26.3")] {
        for known_core in [default_known_core(), vec![protocol], vec![], vec![1556-protocol]] {
            let expected = known_core.contains(&protocol).then_some(name);
            *ACTIVE.write().unwrap() = Some((Rules { protocol, known_core },));
            assert_eq!(negotiated_core(), expected);
            for native in ["26.3","26.4.1"] {
                check_offer(native, expected == Some(native));
            }
        }
    }
}
""",encoding="utf8")
    subprocess.run(["rustc","test.rs","--target","wasm32-unknown-unknown","--crate-type","cdylib"],cwd=d,check=True)
    subprocess.run(["node","-e","new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync('test.wasm'))).exports.check()"],cwd=d,check=True)
    print("PASS session negotiation")
