import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {execFileSync} from "node:child_process";
import {fileURLToPath} from "node:url";

const output = process.argv[2];
assert.ok(output?.endsWith(".wasm"), "provide a disposable output .wasm path");
execFileSync("rustc", ["--edition", "2024", "--crate-type", "cdylib",
    "--target", "wasm32-unknown-unknown", "-O", "-C", "panic=abort",
    "-C", "link-arg=--max-memory=2097152", "-C", "strip=symbols",
    fileURLToPath(new URL("./food_guest.rs", import.meta.url)), "-o", output]);
const mod = new WebAssembly.Module(readFileSync(output));
assert.deepEqual(WebAssembly.Module.imports(mod), []);
const create = () => new WebAssembly.Instance(mod).exports;
const a = create(), b = create();
const state = x => [0,1,2,3].map(i => x.food_field(i));
assert.ok(Number.isNaN(a.food_tick(2,1,1,10)));
assert.equal(a.food_load(20,6,0,0,20,18),1);
assert.equal(b.food_load(0,0,0,0,20,18),1);
for (let i=0;i<9;i++) assert.equal(a.food_tick(2,1,1,10),0);
assert.equal(a.food_load(0,0,0,0,21,18),0);
assert.ok(Number.isNaN(a.food_tick(7,1,1,10)));
assert.deepEqual(state(a),[20,6,0,9]);
assert.equal(a.food_tick(2,1,1,10),1);
assert.deepEqual(state(a),[20,6,6,0]);
assert.equal(a.food_tick(2,1,0,20),0);
assert.deepEqual(state(a),[20,5,2,0]);
assert.deepEqual(state(b),[0,0,0,0]);
for (let i=0;i<79;i++) assert.equal(b.food_tick(3,0,0,1),0);
const restored = create();
assert.equal(restored.food_load(...state(b),20,18),1);
assert.equal(restored.food_tick(2,0,0,1),0);
assert.equal(b.food_tick(3,0,0,1),-1);
assert.deepEqual(state(a),[20,5,2,0]);
assert.throws(() => a.memory.grow(33), RangeError);
console.log("PASS WASM regeneration, exhaustion, starvation, restore, isolation and memory cap");
