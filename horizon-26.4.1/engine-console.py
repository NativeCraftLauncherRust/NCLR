"""Loopback-only NCLR release console, behind the website HTTPS proxy."""
import fcntl
import hashlib
import hmac
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys
import tempfile
import threading
import time
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
admin = runpy.run_path(str(HERE / "engine-admin.py"))
BASE, PUBLIC, HISTORY = (admin[k] for k in ("BASE","PUBLIC","HISTORY"))
PRIVATE = BASE / "console"
DRAFT = PRIVATE / "drafts"
KEY = Path(os.environ.get("CREDENTIALS_DIRECTORY", "/nonexistent")) / "registry.pem"
LIMIT = 64 * 1024 * 1024
PREFIX = "/admin/engines/"
ORIGIN = "https://nclauncher.top"
gate = threading.Lock()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def node(*args):
    return subprocess.check_output(["node", HERE/"version-packs.mjs", *map(str,args)],
                                   text=True, timeout=150, stderr=subprocess.DEVNULL)


def summary(path):
    return json.loads(node("--summary", path))


def stage(data):
    digest = hashlib.sha256(data).hexdigest()
    target = DRAFT / digest
    require(target.exists() or len(list(DRAFT.iterdir())) < 12, "暂存最多 12 个包，请先清理。")
    with tempfile.NamedTemporaryFile(dir=PRIVATE, delete=False) as out:
        tmp = Path(out.name)
        try:
            out.write(data)
            out.flush()
            with ZipFile(tmp) as archive:
                require(len(archive.infolist()) <= 8192 and
                        sum(f.file_size for f in archive.infolist()) <= 256*1024*1024,
                        "解压体积或文件数量超限")
                require(not archive.testzip(), "压缩包损坏")
            abi = int(subprocess.check_output([sys.executable, HERE/"inspect-pack.py"],
                      input=data, timeout=25, stderr=subprocess.DEVNULL))
            os.replace(tmp,target)
            return {"hash": digest, "abi": abi}
        finally:
            tmp.unlink(missing_ok=True)


def draft(digest):
    require(isinstance(digest,str) and re.fullmatch("[0-9a-f]{64}",digest), "无效摘要")
    path = DRAFT / digest
    require(path.is_file() and not path.is_symlink(), "暂存包不存在")
    return path


def state():
    live = summary(PUBLIC/"catalog.json")
    history = sorted((int(p.stem) for p in HISTORY.glob("*.json") if p.stem.isdigit()
                      and int(p.stem) < live["revision"]), reverse=True)
    return dict(live, history=history, drafts=[{"hash":p.name,"size":p.stat().st_size}
                 for p in DRAFT.iterdir() if re.fullmatch("[0-9a-f]{64}",p.name)])


def record(user, action, **details):
    print(json.dumps(dict(time=int(time.time()),user=user,action=action,**details)), flush=True)


def change(op, user):
    live = summary(PUBLIC/"catalog.json")
    current = live["revision"]
    require(type(op.get("expect")) is int and op["expect"] == current, "目录已变更，请刷新。")
    action = op.get("action")
    if action == "discard":
        draft(op["hash"]).unlink()
        record(user,action,digest=op["hash"])
        return {}
    require(action in ("restore","publish","remove"), "未知操作")
    with tempfile.TemporaryDirectory(dir=PRIVATE) as d:
        site = Path(d)/"site"
        if action == "restore":
            rev = op["revision"]
            require(type(rev) is int and 0 < rev < current, "请选择历史版本")
            old = Path(d)/"old"
            old.mkdir()
            archive = HISTORY/f"{rev}.json"
            meta = summary(archive)
            require(meta["revision"] == rev, "历史记录不匹配")
            (old/"catalog.json").write_bytes(archive.read_bytes())
            for r in meta["releases"]:
                names = [r["sha256"]+".nclr", r["sha256"]+".hmod"]
                if "delta" in r:
                    names.extend([r["delta"]["base"]+".nclr", r["delta"]["base"]+".hmod",r["delta"]["sha256"]+".ncd"])
                for name in names:
                    require(re.fullmatch(r"[0-9a-f]{64}\.(nclr|hmod|ncd)",name), "无效历史记录")
                    if not (old/name).exists() and (PUBLIC/name).exists():
                        (old/name).symlink_to(PUBLIC/name)
                for hash in [r["sha256"]] + ([r["delta"]["base"]] if "delta" in r else []):
                    if not any((old/(hash+ext)).exists() for ext in (".nclr", ".hmod")):
                        raise ValueError("历史版本缺少引擎包对象: " + hash)
            node("--restore",old,site,current+1,KEY)
        else:
            require(re.fullmatch(r"[0-9][0-9A-Za-z._-]{0,39}",op["version"]), "版本名格式不正确")
            file = draft(op["hash"]) if action == "publish" else "-"
            if action == "publish":
                require(type(op["auto"]) is bool and type(op["delta"]) is bool and
                        isinstance(op["base"],str) and (op["base"] or not (op["auto"] or op["delta"])),
                        "增量或自动升级需要基线")
            node("--manage",PUBLIC,site,KEY,json.dumps(op),file)
        candidate = summary(site/"catalog.json")
        require(candidate["revision"] == current+1, "目录序号不匹配")
        require(candidate["releases"] or op.get("empty") is True, "此操作会清空目录，请单独确认。")
        record(user,"pending",operation=action,revision=current+1,version=op.get("version"),source=op.get("revision"))
        admin["commit"](site,current)
        record(user,action,revision=current+1)
        if action == "publish":
            file.unlink(missing_ok=True)
        return {"revision":current+1}


def authorize(headers, write):
    conn = HTTPConnection("127.0.0.1",18081,timeout=5)
    try:
        conn.request("GET","/api/auth/session",headers={"Host":"nclauncher.top",
                     "Cookie":headers.get("Cookie",""),"X-Forwarded-Proto":"https"})
        res = conn.getresponse()
        if res.status != 200:
            return None
        info = json.loads(res.read(65536))
    finally:
        conn.close()
    user = info.get("user") or {}
    if "superadmin" not in user.get("roles",[]) or not info.get("csrf"):
        return None
    if write and (headers.get("Origin") != ORIGIN or not hmac.compare_digest(
            headers.get("X-CSRF-Token",""),info["csrf"])):
        return None
    return user["id"]


class Handler(BaseHTTPRequestHandler):
    def reply(self, status, body, mime="application/json"):
        if not isinstance(body,bytes):
            body = json.dumps(body,ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type",mime+"; charset=utf-8")
        self.send_header("Content-Length",str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.handle_api(False)

    def do_POST(self):
        self.handle_api(True)

    def handle_api(self, write):
        try:
            if not self.path.startswith(PREFIX) or self.headers.get("Host") != "nclauncher.top":
                return self.reply(404,{})
            route = self.path[len(PREFIX):]
            if not write and route in ("","console.js","console.css"):
                name = route or "console.html"
                mime = {"html":"text/html","js":"text/javascript","css":"text/css"}[name.split(".")[1]]
                return self.reply(200,(HERE/name).read_bytes(),mime)
            if route not in (("upload","change") if write else ("state",)):
                return self.reply(404,{})
            user = authorize(self.headers,write)
            if not user:
                return self.reply(403,{"error":"请先使用官网超级管理员账号登录，或刷新页面。"})
            if not gate.acquire(False):
                return self.reply(409,{"error":"另一项管理操作正在进行，请稍后刷新。"})
            try:
                if not write:
                    result = state()
                else:
                    size = int(self.headers.get("Content-Length","0"))
                    require(0 < size <= (LIMIT if route=="upload" else 4096),"请求大小不合法")
                    self.connection.settimeout(35)
                    data = self.rfile.read(size)
                    require(len(data)==size,"上传中断")
                    if route=="upload":
                        result = stage(data)
                        record(user,"upload",digest=result["hash"])
                    else:
                        with (BASE/".lock").open("a") as lock:
                            fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
                            result = change(json.loads(data),user)
            finally:
                gate.release()
            self.reply(200,result)
        except BlockingIOError:
            self.reply(409,{"error":"发布锁已被占用，请稍后刷新。"})
        except ValueError as e:
            self.reply(400,{"error":str(e)[:160]})
        except Exception as e:
            print("console error",type(e).__name__,flush=True)
            self.reply(422,{"error":"操作未确认，请刷新目录。检查包完整性、版本冲突和签名配置。"})


if __name__ == "__main__":
    DRAFT.mkdir(mode=0o700,exist_ok=True)
    ThreadingHTTPServer(("127.0.0.1",18716),Handler).serve_forever()
