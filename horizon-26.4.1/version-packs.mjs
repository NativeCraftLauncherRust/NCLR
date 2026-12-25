/** Offline release tool. Takes existing packages only. Never uploads or compiles. */
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";
import { readFileSync, writeFileSync, mkdirSync, renameSync, existsSync } from "node:fs";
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
    console.log("PASS offline signature, integrity, input and revision checks");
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
    if (existsSync(index)) assert(+revision > check(readFileSync(index,"utf8"), pub).revision);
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
        releases.push(r);
    }
    const output = catalog(+revision, releases, key);
    check(output, pub);
    const tmp = index + "." + process.pid;
    writeFileSync(tmp, output, {flag:"wx"});
    renameSync(tmp, index);
}
