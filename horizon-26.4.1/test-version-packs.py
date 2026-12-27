"""Offline package contract checks. No native code, WASM or game is started."""
import os
from pathlib import Path
import io
import json
import runpy
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
api = runpy.run_path(str(HERE / "inspect-pack.py"))
validate = api["validate"]
inspect = api["inspect"]
entry = api["ENTRY"]
fixtures = HERE.parent / "fixtures/compat"
samples = list(fixtures.glob("*.hmod"))
assert samples and all(inspect(f.read_bytes()) == 1 for f in samples)
example = (HERE / "runtime-v2.example.json").read_bytes()
assert validate(example) == 2


def sample(profile, entry=entry, logic=None, food=None):
    # An in-memory fixture, never exported or signed as a playable version.
    buf = io.BytesIO((fixtures / "87f37a-wasm-smoke.hmod").read_bytes())
    with ZipFile(buf, "r") as old:
        wasm = old.read("mod.wasm")
        manifest = old.read("horizon-mod.toml").replace(b'wasm_smoke', b'nclr_runtime')
    out = io.BytesIO()
    with ZipFile(out, "w") as z:
        z.writestr("mod.wasm", wasm)
        z.writestr("horizon-mod.toml", manifest)
        z.writestr(entry, profile)
        if food is not None:
            z.writestr(api["FOOD"], food)
        if logic is not None:
            z.writestr(api["LOGIC"], logic)
    return out.getvalue()


def document(**changes):
    return json.dumps({"schema": 2, "core_protocol": 779, **changes}).encode()


assert inspect(sample(example)) == 2
assert len(api["LEGACY"]) == 38 and len(api["MODERN"]) == 16
for wire in api["LEGACY"]:
    for direction, key in enumerate(("incoming", "outgoing")):
        slots = api["layout"](wire, direction, [])
        first = next(name for name in slots.values() if list(slots.values()).count(name) == 1)
        moved = api["layout"](wire, direction, [[first, 500]])
        assert moved[500] == first and len(moved) == len(slots)
        assert validate(document(protocols=[{"wire": wire, key: [[first, 500]]}])) == 2
for wire, ids in api["MODERN"].items():
    if wire == "779":
        assert validate(document(protocols=[{"wire": 800, "same_layout_as": 779, "label": "fixture",
            "incoming_swaps": [[2,3]], "outgoing_swaps": [[1,2]]}])) == 2
        continue
    assert validate(document(protocols=[{"wire": int(wire), "incoming_swaps": [ids[0][:2]],
                                        "outgoing_swaps": [ids[1][:2]]}])) == 2
invalid = [
    document(schema=3), document(core_protocol=780), document(extra=True),
    document(gameplay={"heal_ticks": 0}), document(gameplay={"climb_ascent": float("inf")}),
    document(gameplay={"hive_capacity": True}), document(gameplay={"villager_food": {"bad": 2}}),
    document(gameplay={"weapon_bonus": {"minecraft:stone_sword": -3}}),
    b'{"schema":2,"schema":2,"core_protocol":779}', b' ' * (api["LIMIT"] + 1),
    document(protocols=[{"wire": 47}, {"wire": 47}])
]
for row in [
    {"wire": 47, "incoming": [["chat", 0]]}, {"wire": 47, "outgoing": [["missing", 2]]},
    {"wire": 47, "chat_limit": 101}, {"wire": 47, "allow_transfer": True},
    {"wire": 777, "incoming_swaps": [[0, 1], [1, 2]]}, {"wire": 777, "outgoing_swaps": [[0, 511]]},
    {"wire": 777, "outgoing": [["chat", 1]]}, {"wire": 779, "incoming_swaps": [[1,2]]},
    {"wire": 800, "same_layout_as": 778, "label":"bad"},
    {"wire": 800, "same_layout_as": 779}, {"wire": 777, "same_layout_as": 779, "label":"bad"},
    {"wire": 800, "same_layout_as": 779, "label":"bad", "outgoing_swaps":[[1,500]]},
    {"wire": 47, "incoming_swaps": [[1,2]]}, {"wire": 9999}, {"wire": 6}, {"wire": 47, "login": []}
]:
    invalid.append(document(protocols=[row]))
v3 = entry.replace("v2", "v3")
assert inspect(sample((HERE / "runtime-v3.example.json").read_bytes(), v3)) == 3
bad_v3 = [example, document(schema=3, render={"matrix": [[1]]}), document(schema=3, render={"cloud": 3}),
          document(schema=3, worldgen={"bad": {}}), document(schema=3, worldgen={"biomes": {"nclr_runtime:a": {}}}),
          document(schema=3, worldgen={"features": {"minecraft:../bad": {}}})]
for wire, ops in [(779, [["copy",1]]), (47, [["copy",1]]), (777, [["copy",0]]),
                  (777, [["expect_u8",256]]), (777, [["copy",1]] * 33), (777, [["unknown",1]])]:
    bad_v3.append(document(schema=3, protocols=[{"wire":wire,"incoming_fields":[[1,ops]]}]))
bad_v3.append(document(schema=3, protocols=[{"wire":777,"registry_aliases":{"a:b":{"a:c":"a:d","a:e":"a:d"}}}]))
bad_v3.extend([
    document(schema=3, protocols=[{"wire":777,"registry_aliases":{"a:b":{"a:c":"a:c"}}}]),
    document(schema=3, protocols=[{"wire":777,"registry_aliases":{f"a:r{i}":{} for i in range(65)}}]),
    document(schema=3, protocols=[{"wire":777,"registry_aliases":{"a:b":{f"a:s{i}":f"a:t{i}" for i in range(4097)}}}]),
    document(schema=3, protocols=[{"wire":779,"registry_aliases":{"a:b":{"a:c":"a:d"}}}]),
])
assert validate(document(schema=3, protocols=[{"wire":777,"registry_aliases":{"minecraft:block":{"nclr:old":"minecraft:new"}}}])) == 3
wire_scoped_aliases = {
    "wire": 800, "same_layout_as": 779, "label": "fixture",
    "registry_aliases": {"minecraft:block": {"nclr:old": "minecraft:new"}},
}
assert validate(document(schema=3, protocols=[wire_scoped_aliases])) == 3
assert validate(document(schema=3, protocols=[wire_scoped_aliases, {"wire": 801, "same_layout_as": 779, "label": "other"}])) == 3
v4 = entry.replace("v2", "v4")
example4 = (HERE / "runtime-v4.example.json").read_bytes()
assert inspect(sample(example4, v4)) == 4
bad_v3.extend([example4, document(schema=3, lightmap=[]), document(schema=3, protocols=[
    {"wire":777, "incoming_fields":[[1,[["zigzag_decode",0]]]]}])])
bad_v4 = [example, document(schema=4, density={"minecraft:overworld":[["mul",65]]}),
          document(schema=4, density={"minecraft:overworld":[["add","../file"]]}),
          document(schema=4, density={"minecraft:overworld":[["add",1]]*13})]
for chain in [[["unknown",0]], [["constant",5]], [["add",0]], [["channel",0]]*2,
              [["u",0]]*9+[["mul",0]]*8, [["channel",0]]+[["invert",0]]*32]:
    bad_v4.append(document(schema=4, lightmap=chain))
for op in [["zigzag_encode",1], ["bytes_varint_to_u16",65536], ["bytes_u16_to_varint",0]]:
    bad_v4.append(document(schema=4, protocols=[{"wire":777,"incoming_fields":[[1,[op]]]}]))
v5 = entry.replace("v2", "v5")
example5 = (HERE / "runtime-v5.example.json").read_bytes()
assert inspect(sample(example5, v5)) == 5
assert inspect(sample(example5.replace(b"u24be", b"u24le"), v5)) == 5
bad_v4.extend([example5, document(schema=4, gpu_post=[["gamma",1]]),
               document(schema=4, protocols=[{"wire":800,"same_layout_as":779,"label":"fixture","framing":"u24be"}])])
bad_v5 = [example4, document(schema=5, protocols=[{"wire":779, "framing":"u24be"}]),
          document(schema=5, protocols=[{"wire":777, "framing":"u24le"}]),
          document(schema=5, protocols=[{"wire":800,"same_layout_as":779,"label":"fixture","framing":"raw"}])]
for stages in [[["gamma",0]], [["exposure",4]], [["contrast",True]], [["shader",1]], [["gamma",1]]*9]:
    bad_v5.append(document(schema=5, gpu_post=stages))
for layer in [["add","n:x",1,0,5],["max","n:x",0,1,1],["min","n:x",1,-1,1],
              ["ridge","../bad",1,1,1],["invalid","n:x",1,1,1]]:
    bad_v5.append(document(schema=5, noise_layers={"minecraft:overworld":[layer]}))
v6 = entry.replace("v2", "v6")
example6 = (HERE / "runtime-v6.example.json").read_bytes()
assert inspect(sample(example6, v6)) == 6
assert inspect(sample(example6.replace(b'"zlib", 3', b'"deflate", 9'), v6)) == 6
alias = {"wire":800, "same_layout_as":779, "label":"fixture"}
bad_v5.extend([example6, document(schema=5, gpu_kernel=[1]+[0]*8),
               document(schema=5, protocols=[dict(alias, compression=["deflate",1])])])
bad_v6 = [example5, document(schema=6, protocols=[{"wire":779, "compression":["zlib",2]}])]
for k in [[0]*9, [1]*9, [False]*9, [5]+[0]*8, [1]*8]:
    bad_v6.append(document(schema=6, gpu_kernel=k))
for i, bad in enumerate(["bad","a:../x","a:",0,65,-3,5,1.1]):
    args = ["a:b","a:x","a:z",.2,1,.1,3,.5]
    args[i] = bad
    bad_v6.append(document(schema=6, warped_noise={"minecraft:overworld":args}))
for mode in [["zlib",0],["deflate",10],["unknown",1],["zlib",True],["deflate"]]:
    bad_v6.append(document(schema=6, protocols=[dict(alias, compression=mode)]))
v7 = entry.replace("v2", "v7")
example7 = (HERE / "runtime-v7.example.json").read_bytes()
assert inspect(sample(example7, v7)) == 7
bad_v6.extend([example7, document(schema=6, gpu_sampler=["linear","nearest","clamp"]),
               document(schema=6, protocols=[dict(alias, run_codec=[3, []])])])
bad_v7 = [example6, document(schema=7, gpu_sampler=["linear","nearest","border"]),
          document(schema=7, octave_samplers={"nclr_runtime:a":[1,1,0]}),
          document(schema=7, protocols=[{"wire":779,"run_codec":[3,[]]}]),
          document(schema=7, protocols=[dict(alias, compression=["zlib",1], run_codec=[3,[]])])]
for args in [[2,[]],[17,[]],[3,[["bad",1]]],[3,[["xor",0]]],[3,[["delta",65]]],[3,[["xor",1]]*5]]:
    bad_v7.append(document(schema=7, protocols=[dict(alias, run_codec=args)]))
for a,b in [(b"base_octave",b"firstOctave"),(b"0.75",b"0.01"),(b"1.125",b"3.0"),
            (b"42",b"-1"),(b'"octave_count": 3',b'"octave_count": 2')]:
    assert a in example7
    bad_v7.append(example7.replace(a,b))
v8 = entry.replace("v2", "v8")
example8 = (HERE / "runtime-v8.example.json").read_bytes()
assert inspect(sample(example8, v8)) == 8
assert inspect(sample(document(schema=8, protocols=[dict(alias, run_codec=[3, []])]), v8)) == 8
bad_v7.extend([example8, document(schema=7, metal_surface=["auto",2])])
bad_v8 = [example7]
for mode in [["fifo",0],["mailbox",4],["native",1],["auto",True]]:
    bad_v8.append(document(schema=8, metal_surface=mode))
inp = [["input",0]]
for ops in [[], [["add",0]], inp*2+[["add",0]], [["constant",2]], inp+[["tap",[5,0]],["mul",0]],
            inp+[["noise","a:b"],["add",0]], inp+[["constant",5],["max",0]], inp+[["shader",0]],
            inp+[["abs",0]]*24, inp+[["tap",[1,0]],["mul",0]]*7, inp+[["constant",1]]*8+[["mul",0]]*8]:
    bad_v8.append(document(schema=8,pixel_program=ops))
for op in [["noise","nclr_runtime:missing"],["tap",[0,0]]]:
    bad_v8.append(document(schema=8,terrain_programs={"minecraft:overworld":inp+[op,["add",0]]}))
v9 = entry.replace("v2", "v9")
example9 = (HERE / "runtime-v9.example.json").read_bytes()
assert inspect(sample(example9, v9)) == 9
assert inspect(sample(example8.replace(b'"schema": 8', b'"schema": 9'), v9)) == 9
bad_v8.extend([example9, document(schema=8, metal_device=["performance","default","batch"])])
bad_v9 = [example8]
for options in [["raw","compact","batch"],["performance","raw","batch"],["low_power","compact","raw"],[]]:
    bad_v9.append(document(schema=9, metal_device=options))
bind = [["pipeline",0],["texture",0]]
for ops in [[], bind, bind+[["rows",1]], bind+[["columns",9]], bind+[["draw",1]],
            bind+[["dispatch",0]], bind+[["draw",False]], [["draw",0]]+bind,
            [["texture",0]]*2+[["draw",0]], [["pipeline",0]]*2+[["draw",0]]]:
    bad_v9.append(document(schema=9,post_commands={"copy":ops}))
bad_v9.append(document(schema=9,post_commands={"pack_filter":bind+[["draw",0]]}))
for extent in [1, 2, 3, 7, 15, 1179, 2556, 4095, 16384]:
    for parts in range(2,9):
        count = min(parts, extent)
        spans = [(i*extent//count, (i+1)*extent//count) for i in range(count)]
        assert spans[0][0] == 0 and spans[-1][1] == extent
        assert all(a < b for a,b in spans) and all(a[1] == b[0] for a,b in zip(spans, spans[1:]))
v10 = entry.replace("v2", "v10")
example10 = (HERE / "runtime-v10.example.json").read_bytes()
for abi in range(2, 11):
    payload = (HERE / f"runtime-v{abi}.example.json").read_bytes()
    assert inspect(sample(payload, entry.replace("v2", f"v{abi}"))) == abi
assert inspect(sample(example10.replace(b'"host"', b'"rebind"'), v10)) == 10
assert inspect(sample(example9.replace(b'"schema": 9', b'"schema": 10'), v10)) == 10
bad_v9.extend([example10, document(schema=9, metal_recovery=[[100],"host"])])
bad_v10 = [example9, document(schema=10,draw_rules={"pack_filter":[]})]
for policy in [[[], "host"], [[0],"host"], [[1501],"host"], [[300,200],"host"],
               [[100]*5,"rebind"], [[1000]*4,"host"], [[True],"host"], [[250],"native"]]:
    bad_v10.append(document(schema=10,metal_recovery=policy))
rule = [1,1,"current","draw",0]
for rows in [[], [rule,rule], [rule,[1024,1,"copy","rows",2]], [[1,1,"pointer","draw",0]],
             [[1,1,"current","rows",9]], [[1,1,"fxaa","draw",1]], [[1,1,"copy","execute",0]],
             [[0,1,"copy","draw",0]], [[16385,1,"fxaa","draw",0]], [[1,1,42,"draw",0]]]:
    bad_v10.append(document(schema=10,draw_rules={"fxaa":rows}))
v11 = entry.replace("v2", "v11")
example11 = (HERE / "runtime-v11.example.json").read_bytes()
# Fixed identity-function bytes for structural inspection. No compiler or VM.
identity = bytes.fromhex("0061736d01000000 010a0160057c7c7c7c7c017c 03020100 070801046865616c0000 0a0601040020000b")
assert inspect(sample(example11, v11, identity)) == 11
if guest_path := os.environ.get("NCLR_FOOD_GUEST"):
    guest = Path(guest_path).read_bytes()
    assert inspect(sample(example11, v11, identity, guest)) == 11
    for broken in (guest[:-1], guest.replace(b"food_tick", b"food_fail")):
        try:
            inspect(sample(example11, v11, identity, broken))
        except ValueError:
            continue
        raise AssertionError("accepted malformed food module")
    print("PASS packaged food guest, truncated body and missing tick export")
bad_logic = [(example10,v10,identity),(example11,v11,None),(example11,v10,identity)]
for names in [[], ["bad"], ["heal","heal"], ["attack"], ["heal","climb"]]:
    bad_logic.append((document(schema=11,logic_hooks=names),v11,identity))
for invalid_module in [identity[:-1], b"x"*65537, b"not wasm", identity[:8]+b"\x02\x01\x00"+identity[8:],
                       identity.replace(b"\x7c",b"\x7f"), identity+b"\x08\x01\x00",identity+b"\x05\x01\x00",
                       identity.replace(b"heal",b"noop"), identity[:8]]:
    bad_logic.append((example11,v11,invalid_module))
bad_logic.extend([(example11,v11,identity,b""), (example11,v11,identity,identity),
                  (example11,v11,identity,bytes(65537)), (example10,v10,None,identity)])
for args in bad_logic:
    try:
        inspect(sample(*args))
    except ValueError:
        continue
    raise AssertionError("accepted malformed logic")
for name, data in [(v10,b) for b in bad_v10] + [(v9,b) for b in bad_v9] + [(v8,b) for b in bad_v8] + [(v7,b) for b in bad_v7] + [(v6,b) for b in bad_v6] + [(v5,b) for b in bad_v5] + [(v4,b) for b in bad_v4] + [(entry, b) for b in invalid] + [(v3,b) for b in bad_v3]:
    try:
        inspect(sample(data,name))
    except ValueError:
        continue
    raise AssertionError(data[:128])
release = runpy.run_path(str(HERE/"release-baselines.py"))
for core in ("26.3","26.4.1"):
    raw = release["package"](core)
    assert inspect(raw)==12
    with ZipFile(io.BytesIO(raw)) as z:
        assert api["baseline"](z)==core
        profile=json.loads(z.read("nclr-engine.json"))
        logic=z.read("logic.wasm")
    for bad in ({"core":"26.5"},{"protocol":0},{"profile_sha256":"0"*64},
                {"mod_abi":2},{"heal_ticks":0},{"food_ticks":True},{"extra":1},{}):
        buf=io.BytesIO()
        with ZipFile(buf,"w") as z:
            z.writestr("nclr-engine.json",json.dumps({**profile,**bad}))
            z.writestr("logic.wasm",logic if bad else logic.replace(bytes([0x6f]),bytes([0x70])))
        try:
            inspect(buf.getvalue())
        except ValueError:
            continue
        raise AssertionError("accepted malformed baseline")
print("PASS v12 dual-core baseline and 16 invalid package cases")
print(f"PASS {len(samples)} existing archives, 38 legacy and 15 modern layouts, {len(invalid)+len(bad_v3)+len(bad_v4)+len(bad_v5)+len(bad_v6)+len(bad_v7)+len(bad_v8)+len(bad_v9)+len(bad_v10)+len(bad_logic)} refusals")

# Only the optional section changes. Old hosts execute the identical trend export.
pacing = release["pacing_program"]
original = pacing(None)
adjusted = pacing((5, 240, 90))
assert adjusted.startswith(original) and adjusted[-3:] == bytes([5, 240, 90])
for module in (original, adjusted, pacing()):
    api["logic_abi"](module, ["frame_trend"])
for bad in (adjusted + adjusted[len(original):], adjusted[:-1], adjusted[:-1]+bytes([241]),
            adjusted[:-3]+bytes([4, 90, 80]), adjusted[:-3]+bytes([30, 0, 120])):
    try:
        api["logic_abi"](bad, ["frame_trend"])
    except ValueError:
        continue
    raise AssertionError("invalid pacing module accepted")
for core in ("26.3", "26.4.1"):
    for thresholds in (None, (7, 60, 90)):
        data = release["package"](core, pacing=True, streaks=thresholds)
        with ZipFile(io.BytesIO(data)) as archive:
            assert archive.read("pacing.wasm") == pacing(thresholds)
        assert inspect(data) == 12
print("PASS both legacy and configurable frame policies and five malformed sections")

interval_marker = b"\x00\x11\x10nclr.interval.v1"
interval = pacing(smoothing=True)
assert interval.count(interval_marker) == 1
api["logic_abi"](interval, ["frame_trend"])
for bad in (interval + interval_marker, original + b"\x00\x12\x10nclr.interval.v1\x01"):
    try:
        api["logic_abi"](bad, ["frame_trend"])
    except ValueError as error:
        assert "frame interval section" in str(error)
    else:
        raise AssertionError("invalid frame interval marker accepted")

raw_marker = bytes([0,21,20]) + b"nclr.raw_interval.v1"
raw_interval = pacing(smoothing=True, legacy_interval=True)
assert raw_interval.count(raw_marker) == 1
api["logic_abi"](raw_interval, ["frame_trend"])
for bad in (raw_interval + raw_marker, original + bytes([0,22,20]) + b"nclr.raw_interval.v1!"):
    try:
        api["logic_abi"](bad, ["frame_trend"])
    except ValueError as error:
        assert "raw interval section" in str(error)
    else:
        raise AssertionError("invalid raw interval marker accepted")

limit_marker = b"\x00\x0e\x0dnclr.limit.v1"
limited = pacing(frame_limit=True)
assert limited.count(limit_marker) == 1
api["logic_abi"](limited, ["frame_trend"])
for bad in (limited + limit_marker, original + b"\x00\x0f\x0dnclr.limit.v1\x01"):
    try:
        api["logic_abi"](bad, ["frame_trend"])
    except ValueError as error:
        assert "frame limit section" in str(error)
    else:
        raise AssertionError("invalid frame limit marker accepted")
print("PASS optional frame limit marker and duplicate or malformed section refusal")

for core in ("26.3", "26.4.1"):
    assert inspect(release["package"](core, fluid_ticks=[1,1200,10])) == 12
    for delays in ([], [1,2], [1,2,3,4], [0,30,10], [5,1201,10], [True,30,10], [1.5,2,3]):
        try:
            release["package"](core, fluid_ticks=delays)
        except ValueError:
            continue
        raise AssertionError("invalid fluid tick policy accepted")
print("PASS bounded water, lava and fast lava intervals")
split = [[i,i] for i in range(5)]
merged = [[0,0],[1,2],[3,4]]
for core, rows, wrong in (("26.3",split,merged), ("26.4.1",merged,split)):
    assert inspect(release["package"](core, fluid_registry=rows)) == 12
    for invalid in (wrong, rows[:-1], [[False,0]] + rows[1:], [[0,9]] + rows[1:]):
        try:
            release["package"](core, fluid_registry=invalid)
        except ValueError:
            continue
        raise AssertionError("invalid fluid layout accepted")
print("PASS both fluid registry layouts and cross-version rejection")

limits = dict(overdue_ms=50, frame_us=1000, catchup_us=4000)
for core in ("26.3", "26.4.1"):
    batch = release["ingress_program"](core)
    for hook in (None, release["ingress_program"](), batch):
        data = release["package"](core, ingress=limits, ingress_wasm=hook)
        assert inspect(data) == 12
    marker = bytes([0,14,13]) + b"nclr.batch.v1"
    assert batch.count(marker) == 1
    for policy, hook in ((None, release["ingress_program"]()), (limits, pacing()),
                         (limits, batch + marker), (limits, batch + bytes([0,15,13]) + b"nclr.batch.v1!")):
        try:
            release["package"](core, ingress=policy, ingress_wasm=hook)
        except ValueError:
            continue
        raise AssertionError("accepted an unbounded or incorrectly named ingress module")
print("PASS both budget-only and WASM ingress packages and duplicate or invalid batch policy markers")

for core in ("26.3", "26.4.1"):
    for enabled in (False, True):
        data = release["package"](core, clock=True, weather=enabled)
        assert inspect(data) == 12
        with ZipFile(io.BytesIO(data)) as archive:
            module = archive.read("clock.wasm")
            assert api["clock_weather"](module) is enabled
            if enabled:
                try:
                    api["clock_weather"](module.replace(b"weather_step", b"weather_badx"))
                except ValueError:
                    pass
                else:
                    raise AssertionError("accepted an unknown clock hook")
    try:
        release["package"](core, weather=True)
    except ValueError:
        pass
    else:
        raise AssertionError("weather requires a clock")
print("PASS old clock, weather extension and missing or unknown hooks on both versions")

for core in ("26.3", "26.4.1"):
    assert inspect(release["package"](core, autosave=[[0,300],[20,120]])) == 12
    for bands in ([], [[1,300]], [[0,59]], [[0,301]], [[0,True]], [[0,300],[0,60]],
                  [[0,300],[10001,120]], [[0,300],[20,120],[10,120]], [[i,120] for i in range(9)]):
        try:
            inspect(release["package"](core, autosave=bands))
        except ValueError as error:
            assert "autosave" in str(error)
        else:
            raise AssertionError(bands)
print("PASS both autosave policies and malformed schedules")

for core in ("26.3","26.4.1"):
    for wires in ([], [777], [779], [777,779]):
        assert inspect(release["package"](core, known_core=wires)) == 12
    for wires in ([777.0], [777,777], [778], [779,777], "777"):
        try:
            inspect(release["package"](core, known_core=wires))
        except ValueError as error:
            assert "known core" in str(error)
        else:
            raise AssertionError(wires)
print("PASS known core negotiation policies")
