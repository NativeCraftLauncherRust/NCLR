from pathlib import Path
import runpy,sys,io,json
from zipfile import ZipFile
package=runpy.run_path(str(Path(__file__).with_name("release-baselines.py")))["package"]
dest=Path(sys.argv[2])
dest.mkdir(exist_ok=True)
guest=Path(sys.argv[1]).read_bytes()
for core, other in [("26.3", "26.4.1"), ("26.4.1", "26.3")]:
    folder = dest / core
    folder.mkdir(exist_ok=True)
    (folder / "wrong.nclr").write_bytes(package(other, food_guest=guest))
    (folder / "old.nclr").write_bytes(package(core))
    (folder / "new.nclr").write_bytes(package(core, food_guest=guest))

    api = runpy.run_path(str(Path(__file__).with_name("test-dynamic-packs.py")))["program"]()
    rows = [["ext_cap",1,1,""], ["ext_heal",1,0,"heal"]]
    for abi in (13,14):
        if abi == 14:
            rows.extend([["ext_"+name,1,0,kind] for name,kind in [
                ("upper","uppercase"), ("json","json.pointer"), ("item","item.use"),
                ("block","block.break"), ("entity","entity.attack")]])
        policy = dict(overdue_ms=50, frame_us=1000 if core == "26.3" else 1250, catchup_us=4000)
        for bad in [dict(overdue_ms=0),dict(frame_us=0),dict(frame_us=True),dict(catchup_us=500),
                    dict(catchup_us=6001),dict(unknown=10)]:
            try:
                package(core, ingress=policy | bad)
            except ValueError as exc:
                assert "invalid ingress budget" in str(exc)
            else:
                raise AssertionError(bad)
        protocol = 777 if core == "26.3" else 779
        aliases = [dict(wire=wire, registry="minecraft:"+kind, names={"test:old":f"test:v{protocol}"})
                   for wire, kind in [(protocol,"biome"),(0,"block"),(0,"fluid")]]
        for bad in [aliases*2, [dict(aliases[0],wire=0)],
                    [dict(aliases[0],names={"a:b":"a:c","a:c":"a:b"})],
                    [dict(aliases[0],names={"a:b":"a:d","a:c":"a:d"})]]:
            try:
                package(core,aliases=bad)
            except ValueError as exc:
                assert "alias" in str(exc)
            else:
                raise AssertionError(bad)
        transforms = [dict(scope=scope,name=name,
            read=[{"from":f"old{protocol}","to":"value","type":"int_to_long"}],
            write=[{"from":"value","to":f"old{protocol}","type":"long_to_int_checked"}])
            for scope,name in [("chunk","root"),("world_saved_data","weather")]]
        for bad in [[dict(transforms[0],read=transforms[0]["read"]*2,write=transforms[0]["write"]*2)],
                    transforms*2, [dict(transforms[0],write=[])],
                    [dict(transforms[0],write=transforms[0]["read"])]]:
            try:
                package(core,nbt_transforms=bad)
            except ValueError as exc:
                assert "NBT" in str(exc)
            else:
                raise AssertionError(bad)
        raw = package(core, nbt_transforms=transforms, pacing=True, clock=True, aliases=aliases, food_guest=guest, apis=rows, api_wasm=api, ingress=policy)
        name = f"runtime-v{abi}.nclr"
        (folder / name).write_bytes(raw)
        invalid = folder / "invalid"
        invalid.mkdir(exist_ok=True)
        with ZipFile(io.BytesIO(raw)) as source, ZipFile(invalid/name,"w") as target:
            for entry in source.namelist():
                data = source.read(entry)
                if entry == "nclr-engine.json":
                    doc = json.loads(data)
                    doc["ingress"]["catchup_us"] = 0
                    data = json.dumps(doc).encode()
                target.writestr(entry,data)

import subprocess
subprocess.run(["rustc","--edition=2024","--target=wasm32-unknown-unknown",
                "--crate-type=cdylib","-O","-Cpanic=abort",
                str(Path(__file__).parent/"food-runner/probe_guest.rs"),
                "-o",str(dest/"probe.wasm")],check=True)
