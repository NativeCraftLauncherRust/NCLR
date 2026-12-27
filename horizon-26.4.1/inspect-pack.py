"""Inspect official runtime archives offline. No module is executed or extracted."""
import io
import json
import math
try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10 deployment hosts
    import tomli as tomllib
from pathlib import Path
import re
import sys
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
ENTRY = "assets/nclr_runtime/runtime-v2.json"
LIMIT = 256 * 1024
TABLES = (HERE.parent / "port/hzr-legacy/protocol/tables.rs").read_text(encoding="utf8")
LEGACY = {int(p): (inc, out) for p, inc, out in re.findall(
    r'protocol: (\d+),\s+name: "[^"]+",\s+incoming: (PACKETS_\d+),\s+outgoing: (PACKETS_\d+),', TABLES
) if int(p) < 764}
PACKETS = {name: json.loads(array) for name, array in re.findall(
    r'const (PACKETS_\d+): &\[&str\] = &(\[.*?\]);', TABLES
)}
MODERN = json.loads((HERE / "play-ids.json").read_bytes())


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def unique(pairs):
    out = {}
    for key, value in pairs:
        require(key not in out, "duplicate " + key)
        out[key] = value
    return out


def integer(n, low, high):
    return type(n) is int and low <= n <= high


def number(n, high):
    return type(n) in (float, int) and 0 <= n <= high and math.isfinite(n)


def validate_rules(rules):
    limits = {"hive_capacity": 64, "heal_ticks": 12000, "food_ticks": 12000}
    floats = {"heal_amount": 20, "strength_factor": 10, "weakness_penalty": 10,
              "climb_horizontal": 2, "climb_descent": 2, "climb_ascent": 2}
    toggles = {"berry_pricks", "peaceful_regeneration", "climb_collision"}
    require(type(rules) is dict, "expected gameplay object")
    for key, value in rules.items():
        if key in limits:
            require(integer(value, 1, limits[key]), key)
        elif key in floats:
            require(number(value, floats[key]), key)
        elif key in toggles:
            require(type(value) is bool, key)
        elif key in {"villager_food", "villager_pickup", "weapon_bonus"}:
            require(type(value) is dict, key)
            for item, v in value.items():
                require(len(item) <= 128 and re.fullmatch(r"[a-z0-9_./-]+:[a-z0-9_./-]+", item), item)
                require({"villager_food": integer(v, 0, 64), "villager_pickup": type(v) is bool,
                         "weapon_bonus": number(v, 128)}[key], key)
        else:
            raise ValueError("unknown gameplay field " + key)


def layout(wire, direction, moves):
    require(wire in LEGACY, "named moves require a legacy codec")
    original = PACKETS[LEGACY[wire][direction]]
    slots = {i: name for i, name in enumerate(original) if name}
    pending = {}
    for name, target in moves:
        require(name and type(name) is str and original.count(name) == 1, "unknown or ambiguous packet")
        require(integer(target, 0, 511) and target not in pending, "bad packet number")
        source = original.index(name)
        require(source in slots, "duplicate packet")
        pending[target] = slots.pop(source)
    require(not slots.keys() & pending.keys(), "packet number in use")
    return slots | pending



BUNDLES = set("features placed_features noises densities carvers structures structure_sets template_pools processor_lists biomes biome_tags block_tags fluid_tags feature_tags settings rules".split())


def ident(value):
    return (type(value) is str and len(value) <= 128 and re.fullmatch(r"[a-z0-9_.-]+:[a-z0-9_./-]+", value)
            and not set(value.split(":")[1].split("/")) & {"", ".", ".."})

def path(value):
    return (type(value) is str and 0 < len(value) <= 512
            and len(value.split(".")) <= 8
            and all(re.fullmatch(r"[A-Za-z0-9_-]{1,64}", part) for part in value.split(".")))


def noise(value):
    count = value.get("octave_count", 1)
    amp = value.get("base_amplitude", 1)
    mods = value.get("amplitude_modifiers", [])
    norm = value.get("normalize", True)
    require(integer(value.get("base_octave"), -32, 32) and integer(count, 1, 32) and
            number(amp, 1e6) and amp >= 1e-5 and (type(norm) is bool or norm == "legacy") and
            type(mods) is list and len(mods) in (0, count) and all(number(m, 1e6) for m in mods), "noise definition")


def program(ops, gpu, noises):
    require(type(ops) is list and 1 <= len(ops) <= 24, "program length")
    depth = inputs = samples = 0
    for row in ops:
        require(type(row) is list and len(row) == 2, "instruction")
        op, arg = row
        zero = integer(arg, 0, 0)
        if op == "input" and zero:
            inputs += 1
            depth += 1
        elif op == "constant" and type(arg) in (int, float) and abs(arg) <= 4:
            depth += 1
        elif op == "tap" and gpu and type(arg) is list and len(arg) == 2 and all(integer(v, -4, 4) for v in arg):
            samples += 1
            depth += 1
        elif op == "noise" and not gpu and ident(arg) and arg.startswith("nclr_runtime:") and arg in noises:
            samples += 1
            depth += 1
        elif op in ("abs", "negate", "square") and zero and depth >= 1:
            pass
        elif op in ("mul", "add", "min", "max") and zero and depth >= 2:
            depth -= 1
        else:
            raise ValueError("invalid instruction or missing operand")
        require(depth <= 8 and samples <= 6, "program cost")
    require(inputs == depth == 1, "program result")


def recovery(doc):
    if "metal_recovery" in doc:
        policy = doc["metal_recovery"]
        require(type(policy) is list and len(policy) == 2 and policy[1] in ("host", "rebind"), "recovery")
        delays = policy[0]
        require(type(delays) is list and 1 <= len(delays) <= 4 and
                all(integer(n, 100, 1500) for n in delays) and sorted(delays) == delays
                and sum(delays) <= 3250, "retry delays")
    passes = doc.get("draw_rules", {})
    require(type(passes) is dict and passes.keys() <= {"copy", "fxaa", "sharpen"}, "draw targets")
    for rows in passes.values():
        require(type(rows) is list and 1 <= len(rows) <= 8, "rule count")
        seen = []
        for row in rows:
            require(type(row) is list and len(row) == 5, "draw rule")
            width, height, target, draw, n = row
            require(integer(width, 1, 16384) and integer(height, 1, 16384)
                    and not any(width >= w and height >= h for w,h in seen), "unreachable draw rule")
            seen.append((width, height))
            require(target in ("current", "copy", "fxaa", "sharpen") and
                    ((draw == "draw" and integer(n, 0, 0)) or
                     (draw in ("rows", "columns") and integer(n, 2, 8))), "draw rule")


def device_plan(doc):
    prefs = doc.get("metal_device", ["performance", "default", "batch"])
    require(type(prefs) is list and len(prefs) == 3 and prefs[0] in ("performance", "low_power")
            and prefs[1] in ("default", "compact") and prefs[2] in ("batch", "uploads_first"), "device")
    passes = doc.get("post_commands", {})
    require(type(passes) is dict and passes.keys() <= {"copy", "fxaa", "sharpen"}, "post passes")
    for name, ops in passes.items():
        require(type(ops) is list and len(ops) == 3 and all(
            type(op) is list and len(op) == 2 and type(op[0]) is str for op in ops), name)
        require({ops[0][0], ops[1][0]} == {"pipeline", "texture"} and
                all(integer(op[1], 0, 0) for op in ops[:2]), "bindings")
        op, n = ops[2]
        require((op == "draw" and integer(n, 0, 0)) or
                (op in ("rows", "columns") and integer(n, 2, 8)), "draw")


def programs(doc):
    mode = doc.get("metal_surface", ["auto", 2])
    require(type(mode) is list and len(mode) == 2 and mode[0] in ("auto", "fifo", "mailbox")
            and integer(mode[1], 1, 3), "Metal surface")
    if "pixel_program" in doc:
        program(doc["pixel_program"], True, {})
    terrain = doc.get("terrain_programs", {})
    require(type(terrain) is dict and len(terrain) <= 8, "terrain programs")
    for name, ops in terrain.items():
        require(ident(name) and name.startswith(("minecraft:", "nclr_runtime:")), name)
        program(ops, False, doc.get("worldgen", {}).get("noises", {}))


def samplers(doc):
    gpu = doc.get("gpu_sampler", ["linear", "linear", "clamp"])
    require(type(gpu) is list and len(gpu) == 3 and all(f in ("nearest", "linear") for f in gpu[:2])
            and gpu[2] in ("clamp", "mirror", "repeat"), "GPU sampler")
    tables = doc.get("octave_samplers", {})
    require(type(tables) is dict and len(tables) <= 32, "octave samplers")
    for key, settings in tables.items():
        require(key.startswith("nclr_runtime:") and key in doc.get("worldgen", {}).get("noises", {}) and
                type(settings) is list and len(settings) == 3 and number(settings[0], 4) and settings[0] >= .125
                and number(settings[1], 2) and settings[1] >= .5 and integer(settings[2], 0, 2**32-1), key)


def overlays(doc):
    world = doc.get("worldgen", {})
    require(type(world) is dict and world.keys() <= BUNDLES, "worldgen")
    for name, rows in world.items():
        require(type(rows) is dict, name)
        for key, value in rows.items():
            require(ident(key) and (key.startswith("minecraft:") or
                    (name != "biomes" and key.startswith("nclr_runtime:"))) and type(value) is dict, key)
            if name == "noises":
                noise(value)
    json.dumps(world, allow_nan=False)
    render = doc.get("render", {})
    require(type(render) is dict and render.keys() <= {"matrix", "sky", "cloud", "distance"}, "render")
    for name, value in render.items():
        if name == "matrix":
            require(type(value) is list and len(value) == 3 and all(
                type(row) is list and len(row) == 3 and all(type(n) in (int, float) and -2 <= n <= 2
                for n in row) for row in value), name)
        else:
            require(number(value, 2) and value >= .25, name)


def filters(doc):
    if "gpu_kernel" in doc:
        k = doc["gpu_kernel"]
        require(type(k) is list and len(k) == 9 and
                all(type(n) in (int, float) and abs(n) <= 4 for n in k)
                and 0 < sum(map(abs, k)) <= 8, "gpu kernel")
    warps = doc.get("warped_noise", {})
    require(type(warps) is dict and len(warps) <= 8, "warped settings")
    for name, args in warps.items():
        require(ident(name) and name.startswith(("minecraft:", "nclr_runtime:")) and
                type(args) is list and len(args) == 8 and all(ident(s) for s in args[:3]), name)
        freq, shift, gain, octaves, persistence = args[3:]
        require(number(freq, 2) and freq >= .001 and number(shift, 64) and
                type(gain) in (int, float) and abs(gain) <= 2 and integer(octaves, 1, 4) and
                number(persistence, 1), "warp parameters")


def pipeline(doc):
    gpu = doc.get("gpu_post", [])
    require(type(gpu) is list and len(gpu) <= 8, "gpu stages")
    for stage in gpu:
        require(type(stage) is list and len(stage) == 2 and
                stage[0] in ("contrast", "saturation", "gamma", "exposure") and
                number(stage[1], 3) and stage[1] >= .125, "gpu stage")
    layers = doc.get("noise_layers", {})
    require(type(layers) is dict and len(layers) <= 16, "noise layers")
    for key, rows in layers.items():
        require(ident(key) and key.startswith(("minecraft:", "nclr_runtime:")) and
                type(rows) is list and 1 <= len(rows) <= 8, key)
        for layer in rows:
            require(type(layer) is list and len(layer) == 5, "layer")
            op, name, xz, y, gain = layer
            require(op in ("add", "min", "max", "ridge") and ident(name) and
                    number(xz, 16) and xz >= .0001 and number(y, 16) and
                    type(gain) in (int, float) and abs(gain) <= 4, "noise parameters")


def algorithms(doc):
    density = doc.get("density", {})
    require(type(density) is dict and len(density) <= 32, "density")
    for key, chain in density.items():
        require(ident(key) and key.startswith(("minecraft:", "nclr_runtime:"))
                and type(chain) is list and 1 <= len(chain) <= 12, key)
        for step in chain:
            require(type(step) is list and len(step) == 2 and step[0] in ("add", "mul", "min", "max")
                    and (ident(step[1]) or (type(step[1]) in (int, float) and abs(step[1]) <= 64)), key)
    light = doc.get("lightmap", [])
    require(type(light) is list and len(light) <= 32, "lightmap")
    depth = 0
    for step in light:
        require(type(step) is list and len(step) == 2 and type(step[1]) in (int, float), "light step")
        op, n = step
        require(abs(n) <= 4 if op == "constant" else n == 0, "operand")
        if op in ("constant", "channel", "red", "green", "blue", "u", "v"):
            depth += 1
        elif op in ("add", "sub", "mul", "min", "max"):
            depth -= 1
        else:
            require(op in ("sqrt", "invert", "square"), "light operation")
        require(1 <= depth <= 8, "light stack")
    require(not light or depth == 1, "light result")


def fields(row, wire, v4):
    aliases = row.get("registry_aliases", {})
    require(type(aliases) is dict and len(aliases) <= 64, "aliases")
    for registry, names in aliases.items():
        require(ident(registry) and type(names) is dict and len(names) <= 4096 and
                all(ident(k) and ident(v) and k != v for k, v in names.items()) and
                len(set(names.values())) == len(names), registry)
    limits = {"copy": (1, 65536), "expect_u8": (0, 255), "emit_u8": (0, 255),
              "emit_varint": (-2**31, 2**31-1), "varint_to_i32": (0, 0), "i32_to_varint": (0, 0)}
    if v4:
        limits.update(dict.fromkeys(("varlong_to_i64", "i64_to_varlong", "zigzag_encode", "zigzag_decode"), (0, 0)))
        limits.update(dict.fromkeys(("bytes_varint_to_u16", "bytes_u16_to_varint"), (1, 65535)))
    for i, name in enumerate(("incoming_fields", "outgoing_fields")):
        rows = row.get(name, [])
        require(type(rows) is list and (not (rows or aliases) or 764 <= wire != 779), name)
        seen = set()
        for pair in rows:
            require(type(pair) is list and len(pair) == 2, name)
            pid, ops = pair
            require(type(pid) is int and pid in MODERN[str(min(wire, 779))][i] and pid not in seen, name)
            seen.add(pid)
            require(type(ops) is list and 1 <= len(ops) <= 32, name)
            for op in ops:
                require(type(op) is list and len(op) == 2 and type(op[0]) is str and op[0] in limits
                        and integer(op[1], *limits[op[0]]), name)


LOGIC = "assets/nclr_runtime/logic.wasm"
HOOKS = {"heal", "saturation", "exhaustion", "climb", "attack", "food_points"}


FOOD = "assets/nclr_runtime/food_guest.wasm"
FOOD_TYPES = {
    "food_load": (bytes([127,125,125,127,127,127]), bytes([127])),
    "food_tick": (bytes([127,127,127,125]), bytes([125])),
    "food_field": (bytes([127]), bytes([124])),
}


def logic_abi(data, hooks, *, food=False):
    """Structural check only. Wasmtime validates function instructions on admission."""
    stream = io.BytesIO(data)

    def take(n):
        require(n <= len(data), "section length")
        value = stream.read(n)
        require(len(value) == n, "truncated logic")
        return value

    def uint():
        value = 0
        for shift in range(0, 35, 7):
            byte = take(1)[0]
            value |= (byte & 127) << shift
            if byte < 128:
                require(value <= 0xffffffff, "invalid uint")
                return value
        raise ValueError("invalid LEB")

    require(take(8) == b"\0asm\1\0\0\0", "logic header")
    order = [1, 3, 4, 5, 7, 10] if food else [1, 3, 7, 10]
    types, funcs, exports = [], [], set()
    seen_batch = False
    seen_raw = False
    seen_interval = False
    seen_limit = False
    seen_streak = False
    while stream.tell() < len(data):
        section, size = take(1)[0], uint()
        end = stream.tell() + size
        if section == 0:
            if hooks == ["ingress_us"]:
                name = take(uint())
                require(stream.tell() <= end, "custom section bounds")
                if name == b"nclr.batch.v1":
                    require(not seen_batch and stream.tell() == end, "batch policy section")
                    seen_batch = True
                take(end - stream.tell())
            elif hooks == ["frame_trend"]:
                name = take(uint())
                require(stream.tell() <= end, "custom section bounds")
                if name == b"nclr.raw_interval.v1":
                    require(not seen_raw and stream.tell() == end, "raw interval section")
                    seen_raw = True
                if name == b"nclr.interval.v1":
                    require(not seen_interval and stream.tell() == end, "frame interval section")
                    seen_interval = True
                if name == b"nclr.limit.v1":
                    require(not seen_limit and stream.tell() == end, "frame limit section")
                    seen_limit = True
                if name == b"nclr.streak.v1":
                    require(not seen_streak and end - stream.tell() == 3, "frame streak section")
                    require(all(5 <= n <= 240 for n in take(3)), "frame streak bounds")
                    seen_streak = True
                take(end - stream.tell())
            else:
                take(size)
            continue
        if food and section == 5 and order[:1] == [4]:
            order.pop(0)
        require(order and section == order.pop(0), "forbidden or misplaced logic section")
        count = uint()
        require(1 <= count <= 64, "logic count")
        if section == 1:
            for _ in range(count):
                require(take(1) == b"\x60", "function type")
                args, result = take(uint()), take(uint())
                require(all(124 <= t <= 127 for t in args + result), "numeric types only")
                types.append((args, result))
        elif section == 3:
            funcs = [uint() for _ in range(count)]
            require(all(i < len(types) for i in funcs), "function index")
        elif section == 4:
            require(count == 1 and take(4) == bytes([112,1,1,1]), "food table")
        elif section == 5:
            require(count == 1 and uint() == 1 and uint() <= uint() <= 32, "food memory")
        elif section == 7:
            for _ in range(count):
                name = take(uint()).decode("utf8")
                if food and name == "memory":
                    require(name not in exports and take(1) == bytes([2]) and uint() == 0, "memory export")
                    exports.add(name)
                    continue
                require(name in hooks and name not in exports and take(1) == bytes([0]), "unexpected hook")
                i = uint()
                require(i < len(funcs) and types[funcs[i]] == (FOOD_TYPES[name] if food else (bytes([124])*5, bytes([124]))), "hook signature")
                exports.add(name)
        else:
            require(count == len(funcs), "body count")
            for _ in range(count):
                require(take(uint()).endswith(b"\x0b"), "logic body")
        require(stream.tell() == end, "logic section size")
    require(not order and exports == (set(hooks) | ({"memory"} if food else set())), "incomplete logic module")


def validate_nbt(transforms, session=False):
    require(type(transforms) is list and len(transforms) <= 128, "NBT transforms")
    seen_transforms = set()
    for transform in transforms:
        require(type(transform) is dict and transform.keys() <= {"scope", "name", "read", "write"}
                and transform.get("scope") in ("world_saved_data", "chunk")
                and type(transform.get("name")) is str and 0 < len(transform["name"].encode("utf8")) <= 128,
                "NBT transform profile")
        key = (transform["scope"], transform["name"])
        require((key[0] != "chunk" or key[1] == "root") and key not in seen_transforms,
                "duplicate or invalid NBT transform scope")
        seen_transforms.add(key)
        for side in ("read", "write"):
            rows = transform.get(side, [])
            require(type(rows) is list and len(rows) <= 64, "NBT transform operations")
            for op in rows:
                require(type(op) is dict and op.keys() == {"from", "to", "type"}
                        and path(op["from"]) and path(op["to"])
                        and op["type"] in ("rename", "int_to_long", "long_to_int_checked", "string_to_string"),
                        "NBT transform operation")
        if session:
            read, write = transform.get("read",[]), transform.get("write",[])
            require(read and len(read) == len(write), "missing inverse NBT operations")
            inverse = {"int_to_long":"long_to_int_checked","long_to_int_checked":"int_to_long"}
            paths = {op[k] for op in read for k in ("from","to")}
            require(transform["scope"] != "chunk" or all(p.split(".")[0] != "DataVersion" for p in paths),
                    "reserved chunk NBT DataVersion")
            require(len(paths) == 2*len(read) and not any(
                p.startswith(q+".") for p in paths for q in paths), "overlapping NBT paths")
            for x,y in zip(read,reversed(write)):
                require(x["from"] == y["to"] and x["to"] == y["from"] and
                        y["type"] == inverse.get(x["type"],x["type"]), "non-invertible NBT operations")


def validate(data):
    require(len(data) <= LIMIT, "oversize profile")
    doc = json.loads(data.decode("utf8"), object_pairs_hook=unique)
    require(type(doc) is dict, "profile")
    v3 = doc.get("schema") in (3, 4, 5, 6, 7, 8, 9, 10, 11)
    v4 = doc.get("schema") in (4, 5, 6, 7, 8, 9, 10, 11)
    v5 = doc.get("schema") in (5, 6, 7, 8, 9, 10, 11)
    v6 = doc.get("schema") in (6, 7, 8, 9, 10, 11)
    extra = {"worldgen", "render", "saved_tick_aliases", "nbt_transforms"} if v3 else set()
    saved = doc.get("saved_tick_aliases", {})
    require(type(saved) is dict and len(saved) <= 2, "saved tick aliases")
    for registry, aliases in saved.items():
        require(registry in ("minecraft:block", "minecraft:fluid") and type(aliases) is dict
                and len(aliases) <= 4096 and all(ident(a) and ident(b) and a != b
                for a, b in aliases.items()), "saved tick alias")
    validate_nbt(doc.get("nbt_transforms", []))
    network = {"incoming_fields", "outgoing_fields", "registry_aliases"} if v3 else set()
    if v4:
        extra.update(("density", "lightmap"))
        algorithms(doc)
    if v5:
        extra.update(("gpu_post", "noise_layers"))
        network.add("framing")
        pipeline(doc)
    if v6:
        extra.update(("gpu_kernel", "warped_noise"))
        network.add("compression")
        filters(doc)
    overlays(doc)
    if doc.get("schema") in (7, 8, 9, 10, 11):
        extra.update(("gpu_sampler", "octave_samplers"))
        network.add("run_codec")
        samplers(doc)
    if doc.get("schema") in (8, 9, 10, 11):
        extra.update(("metal_surface", "pixel_program", "terrain_programs"))
        programs(doc)
    if doc.get("schema") in (9, 10, 11):
        extra.update(("metal_device", "post_commands"))
        device_plan(doc)
    if doc.get("schema") in (10, 11):
        extra.update(("metal_recovery", "draw_rules"))
        recovery(doc)
    if doc.get("schema") == 11:
        extra.add("logic_hooks")
        hooks = doc.get("logic_hooks")
        require(type(hooks) is list and 1 <= len(hooks) <= len(HOOKS) and
                all(type(n) is str and n in HOOKS for n in hooks) and len(set(hooks)) == len(hooks), "logic hooks")
    require(doc.keys() <= extra | {"schema", "core_protocol", "gameplay", "protocols"}, "schema")
    require(integer(doc.get("schema"), 2, 11) and integer(doc.get("core_protocol"), 779, 779), "core")
    validate_rules(doc.get("gameplay", {}))
    rows = doc.get("protocols", [])
    require(type(rows) is list and len(rows) <= 128, "protocols")
    seen = set()
    for row in rows:
        require(type(row) is dict and row.keys() <= network | {"wire", "label", "chat_limit", "allow_transfer", "same_layout_as",
            "local_chunk_center", "incoming", "outgoing", "incoming_swaps", "outgoing_swaps"}, "protocol fields")
        p = row.get("wire")
        compatible = "same_layout_as" in row
        if "run_codec" in row:
            codec = row["run_codec"]
            require(compatible and "compression" not in row and type(codec) is list and len(codec) == 2
                    and integer(codec[0], 3, 16) and type(codec[1]) is list and len(codec[1]) <= 4, "run codec")
            for step in codec[1]:
                require(type(step) is list and len(step) == 2 and step[0] in ("delta", "xor")
                        and integer(step[1], 1, 64), "byte filter")
        if "compression" in row:
            mode = row["compression"]
            require(compatible and type(mode) is list and len(mode) == 2 and
                    mode[0] in ("zlib", "deflate") and integer(mode[1], 1, 9), "compression")
        if "framing" in row:
            require(compatible and row["framing"] in ("u24be", "u24le"), "framing")
        if compatible:
            require(integer(p, 780, 65535) and integer(row["same_layout_as"],779,779) and "label" in row, "wire alias")
        require(type(p) is int and (compatible or p in LEGACY or 764 <= p <= 779) and p not in seen, "wire")
        fields(row, p, v4)
        seen.add(p)
        label = row.get("label", "default")
        require(isinstance(label, str) and label.isprintable() and 0 < len(label.encode()) <= 64, "label")
        require(integer(row.get("chat_limit", 1), 1, 100 if p < 315 else 256), "chat_limit")
        for key in ("allow_transfer", "local_chunk_center"):
            require(type(row.get(key, False)) is bool, key)
        require(not row.get("allow_transfer") or p >= 766, "transfer")
        for i, key in enumerate(("incoming", "outgoing")):
            moves, swaps = row.get(key, []), row.get(key + "_swaps", [])
            for entries in (moves, swaps):
                require(type(entries) is list and all(type(v) is list and len(v) == 2 for v in entries), key)
            if moves:
                layout(p, i, moves)
            if swaps:
                require(compatible or 764 <= p < 779, "no translated codec")
                ids = MODERN["779" if compatible else str(p)][i]
                used = set()
                for pair in swaps:
                    for n in pair:
                        require(type(n) is int and n in ids and n not in used, "invalid or repeated swap")
                        used.add(n)
    return doc["schema"]


def clock_weather(clock):
    for names in (["clock_step", "level_flags", "weather_step"], ["clock_step", "level_flags"]):
        try:
            logic_abi(clock, names)
            return "weather_step" in names
        except ValueError:
            pass
    logic_abi(clock, ["clock_step"])
    return False


def baseline(z):
    extended = "api.wasm" in z.namelist()
    expected = ["logic.wasm","nclr-engine.json"] + (["api.wasm"] if extended else [])
    if "ingress.wasm" in z.namelist():
        expected.append("ingress.wasm")
        logic_abi(z.read("ingress.wasm"), ["ingress_us"])
    if "pacing.wasm" in z.namelist():
        expected.append("pacing.wasm")
        logic_abi(z.read("pacing.wasm"), ["frame_trend"])
    if "clock.wasm" in z.namelist():
        expected.append("clock.wasm")
        clock = z.read("clock.wasm")
        clock_weather(clock)
    has_food = "food_guest.wasm" in z.namelist()
    if has_food:
        expected.append("food_guest.wasm")
    require(sorted(z.namelist()) == sorted(expected), "unexpected engine files")
    require(all(i.file_size <= 65536 and i.compress_type == 0 for i in z.infolist()), "engine size")
    doc = json.loads(z.read("nclr-engine.json"), object_pairs_hook=unique)
    if has_food:
        require(doc.get("core") in ("26.3", "26.4.1"), "unsupported food core")
        logic_abi(z.read("food_guest.wasm"), FOOD_TYPES, food=True)
    if extended:
        rows = doc.pop("apis", None)
        require(type(rows) is list and 1 <= len(rows) <= 11, "API count")
        names = set()
        numeric = set()
        for row in rows:
            require(type(row) is list and len(row)==4, "API row")
            name, major, minor, event = row
            require(type(name) is str and re.fullmatch(r"ext_[a-z0-9_]{1,44}",name)
                    and name not in names and integer(major,1,65535) and integer(minor,0,65535)
                    and event in ("","heal","exhaustion","uppercase","json.pointer","item.use","block.break","entity.attack"), "API binding")
            if event in ("","heal","exhaustion"):
                numeric.add(name)
            names.add(name)
        require(1 <= len(numeric) <= 6 and len(names-numeric)<=5 and
                (doc["schema"]==14)==bool(names-numeric), "typed API count")
        logic_abi(z.read("api.wasm"),numeric)
    if "nbt_transforms" in doc:
        validate_nbt(doc.pop("nbt_transforms"), session=True)
    if "aliases" in doc:
        rows = doc.pop("aliases")
        require(type(rows) is list and len(rows) <= 64, "alias rows")
        seen = set()
        for row in rows:
            require(type(row) is dict and set(row) == {"wire","registry","names"}, "alias row")
            wire, registry, names = row["wire"], row["registry"], row["names"]
            require(type(wire) is int and (wire in (777,779) or
                    (wire == 0 and registry in ("minecraft:block","minecraft:fluid")))
                    and ident(registry) and (wire,registry) not in seen, "alias scope")
            seen.add((wire,registry))
            require(type(names) is dict and 1 <= len(names) <= 4096 and
                    all(ident(a) and ident(b) and b not in names for a,b in names.items())
                    and len(set(names.values())) == len(names), "alias targets")
    if "fluid_registry" in doc:
        table = doc.pop("fluid_registry")
        expected_rows = [[i,i] for i in range(5)] if doc.get("core") == "26.3" else [[0,0],[1,2],[3,4]]
        require(table == expected_rows and all(type(n) is int for row in table for n in row),
                "fluid registry incompatible with resource profile")
    if "fluid_ticks" in doc:
        delays = doc.pop("fluid_ticks")
        require(type(delays) is list and len(delays) == 3 and
                all(type(v) is int and 1 <= v <= 1200 for v in delays), "invalid fluid ticks")
    if "ingress.wasm" in expected:
        require("ingress" in doc, "missing ingress limits")
    if "ingress" in doc:
        policy = doc.pop("ingress")
        require(type(policy) is dict and set(policy) == {"overdue_ms","frame_us","catchup_us"}
                and all(type(v) is int for v in policy.values())
                and 10 <= policy["overdue_ms"] <= 100 and 250 <= policy["frame_us"] <= 2000
                and policy["frame_us"] <= policy["catchup_us"] <= 6000, "invalid ingress budget")
    if "known_core" in doc:
        wires = doc.pop("known_core")
        require(wires in ([], [777], [779], [777,779]) and all(type(w) is int for w in wires),
                "invalid known core policy")
    if "autosave" in doc:
        bands = doc.pop("autosave")
        require(type(bands) is list and 1 <= len(bands) <= 8 and
                all(type(row) is list and len(row) == 2 and all(type(x) is int for x in row)
                    and 0 <= row[0] <= 10000 and 60 <= row[1] <= 300 for row in bands)
                and bands[0][0] == 0 and all(a[0] < b[0] for a,b in zip(bands,bands[1:])),
                "invalid autosave schedule")
    require(set(doc) == {"schema","core","protocol","mod_abi","profile_sha256","heal_ticks","food_ticks"}, "engine schema")
    profiles = {
        "26.3": (777,"e40ca94eb0d16d2bc2aaf7ea8220b68eebc84ef87aa7255dbff8b7a371b9168f"),
        "26.4.1": (779,"dfb6e1c7563c7027114e2879f15bc6e5663a380b1724b2f1f7f2e0ff74ed0b0e")
    }
    require(doc["core"] in profiles and (doc["protocol"],doc["profile_sha256"]) == profiles[doc["core"]], "wrong core")
    require(all(type(doc[k]) is int for k in ("schema","mod_abi","protocol","heal_ticks","food_ticks"))
            and doc["schema"] in ((13,14) if extended else (12,)) and doc["mod_abi"] == 1 and
            all(1 <= doc[k] <= 12000 for k in ("heal_ticks","food_ticks")), "engine rules")
    logic = z.read("logic.wasm")
    logic_abi(logic, ["regeneration"])
    # ABI 12 accepts a single reviewed, stateless schedule. New programs
    # require separate review before the origin can sign them.
    import hashlib
    require(hashlib.sha256(logic).hexdigest() == "175af2f84d1e0f00c0ae4e5298a47241145fd498898167cd63ec23d6de8f1fe7", "unreviewed schedule")
    return doc["core"]


def inspect(data):
    require(len(data) <= 64 * 1024 * 1024, "oversize hmod")
    with ZipFile(io.BytesIO(data)) as z:
        names = z.namelist()
        if "nclr-engine.json" in names:
            baseline(z)
            return json.loads(z.read("nclr-engine.json"))["schema"]
        require(len(set(n.casefold() for n in names)) == len(names), "duplicate archive entry")
        require({"horizon-mod.toml", "mod.wasm"} <= set(names), "expected WASM hmod")
        with z.open("mod.wasm") as wasm:
            require(wasm.read(8) == b"\x00asm\x01\x00\x00\x00", "invalid WASM header")
        profiles = {ENTRY.replace("v2", f"v{i}"): i for i in range(2, 12)}
        entry = next((n for n in names if n in profiles), ENTRY)
        abi = profiles[entry]
        require(not any(n != entry and n.lower().startswith("assets/nclr_runtime/runtime-") for n in names), "unknown ABI")
        require([n for n in names if n.lower() == LOGIC] == ([LOGIC] if abi == 11 else []), "logic entry")
        for name in names:
            if name.lower() == FOOD:
                require(name == FOOD and abi == 11, "food entry")
                require(z.getinfo(name).file_size <= 65536, "oversize food")
                logic_abi(z.read(name), FOOD_TYPES, food=True)
        if entry not in names:
            return 1
        require(z.getinfo("horizon-mod.toml").file_size <= LIMIT, "oversize manifest")
        manifest = tomllib.loads(z.read("horizon-mod.toml").decode("utf8"))
        namespaces = manifest.get("namespaces", [])
        require(type(namespaces) is list and ((manifest.get("id") == "nclr_runtime") +
                namespaces.count("nclr_runtime") == 1),
                "declare the nclr_runtime asset namespace")
        require("wasm" in manifest, "no WASM manifest")
        require(z.getinfo(entry).file_size <= LIMIT, "oversize profile")
        profile = z.read(entry)
        require(validate(profile) == abi, "ABI mismatch")
        if abi == 11:
            require(z.getinfo(LOGIC).file_size <= 65536, "oversize logic")
            logic_abi(z.read(LOGIC), json.loads(profile)["logic_hooks"])
        return abi


if __name__ == "__main__":
    raw = sys.stdin.buffer.read(64 * 1024 * 1024 + 1)
    abi = inspect(raw)
    if abi in (12,13,14) and "--identity" in sys.argv:
        with ZipFile(io.BytesIO(raw)) as z:
            info = {"core":baseline(z),"abi":abi}
            features = []
            manifest = json.loads(z.read("nclr-engine.json"))
            if "autosave" in manifest:
                features.append("autosave-v1")
            if "fluid_registry" in manifest:
                features.append("fluid-registry-v1")
            if "fluid_ticks" in manifest:
                features.append("fluid-ticks-v1")
            if "known_core" in manifest:
                features.append("known-core-v1")
            if "clock.wasm" in z.namelist() and clock_weather(z.read("clock.wasm")):
                features.append("weather-wasm-v1")
            for entry, feature in (("food_guest.wasm","food-wasm-v1"), ("clock.wasm","clock-wasm-v1"), ("pacing.wasm","frame-pacing-v1"), ("ingress.wasm","ingress-wasm-v1")):
                if entry in z.namelist():
                    features.append(feature)
            if "nbt_transforms" in json.loads(z.read("nclr-engine.json")):
                features.append("session-nbt-v1")
            if "aliases" in json.loads(z.read("nclr-engine.json")):
                features.append("registry-aliases-v1")
            if "ingress" in json.loads(z.read("nclr-engine.json")):
                features.append("chunk-ingress-v1")
            if features:
                info["features"] = features
            if abi>=13:
                info["apis"]=json.loads(z.read("nclr-engine.json"))["apis"]
            print(json.dumps(info))
    else:
        print(abi)
