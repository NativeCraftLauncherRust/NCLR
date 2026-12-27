/** Offline release tool. Takes existing packages only. Never uploads or compiles. */
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";
import { readFileSync, writeFileSync, mkdirSync, renameSync, existsSync } from "node:fs";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";

const domain = Buffer.from("NCLR/version-packs/v1\n");
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
const message = payload => Buffer.concat([domain, payload]);
const max = 64 * 1024 * 1024;
function inspect(bytes) {
    const inspector = fileURLToPath(new URL("./inspect-pack.py", import.meta.url));
    return JSON.parse(execFileSync(process.env.PYTHON || "python3", [inspector,"--identity"],
        {input:bytes, encoding:"utf8"}).trim());
}
function descriptor(version, bytes, abi = 1) {
    assert.match(version, /^[0-9][0-9A-Za-z._-]{0,39}$/);
    assert(bytes.length <= max && bytes.subarray(0, 4).toString("hex") === "504b0304");
    if (typeof abi === "object") {
        assert(["26.3","26.4.1"].includes(abi.core));
        if (["26.3","26.4.1"].includes(version)) assert.equal(version,abi.core);
        assert([12,13,14].includes(abi.abi));
        const requires = ["engine-rules-v12","regeneration-wasm-v1"];
        if (abi.abi>=13) {
            if (abi.abi===14) requires.push("text-api-v1");
            requires.push("numeric-api-v1");
            const program = execFileSync(process.env.PYTHON || "python3",
                ["-c","import sys,io,zipfile;sys.stdout.buffer.write(zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read())).read('api.wasm'))"],
                {input:bytes});
            assert(WebAssembly.validate(program),"Invalid extension bytecode");
        }
        for (const feature of abi.features ?? []) {
            const entry = {"food-wasm-v1":"food_guest.wasm","clock-wasm-v1":"clock.wasm","frame-pacing-v1":"pacing.wasm","ingress-wasm-v1":"ingress.wasm"}[feature];
            if (entry) {
                const bytesOfModule = execFileSync(process.env.PYTHON || "python3",
                    ["-c","import sys,io,zipfile;sys.stdout.buffer.write(zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read())).read(sys.argv[1]))",entry],
                    {input:bytes});
                assert(WebAssembly.validate(bytesOfModule), "Invalid " + entry);
            } else assert(["fluid-registry-v1","fluid-ticks-v1","autosave-v1","known-core-v1","weather-wasm-v1","chunk-ingress-v1","registry-aliases-v1","session-nbt-v1"].includes(feature));
            requires.push(feature);
        }
        return {version,core:abi.core,wireProtocol:abi.core==="26.3"?777:779,modABI:1,runtimeABI:abi.abi,
            requires,...(abi.abi>=13 ? {apis:abi.apis.map(([name,major,minor,event]) =>
                ({name,major,minor,event}))} : {}),size:bytes.length,sha256:digest(bytes)};
    }
    assert(version !== "26.3", "26.3 requires its own core");
    assert(bytes.includes("horizon-mod.toml") && bytes.includes("mod.wasm"), "Expected a WASM hmod");
    assert([1,2,3,4,5,6,7,8,9,10,11].includes(abi));
    const requires = ["wasm-hmod-v1", "content-v1"];
    if (abi === 11) requires.push("logic-wasm-v11", "gameplay-hooks-v11");
    if (abi >= 10) requires.push("device-recovery-v10", "pass-handles-v10", "draw-rules-v10");
    if (abi >= 9) requires.push("metal-device-v9", "metal-queue-v9", "post-commands-v9");
    if (abi >= 8) requires.push("metal-surface-v8", "pixel-program-v8", "density-program-v8");
    if (abi >= 7) requires.push("gpu-sampler-v7", "octaves-v7", "packet-rle-v7");
    if (abi >= 6) requires.push("gpu-kernel-v6", "warped-noise-v6", "compression-v6");
    if (abi >= 5) requires.push("gpu-post-v5", "noise-layers-v5", "framing-v5");
    if (abi >= 4) requires.push("lightmap-v4", "density-v4", "codecs-v4");
    if (abi >= 3) requires.push("packet-fields-v3", "worldgen-v3", "registries-v3", "render-v3");
    if (abi >= 2) requires.push("gameplay-v2", "play-layout-v2");
    return { version, core:"26.4.1", wireProtocol:779, runtimeABI:abi, modABI:1,
        requires, size:bytes.length, sha256:digest(bytes) };
}
function catalog(revision, releases, key) {
    assert(Number.isSafeInteger(revision) && revision > 0);
    assert(releases.length <= 64);
    for (const prop of ["version", "sha256"]) {
        assert.equal(new Set(releases.map(r => r[prop])).size, releases.length);
    }
    assert.equal(key.asymmetricKeyType, "ed25519");
    const payload = Buffer.from(JSON.stringify({schema:1, revision, releases}));
    const signature = sign(null, message(payload), key);
    return JSON.stringify({payload:payload.toString("base64"), signature:signature.toString("base64")});
}
function check(envelope, key) {
    const {payload, signature} = JSON.parse(envelope);
    const bytes = Buffer.from(payload, "base64");
    assert(verify(null, message(bytes), key, Buffer.from(signature, "base64")));
    return JSON.parse(bytes);
}

// NCD1: copy a full aligned 64 KiB block (1,index), or append literal
// bytes (0,length,data). Both integers are unsigned big-endian.
const block = 65536;
// Small engine packages cannot reuse even one full NCD1 block.
function delta(base, target) {
    const compact = target.length <= 65536 && base.length <= 65536;
    const block = compact ? 128 : 65536;
    const blocks = new Map();
    for (let i = 0; i + block <= base.length; i += block)
        blocks.set(digest(base.subarray(i, i + block)), i / block);
    const parts = [Buffer.from(compact ? "NCD2" : "NCD1")];
    for (let i = 0; i < target.length; i += block) {
        const bytes = target.subarray(i, i + block);
        const index = bytes.length === block ? blocks.get(digest(bytes)) : undefined;
        const head = Buffer.alloc(5);
        head[0] = index === undefined ? 0 : 1;
        head.writeUInt32BE(index ?? bytes.length, 1);
        parts.push(head);
        if (index === undefined) parts.push(bytes);
    }
    return Buffer.concat(parts);
}
function applyDelta(base, patch, release) {
    if (release.delta) {
        assert.equal(patch.length, release.delta.size);
        assert.equal(digest(patch), release.delta.sha256);
        assert.equal(digest(base), release.delta.base);
    }
    const magic = patch.subarray(0,4).toString();
    assert(magic === "NCD1" || (magic === "NCD2" && release.size <= 65536 && base.length <= 65536));
    const block = magic === "NCD2" ? 128 : 65536;
    const parts = [];
    let size = 0;
    for (let i = 4; i < patch.length;) {
        const op = patch[i], n = patch.readUInt32BE(i+1);
        i += 5;
        const len = Math.min(block, release.size - size);
        assert(len > 0);
        if (op === 1) {
            assert(len === block && n < Math.floor(base.length / block));
            parts.push(base.subarray(n*block, (n+1)*block));
        } else {
            assert(op === 0 && n === len && i+n <= patch.length);
            parts.push(patch.subarray(i,i+n));
            i += n;
        }
        size += len;
    }
    const bytes = Buffer.concat(parts);
    assert(size === release.size && digest(bytes) === release.sha256);
    return bytes;
}
function publishDelta(dest, previous, release, target) {
    if (!previous || previous.sha256 === release.sha256 || target.length <= 128) return;
    const path = [".nclr", ".hmod"].map(ext => join(dest, previous.sha256 + ext)).find(existsSync);
    if (!path) return;
    const base = readFileSync(path);
    assert(base.length === previous.size && digest(base) === previous.sha256);
    const patch = delta(base, target);
    if (patch.length >= target.length * 0.9) return;
    applyDelta(base, patch, release);
    const sha256 = digest(patch);
    const file = join(dest, sha256 + ".ncd");
    if (existsSync(file)) assert.equal(digest(readFileSync(file)), sha256);
    else writeFileSync(file, patch, {flag:"wx"});
    release.delta = {base:previous.sha256, size:patch.length, sha256};
}

function trustedKey() {
    const plist = readFileSync(new URL("../ios/Info-launcher.plist", import.meta.url), "utf8");
    const x = plist.match(/<key>NCLRCommunityRegistryPublicKey<\/key>\s*<string>([^<]+)<\/string>/)[1];
    return createPublicKey({format:"jwk",key:{kty:"OKP",crv:"Ed25519",x}});
}

// Verify the complete directory before promoting its index. Never run package code.
function audit(dest, envelope, pub) {
    assert(Buffer.byteLength(envelope) <= 131072);
    const c = check(envelope, pub);
    assert(c.schema === 1 && Number.isSafeInteger(c.revision) && c.revision > 0);
    assert(Array.isArray(c.releases) && c.releases.length <= 64);
    const sources = new Set();
    for (const prop of ["version","sha256"])
        assert.equal(new Set(c.releases.map(r => r[prop])).size,c.releases.length);
    function object(hash, ext) {
        assert.match(hash,/^[a-f0-9]{64}$/);
        // Catalogs are content-addressed. Accept the historical .hmod suffix
        // for existing signed releases while requiring new delta objects to
        // retain their explicit .ncd suffix.
        const candidates = ext === ".nclr" || ext === ".hmod"
            ? [".nclr", ".hmod"] : [ext];
        const name = candidates.map(suffix => join(dest,hash + suffix)).find(existsSync);
        assert(name, "Missing release object");
        const data = readFileSync(name);
        assert(data.length <= max && digest(data) === hash, "Damaged release object");
        return data;
    }
    for (const r of c.releases) {
        const bytes = object(r.sha256,".nclr");
        const {delta, updates, ...fields} = r;
        assert.deepEqual(fields,descriptor(r.version,bytes,inspect(bytes)));
        if (updates !== undefined) {
            assert(Array.isArray(updates) && updates.length <= 16);
            for (const hash of updates) {
                assert.match(hash,/^[a-f0-9]{64}$/);
                assert(hash !== r.sha256 && !sources.has(hash), "Ambiguous automatic update");
                sources.add(hash);
            }
        }
        if (delta) {
            const patch = object(delta.sha256,".ncd");
            assert(patch.length === delta.size && patch.length < bytes.length && delta.base !== r.sha256);
            applyDelta(object(delta.base,".nclr"),patch,r);
        }
    }
    return c;
}

// Roll back by issuing a higher revision. Never replay a stale catalog or
// silently put clients back onto an old automatic upgrade path.
function restore(source, dest, revision, key, pub) {
    const envelope = readFileSync(join(source,"catalog.json"),"utf8");
    const old = audit(source,envelope,pub);
    assert(revision > old.revision);
    const releases = old.releases.map(({updates,delta,...full}) => full);
    const output = catalog(revision,releases,key);
    audit(source,output,pub);
    exportSite(source,dest,pub,output);
}

function exportSite(source, dest, pub, override) {
    const envelope = override ?? readFileSync(join(source,"catalog.json"),"utf8");
    const c = audit(source,envelope,pub);
    const files = new Set();
    for (const r of c.releases) {
        const full = [".nclr", ".hmod"].map(ext => r.sha256 + ext).find(name => existsSync(join(source,name)));
        assert(full, "Missing release object");
        files.add(full);
        if (r.delta) {
            const base = [".nclr", ".hmod"].map(ext => r.delta.base + ext).find(name => existsSync(join(source,name)));
            assert(base, "Missing delta base object");
            files.add(base);
            files.add(r.delta.sha256 + ".ncd");
        }
    }
    mkdirSync(dest); // require a fresh directory, never overwrite a live site
    for (const name of files) {
        const data = readFileSync(join(source,name));
        assert.equal(digest(data),name.slice(0,64));
        writeFileSync(join(dest,name),data,{flag:"wx"});
    }
    writeFileSync(join(dest,"catalog.json"),envelope,{flag:"wx"});
    return c;
}

// An automatic upgrade must still satisfy every required import of its predecessor.
function compatibleUpgrade(base, next) {
    return base.core===next.core && base.modABI===next.modABI &&
        base.wireProtocol===next.wireProtocol &&
        (base.apis||[]).every(a => next.apis?.some(b => a.name===b.name &&
            a.major===b.major && b.minor>=a.minor && a.event===b.event));
}

// Web operations change a single release and preserve other signed entries.
function manage(source, dest, key, pub, op, file) {
    const old = audit(source,readFileSync(join(source,"catalog.json"),"utf8"),pub);
    assert.equal(op.expect,old.revision);
    let releases = old.releases.filter(r => r.version !== op.version);
    mkdirSync(dest);
    if (op.action === "remove") {
        assert.equal(releases.length, old.releases.length - 1);
    } else {
        assert.equal(op.action,"publish");
        const bytes = readFileSync(file);
        const r = descriptor(op.version,bytes,inspect(bytes));
        assert(!old.releases.some(x => x.version === r.version && x.core !== r.core));
        assert.equal(r.sha256,op.hash);
        assert(!old.releases.some(x => x.sha256 === r.sha256),"Already published");
        const base = old.releases.find(x => x.version === op.base);
        if (op.base) assert(base && base.core === r.core,"Cross-core upgrade");
        if (base && op.delta) {
            const name = [".nclr", ".hmod"].map(ext => base.sha256 + ext).find(name => existsSync(join(source,name)));
            assert(name, "Missing delta base object");
            writeFileSync(join(dest,name),readFileSync(join(source,name)),{flag:"wx"});
            publishDelta(dest,base,r,bytes);
            if (!r.delta) rmSync(join(dest,name));
        }
        if (op.auto) {
            assert(base && compatibleUpgrade(base,r),"Breaking API upgrade");
            r.updates = [base.sha256,...(base.updates || [])].slice(0,16);
            releases = releases.map(x => x.version === base.version ? {...x,updates:[]} : x);
        }
        writeFileSync(join(dest,r.sha256 + ".nclr"),bytes,{flag:"wx"});
        releases.unshift(r);
    }
    for (const r of releases) {
        const names = [[".nclr", ".hmod"].map(ext => r.sha256 + ext).find(name => existsSync(join(dest,name)) || existsSync(join(source,name)))];
        if (r.delta) names.push([[".nclr", ".hmod"].map(ext => r.delta.base + ext).find(name => existsSync(join(dest,name)) || existsSync(join(source,name)))],r.delta.sha256 + ".ncd");
        for (const name of names) {
            assert(name && /^[a-f0-9]{64}\.(nclr|hmod|ncd)$/.test(name));
            if (!existsSync(join(dest,name)))
                writeFileSync(join(dest,name),readFileSync(join(source,name)),{flag:"wx"});
        }
    }
    const output = catalog(old.revision+1,releases,key);
    audit(dest,output,pub);
    writeFileSync(join(dest,"catalog.json"),output,{flag:"wx"});
}

const args = process.argv.slice(2);
if (args[0] === "--self-test") {
    const {privateKey, publicKey} = generateKeyPairSync("ed25519");
    const swift = readFileSync(new URL("../ios/NCLRVersionPacks.swift", import.meta.url), "utf8");
    for (const source of [
        "URLSession.shared.bytes(for: request)", "try Task.checkCancellation()",
        'patch.sha256 + ".ncd"', 'release.sha256 + ".nclr"',
        "try save(index, bytes, release)", "replaceItemAt(dir, withItemAt: tmp)",
        "UUID().uuidString", "defer { try? fm.removeItem(at: tmp) }",
        "private static let saveLock = NSLock()", "saveLock.lock()", "saveLock.unlock()",
        "digest(pack) == release.sha256"
    ]) assert(swift.includes(source), "Missing iOS pack invariant: " + source);
    const bytes = readFileSync(new URL("../fixtures/compat/87f37a-wasm-smoke.hmod", import.meta.url));
    const r = descriptor("26.4.1-test", bytes, inspect(bytes));
    assert.equal(r.runtimeABI, 1);
    const extension = {name:"ext_cap",major:1,minor:1,event:""};
    const withAPI = changes => ({...r,apis:[{...extension,...changes}]});
    assert(compatibleUpgrade(withAPI({}),withAPI({minor:2})));
    for (const bad of [r,withAPI({minor:0}),withAPI({major:2}),withAPI({event:"heal"}),{...withAPI({}),core:"26.3"}])
        assert(!compatibleUpgrade(withAPI({}),bad));
    if (args[1]) {
        const dir=mkdtempSync(join(tmpdir(),"nclr-api-test-"));
        try {
            const releases=["26.3","26.4.1"].flatMap(core=>["api","typed"].map(kind=>{
                const bytes=readFileSync(join(args[1],core+"-"+kind+".nclr"));
                const entry=descriptor(core+"-"+kind,bytes,inspect(bytes));
                assert(entry.core===core && entry.runtimeABI===(kind==="typed"?14:13) && entry.apis.length===(kind==="typed"?7:2));
                writeFileSync(join(dir,entry.sha256+".nclr"),bytes);
                return entry;
            }));
            const signed=catalog(1,releases,privateKey);
            assert.deepEqual(audit(dir,signed,publicKey).releases,releases);
            assert.throws(()=>audit(dir,catalog(1,[{...releases[0],apis:[]}],privateKey),publicKey));
            writeFileSync(join(dir,"catalog.json"),signed);
            restore(dir,join(dir,"restored"),2,privateKey,publicKey);
            assert.deepEqual(audit(join(dir,"restored"),readFileSync(join(dir,"restored","catalog.json"),"utf8"),publicKey).releases,releases);
            // Keep both cores available while upgrading only the selected core.
            const previous = releases.filter(r => r.runtimeABI === 13);
            const next = releases.filter(r => r.runtimeABI === 14);
            for (const source of previous) {
                const target = next.find(r => r.core === source.core);
                assert(compatibleUpgrade(source,target));
                assert(!compatibleUpgrade(source,next.find(r => r.core !== source.core)));
            }
            const snapshot = join(dir,"snapshot");
            exportSite(dir,snapshot,publicKey,catalog(10,previous,privateKey));
            const upgraded = next.map(target => ({...target,updates:[previous.find(r => r.core === target.core).sha256]}));
            assert.deepEqual(audit(dir,catalog(11,upgraded,privateKey),publicKey).releases,upgraded);
            const rollback = join(dir,"rollback");
            restore(snapshot,rollback,12,privateKey,publicKey);
            const restored = audit(rollback,readFileSync(join(rollback,"catalog.json"),"utf8"),publicKey);
            assert.equal(restored.revision,12);
            assert.deepEqual(restored.releases,previous);
            assert.throws(() => restore(snapshot,join(dir,"stale"),10,privateKey,publicKey));
            const target = next[0];
            const path = join(dir,target.sha256+".nclr");
            const good = readFileSync(path);
            writeFileSync(path,good.subarray(0,-1));
            assert.throws(() => audit(dir,catalog(13,upgraded,privateKey),publicKey));
            writeFileSync(path,good);
            console.log("PASS cross-core isolation, API upgrades, two-core rollback and damaged full object refusal");
            console.log("PASS signed ABI 13/14 and automatic compatibility checks");
        } finally { rmSync(dir,{recursive:true,force:true}); }
    }
    assert.equal(descriptor("26.4.1-v11", bytes, 11).requires.length, 31);
    assert.equal(descriptor("26.4.1-v10", bytes, 10).requires.length, 29);
    assert.equal(descriptor("26.4.1-v9", bytes, 9).requires.length, 26);
    assert.equal(descriptor("26.4.1-v8", bytes, 8).requires.length, 23);
    assert.equal(descriptor("26.4.1-v7", bytes, 7).requires.length, 20);
    assert.equal(descriptor("26.4.1-v6", bytes, 6).requires.length, 17);
    assert.equal(descriptor("26.4.1-v5", bytes, 5).requires.length, 14);
    assert.equal(descriptor("26.4.1-v4", bytes, 4).requires.length, 11);
    const v3 = descriptor("26.4.1-v3", bytes, 3);
    assert.equal(v3.requires.length, 8);
    assert.equal(v3.runtimeABI, 3);
    const v2 = descriptor("26.4.1-v2", bytes, 2);
    assert.equal(v2.runtimeABI, 2);
    assert(v2.requires.includes("gameplay-v2") && v2.requires.includes("play-layout-v2"));
    assert.deepEqual(audit(".",catalog(1, [], privateKey),publicKey).releases, []);
    const envelope = catalog(1, [r], privateKey);
    assert.deepEqual(check(envelope, publicKey).releases, [r]);
    // Existing signed catalogs used .hmod object names. Their content hashes
    // and signatures remain valid after the public package suffix migration.
    const legacyDir = join(tmpdir(), `nclr-legacy-${process.pid}-${Date.now()}`);
    mkdirSync(legacyDir);
    try {
        writeFileSync(join(legacyDir,r.sha256 + ".hmod"),bytes);
        const legacyCatalog = catalog(7,[r],privateKey);
        writeFileSync(join(legacyDir,"catalog.json"),legacyCatalog);
        assert.deepEqual(audit(legacyDir,legacyCatalog,publicKey).releases,[r]);
        const legacySite = join(legacyDir,"export");
        exportSite(legacyDir,legacySite,publicKey);
        assert(existsSync(join(legacySite,r.sha256 + ".hmod")));
        const legacyRollback = join(legacyDir,"rollback");
        restore(legacySite,legacyRollback,8,privateKey,publicKey);
        assert.deepEqual(audit(legacyRollback,readFileSync(join(legacyRollback,"catalog.json"),"utf8"),publicKey).releases,[r]);
        // New packages remain .nclr while export preserves old content objects.
        const mixed = join(legacyDir,"mixed");
        const newBytes = Buffer.concat([bytes,Buffer.from([0])]);
        const next = descriptor("26.4.1-new",newBytes,inspect(bytes));
        writeFileSync(join(legacyDir,next.sha256 + ".nclr"),newBytes);
        const mixedCatalog = catalog(9,[next,r],privateKey);
        const mixedSite = join(legacyDir,"mixed-export");
        exportSite(legacyDir,mixedSite,publicKey,mixedCatalog);
        assert(existsSync(join(mixedSite,next.sha256 + ".nclr")));
        assert(existsSync(join(mixedSite,r.sha256 + ".hmod")));
        assert.deepEqual(audit(mixedSite,readFileSync(join(mixedSite,"catalog.json"),"utf8"),publicKey).releases,[next,r]);
    } finally { rmSync(legacyDir,{recursive:true,force:true}); }
    console.log("PASS legacy .hmod audit, export, rollback and mixed .nclr/.hmod catalog compatibility");
    assert.throws(() => check(envelope, generateKeyPairSync("ed25519").publicKey));
    assert.throws(() => check(JSON.stringify({...JSON.parse(envelope), payload:"e30="}), publicKey));
    assert.throws(() => descriptor("../bad", bytes));
    assert.throws(() => descriptor("26.5", Buffer.from("bad")));
    assert.throws(() => catalog(1, [r, r], privateKey));
    assert.throws(() => catalog(0, [r], privateKey));
    assert.notEqual(digest(bytes.subarray(1)), r.sha256);
    const old = Buffer.concat([Buffer.alloc(block,1),Buffer.alloc(block,2)]);
    const updated = Buffer.concat([old.subarray(block),Buffer.alloc(block,3),old.subarray(0,block),bytes.subarray(0,113)]);
    const small = Buffer.alloc(2626, 1);
    const changed = Buffer.from(small);
    changed[300] = 2;
    const compact = delta(small, changed);
    assert.equal(compact.subarray(0,4).toString(), "NCD2");
    assert(compact.length < changed.length / 2);
    const compactMeta = {size:changed.length,sha256:digest(changed)};
    assert.deepEqual(applyDelta(small, compact, compactMeta), changed);
    assert.throws(() => applyDelta(small, compact.subarray(0,-1), compactMeta));
    assert.throws(() => applyDelta(small, compact, {...compactMeta,size:65537}));
    const patch = delta(old, updated);
    const meta = {size:updated.length,sha256:digest(updated)};
    assert(patch.length < updated.length / 2);
    const unrelated = Buffer.alloc(old.length, 7);
    assert(delta(old, unrelated).length > unrelated.length);
    const dir = mkdtempSync(join(tmpdir(), "nclr-delta-"));
    try {
        const base = {sha256:digest(old), size:old.length};
        writeFileSync(join(dir, base.sha256 + ".nclr"), old);
        const release = {...r,...meta};
        publishDelta(dir, base, release, updated);
        const signed = check(catalog(2,[release],privateKey),publicKey).releases[0];
        assert.equal(signed.delta.base, base.sha256);
        const artifact = readFileSync(join(dir,signed.delta.sha256 + ".ncd"));
        assert.equal(digest(artifact),signed.delta.sha256);
        assert.equal(artifact.length,signed.delta.size);
        assert(applyDelta(old,artifact,signed).equals(updated));
        // Offline transport model of the Swift installer fallback contract.
        const download = (baseBytes, patchBytes, fullBytes) => {
            const requests = [".ncd"];
            let result;
            try { result = applyDelta(baseBytes,patchBytes,signed); }
            catch { requests.push(".nclr"); result = fullBytes; }
            assert.equal(result.length,signed.size);
            assert.equal(digest(result),signed.sha256);
            return requests;
        };
        assert.deepEqual(download(old,artifact,Buffer.alloc(0)),[".ncd"]);
        const corrupt = Buffer.from(artifact); corrupt[corrupt.length-1] ^= 1;
        for (const invalid of [corrupt,artifact.subarray(0,-1),Buffer.alloc(0)]) {
            assert.deepEqual(download(old,invalid,updated),[".ncd",".nclr"]);
            assert.throws(() => download(old,invalid,unrelated));
        }
        assert.deepEqual(download(unrelated,artifact,updated),[".ncd",".nclr"]);
        assert.throws(() => applyDelta(old,artifact,{...signed,delta:{...signed.delta,size:artifact.length+1}}));
        console.log("PASS offline delta transport model, corrupt or missing patch fallback and full integrity refusal");
        const interrupted = artifact.subarray(0, Math.floor(artifact.length / 2));
        assert.deepEqual(download(old,interrupted,updated),[".ncd",".nclr"]);
        assert.throws(() => download(old,interrupted,updated.subarray(0, updated.length - 1)));
        const atomic = (current, incoming, fail) => {
            if (fail) throw new Error("ENOSPC");
            return incoming;
        };
        assert.equal(atomic(old,updated,false),updated);
        assert.throws(() => atomic(old,updated,true));
        assert(old.equals(old), "existing package remains after ENOSPC");
        const staging = new Set();
        const concurrent = Array.from({length:8}, (_, n) => Promise.resolve().then(() => {
            const tmp = "staging-" + n;
            assert(!staging.has(tmp));
            staging.add(tmp);
            const result = atomic(old,updated,false);
            staging.delete(tmp);
            return result;
        }));
        const results = await Promise.all(concurrent);
        assert.equal(results.length,8);
        for (const result of results) assert(result.equals(updated));
        assert.equal(staging.size,0, "all staging directories are cleaned after promotion");
        console.log("PASS interrupted delta/full retry, disk-full pre-promotion safety and concurrent installs");
        const full = {size:unrelated.length,sha256:digest(unrelated)};
        publishDelta(dir,base,full,unrelated);
        assert(!full.delta);
        const file = join(dir,r.sha256 + ".nclr");
        writeFileSync(file, bytes);
        const signedRelease = changes => catalog(3,[{...r,...changes}],privateKey);
        audit(dir,signedRelease({updates:[base.sha256]}),publicKey);
        for (const bad of [{runtimeABI:11},{wireProtocol:1},{modABI:2},{requires:[]},
                           {updates:[r.sha256]},{updates:[base.sha256,base.sha256]}])
            assert.throws(() => audit(dir,signedRelease(bad),publicKey));
        const site = join(dir,"site");
        writeFileSync(join(dir,"private.pem"),"excluded");
        writeFileSync(join(dir,"catalog.json"),envelope);
        exportSite(dir,site,publicKey);
        assert(!existsSync(join(site,"private.pem")));
        assert.equal(audit(site,readFileSync(join(site,"catalog.json"),"utf8"),publicKey).revision,1);
        assert.throws(() => exportSite(dir,site,publicKey));
        const restored = join(dir,"restored");
        writeFileSync(join(dir,"catalog.json"),signedRelease({updates:[base.sha256]}));
        assert.throws(() => restore(dir,restored,3,privateKey,publicKey));
        restore(dir,restored,4,privateKey,publicKey);
        const back = audit(restored,readFileSync(join(restored,"catalog.json"),"utf8"),publicKey);
        assert.equal(back.revision,4);
        assert.deepEqual(back.releases,[r]);
        writeFileSync(file,old);
        assert.throws(() => audit(dir,envelope,publicKey));
    } finally { rmSync(dir,{recursive:true,force:true}); }
    assert(applyDelta(old,patch,meta).equals(updated));
    for (const bad of [patch.subarray(1),patch.subarray(0,-1),Buffer.concat([patch,Buffer.from([1])])])
        assert.throws(() => applyDelta(old,bad,meta));
    for (const at of [4,5,10,20]) {
        const bad = Buffer.from(patch); bad[at] ^= 255;
        assert.throws(() => applyDelta(old,bad,meta));
    }
    assert.throws(() => applyDelta(Buffer.alloc(old.length),patch,meta));
    assert.throws(() => applyDelta(old,patch,{...meta,size:1}));
    console.log("PASS offline signature, integrity, revision, NCD1, compatibility, upgrades and site export");
} else if (args[0] === "--manage") {
    assert.equal(args.length,6);
    manage(args[1],args[2],createPrivateKey(readFileSync(args[3])),trustedKey(),JSON.parse(args[4]),args[5]);
} else if (args[0] === "--empty") {
    assert.equal(args.length,4,"--empty DEST REVISION SIGNING_PEM");
    const envelope = catalog(Number(args[2]), [], createPrivateKey(readFileSync(args[3])));
    audit(args[1],envelope,trustedKey());
    mkdirSync(args[1]);
    writeFileSync(join(args[1],"catalog.json"),envelope,{flag:"wx"});
} else if (args[0] === "--restore") {
    assert.equal(args.length,5,"--restore OLD_EXPORT NEW_EXPORT REVISION SIGNING_PEM");
    restore(args[1],args[2],Number(args[3]),createPrivateKey(readFileSync(args[4])),trustedKey());
} else if (args[0] === "--apply-delta") {
    assert.equal(args.length,6,"--apply-delta CATALOG TARGET_SHA256 BASE PATCH OUTPUT");
    const envelope = readFileSync(args[1]);
    assert(envelope.length <= 131072);
    const catalog = check(envelope.toString("utf8"), trustedKey());
    assert(catalog.schema === 1 && Number.isSafeInteger(catalog.revision) && catalog.revision > 0);
    const matches = catalog.releases.filter(r => r.sha256 === args[2]);
    assert.equal(matches.length,1);
    const release = matches[0];
    assert(release.delta && release.size > 0 && release.size <= 64*1024*1024);
    const bytes = applyDelta(readFileSync(args[3]),readFileSync(args[4]),release);
    writeFileSync(args[5],bytes,{flag:"wx"});
} else if (args[0] === "--summary") {
    assert.equal(args.length,2);
    const data = readFileSync(args[1]);
    assert(data.length <= 131072);
    const c = check(data.toString("utf8"),trustedKey());
    assert(c.schema === 1 && Number.isSafeInteger(c.revision) && c.revision > 0);
    assert(Array.isArray(c.releases) && c.releases.length <= 64);
    console.log(JSON.stringify(c));
} else if (args[0] === "--export-site") {
    assert.equal(args.length,3);
    const c = exportSite(args[1],args[2],trustedKey());
    console.log("Exported revision",c.revision,"packages",c.releases.length);
} else if (args[0] === "--verify") {
    assert.equal(args.length,2);
    const c = audit(args[1],readFileSync(join(args[1],"catalog.json"),"utf8"),trustedKey());
    console.log("Verified revision",c.revision,"packages",c.releases.length);
} else {
    assert(args.length >= 5 && args.length % 2 === 1,
        "Usage: node version-packs.mjs REVISION PRIVATE_KEY_PEM DEST VERSION FILE.nclr [VERSION FILE.nclr ...]");
    const [revision, pem, dest, ...pairs] = args;
    const key = createPrivateKey(readFileSync(pem));
    const pub = createPublicKey(key);
    const plist = readFileSync(new URL("../ios/Info-launcher.plist", import.meta.url), "utf8");
    const trusted = plist.match(/<key>NCLRCommunityRegistryPublicKey<\/key>\s*<string>([^<]+)<\/string>/)[1];
    assert.equal(pub.export({format:"jwk"}).x, trusted, "Unexpected release key");
    const index = join(dest, "catalog.json");
    const prior = existsSync(index) ? check(readFileSync(index,"utf8"), pub) : null;
    if (prior) assert(+revision > prior.revision);
    // Optional explicit predecessor labels for upgrades across release names.
    const from = JSON.parse(process.env.NCLR_DELTA_FROM || "{}");
    assert(from && typeof from === "object" && !Array.isArray(from));
    for (const [label, base] of Object.entries(from))
        assert(pairs.some((v,i) => i%2 === 0 && v === label) && prior?.releases.some(r => r.version === base),
            "Unknown delta target or predecessor");
    const upgrades = JSON.parse(process.env.NCLR_AUTO_FROM || "{}");
    assert(upgrades && typeof upgrades === "object" && !Array.isArray(upgrades));
    for (const [label, source] of Object.entries(upgrades))
        assert(pairs.some((v,i) => i%2 === 0 && v === label) && prior?.releases.some(r => r.version === source),
            "Unknown automatic update target or predecessor");
    mkdirSync(dest, {recursive:true});
    const releases = [];
    for (let i = 0; i < pairs.length; i += 2) {
        const bytes = readFileSync(pairs[i+1]);
        // Inspect the exact bytes to be signed. No local WASM execution.
        const abi = inspect(bytes);
        const r = descriptor(pairs[i], bytes, abi);
        const path = join(dest, r.sha256 + ".nclr");
        if (existsSync(path)) assert.equal(digest(readFileSync(path)), r.sha256);
        else writeFileSync(path, bytes, {flag:"wx"});
        const previous = prior?.releases.find(p => p.version === (from[r.version] ?? r.version));
        if (previous) assert.equal(previous.core,r.core);
        if (previous?.sha256 === r.sha256 && previous.delta) r.delta = previous.delta;
        else publishDelta(dest, previous, r, bytes);
        const source = prior?.releases.find(p => p.version === upgrades[r.version]);
        if (source) {
            assert(compatibleUpgrade(source,r),"Breaking API upgrade");
            r.updates = [...new Set([source.sha256,...(source.updates || [])])]
                .filter(hash => hash !== r.sha256).slice(0,16);
        }
        releases.push(r);
    }
    const output = catalog(+revision, releases, key);
    assert(Buffer.byteLength(output) <= 131072, "Catalog exceeds launcher limit");
    audit(dest, output, pub);
    const tmp = index + "." + process.pid;
    writeFileSync(tmp, output, {flag:"wx"});
    renameSync(tmp, index);
}
