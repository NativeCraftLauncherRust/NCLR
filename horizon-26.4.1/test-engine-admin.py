"""Linux origin integration test. Disposable key and storage, no network or builds."""
import runpy, tempfile, sys, subprocess, os
from pathlib import Path
os.chdir(Path(__file__).resolve().parent)
os.environ["PYTHONPATH"] = str(Path.cwd())
main = runpy.run_path("engine-admin.py")["main"]
with tempfile.TemporaryDirectory() as d:
    base = Path(d)
    key = base/"test.pem"
    subprocess.run(["openssl","genpkey","-algorithm","ed25519","-out",key],check=True)
    tool = base/"app/version-packs.mjs"
    tool.parent.mkdir()
    tool.write_bytes(Path("version-packs.mjs").read_bytes())
    x = subprocess.check_output(["node","-e","console.log(require('crypto').createPublicKey(require('fs').readFileSync(process.argv[1])).export({format:'jwk'}).x)",str(key)],text=True).strip()
    (base/"ios").mkdir()
    (base/"ios/Info-launcher.plist").write_text("<key>NCLRCommunityRegistryPublicKey</key><string>"+x+"</string>")
    main.__globals__.update(BASE=base, PUBLIC=base/"public", HISTORY=base/"history", KEY=key, TOOL=tool)
    def run(*args):
        sys.argv=["admin", *args, "--allow-empty"]
        main()
    run("empty","--expect","0")
    import shutil
    for file in ("inspect-pack.py","play-ids.json"):
        shutil.copyfile(file,tool.parent/file)
    (base/"port/hzr-legacy/protocol").mkdir(parents=True)
    shutil.copyfile("../port/hzr-legacy/protocol/tables.rs",base/"port/hzr-legacy/protocol/tables.rs")
    module=Path("../fixtures/compat/87f37a-wasm-smoke.hmod").resolve()
    release=base/"release"
    main.__globals__["node"](2,key,release,"26.4.1-test",module)
    run("plan","--expect","1","--source",str(release))
    assert not (base/"history/2.json").exists()
    run("publish","--expect","1","--source",str(release))
    assert len(main.__globals__["verify"](base/"public")["releases"]) == 1
    try: run("empty","--expect","1")
    except SystemExit as e: assert e.code==2
    else: raise RuntimeError("stale write accepted")
    run("restore","--from-revision","1","--expect","2")
    assert (base/"history/3.json").exists()
    run("restore","--from-revision","2","--expect","3")
    assert len(main.__globals__["verify"](base/"public")["releases"]) == 1
    print("PASS preview, publish, rollback, restore, stale revision rejection")
