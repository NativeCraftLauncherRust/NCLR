"""Exercise the actual packaged renderer exports in both unsigned candidates."""
from pathlib import Path
import subprocess
import sys
import zipfile

for core in ("26.3", "26.4.1"):
    with zipfile.ZipFile(Path(sys.argv[1]) / (core + ".nclr")) as archive:
        module = archive.read("pacing.wasm")
    subprocess.run(["node", "-e", """
const assert = require("node:assert/strict");
const mod = new WebAssembly.Module(require("fs").readFileSync(0));
assert.equal(WebAssembly.Module.customSections(mod, "nclr.limit.v1").length, 1);
const {frame_trend} = new WebAssembly.Instance(mod).exports;
const f = Math.fround;
assert.equal(WebAssembly.Module.customSections(mod, "nclr.interval.v1").length, 1);
const legacy = process.argv[1] === "26.3";
assert.equal(WebAssembly.Module.customSections(mod, "nclr.raw_interval.v1").length, Number(legacy));
if (legacy) {
    for (const dt of [0, 1, 99000000, 101000000, 249999999, 250000000, 4000000000]) {
        assert.equal(frame_trend(16,8333333,dt,0,0),
                     Math.round(8333333*f(.9))+Math.round(Math.min(dt,250000000)*f(.1)));
    }
}
for (const previous of [8333333, 16666667, 33333333, 50000000]) {
    for (const sample of [previous, previous*2, Math.floor(previous/2)]) {
        assert.equal(frame_trend(8,previous,sample,0,0),
                     Math.round(previous*f(0.8))+Math.round(sample*f(0.2)));
    }
}
for (const hz of [1,24,30,59,60,90,120,144,165,240,10000]) {
    for (let i = 0; i <= 1000; i++) {
        const share = f(i / 1000);
        assert.equal(frame_trend(4,hz,share,0,0), Math.floor(f(hz / f(1 + share))));
    }
}
assert.equal(frame_trend(0,1,10,1,1),0);
assert.equal(frame_trend(1,1,10,20,1),1);
assert.equal(frame_trend(1,1,10,1,1),2);
assert.equal(frame_trend(3,1,10,1,1),3);
""", core], input=module, check=True)
    print("PASS", core, "frame limit and trend")
