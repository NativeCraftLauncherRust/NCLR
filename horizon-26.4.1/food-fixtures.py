from pathlib import Path
import runpy,sys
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
        raw = package(core, food_guest=guest, apis=rows, api_wasm=api)
        (folder / f"runtime-v{abi}.nclr").write_bytes(raw)

import subprocess
subprocess.run(["rustc","--edition=2024","--target=wasm32-unknown-unknown",
                "--crate-type=cdylib","-O","-Cpanic=abort",
                str(Path(__file__).parent/"food-runner/probe_guest.rs"),
                "-o",str(dest/"probe.wasm")],check=True)
