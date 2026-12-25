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
    return Number(execFileSync(process.env.PYTHON || "python3", [inspector],
        {input:bytes, encoding:"utf8"}).trim());
}
function descriptor(version, bytes, abi = 1) {
    assert.match(version, /^[0-9][0-9A-Za-z._-]{0,39}$/);
    assert(bytes.length <= max && bytes.subarray(0, 4).toString("hex") === "504b0304");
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
    assert(releases.length > 0 && releases.length <= 64);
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
function delta(base, target) {
    const blocks = new Map();
    for (let i = 0; i + block <= base.length; i += block)
        blocks.set(digest(base.subarray(i, i + block)), i / block);
    const parts = [Buffer.from("NCD1")];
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
    assert.equal(patch.subarray(0,4).toString(), "NCD1");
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
    if (!previous || previous.sha256 === release.sha256 || target.length <= block) return;
    const path = join(dest, previous.sha256 + ".hmod");
    if (!existsSync(path)) return;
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

const args = process.argv.slice(2);
if (args[0] === "--self-test") {
    const {privateKey, publicKey} = generateKeyPairSync("ed25519");
    const bytes = readFileSync(new URL("../fixtures/compat/87f37a-wasm-smoke.hmod", import.meta.url));
    const r = descriptor("26.4.1-test", bytes, inspect(bytes));
    assert.equal(r.runtimeABI, 1);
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
    const envelope = catalog(1, [r], privateKey);
    assert.deepEqual(check(envelope, publicKey).releases, [r]);
    assert.throws(() => check(envelope, generateKeyPairSync("ed25519").publicKey));
    assert.throws(() => check(JSON.stringify({...JSON.parse(envelope), payload:"e30="}), publicKey));
    assert.throws(() => descriptor("../bad", bytes));
    assert.throws(() => descriptor("26.5", Buffer.from("bad")));
    assert.throws(() => catalog(1, [r, r], privateKey));
    assert.throws(() => catalog(0, [r], privateKey));
    assert.notEqual(digest(bytes.subarray(1)), r.sha256);
    const old = Buffer.concat([Buffer.alloc(block,1),Buffer.alloc(block,2)]);
    const updated = Buffer.concat([old.subarray(block),Buffer.alloc(block,3),old.subarray(0,block),bytes.subarray(0,113)]);
    const patch = delta(old, updated);
    const meta = {size:updated.length,sha256:digest(updated)};
    assert(patch.length < updated.length / 2);
    const unrelated = Buffer.alloc(old.length, 7);
    assert(delta(old, unrelated).length > unrelated.length);
    const dir = mkdtempSync(join(tmpdir(), "nclr-delta-"));
    try {
        const base = {sha256:digest(old), size:old.length};
        writeFileSync(join(dir, base.sha256 + ".hmod"), old);
        const release = {...r,...meta};
        publishDelta(dir, base, release, updated);
        const signed = check(catalog(2,[release],privateKey),publicKey).releases[0];
        assert.equal(signed.delta.base, base.sha256);
        const artifact = readFileSync(join(dir,signed.delta.sha256 + ".ncd"));
        assert.equal(digest(artifact),signed.delta.sha256);
        assert.equal(artifact.length,signed.delta.size);
        assert(applyDelta(old,artifact,signed).equals(updated));
        const full = {size:unrelated.length,sha256:digest(unrelated)};
        publishDelta(dir,base,full,unrelated);
        assert(!full.delta);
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
    console.log("PASS offline signature, integrity, revision and NCD1 delta checks");
} else {
    assert(args.length >= 5 && args.length % 2 === 1,
        "Usage: node version-packs.mjs REVISION PRIVATE_KEY_PEM DEST VERSION FILE.hmod [VERSION FILE.hmod ...]");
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
    mkdirSync(dest, {recursive:true});
    const releases = [];
    for (let i = 0; i < pairs.length; i += 2) {
        const bytes = readFileSync(pairs[i+1]);
        // Inspect the exact bytes to be signed. No local WASM execution.
        const abi = inspect(bytes);
        const r = descriptor(pairs[i], bytes, abi);
        const path = join(dest, r.sha256 + ".hmod");
        if (existsSync(path)) assert.equal(digest(readFileSync(path)), r.sha256);
        else writeFileSync(path, bytes, {flag:"wx"});
        const previous = prior?.releases.find(p => p.version === (from[r.version] ?? r.version));
        if (previous?.sha256 === r.sha256 && previous.delta) r.delta = previous.delta;
        else publishDelta(dest, previous, r, bytes);
        releases.push(r);
    }
    const output = catalog(+revision, releases, key);
    assert(Buffer.byteLength(output) <= 131072, "Catalog exceeds launcher limit");
    check(output, pub);
    const tmp = index + "." + process.pid;
    writeFileSync(tmp, output, {flag:"wx"});
    renameSync(tmp, index);
}
