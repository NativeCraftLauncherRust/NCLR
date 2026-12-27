"""Reproducible signed-catalog inputs. No iOS build or mod fixture required."""
from pathlib import Path
import hashlib
import io
import json
import subprocess
import sys
from zipfile import ZipFile, ZipInfo

HERE = Path(__file__).resolve().parent


def logic():
    # (fallback mask, player tick, health interval, food interval, reserved)
    # Return bit 0 for healing + saturation and bit 1 for food regeneration.
    def vec(data):
        assert len(data) < 128
        return bytes([len(data)]) + data

    def section(i, data):
        return bytes([i]) + vec(b"\1" + data)

    def due(arg):
        # local.get 1; i32.trunc_f64_s; local.get arg; i32.trunc_f64_s;
        # i32.rem_s; i32.eqz
        return bytes([0x20, 1, 0xaa, 0x20, arg, 0xaa, 0x6f, 0x45])

    body = b"\0" + due(2) + due(3) + bytes([0x41, 1, 0x74, 0x72, 0xb8, 0x0b])
    return (b"\0asm\1\0\0\0" + section(1, b"\x60\5" + b"\x7c"*5 + b"\1\x7c")
            + section(3, b"\0") + section(7, vec(b"regeneration") + b"\0\0")
            + section(10, vec(body)))


def clock_program(weather=False):
    # clock_step(partial_tick, delta, rate, reserved, reserved) -> f64
    # local.get 0; local.get 1; local.get 2; f64.mul; f64.add
    def vec(data):
        return bytes([len(data)]) + data
    def section(i, data, count=1):
        return bytes([i]) + vec(bytes([count]) + data)
    code = bytes([0, 32,0, 32,1, 32,2, 0xa2,0xa0, 11])
    # level_flags(running, still, ...): bit 0 holds visual timers while
    # frozen and still, bit 1 counts down item use even on frozen ticks.
    # (1 - running) * still + 2
    import struct
    flags = (bytes([0, 68]) + struct.pack("<d", 1.) + bytes([32,0,0xa1,32,1,0xa2,68])
             + struct.pack("<d", 2.) + bytes([0xa0,11]))
    hooks = [(b"clock_step", code), (b"level_flags", flags)]
    if weather:
        # Round the addition as f32, exactly like Weather::tick_levels.
        def f32(value):
            return bytes([0x43]) + struct.pack("<f", value)
        step = (bytes([0, 32,0,0xb6]) + f32(0.01) + f32(-0.01)
                + bytes([32,1,0xaa,0x1b,0x92]) + f32(0) + bytes([0x97])
                + f32(1) + bytes([0x96,0xbb,11]))
        # Slot 3 = 1: positive timer tick. Magnitude is remaining + 2
        # (legacy level results never exceed 1), sign is the new active flag.
        timer = bytes([
            32,0,0xaa,65,1,0x6a,0xb8,  # ticks + 1, unsigned for i32::MAX
            34,0,0x9a,32,0,           # negative and positive encodings
            32,1,0xaa,32,0,0xab,65,2,0x46,0x73,0x1b,
        ])
        step = bytes([0,32,3,0xaa,4,0x7c]) + timer + bytes([5]) + step[1:] + bytes([11])
        hooks.append((b"weather_step", step))
    count = len(hooks)
    return (bytes.fromhex("0061736d01000000") + section(1, bytes([96,5]+[124]*5+[1,124]))
            + section(3, bytes(count), count)
            + section(7, b"".join(vec(name)+bytes([0,i]) for i,(name,_) in enumerate(hooks)), count)
            + section(10, b"".join(vec(body) for _,body in hooks), count))


def ingress_program(batch_version=None):
    # (oldest_us, overdue_us, normal_us, catchup_us, queued) -> budget_us.
    # select(catchup, normal, oldest >= overdue), matching Duration comparison.
    def vec(data):
        return bytes([len(data)]) + data
    def section(i, data):
        return bytes([i]) + vec(bytes([1]) + data)
    code = bytes([0, 32,3, 32,2, 32,0, 32,1, 0x66, 0x1b, 11])
    marker = b""
    if batch_version is not None:
        import struct
        if batch_version not in ("26.3", "26.4.1"):
            raise ValueError("unknown batch policy")
        marker = bytes([0]) + vec(vec(b"nclr.batch.v1"))
        # Negative queue lengths select rate (-1) or ACK window (-2).
        # Inputs: sanitized request, previous rate, congestion, window.
        def f(value):
            return bytes([0x43]) + struct.pack("<f", value)
        def get(i):
            return bytes([32, i, 0xb6])
        busy = bytes([32, 2, 0xaa])
        rate, window = get(0) + f(64) + bytes([0x96]), f(10)
        if batch_version == "26.4.1":
            def cap(scale, floor):
                return get(1) + f(scale) + bytes([0x94]) + f(floor) + bytes([0x97])
            rate = get(0) + cap(.5, 4) + cap(2, 9) + busy + bytes([0x1b,0x96])
            window = (get(3) + f(1) + bytes([0x93]) + f(1) + bytes([0x97])
                      + get(3) + f(1) + bytes([0x92]) + f(10) + bytes([0x96])
                      + busy + bytes([0x1b]))
        code = (bytes([0,32,4,0xb6]) + f(0) + bytes([0x5d,4,0x7c])
                + rate + window + get(4) + f(-1) + bytes([0x5b,0x1b,0xbb,5])
                + code[1:] + bytes([11]))
        assert len(code) < 126
    return (bytes.fromhex("0061736d01000000") + marker + section(1, bytes([96,5]+[124]*5+[1,124]))
            + section(3, bytes(1)) + section(7, vec(b"ingress_us")+bytes(2))
            + section(10, vec(code)))


def pacing_program(streaks=(30, 180, 120), frame_limit=False, smoothing=False, legacy_interval=False):
    """Streaks are reduce, improve, native. None reproduces the original module."""
    if streaks is not None and (len(streaks) != 3 or
            any(type(n) is not int or not 5 <= n <= 240 for n in streaks)):
        raise ValueError("invalid frame streaks")
    import struct
    def length(n):
        return bytes([n]) if n < 128 else bytes([128 | (n & 127), n >> 7])
    def vec(data):
        return length(len(data)) + data
    def section(i,data):
        return bytes([i]) + vec(bytes([1]) + data)
    def f32(i):
        return bytes([0x20,i,0xb6])  # local.get, f32.demote_f64
    def flag(mask):
        return bytes([0x20,0,0xaa,0x41,mask,0x71])
    def compare(i, ratio, op):
        return f32(i) + f32(2) + b"\x43" + struct.pack("<f",ratio) + bytes([0x94,op])
    def choose(cond, yes, no):
        return cond + bytes([4,0x7c]) + yes + bytes([5]) + no + bytes([11])
    hold,reduce,improve,native = [b"\x44"+struct.pack("<d",n) for n in range(4)]
    lt,gt = 0x5d,0x5e
    both,either = bytes([0x71]),bytes([0x72])
    # Flags: bit zero active, bit one valid GPU sample. Normalize before AND.
    gpu = flag(2) + bytes([0x45,0x45])
    slow = compare(3,1.12,gt) + gpu + bytes([0x45]) + compare(4,1.25,gt) + both + either
    reduce_now = compare(3,1.75,gt) + compare(4,2.25,gt) + either
    native_now = gpu + compare(3,0.80,lt) + both + compare(4,2.15,lt) + both
    improve_now = f32(1) + bytes([0x43,0,0,0,0,gt]) + compare(3,1.35,lt) + both + compare(4,2.10,lt) + both
    active = choose(reduce_now,reduce,choose(native_now,native,choose(improve_now,improve,hold)))
    body = choose(flag(1),active,choose(slow,reduce,hold))
    if frame_limit:
        # f32.floor(hz / (1 + normalized intermediate-frame share))
        limit = f32(1) + bytes([0x43,0,0,128,63]) + f32(2) + bytes([0x92,0x95,0x8e,0xbb])
        body = choose(flag(4),limit,body)
    # Promote the exact f32 weights before multiplying integer nanoseconds.
    # Rust Duration rounds each product separately, ties to even.
    def weighted(index, weight, cap=False):
        term = bytes([0x20,index])
        if cap:
            term += bytes([0x44]) + struct.pack("<d", 250e6) + bytes([0xa4])
        return term + bytes([0x43]) + struct.pack("<f", weight) + bytes([0xbb,0xa2,0x9e])
    if smoothing:
        body = choose(flag(8), weighted(1,0.8) + weighted(2,0.2) + bytes([0xa0]), body)
    if legacy_interval:
        # Opcode 16 sees raw time before the modern stall filter.
        body = choose(flag(16), weighted(1,.9) + weighted(2,.1,True) + bytes([0xa0]), body)
    code = bytes([0]) + body + bytes([11])
    return (bytes.fromhex("0061736d01000000") + section(1, bytes([96,5]+[124]*5+[1,124]))
            + section(3, bytes([0])) + section(7, vec(b"frame_trend")+bytes(2))
            + section(10, vec(code))
            + (b"\0" + vec(vec(b"nclr.limit.v1")) if frame_limit else b"")
            + (b"\0" + vec(vec(b"nclr.interval.v1")) if smoothing else b"")
            + (b"\0" + vec(vec(b"nclr.raw_interval.v1")) if legacy_interval else b"")
            + (b"" if streaks is None else b"\0" + vec(vec(b"nclr.streak.v1") + bytes(streaks))))


def package(core, *, frame_limit=False, smoothing=False, fluid_registry=None, fluid_ticks=None, known_core=None, autosave=None, nbt_transforms=None, pacing=False, streaks=(30, 180, 120), clock=False, weather=False, aliases=None, food_guest=None, apis=None, api_wasm=None, ingress=None, ingress_wasm=None):
    profile = (HERE/"website/download/engines"/(core+".json")).read_bytes()
    doc = json.loads(profile)
    data = {"schema":12, "core":core, "protocol":doc["protocol"], "mod_abi":1,
            "profile_sha256":hashlib.sha256(profile).hexdigest(), "heal_ticks":20, "food_ticks":10}
    if known_core is not None:
        data["known_core"] = known_core
    if autosave is not None:
        data["autosave"] = autosave
    if nbt_transforms is not None:
        data["nbt_transforms"] = nbt_transforms
    if aliases is not None:
        data["aliases"] = aliases
    if fluid_ticks is not None:
        data["fluid_ticks"] = fluid_ticks
    if fluid_registry is not None:
        data["fluid_registry"] = fluid_registry
    if ingress is not None:
        data["ingress"] = ingress
    if (apis is None) != (api_wasm is None):
        raise ValueError("API declarations and module must be supplied together")
    if apis is not None:
        typed = any(row[3] not in ("", "heal", "exhaustion") for row in apis)
        data.update(schema=14 if typed else 13, apis=apis)
    buf = io.BytesIO()
    with ZipFile(buf, "w") as archive:
        entries = [("nclr-engine.json",json.dumps(data, sort_keys=True).encode()),("logic.wasm",logic())]
        if ingress_wasm is not None:
            if ingress is None:
                raise ValueError("missing ingress limits")
            entries.append(("ingress.wasm", ingress_wasm))
        if pacing:
            entries.append(("pacing.wasm", pacing_program(streaks, frame_limit, smoothing, smoothing and core == "26.3")))
        if weather and not clock:
            raise ValueError("weather requires clock")
        if clock:
            entries.append(("clock.wasm", clock_program(weather)))
        if api_wasm is not None:
            entries.append(("api.wasm", api_wasm))
        if food_guest is not None:
            if core not in ("26.3", "26.4.1"):
                raise ValueError("unsupported food core")
            entries.append(("food_guest.wasm", food_guest))
        # Keep WASM offsets stable when policy values change digit count.
        # Preserve historical byte hashes for packs without the new capability.
        if fluid_ticks is not None:
            entries.append(entries.pop(0))
        for name, content in entries:
            entry = ZipInfo(name)
            entry.create_system = 0
            archive.writestr(entry,content)
    raw = buf.getvalue()
    if fluid_registry is not None or fluid_ticks is not None or ingress_wasm is not None or nbt_transforms is not None or pacing or aliases is not None or clock or food_guest is not None or api_wasm is not None or ingress is not None:
        import runpy
        runpy.run_path(str(HERE / "inspect-pack.py"))["inspect"](raw)
    return raw


if __name__ == "__main__":
    dest = Path(sys.argv[1])
    dest.mkdir(exist_ok=True, parents=True)
    for version in ("26.3","26.4.1"):
        raw = package(version)
        assert raw == package(version)
        assert hashlib.sha256(raw).hexdigest() == {
            "26.3":"72af50dfc404c182c387ec554469fa8a509cbb36ef1e4ff588c25a7aca82401d",
            "26.4.1":"99a6a9559cf13bf11b549a439a3735743005b5eca1bc1ba34a4d37d9e8bbd7cc"
        }[version]
        subprocess.run([sys.executable,HERE/"inspect-pack.py"],input=raw,check=True)
        (dest/(version+".nclr")).write_bytes(raw)
        print(version,hashlib.sha256(raw).hexdigest())
    subprocess.run(["node","-e", """
const fn = new WebAssembly.Instance(new WebAssembly.Module(require('node:fs').readFileSync(0))).exports.regeneration;
for (const [a,b] of [[20,10],[13,7]]) {
    for(let i=-100000;i<=100000;i++) {
        if(fn(0,i,a,b,0)!==Number(i%a===0)+2*Number(i%b===0)) throw Error("regeneration mismatch");
    }
}
console.log("PASS 400002 signed tick cases");
"""],input=logic(),check=True)
