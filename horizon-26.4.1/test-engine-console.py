"""Offline HTTP integration. Only temporary keys and directories are used."""
import hashlib
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import threading
from zipfile import ZipFile, ZIP_STORED

here = Path(__file__).resolve().parent
os.chdir(here)
with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp)
    tools = base/"tools"
    tools.mkdir()
    for name in ["engine-console.py","engine-admin.py","version-packs.mjs","inspect-pack.py","play-ids.json"]:
        shutil.copyfile(here/name,tools/name)
    os.environ["PYTHONPATH"] = str(here)
    (base/"port/hzr-legacy/protocol").mkdir(parents=True)
    shutil.copyfile("../port/hzr-legacy/protocol/tables.rs",base/"port/hzr-legacy/protocol/tables.rs")
    (base/"ios").mkdir()
    key = base/"test.pem"
    subprocess.run(["openssl","genpkey","-algorithm","ed25519","-out",key],check=True)
    x = subprocess.check_output(["node","-e","console.log(require('crypto').createPublicKey(require('fs').readFileSync(process.argv[1])).export({format:'jwk'}).x)",str(key)],text=True).strip()
    (base/"ios/Info-launcher.plist").write_text("<key>NCLRCommunityRegistryPublicKey</key><string>"+x+"</string>")
    env = runpy.run_path(str(tools/"engine-console.py"))["change"].__globals__
    public = base/"public"
    history = base/"history"
    history.mkdir()
    drafts = base/"drafts"
    drafts.mkdir()
    paths = dict(BASE=base,PUBLIC=public,HISTORY=history,KEY=key)
    env.update(**paths,DRAFT=drafts,PRIVATE=base)
    env["admin"]["commit"].__globals__.update(**paths)
    env["node"]("--empty",public,1,key)
    shutil.copyfile(public/"catalog.json",history/"1.json")
    class Session:
        status = 200
        def __init__(self,*args,**kwargs): pass
        def request(self,*args,**kwargs): self.cookie=kwargs["headers"]["Cookie"]
        def close(self): pass
        def getresponse(self): return self
        def read(self,n):
            return json.dumps({"user":{"id":"test","roles":[self.cookie]},"csrf":"test"}).encode()
    env["HTTPConnection"]=Session
    server = env["ThreadingHTTPServer"](("127.0.0.1",0),env["Handler"])
    threading.Thread(target=server.serve_forever,daemon=True).start()
    def call(route,body=None,status=200,role="superadmin",csrf="test",origin=env["ORIGIN"]):
        conn = HTTPConnection(*server.server_address,timeout=90)
        headers = {"Host":"nclauncher.top","Origin":origin,"X-CSRF-Token":csrf,"Cookie":role}
        if isinstance(body,dict): body=json.dumps(body)
        conn.request("GET" if body is None else "POST",env["PREFIX"]+route,body,headers)
        res = conn.getresponse()
        obj = json.loads(res.read())
        conn.close()
        assert res.status == status,(res.status,obj)
        return obj
    call("state",role="member",status=403)
    call("change",{},403,csrf="wrong")
    call("change",{},403,origin="https://invalid.example")
    call("upload",b"bad",422)
    for i in (1,2):
        fixture=base/f"{i}.hmod"
        shutil.copyfile("../fixtures/compat/87f37a-wasm-smoke.hmod",fixture)
        with ZipFile(fixture,"a",compression=ZIP_STORED) as z:
            z.writestr("assets/example/padding",bytes(500000)+bytes([i]))
        data=fixture.read_bytes()
        h=call("upload",data)["hash"]
        assert h==hashlib.sha256(data).hexdigest()
        op=dict(action="publish",version=f"26.{i}",hash=h,base="26.1" if i==2 else "",
                auto=i==2,delta=i==2,expect=i)
        call("change",op)
        call("change",op,400)
    state=call("state")
    assert state["releases"][0]["updates"]==[state["releases"][1]["sha256"]]
    assert state["releases"][0]["delta"]["size"] < len(data)
    call("change",dict(action="remove",version="26.2",expect=3))
    assert len(call("state")["releases"])==1
    call("change",dict(action="restore",revision=3,expect=4))
    result=call("state")
    assert result["revision"]==5 and len(result["releases"])==2
    assert all("updates" not in r and "delta" not in r for r in result["releases"])
    call("change",dict(action="remove",version="26.2",expect=5))
    call("change",dict(action="remove",version="26.1",expect=6),400)
    assert call("state")["revision"]==6
    server.shutdown()
    print("PASS console auth, CSRF, upload, publish, stale writes, delta, removal, restore and empty guard")
