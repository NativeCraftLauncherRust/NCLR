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
