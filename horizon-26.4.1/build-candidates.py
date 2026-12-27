"""Generate unsigned gameplay candidates. Never publish or sign from this command."""
import hashlib, json, runpy, subprocess, sys, tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
package = runpy.run_path(str(here / "release-baselines.py"))["package"]
def extensions(protocol):
    # Public queries only. Never override the native heal/exhaustion events.
    import struct
    def vec(data):
        if len(data) >= 128:
            raise ValueError("WASM section too large for single byte length")
        return bytes([len(data)]) + data
    functions = [
        ("ext_cap", bytes([0,32,0,32,1,164,11])),
        ("ext_protocol", bytes([0,68])+struct.pack("<d", protocol)+bytes([11])),
    ]
    exports = b"".join(vec(name.encode())+bytes([0,i]) for i,(name,_) in enumerate(functions))
    wasm = (bytes.fromhex("0061736d0100000001")+vec(bytes([1,96,5]+[124]*5+[1,124]))
            + bytes([3])+vec(bytes([2,0,0]))+bytes([7])+vec(bytes([2])+exports)
            + bytes([10])+vec(bytes([2])+b"".join(vec(body) for _,body in functions)))
    rows = [["ext_cap",1,1,""],["ext_protocol",1,0,""]]
    rows.extend([["ext_"+name,1,0,event] for name,event in [
        ("upper","uppercase"),("json","json.pointer"),("item","item.use"),
        ("block","block.break"),("entity","entity.attack")]])
    return rows, wasm

out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(dir=out) as temp:
    guest = Path(temp) / "food.wasm"
    subprocess.run(["node", here/"test-food-guest.mjs", guest], check=True)
    food = guest.read_bytes()
    builds = {}
    for version in ("26.3", "26.4.1"):
        def build():
            rows, api = extensions(777 if version == "26.3" else 779)
            registry = [[i,i] for i in range(5)] if version == "26.3" else [[0,0],[1,2],[3,4]]
            return package(version, fluid_registry=registry, fluid_ticks=[5,30,10], known_core=[777 if version=='26.3' else 779], autosave=[[0,300]], apis=rows, api_wasm=api, food_guest=food, clock=True, weather=True, pacing=True, frame_limit=True, smoothing=True,
                ingress_wasm=package.__globals__["ingress_program"](version),
                ingress=dict(overdue_ms=50, frame_us=1000 if version=="26.3" else 1250, catchup_us=4000))
        data = build()
        if data != build():
            raise ValueError("non-reproducible candidate")
        identity = json.loads(subprocess.check_output([sys.executable, here/"inspect-pack.py", "--identity"], input=data))
        if identity["core"] != version or identity["abi"] != 14:
            raise ValueError(identity)
        builds[version] = data
    for version, data in builds.items():
        path = out / (version+".nclr")
        path.write_bytes(data)
        print("UNSIGNED CANDIDATE", path, len(data), hashlib.sha256(data).hexdigest())
