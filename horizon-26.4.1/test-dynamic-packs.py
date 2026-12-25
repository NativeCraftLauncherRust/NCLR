"""Create unpublished ABI 13 examples and check compatibility failures."""
import io
import json
from pathlib import Path
import runpy
import subprocess
import sys
from zipfile import ZipFile, ZipInfo

HERE = Path(__file__).resolve().parent
release = runpy.run_path(str(HERE / "release-baselines.py"))
inspect = runpy.run_path(str(HERE / "inspect-pack.py"))["inspect"]


def program():
    # Two pure functions: clamp a mod's value to a supplied maximum, and cap
    # the heal event at 20. Both take five f64 inputs and produce one f64.
    import struct
    def vec(raw):
        assert len(raw)<128
        return bytes([len(raw)])+raw
    exports = vec(b"ext_cap")+b"\0\0"+vec(b"ext_heal")+b"\0\1"
    cap = b"\0\x20\0\x20\1\xa4\x0b"
    heal = b"\0\x20\0\x44"+struct.pack("<d",20)+b"\xa4\x0b"
    return (b"\0asm\1\0\0\0\x01"+vec(b"\1\x60\5"+b"\x7c"*5+b"\1\x7c")
            + b"\3"+vec(b"\2\0\0")+b"\7"+vec(b"\2"+exports)
            + b"\x0a"+vec(b"\2"+vec(cap)+vec(heal)))


def package(core, rows, wasm, schema=13):
    with ZipFile(io.BytesIO(release["package"](core))) as old:
        doc = json.loads(old.read("nclr-engine.json"))
        doc.update(schema=schema,apis=rows)
        out=io.BytesIO()
        with ZipFile(out,"w") as z:
            for name, data in [("nclr-engine.json",json.dumps(doc,sort_keys=True).encode()),
                               ("logic.wasm",old.read("logic.wasm")),("api.wasm",wasm)]:
                info=ZipInfo(name)
                info.create_system=0
                z.writestr(info,data)
    return out.getvalue()


if __name__=="__main__":
    dest=Path(sys.argv[1])
    dest.mkdir(parents=True,exist_ok=True)
    rows=[["ext_cap",1,1,""],["ext_heal",1,0,"heal"]]
    for core in ("26.3","26.4.1"):
        raw=package(core,rows,program())
        assert inspect(raw)==13
        (dest/(core+"-api.nclr")).write_bytes(raw)
        typed = rows + [["ext_"+kind.replace(".","_"),1,0,kind] for kind in
                        ("uppercase","json.pointer","item.use","block.break","entity.attack")]
        raw = package(core,typed,program(),14)
        assert inspect(raw)==14
        (dest/(core+"-typed.nclr")).write_bytes(raw)
        for invalid,abi in [(typed,13),(rows,14),(typed[:-1]+[["ext_invalid",1,0,"disk"]],14)]:
            try: inspect(package(core,invalid,program(),abi))
            except ValueError: pass
            else: raise AssertionError("unexpected ABI acceptance")
        for bad in [[],rows[:1],rows*2,[["host",1,0,""]]+rows[1:],
                    [["ext_cap",0,1,""]]+rows[1:],[["ext_cap",True,0,""]]+rows[1:],
                    [["ext_cap",1,1,"disk"]]+rows[1:]]:
            try: inspect(package(core,bad,program()))
            except ValueError: continue
            raise AssertionError(bad)
    subprocess.run(["node","-e","""
const api=new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync(0))).exports;
if(api.ext_cap(9,4,0,0,0)!==4 || api.ext_heal(1,0,0,0,0)!==1 || api.ext_heal(28,0,0,0,0)!==20) throw Error("API");
// Link a real five-argument WASM guest to the example numeric export.
const vec=bytes=>[bytes.length,...bytes], str=s=>vec([...Buffer.from(s)]);
const guest=new Uint8Array([0,97,115,109,1,0,0,0,
  1,...vec([1,96,5,124,124,124,124,124,1,124]),
  2,...vec([1,...str("nclr_api"),...str("ext_cap@1.0"),0,0]),
  7,...vec([1,...str("invoke"),0,0])]);
const instance=new WebAssembly.Instance(new WebAssembly.Module(guest),{nclr_api:{"ext_cap@1.0":api.ext_cap}});
if(instance.exports.invoke(12,7,0,0,0)!==7) throw Error("guest link");
console.log("PASS both cores, 14 refusals, numeric WASM and example guest import");
"""],input=program(),check=True)
