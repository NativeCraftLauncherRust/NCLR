from pathlib import Path
import runpy,sys
package=runpy.run_path(str(Path(__file__).with_name("release-baselines.py")))["package"]
dest=Path(sys.argv[2])
dest.mkdir(exist_ok=True)
guest=Path(sys.argv[1]).read_bytes()
(dest/"wrong.nclr").write_bytes(package("26.3"))
(dest/"old.nclr").write_bytes(package("26.4.1"))
(dest/"new.nclr").write_bytes(package("26.4.1",food_guest=guest))
