"use strict";
const el = id => document.getElementById(id);
let csrf, data, busy = false;
function note(text, error=false) {
    el("message").textContent = text;
    el("message").className = error ? "error" : "";
}
async function request(path, body) {
    const options = {cache:"no-store",redirect:"error",credentials:"same-origin"};
    if (body) Object.assign(options,{method:"POST",body,headers:{"X-CSRF-Token":csrf}});
    const response = await fetch(path,options);
    if (response.status === 403) el("panel").hidden = true;
    const result = await response.json().catch(()=>({error:"请求失败，请刷新后核对官网目录。"}));
    if (!response.ok || result.error) throw new Error(result.error || "请求失败");
    return result;
}
function option(id, text, value) { el(id).add(new Option(text,value)); }
const size = n => (n/1048576).toFixed(2)+" MiB";
async function refresh(selected) {
    data = await request("state");
    el("panel").hidden = false;
    el("revision").textContent = "目录 #"+data.revision+" · "+data.releases.length+" 个版本";
    for (const id of ["hash","base","history","live"]) el(id).replaceChildren();
    option("base","无基线","");
    el("auto").checked = el("delta").checked = false;
    if (!data.releases.length) el("live").textContent = "暂无正式版本包";
    for (const r of data.releases) {
        option("base",r.version,r.version);
        const row = document.createElement("article"), info = document.createElement("div");
        const a = document.createElement("a");
        a.href = "/download/engines/v1/"+r.sha256+".nclr";
        a.download = r.version+".nclr";
        a.textContent = r.version+" ↗";
        const detail = document.createElement("small");
        detail.textContent = ["核心 "+r.core,"协议 "+r.wireProtocol,size(r.size),"运行时 v"+r.runtimeABI,"模组 ABI "+r.modABI,
            r.delta ? "增量 "+size(r.delta.size) : "完整包", (r.updates||[]).length+" 条升级路径",r.sha256.slice(0,12)].join(" · ");
        if (r.apis?.length) detail.textContent += " · "+r.apis.map(a=>a.name+" v"+a.major+"."+a.minor).join("、");
        detail.title = r.sha256;
        info.append(a,document.createElement("br"),detail);
        const button = document.createElement("button");
        button.textContent = "下架"; button.className = "warn";
        button.onclick = () => change({action:"remove",version:r.version},"下架 "+r.version+"？已下载的包不会被删除。",data.releases.length===1);
        row.append(info,button); el("live").append(row);
    }
    for (const d of data.drafts) option("hash",d.hash+" · "+size(d.size),d.hash);
    if (selected) el("hash").value = selected;
    for (const n of data.history) option("history","目录 #"+n,n);
    el("publish").hidden = !data.drafts.length;
    el("rollback").hidden = !data.history.length;
}
async function run(fn) {
    if (busy) return;
    busy = true;
    document.querySelectorAll("button").forEach(b=>b.disabled=true);
    note("正在处理，请稍候…");
    try { note(await fn()); }
    catch(e) { note(e.message,true); }
    finally { busy=false; document.querySelectorAll("button").forEach(b=>b.disabled=false); el("message").scrollIntoView({block:"nearest"}); }
}
function change(op, question, empty=false) {
    if (!confirm(question)) return;
    if (empty && !confirm("最后一个版本将被移除。确认发布空目录？")) return;
    run(async()=>{
        const post = () => request("change",JSON.stringify({...op,empty,expect:data.revision}));
        try { await post(); }
        catch(e) {
            if (!e.message.includes("清空目录") || !confirm(e.message)) throw e;
            empty=true; await post();
        }
        await refresh();
        return "操作成功，当前线上目录 #"+data.revision;
    });
}
el("upload").onsubmit = e => {
    e.preventDefault();
    const file = el("file").files[0];
    if (file.size>67108864 || !/\.nclr$/i.test(file.name)) return note("请选择不超过 64 MiB 的 .nclr 文件。",true);
    run(async()=>{
        const result = await request("upload",file);
        await refresh(result.hash); el("file").value="";
        return "已暂存 · 运行时 v"+result.abi+" · SHA-256 "+result.hash;
    });
};
el("discard").onclick = ()=>change({action:"discard",hash:el("hash").value},"删除所选暂存包？");
el("publish").onsubmit = e=>{
    e.preventDefault();
    const version=el("version").value, base=el("base").value;
    const replace=data.releases.some(r=>r.version===version);
    change({action:"publish",hash:el("hash").value,version,base,auto:el("auto").checked,delta:el("delta").checked},
        (replace?"替换线上版本 ":"发布新版本 ")+version+"？"+(base?" 基线 "+base:"")+(el("auto").checked?"，开启自动预下载":""));
};
el("rollback").onsubmit = e=>{
    e.preventDefault();
    const revision=Number(el("history").value);
    change({action:"restore",revision},"恢复目录 #"+revision+" 的全部版本？当前目录将被替换。");
};
el("refresh").onclick = ()=>run(async()=>{
    const session = await request("/api/auth/session");
    if (!session.user?.roles?.includes("superadmin") || !session.csrf) {
        el("panel").hidden = true;
        throw new Error("请先在官网社区登录超级管理员账号，然后刷新目录。");
    }
    csrf=session.csrf;
    await refresh();
    return "已连接官网 · "+session.user.username;
});
el("refresh").click();
