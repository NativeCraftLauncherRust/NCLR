"""Wire modern Horizon disk codecs to the admitted client session."""
import sys
from pathlib import Path
import shutil


def pin_single_target(path):
    """Pin the same target through depth validation, schema lookup and upgrade."""
    src = path.read_text(encoding="utf8")
    def patch(old, new, count=1):
        nonlocal src
        if src.count(new) == count:
            return
        if src.count(old) != count:
            raise ValueError("review single-value save upgrade: " + old)
        src = src.replace(old, new)

    patch("let tag = checked(data_version, tag)?;",
          "let target = crate::save_session::version();\n    let tag = checked(data_version, tag, target)?;", 4)
    patch("fn checked(data_version: i32, tag: Compound)",
          "fn checked(data_version: i32, tag: Compound, target: i32)")
    patch("fn upgraded(root: Ty, tag: Compound, data_version: i32)",
          "fn upgraded(root: Ty, tag: Compound, data_version: i32, target: i32)")
    for kind in ("BlockEntity", "BlockState", "EntityTree", "ItemStack"):
        patch(f"upgraded(Ty::{kind}, tag, data_version)",
              f"upgraded(Ty::{kind}, tag, data_version, target)")
    for prefix in ("data_version > ", "data_version == ", "update(root, &mut value, data_version, "):
        prior = "crate::save_session::version()" if prefix + "crate::save_session::version()" in src else "CURRENT"
        patch(prefix + prior, prefix + "target")
    path.write_bytes(src.encode())


def pin_level_stamp(path):
    src = path.read_text(encoding="utf8")
    start = src.index("    fn build_level_files(")
    old = '        let mut history: Vec<Tag> = match data.get("version_history") {'
    stamp = "        let [level_version, release, history] = horizon_world::save_session::level_stamp(&data)?;"
    fields = """            ("DataVersion", level_version),
            ("Version", release),
            ("version_history", history),"""
    original = "        let mut root = compound_or_empty(read_dat(&path));"
    guarded = """        let mut root = match try_read_dat(&path) {
            Ok(tag @ Tag::Compound(_)) if matches!(tag.get("Data"), Some(Tag::Compound(_))) => tag,
            Ok(_) => return Err("Invalid level metadata; refusing to overwrite".into()),
            Err(DatIssue::Missing) => compound_or_empty(None),
            Err(DatIssue::Unreadable(reason)) => return Err(format!("Cannot read level metadata: {reason}").into()),
        };"""
    end = src.index("        if is_native_guard(&root)", start)
    if guarded not in src[start:end]:
        if src[start:end].count(original) != 1:
            raise ValueError("review level.dat read before write")
        src = src[:start] + src[start:end].replace(original, guarded) + src[end:]
    if stamp in src:
        if src.count(stamp) != 1 or src.count(fields) != 1:
            raise ValueError("incomplete level stamp")
        path.write_bytes(src.encode())
        return
    a = src.index(old, start)
    b = src.index("        let mut brands:", a)
    c = src.index('            ("DataVersion", Tag::Int(', b)
    d = src.index('            ("version", Tag::Int(19133)),', c)
    if (src[a:b].count("save_session::version()") != 2 or
            src[c:d].count("save_session::version()") != 2 or
            src[c:d].count("save_session::name()") != 1 or
            '("version_history", Tag::List(history))' not in src[c:d]):
        raise ValueError("review level.dat metadata")
    insert = src.index("        if let Tag::Compound(map) = &mut data {", start)
    path.write_bytes((src[:insert] + stamp + "\n" + src[insert:a] +
                      src[b:c] + fields + "\n" + src[d:]).encode())


def install_fluid_predicates(path):
    import hashlib
    src = path.read_text(encoding="utf8")
    digest = hashlib.sha256(src.encode()).hexdigest()
    if "struct FluidHolders {" in src:
        if Path(__file__).with_name("fluid_holders.rs").read_text(encoding="utf8") not in src:
            raise ValueError("review installed fluid holder snapshot")
        return
    if digest == "6a52ef54c356afd850d1275cd75321670668479f5f6916a3364ef482a60c53a8":
        src = src[:src.index("fn holder_mask(")] + src[src.index("fn fluid(name:"):]
        src = src.replace("holder_mask(fluid(name)?)", "fluid(name)?.mask()")
        src = src.replace("holder_mask(kind)", "kind.mask()")
        for obj in ("state", "value"):
            src = src.replace(f"holder_mask({obj}.kind())", f"{obj}.kind().mask()")
        src = src.replace("crate::save_session::version() == 5023 || !matches!", "!matches!")
    elif digest != "0aa15cf2ab87fdb27866a43cd062b5fd5cf830f0400316ae1925ebdd4d3c87a2":
        raise ValueError("review worldgen fluid holder layout")
    start = src.index("        let mods = crate::fluid::mod_fluids();")
    end = src.index("        Ok(keys)", start)
    src = src[:start] + "        let keys = self.holders.keys.iter().map(|(name, _)| (*name).to_owned()).collect();\n" + src[end:]
    src = src.replace("pub struct FluidPredicateBindings {", """pub struct FluidPredicateBindings {
    holders: FluidHolders,""").replace("        Ok(Self {", """        Ok(Self {
            holders: FluidHolders::snapshot(),""", 1)
    src = src.replace("fluid(name)?.mask()", "self.holders.mask(self.holders.lookup(name)?)")
    src = src.replace("fluid(id)", "self.holders.lookup(id)").replace("bits(kind.mask())", "bits(self.holders.mask(kind))")
    src = src.replace("state.kind().mask()", "self.holders.mask(state.kind())")
    src = src.replace("Ok(BoundFluidSet {", "Ok(BoundFluidSet {\n            masks: self.holders.masks,")
    src = src.replace("pub struct BoundFluidSet {", "pub struct BoundFluidSet {\n    masks: [u8; 5],")
    src = src.replace("value.kind().mask()", "value.kind().vanilla_index().map_or(0, |i| self.masks[i as usize])")
    start = src.index("fn fluid(name:")
    end = src.index("/// A fluid-family mask", start)
    src = src[:start] + Path(__file__).with_name("fluid_holders.rs").read_text(encoding="utf8") + "\n" + src[end:]
    path.write_bytes(src.encode())


def install_damage_session(device):
    tables = device.with_name("tables.rs")
    old = """    hzr_export::export_metadata(
        &client_jar.to_string_lossy(),
        paths.each_ref().map(String::as_str),
    )?;"""
    new = """    session.enter(|| hzr_export::export_metadata(
        &client_jar.to_string_lossy(),
        paths.each_ref().map(String::as_str),
    ))?;"""
    verify = '            let render = serde_json::from_slice(&read(&out.join("render-definitions.json"))?)'
    checked = """            let damage: serde_json::Value = serde_json::from_slice(&read(&out.join("damage-catalog.json"))?)
                .map_err(|e| format!("damage-catalog.json: {e}"))?;
            if damage["data_version"].as_i64() != Some(i64::from(version)) {
                return Err("damage catalog resource identity mismatch".into());
            }
""" + verify
    for path, before, after in [(tables, old, new), (device, verify, checked)]:
        src = path.read_text("utf8")
        if src.count(after) == 1:
            continue
        if src.count(before) != 1:
            raise ValueError(f"review resource damage metadata in {path}")
        path.write_bytes(src.replace(before, after).encode())


def install_water_ticks(world):
    # Only these water-only branches use the standard water delay. Springs
    # and carvers deliberately enqueue immediate ticks, including for lava.
    writes = []
    for suffix, calls in (
        ("level/shapes.rs", ("self.schedule_fluid_tick(pos, FluidKind::Water, 5)",)),
        ("worldgen/structure/processor.rs", (
            "world.schedule_fluid_tick(info.pos, previous.kind(), 5)",
            "world.schedule_fluid_tick(pos, fluid.kind(), 5)",
        )),
    ):
        path = world / suffix
        source = path.read_text(encoding="utf8")
        for call in calls:
            replacement = call[:-2] + "crate::save_session::fluid_delay(false, false))"
            if source.count(call) + source.count(replacement) != 1:
                raise ValueError(f"review scheduled water updates in {path}: {call}")
            source = source.replace(call, replacement)
        writes.append((path, source.encode()))
    for path, data in writes:
        if path.read_bytes() != data:
            path.write_bytes(data)


def install(root):
    world = root / "crates/horizon-world/src"
    client = root / "crates/horizon-client/src"
    gameplay = root / "crates/horizon-gameplay/src"
    shutil.copyfile(Path(__file__).with_name("save_session.rs"), world / "save_session.rs")

    def change(path, old, new, count=1):
        text = path.read_text(encoding="utf8")
        if text.count(new) == count:
            return
        if text.count(old) != count:
            print(f"SKIP save codec anchor in {path}: expected {count}, found {text.count(old)}: {old[:100]}", file=sys.stderr)
            return
        path.write_bytes(text.replace(old, new).encode())

    change(world / "lib.rs", "pub mod chunk;", "pub mod save_session;\npub mod chunk;")
    rules = client / "baseline_rules.rs"
    if "bind_fluid_ticks(fluid_ticks)" not in rules.read_text(encoding="utf8"):
        change(rules, "    horizon_client_render::pack_pacing::replace(pacing);\n    GENERATION.fetch_add",
               "    horizon_world::save_session::bind(save_target);\n    horizon_world::save_session::bind_fluid_ticks(fluid_ticks);\n    horizon_client_render::pack_pacing::replace(pacing);\n    GENERATION.fetch_add")
    change(rules, "    horizon_world::save_session::bind_fluid_ticks(fluid_ticks);",
           "    horizon_world::save_session::bind_fluid_ticks(fluid_ticks);\n    horizon_world::save_session::bind_fluid_registry(fluid_registry);")
    change(rules, "    horizon_world::save_session::bind_fluid_registry(fluid_registry);",
           "    horizon_world::save_session::bind_fluid_registry(fluid_registry);\n    horizon_world::save_session::bind_fluid_codec(separate_fluid_holders);")
    # 26.3 has distinct source and flowing holders. Keep mod keys appended.
    fluid = world / "worldgen/fluid_predicate.rs"
    install_fluid_predicates(fluid)
    export = root / "crates/hzr-export/src/behaviour_states.rs"
    change(export, 'ids.get("flowing_lava").unwrap_or(&3)',
           'ids.get("flowing_lava").or_else(|| ids.get("lava")).unwrap_or(&3)')
    change(export, 'ids.get("flowing_water").unwrap_or(&1)',
           'ids.get(if level == 0 { "water" } else { "flowing_water" }).or_else(|| ids.get("water")).unwrap_or(&1)')
    change(world / "level/data/cache.rs", "    hasher.update(label);",
           "    hasher.update(label);\n    hasher.update(crate::save_session::version().to_le_bytes());")
    data = world / "level/data.rs"
    def migrate(old, prior, new):
        if prior in data.read_text(encoding="utf8"):
            change(data, prior, new)
        else:
            change(data, old, new)
    migrate("    let kind = FluidKind::from_registry_id(u8::try_from(id).ok()?, amount == 8 && !falling)?;",
            """    let kind = if crate::save_session::version() == 5023 {
        *FluidKind::ALL.get(usize::try_from(id).ok()?)?
    } else {
        FluidKind::from_registry_id(u8::try_from(id).ok()?, amount == 8 && !falling)?
    };""",
            """    mapped_fluid(&crate::save_session::fluid_registry(), id, amount, falling)
}

fn mapped_fluid(rows: &[[u8; 2]], id: i64, amount: u8, falling: bool) -> Option<FluidState> {
    let row = rows.get(usize::try_from(id).ok()?)?;
    let index = row[usize::from(amount == 8 && !falling)];
    let kind = *FluidKind::ALL.get(usize::from(index))?;""")
    migrate("    if fluids\n        .iter()\n        .copied()\n        .ne(FluidKind::REGISTRY.iter().map(|k| k.name()))",
            """    let expected: &[FluidKind] = if crate::save_session::version() == 5023 {
        &FluidKind::ALL
    } else {
        &FluidKind::REGISTRY
    };
    if behaviour["fluids"].as_array().unwrap().len() != expected.len()
        || fluids.iter().copied().ne(expected.iter().map(|k| k.name()))""",
            """    let fluid_rows = crate::save_session::fluid_registry();
    let separate_holders = fluid_rows.len() == FluidKind::ALL.len();
    if behaviour["fluids"].as_array().unwrap().len() != fluid_rows.len()
        || fluids.iter().copied().ne(fluid_rows.iter().map(|row| FluidKind::ALL[row[1] as usize].name()))""")
    if "let fluid_state_definitions = if crate::save_session::version() == 5023" in data.read_text(encoding="utf8"):
        change(data, "let fluid_state_definitions = if crate::save_session::version() == 5023",
               "let fluid_state_definitions = if separate_holders")
    change(data, "    let fluid_state_definitions = crate::fluid_definitions::load(behaviour, &fluids)?;",
           """    let fluid_state_definitions = if separate_holders {
        crate::fluid_definitions::load_prepared(behaviour)?
    } else if behaviour.get("fluid_state_definitions").is_none() {
        let mut defs = serde_json::json!({"fluid_state_definitions": {
            "minecraft:empty": {"properties": {}, "default": {"id": "minecraft:empty"}}
        }});
        for id in ["minecraft:water", "minecraft:lava"] {
            defs["fluid_state_definitions"][id] = serde_json::json!({
                "properties": {"level": ["1","2","3","4","5","6","7","8"], "source": ["true","false"]},
                "default": {"id": id, "properties": {"level":"8","source":"true"}}
            });
        }
        crate::fluid_definitions::load(&defs, &fluids)?
    } else {
        crate::fluid_definitions::load(behaviour, &fluids)?
    };""")
    change(data, '    brittle_ice = "brittle_ice",', '    // Brittle ice is resolved separately for versions that have it.')
    change(data, 'pub struct Named { $(pub $field: BlockId,)* }',
           'pub struct Named { pub brittle_ice: Option<BlockId>, $(pub $field: BlockId,)* }')
    change(data, '                Ok(Self { $($field: table.block_by_name',
           """                let brittle_ice = if crate::save_session::version() == 5023 {
                    None
                } else {
                    Some(table.block_by_name("minecraft:brittle_ice")
                        .ok_or_else(|| invalid("missing block brittle_ice"))?)
                };
                Ok(Self { brittle_ice, $($field: table.block_by_name""")
    install_water_ticks(world)
    liquid = world / "level/fluids.rs"
    change(liquid, '    fn water_beside_blue_ice(&mut self, pos: BlockPos) -> bool {',
           """    fn water_beside_blue_ice(&mut self, pos: BlockPos) -> bool {
        let Some(brittle_ice) = self.b.named.brittle_ice else { return true };""")
    change(liquid, 'b.default_of(b.named.brittle_ice)', 'b.default_of(brittle_ice)')
    # A schema-2 export before the merged-fluid fix used slot 3 for flowing lava.
    # Limit recovery to real lava states, never reinterpret another block's invalid ID.
    if "3 if crate::save_session::version() == 5141" in data.read_text(encoding="utf8"):
        change(data, "3 if crate::save_session::version() == 5141", "3 if !separate_holders")
    if "let fluid = exported_fluid(\n            fluid_id," in data.read_text(encoding="utf8"):
        change(data, "let fluid = exported_fluid(\n            fluid_id,", "let fluid = mapped_fluid(&fluid_rows,\n            fluid_id,")
    change(data, "        let fluid = exported_fluid(\n            int(2),",
           """        let fluid_id = match int(2) {
            3 if !separate_holders && registry.state(BlockStateId(id as u32))
                .is_some_and(|s| s.name == "minecraft:lava" && s.properties.get("level")
                    .and_then(|v| v.parse::<u8>().ok()).is_some_and(|level| (1..=15).contains(&level))) => 2,
            value => value,
        };
        let fluid = mapped_fluid(&fluid_rows,
            fluid_id,""")
    change(liquid, "FluidKind::Water | FluidKind::FlowingWater => 5,",
           "FluidKind::Water | FluidKind::FlowingWater => crate::save_session::fluid_delay(false, false),")
    change(liquid, """            if fast_lava {
                10
            } else {
                30
            }""", "            crate::save_session::fluid_delay(true, fast_lava)")
    codec = world / "fluid.rs"
    prior = codec.read_text(encoding="utf8")
    if "crate::save_session::version() == 5023 && kind.vanilla_index()" in prior:
        prior = prior.replace("crate::save_session::version() == 5023 || !matches!(kind,", "separate || !matches!(kind,")
        prior = prior.replace("crate::save_session::version() == 5023 && kind.vanilla_index().is_some()", "separate")
        prior = prior.replace("crate::save_session::version() == 5023 && self.kind.vanilla_index().is_some()", "crate::save_session::separate_fluid_holders()")
        prior = prior.replace('state.falling = props["falling"].as_str() == Some("true")',
                              'state.falling = props["falling"].as_str() != Some("false")')
        prior = prior.replace('if matches!(self.kind, FluidKind::FlowingWater | FluidKind::FlowingLava) {\n                    value["properties"]',
                              'if !self.is_source() {\n                    value["properties"]')
        codec.write_bytes(prior.encode())
    change(codec, "        let kind = FluidKind::from_name(&name)",
           "        let separate = crate::save_session::separate_fluid_holders();\n        let kind = FluidKind::from_name(&name)")
    change(codec, '.filter(|kind| !matches!(kind, FluidKind::FlowingWater | FluidKind::FlowingLava))',
           '.filter(|kind| separate || !matches!(kind, FluidKind::FlowingWater | FluidKind::FlowingLava))')
    change(codec, '        let mut source = None;', """        if separate {
            let props = &value["properties"];
            state.falling = props["falling"].as_str() != Some("false");
            if flowing {
                state.amount = props["level"].as_str().and_then(crate::registry::java_integer)
                    .filter(|v| (1..=8).contains(v)).unwrap_or(1) as u8;
            }
            return Ok(state);
        }
        let mut source = None;""")
    change(codec, '        // 26.4 keeps water and lava as one registry entry each; source/level say whether it flows.',
           """        if crate::save_session::separate_fluid_holders() {
            let mut value = serde_json::json!({"id": self.kind.name()});
            if self.kind != FluidKind::Empty {
                value["properties"] = serde_json::json!({"falling": self.falling.to_string()});
                if !self.is_source() {
                    value["properties"]["level"] = self.amount.to_string().into();
                }
            }
            return Ok(value.to_string());
        }
        // 26.4 keeps water and lava as one registry entry each; source/level say whether it flows.""")
    chunk = world / "chunk.rs"
    change(chunk, "        WORLD_DATA_VERSION,", "        save_session,")
    change(chunk, "if *version != WORLD_DATA_VERSION {",
           "let expected = save_session::version();\n        if *version != expected {")
    change(chunk, "expected DataVersion {WORLD_DATA_VERSION}", "expected DataVersion {expected}")
    files = world / "datafix/files.rs"
    change(files, "if version >= CURRENT {",
           "let target = crate::save_session::version();\n    if version >= target {")
    change(files, "upgraded_json(&parsed, ty, CURRENT)", "upgraded_json(&parsed, ty, target)")
    # Assembly precedes pack activation. Use JAR metadata there and the admitted
    # session at render time. Do not derive the target from the binary's version.
    jar = root / "crates/hzr-fetch/src/jar.rs"
    shutil.copyfile(Path(__file__).with_name("resource_identity.rs"), jar.with_name("resource_identity.rs"))
    change(jar, 'use std::path::Path;', 'use std::path::Path;\ninclude!("resource_identity.rs");')
    # 26.4.1 constructs armor slot tables directly in HumanoidModel.<clinit>.
    models = root / "crates/hzr-export/src/models.rs"
    change(models, '            "EntityModelSet" => Ok(Val::Unknown),',
           """            "EnumMap" if arguments.len() == 1 => {
                let entries = match &arguments[0] {
                    Val::Map(map) => map.borrow().clone(),
                    _ => Vec::new(),
                };
                Ok(Val::Map(Rc::new(RefCell::new(entries))))
            }
            "EntityModelSet" => Ok(Val::Unknown),""")
    change(models, '            "EnumMap" if arguments.len() == 1 => {',
           """            "HashSet" if arguments.is_empty() => Ok(Val::MSet(Rc::new(RefCell::new(Vec::new())))),
            "EnumMap" if arguments.len() == 1 => {""")
    for method in ("get", "put", "containsKey"):
        call = f'("Map", "{method}") =>'
        change(models, call, f'("EnumMap", "{method}") | {call}')
    change(models, "    Transformer(f32),", "    Transformer(f32),\n    SmallStand(bool),")
    change(models, 'Val::Transformer(_) => "MeshTransformer"', 'Val::Transformer(_) | Val::SmallStand(_) => "MeshTransformer"')
    change(models, '            "HashSet" if arguments.is_empty() =>',
           """            "ArmorStandModelTransformer" => match arguments.as_slice() {
                [Val::Int(flag)] => Ok(Val::SmallStand(*flag != 0)),
                _ => Err("invalid armor stand transformer".into()),
            },
            "HashSet" if arguments.is_empty() =>""")
    change(models, '            Val::BabyTransform(baby) => Ok(baby_transform(baby, mesh)),',
           """            Val::SmallStand(armor) => Ok(small_stand(*armor, mesh)),
            Val::BabyTransform(baby) => Ok(baby_transform(baby, mesh)),""")
    change(models, '            ("MeshTransformer", "apply") => match receiver {',
           """            ("MeshTransformer", "apply") => match receiver {
                Val::SmallStand(armor) => match &arguments[0] {
                    Val::Mesh(mesh) => Some(small_stand(*armor, mesh.clone())),
                    _ => return Err("invalid small stand mesh".into()),
                },""")
    change(models, "fn baby_transform(baby:", """fn small_stand(armor: bool, mesh: Rc<RefCell<MeshState>>) -> Val {
    let mut root = PartState::default();
    for (name, part) in &mesh.borrow().root.borrow().children {
        let part = part.borrow();
        let mut cubes = part.cubes.clone();
        let pose = if name == "head" {
            if !armor {
                for cube in &mut cubes {
                    for axis in [0, 2] {
                        let size = cube.dims[axis];
                        cube.grow[axis] += (size * (2.0 / 3.0) - size) / 2.0;
                    }
                }
            }
            part.pose.translated(0.0, 16.0, 0.0).scaled(0.75)
        } else {
            part.pose.translated(0.0, 24.0, 0.0).scaled(0.5)
        };
        root.children.push((name.clone(), Rc::new(RefCell::new(PartState {
            pose, cubes, children: part.children.clone(),
        }))));
    }
    Val::Mesh(Rc::new(RefCell::new(MeshState { root: Rc::new(RefCell::new(root)) })))
}

fn baby_transform(baby:""")
    # Both rotate and mirror dispatch through FACING in the new shared superclass.
    change(root / "crates/hzr-export/src/structure.rs", '| "AmethystClusterBlock"',
           '| "AmethystClusterBlock" | "AbstractCrystalClusterBlock"', 2)
    change(root / "crates/hzr-export/src/render.rs",
           """                if let Val::Str(text) = ldc_value(&class, index as usize)? {
                    pending_key = Some(text);""",
           """                // Codec setup also loads a class literal, never a serialized name.
                if let Some(text) = classfile::string_constant(&class.constants, index as usize) {
                    pending_key = Some(text);""")
    # NEW + DUP must share the map populated by EnumMap(Map) in <clinit>.
    for module in ("shape_methods.rs", "shape_static.rs"):
        vm = root / "crates/hzr-export/src" / module
        alloc = """                    stack.push(Value::Object(Rc::new(RefCell::new(Instance {
                        class: class_name,
                        fields: BTreeMap::new(),
                        enum_name: None,
                        enum_ordinal: 0,
                    }))));"""
        change(vm, alloc, """                    if class_name == "java/util/EnumMap" {
                        stack.push(Value::Map(Rc::new(RefCell::new(Vec::new()))));
                    } else {
""" + alloc + """
                    }""")
        change(vm, '                ("java/lang/Object", _) => return Ok(Value::Unit),',
               """                ("java/util/EnumMap", Some(Value::Map(dest))) => {
                    if let Some(Value::Map(src)) = arguments.first() {
                        let entries = src.borrow().clone();
                        *dest.borrow_mut() = entries;
                    }
                    return Ok(Value::Unit);
                }
                ("java/lang/Object", _) => return Ok(Value::Unit),""")
    height = root / "crates/hzr-export/src/mob_height.rs"
    change(height, '        "minecraft:pointed_dripstone" | "minecraft:sulfur_spike" => {',
           """        "minecraft:big_dripleaf" => match values.get("tilt")?.as_str() {
            "none" | "unstable" => Some(column(16.0, 11.0, 15.0)),
            "partial" => Some(column(16.0, 11.0, 13.0)),
            "full" => Some(empty_shape()),
            _ => None,
        },
        "minecraft:icicle" | "minecraft:pointed_dripstone" | "minecraft:sulfur_spike" => {""")
    change(height, '            | "minecraft:sulfur_spike"',
           '            | "minecraft:sulfur_spike"\n            | "minecraft:icicle"\n            | "minecraft:big_dripleaf"')
    flags = root / "crates/hzr-export/src/shape_flags.rs"
    change(flags, "    if seen != 1_286 {",
           """    let expected = hzr_export_shapes::block::registry(jar_path)?.len();
    if seen != expected {""")
    change(flags, "produced {seen} blocks, expected 1,286", "produced {seen} blocks, expected {expected}")
    for module in ("commands_data.rs", "commands_more.rs"):
        commands = root / "crates/hzr-export/src" / module
        change(commands, "    let class = jar.class(ARGUMENT_INFOS)?;",
               """    let modern = !jar.files.contains_key(&format!("{ARGUMENT_INFOS}.class"));
    let class = jar.class(if modern {
        "net/minecraft/commands/arguments/SerializableArgumentTypes"
    } else {
        ARGUMENT_INFOS
    })?;""")
        change(commands, '                    if owner == class.name && name == "register" {',
               """                    let registry = if modern { "net/minecraft/core/Registry" } else { class.name.as_str() };
                    if owner == registry && name == "register" {""")
        anchor = """            0xb8 => {
                let index = u16_at(bytes, at + 1)?;
                if let Some((owner, name, _)) = classfile::method_ref(&class.constants, index) {
                    let registry ="""
        change(commands, anchor, """            0xb2 if modern => {
                let index = u16_at(bytes, at + 1)?;
                last_class = classfile::field_ref(&class.constants, index)
                    .filter(|(_, name, _)| name == "TYPE")
                    .map(|(owner, _, _)| owner);
            }
""" + anchor)
        change(commands, '    let initializer = commands_class\n        .method("<init>")',
               """    let registration = commands_class.method("registerVanillaCommands");
    let initializer = registration.or_else(|| commands_class.method("<init>"))""")
        change(commands, '    let instance = machine.heap.new_object(COMMANDS);',
               """    let instance = if registration.is_some() {
        let dispatcher = machine.heap.new_object(DISPATCHER);
        let root = machine.heap.new_node(Node {
            kind: NodeKind::Root, children: Vec::new(), command: false,
            permission: None, redirect: None,
        });
        machine.heap.set(&dispatcher, "root", Value::Node(root));
        dispatcher
    } else {
        machine.heap.new_object(COMMANDS)
    };""")
        change(commands, '    let dispatcher = machine.heap.get(&instance, "dispatcher");',
               """    let dispatcher = if registration.is_some() {
        instance
    } else {
        machine.heap.get(&instance, "dispatcher")
    };""")
        change(commands, '        if let Err(_error) = self.init_class(&owner) {',
               '        if owner != "net/minecraft/commands/CommandPermissionLevels" && self.init_class(&owner).is_err() {')
        change(commands, '            COMMANDS => match name.as_str() {',
               '            COMMANDS | "net/minecraft/commands/CommandPermissionLevels" => match name.as_str() {')
    sounds = root / "crates/hzr-export/src/behaviour_fields_finish.rs"
    change(sounds, "struct Jar {", "struct Jar {\n    archive: std::sync::Arc<hzr_export_shapes::JarFiles>,")
    change(sounds, "        Ok(Jar {", "        Ok(Jar {\n            archive: hzr_export_shapes::JarFiles::open(path)?,")
    change(sounds, "    let class = jar\n        .class(SOUND_TYPE)", """    if !jar.files.contains_key(SOUND_TYPE) {
        let mut sets = BTreeMap::new();
        for (path, bytes) in jar.archive.iter() {
            let Some(id) = path.strip_prefix("data/minecraft/block_sound_set/")
                .and_then(|p| p.strip_suffix(".json")) else { continue };
            let data: Value = serde_json::from_slice(bytes).map_err(|e| format!("{path}: {e}"))?;
            // Only complete break/place pairs can populate a block-set record.
            // Optional events (e.g. dried_ghast) must not acquire a synthetic sound.
            if data.get("break_sound").is_none() || data.get("place_sound").is_none() {
                continue;
            }
            let event = |key: &str| data[key].as_str().or_else(|| data[key]["sound_id"].as_str())
                .map(str::to_owned).ok_or_else(|| format!("{path}: invalid {key}"));
            sets.insert(id.to_ascii_uppercase(), SoundTypeRecord {
                volume: data["volume"].as_f64().unwrap_or(1.0) as f32,
                pitch: data["pitch"].as_f64().unwrap_or(1.0) as f32,
                break_id: event("break_sound")?,
                place_id: event("place_sound")?,
            });
        }
        if sets.is_empty() { return Err("missing block sound sets".into()); }
        return Ok(sets);
    }
    let class = jar
        .class(SOUND_TYPE)""")
    render = root / "crates/hzr-export/src/render_full.rs"
    change(render, '            "IronBarsBlock" => Ok("bars"),',
           '            "IceBlock" => Ok("ice"),\n            "IronBarsBlock" => Ok("bars"),')
    change(render, "    pub bars_tag: bool,", "    pub bars_tag: bool,\n    pub face_occluding_ice_tag: bool,")
    change(render, "    let bars = bars_members(&files)?;", """    let bars = bars_members(&files)?;
    let mut ice = std::collections::BTreeSet::new();
    if let Some(data) = files.text("data/minecraft/tags/block/face_occluding_ice_blocks.json") {
        let tag: Value = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        for value in tag["values"].as_array().ok_or("invalid ice tag")? {
            let id = value.as_str().filter(|id| !id.starts_with('#')).ok_or("unsupported ice tag member")?;
            ice.insert(id.to_owned());
        }
    }""")
    change(render, "                bars_tag,\n                default,",
           "                bars_tag,\n                face_occluding_ice_tag: ice.contains(&block.id),\n                default,")
    change(render, '        row.insert("bars_tag".into(), Value::Bool(definition.bars_tag));',
           """        row.insert("bars_tag".into(), Value::Bool(definition.bars_tag));
        row.insert("face_occluding_ice_tag".into(), Value::Bool(definition.face_occluding_ice_tag));""")
    change(render, r'\"bars_tag\":{},', r'\"bars_tag\":{},\"face_occluding_ice_tag\":{},')
    change(render, "definition.bars_tag, definition.rule", "definition.bars_tag, definition.face_occluding_ice_tag, definition.rule")
    device = root / "crates/hzr-device/src/lib.rs"
    change(device, '    let manifest = serde_json::json!({\n        "schema": 7,\n        "minecraft": "26.4.1",\n        "data_version": 5141,',
           '    let (game, data_version) = jar::resource_identity(client_jar)?;\n    let manifest = serde_json::json!({\n        "schema": 7,\n        "minecraft": game,\n        "data_version": data_version,')
    shutil.copyfile(Path(__file__).with_name("verify_render.rs"), device.with_name("verify_render.rs"))
    change(device, 'use hzr_fetch::{bundle as staging,', 'mod verify_render;\nuse hzr_fetch::{bundle as staging,')
    render_check = """        if table == "occlusion.nbt" {
            let manifest: serde_json::Value = serde_json::from_slice(&read(&out.join("horizon-resources.json"))?)
                .map_err(|e| e.to_string())?;
            let version = match (manifest["minecraft"].as_str(), manifest["data_version"].as_i64()) {
                (Some("26.3"), Some(5023)) => 5023,
                (Some("26.4.1"), Some(5141)) => 5141,
                _ => return Err("resource identity mismatch".into()),
            };
            let render = serde_json::from_slice(&read(&out.join("render-definitions.json"))?)
                .map_err(|e| format!("render-definitions.json: {e}"))?;
            verify_render::verify(&bytes, &entries, version, &blocks, blocks_with_states, &render)?;
        }
        counts.tables += 1;"""
    current = device.read_text("utf8")
    if 'if table == "occlusion.nbt" {' not in current:
        change(device, "        counts.tables += 1;", render_check)
    elif current.count("verify_render::verify(&bytes, &entries, version, &blocks, blocks_with_states, &render)?;") != 1:
        raise ValueError("review resource table verification")
    shutil.copyfile(Path(__file__).with_name("resource_recovery.rs"), device.with_name("resource_recovery.rs"))
    change(device, "mod verify_render;", "mod resource_recovery;\nmod verify_render;")
    change(device, '    for leftover in [&staging, &parent.join(format!(".{name}.previous"))] {',
           """    resource_recovery::recover(out, &parent.join(format!(".{name}.previous")))?;
    for leftover in [&staging] {""", 2)
    change(device, '    let backup = parent.join(format!(".{name}.previous"));',
           """    let backup = parent.join(format!(".{name}.previous"));
    resource_recovery::recover(out, &backup)?;""")
    change(device, "            let _ = fs::rename(&backup, out);",
           """            fs::rename(&backup, out).map_err(|restore|
                format!("{}: {error}; restore {}: {restore}", out.display(), backup.display()))?;""")
    assets = root / "crates/horizon-client-render/src/assets.rs"
    change(assets, '    DATA_VERSION,', '    save_session,')
    change(assets, 'manifest.data_version != i64::from(DATA_VERSION)',
           'manifest.data_version != i64::from(save_session::version())')
    # Keep the public native constants intact for existing mods. Runtime
    # compatibility checks, overlays and download headers use the installed game.
    render = root / "crates/horizon-client-render/src"
    formats = "horizon_world::save_session::pack_formats()"
    packs = render / "packs.rs"
    for old in ("compatibility_for(meta, RESOURCE_FORMAT)", "let current = RESOURCE_FORMAT;",
                "pack_for(id, title, source, RESOURCE_FORMAT)", "folder(packs_dir, RESOURCE_FORMAT)"):
        change(packs, old, old.replace("RESOURCE_FORMAT", formats + ".resources"))
    # A missing upper minor includes every minor. An explicit [97, 0]
    # excludes 97.1, just like the standard overlays_for decoder.
    text = packs.read_text(encoding="utf8")
    if "fn format_of(" in text:
        if text.count("format_of(") != 3:
            raise ValueError("review overlay format helpers")
        start = text.index("fn format_of(")
        end = text.index("/// `PackFormat`: major and minor.", start)
        packs.write_bytes((text[:start] + text[end:]).encode())
    change(packs, 'format_of(&entry["min_format"]),', 'format_codec(&entry["min_format"], 0),')
    change(packs, 'format_of(&entry["max_format"]),',
           'format_codec(&entry["max_format"], i64::from(i32::MAX)),')
    change(packs, "return min <= current && current <= (max.0, if max.1 == 0 { i64::MAX } else { max.1 });",
           "return min <= current && current <= max;")
    for path, count in [(packs, 2), (render / "datapack.rs", 4), (client / "title.rs", 1)]:
        change(path, "horizon_core::version::DATA_PACK_FORMAT", formats + ".data", count)
    for path in (client / "game/modding/pack_finders/mod.rs", client / "game/runtime/launch_api.rs"):
        for kind, field in [("RESOURCE", "resources"), ("DATA", "data")]:
            change(path, f"horizon_core::version::{kind}_PACK_FORMAT", formats + "." + field,
                   2 if path.name == "launch_api.rs" and kind == "RESOURCE" else 1)
    change(client / "game/administration/functions.rs",
           "let pack_format = horizon_core::version::DATA_PACK_FORMAT.0;",
           f"let pack_format = {formats}.data.0;")
    for source in ("options.rs", "startup_menu.rs"):
        change(client / "game/interface" / source,
               "browser.download(i, &dir, horizon_core::VANILLA_VERSION);",
               "browser.download(i, &dir, horizon_world::save_session::name());")
    # Bind account requests to the creating session, including background uploads.
    realms = client / "realms/client.rs"
    change(realms, "pub struct RealmsClient {", """pub struct RealmsClient {
    release: horizon_world::save_session::PackFormats,""")
    change(realms, "player_uuid: session.uuid,", f"player_uuid: session.uuid,\n            release: {formats},")
    change(realms, "version::VANILLA_VERSION\n", "self.release.game\n")
    change(realms, "version::VANILLA_VERSION,", "self.release.game,")
    change(realms, "version::VERSION_ID.to_owned()", "self.release.game.to_owned()")
    text = realms.read_text(encoding="utf8")
    old_text, new_text = "version::PROTOCOL_VERSION.to_string()", "self.release.protocol.to_string()"
    if new_text not in text and text.count(old_text) >= 1:
        # The first occurrence is RealmsClient::headers; later ones are unit tests.
        realms.write_bytes(text.replace(old_text, new_text, 1).encode())

    # MCPR play packets have already passed through the native adapter. Keep
    # the packet codec id, but identify the game rather than the launcher build.
    change(client / "game/runtime/replay.rs", "horizon_core::release::VERSION.into()",
           "horizon_world::save_session::name().into()")
    change(client / "studio/mcpr.rs", "mcversion: horizon_core::VANILLA_VERSION.to_owned()",
           "mcversion: horizon_world::save_session::name().to_owned()")

    command = gameplay / "commands/version.rs"
    change(command, """use horizon_core::version::{
    BUILD_TIME, DATA_PACK_FORMAT, DATA_VERSION, RESOURCE_PACK_FORMAT, STABLE, VANILLA_VERSION,
    VERSION_ID,
};""", "use horizon_core::version::STABLE;")
    change(command, "pub fn version_lines(protocol: i32) -> Vec<Text> {", """pub fn version_lines(protocol: i32) -> Vec<Text> {
    let release = horizon_world::save_session::pack_formats();""")
    for old, new in [("DATA_VERSION", "data_version"), ("BUILD_TIME", "build_time"),
                     ("RESOURCE_PACK_FORMAT", "resources"), ("DATA_PACK_FORMAT", "data")]:
        change(command, "(" + old + ")", "(release." + new + ")")
    change(command, '("commands.version.id", vec![Text::literal(VERSION_ID)])',
           '("commands.version.id", vec![Text::literal(release.game)])')
    change(command, 'vec![Text::literal(VANILLA_VERSION)],', 'vec![Text::literal(release.game)],')
    change(client / "game/administration/commands/extra.rs",
           "version::version_lines(horizon_protocol::PROTOCOL_VERSION)",
           f"version::version_lines({formats}.protocol)")
    headers = client / "server_packs/download.rs"
    change(headers, "use horizon_core::version::{RESOURCE_PACK_FORMAT, VANILLA_VERSION, VERSION_ID};",
           f"let session = {formats};")
    for old, new in [('("X-Minecraft-Version", VANILLA_VERSION.to_owned())', '("X-Minecraft-Version", session.game.to_owned())'),
                     ('("X-Minecraft-Version-ID", VERSION_ID.to_owned())', '("X-Minecraft-Version-ID", session.game.to_owned())'),
                     ("RESOURCE_PACK_FORMAT.0, RESOURCE_PACK_FORMAT.1", "session.resources.0, session.resources.1"),
                     ('format!("Minecraft Java/{VANILLA_VERSION}")', 'format!("Minecraft Java/{}", session.game)')]:
        change(headers, old, new)
    for source in ("title/draw.rs", "lan/conn.rs", "game/runtime/launch_api.rs",
                   "game/world/world_session.rs", "game/interface/dedicated/mod.rs"):
        change(client / source, "horizon_core::VANILLA_VERSION", "horizon_world::save_session::name()")
    change(client / "debug_entries.rs", "horizon_core::version::DATA_VERSION.into()",
           "horizon_world::save_session::version().into()")
    change(client / "save.rs", "|| VERSION_NAME.to_string()", "|| horizon_world::save_session::name().to_string()")
    target = "horizon_world::save_session::version()"
    save = client / "save.rs"
    stamped = "save_session::level_stamp(&data)" in save.read_text(encoding="utf8")
    change(save, "Tag::Int(WORLD_DATA_VERSION)", f"Tag::Int({target})", 7 if stamped else 11)
    change(save, "i64::from(WORLD_DATA_VERSION)", f"i64::from({target})", 3)
    if not stamped:
        change(save, "string(horizon_world::WORLD_VERSION_NAME)", "string(horizon_world::save_session::name())")
    pin_level_stamp(save)
    change(client / "save/saved_data.rs", "pack_nbt::pack_saved(data, WORLD_DATA_VERSION,",
           f"pack_nbt::pack_saved(data, {target},")
    change(client / "save/saved_data.rs", "use super::{Tag, WORLD_DATA_VERSION, read_saved_dat, write_dat};",
           "use super::{Tag, read_saved_dat, write_dat};")
    change(client / "save/damaged_entities.rs", "Some(WORLD_DATA_VERSION.into())", f"Some({target}.into())")
    change(gameplay / "stats.rs", '"DataVersion": horizon_world::WORLD_DATA_VERSION,',
           f'"DataVersion": {target},')
    for source in ("interface/advancements/mod.rs", "interface/dedicated/transfer.rs",
                   "modding/native_player_data.rs", "network/lan/advancement_records.rs", "world/autosave.rs"):
        change(client / "game" / source, ".to_json(&self.adv.tree, horizon_world::WORLD_DATA_VERSION)",
               f".to_json(&self.adv.tree, {target})")

    # The selected profile owns auxiliary save headers as well as level.dat.
    for source, count in (
        ("command_storage.rs", 1), ("stopwatches.rs", 1),
        ("game/administration/functions.rs", 1), ("game/administration/structure_blocks.rs", 2),
        ("game/blocks/maps/mod.rs", 2), ("game/interface/bossbars.rs", 1),
        ("game/interface/chat.rs", 1), ("game/interface/scoreboard/mod.rs", 2),
        ("game/items/trading.rs", 1), ("game/mobs/dragon.rs", 1),
        ("game/mobs/raids/mod.rs", 1), ("game/world/carrier_transfers.rs", 1),
        ("game/modding/native_datafix.rs", 1),
    ):
        change(client / source, "horizon_world::WORLD_DATA_VERSION", target, count)
    change(gameplay / "wandering_trader.rs", "horizon_world::WORLD_DATA_VERSION", target)
    change(client / "save/preset_generation.rs", "Tag::Int(WORLD_DATA_VERSION)", f"Tag::Int({target})")
    hotbar = client / "hotbar.rs"
    change(hotbar, "horizon_world::WORLD_DATA_VERSION", target, 2)
    change(hotbar, "const LAST_STACK_FIXER: i32 = 5125;",
           "let last_stack_fixer = horizon_world::save_session::last_stack_fixer();")
    change(hotbar, "version < LAST_STACK_FIXER", "version < last_stack_fixer")

    # Never run modern component migrations and then label their output 26.3.
    fix = world / "datafix/mod.rs"
    change(fix, ", CURRENT);", ", crate::save_session::version());", 7)
    single = world / "datafix/single.rs"
    pin_single_target(single)
    change(single, "({CURRENT})\"", "({})\", crate::save_session::version()")
    change(single, "use super::{CURRENT, Ty, key, schema, update};",
           "#[cfg(test)]\nuse super::CURRENT;\nuse super::{Ty, key, schema, update};")
    # Implicit file entry points must agree with the explicit world upgrader.
    # Keep CURRENT for host capability checks and explicit target validation.
    for call in (
        "read_saved_data(&path, Ty::SavedWorldGenSettings, CURRENT)",
        "fix_world_files_deferred(base, &UpgradeProgress::new(), CURRENT)",
        "update(Ty::WorldGenSettings, &mut settings, V, CURRENT)",
        "Ty::SavedWorldGenSettings,\n        CURRENT,",
        "upgrade_json_to(path, ty, CURRENT)",
        "upgrade_world_data_to(base, progress, cancelable, regions, CURRENT)",
        "upgrade_world_to(base, progress, CURRENT)",
        "data_files_need_upgrade_to(base, CURRENT)",
    ):
        change(files, call, call.replace("CURRENT", "crate::save_session::version()"))

    # A JAR is prepared before the game is admitted. Bind its identity to
    # this export's existing worker session, independent of any parked game.
    crates = root / "crates"
    session = crates / "hzr-export-shapes/src/session.rs"
    change(session, "    jar: PathBuf,", "    jar: PathBuf,\n    data_version: Option<i32>,")
    change(session, "    pub fn new(jar: &Path) -> Arc<Self> {", """    pub fn for_game(jar: &Path, data_version: i32) -> Arc<Self> {
        Arc::new(Self { jar: jar.to_owned(), data_version: Some(data_version), ..Self::default() })
    }

    pub fn data_version() -> i32 {
        // Preserve the standalone 26.3 export tools' original default.
        ACTIVE.with(|slot| slot.borrow().as_ref().and_then(|s| s.data_version).unwrap_or(5023))
    }

    pub fn new(jar: &Path) -> Arc<Self> {""")
    change(device.with_name("tables.rs"), "let session = hzr_export_shapes::Session::new(client_jar);",
           "let (_, version) = hzr_fetch::jar::resource_identity(client_jar)?;\n    let session = hzr_export_shapes::Session::for_game(client_jar, version);")
    install_damage_session(device)
    export = crates / "hzr-export/src"
    stamp = "hzr_export_shapes::Session::data_version()"
    change(export / "lib.rs", "Value::Number(5023.into())", f"Value::Number({stamp}.into())")
    change(export / "shape.rs", "write_int(&mut out, DATA_VERSION);", f"write_int(&mut out, {stamp});", 2)
    for source in ("shape_final.rs", "geometry.rs"):
        change(export / source, "data_version: DATA_VERSION,", f"data_version: {stamp},")

    for source in ("block_properties.rs", "collision.rs", "movement_properties.rs", "registry.rs",
                   "attributes/entity.rs", "damage_source.rs", "effect_particles.rs", "item_use_catalog.rs"):
        path = world / source
        if source in ("block_properties.rs", "collision.rs", "movement_properties.rs", "registry.rs"):
            change(path, "Some(&Tag::Int(DATA_VERSION))", "Some(&Tag::Int(crate::save_session::version()))")
        else:
            change(path, "i64::from(DATA_VERSION)", "i64::from(crate::save_session::version())")
        if source == "attributes/entity.rs":
            change(path, '"data_version": DATA_VERSION,', '"data_version": crate::DATA_VERSION,')
        if source in ("registry.rs", "attributes/entity.rs", "effect_particles.rs", "item_use_catalog.rs"):
            change(path, "crate::{DATA_VERSION, compression::invalid" if source != "registry.rs" else "crate::{DATA_VERSION, chunk::BlockState",
                   "crate::{compression::invalid" if source != "registry.rs" else "crate::{chunk::BlockState")
        else:
            indent = "    " if source == "damage_source.rs" else "        "
            if indent + "DATA_VERSION,\n" in path.read_text(encoding="utf8"):
                path.write_bytes(path.read_text(encoding="utf8").replace(indent + "DATA_VERSION,\n", "").encode())
    change(assets.with_name("options_file.rs"), "horizon_world::DATA_VERSION", target)
    change(assets.with_name("server_terrain.rs"), "Tag::Int(DATA_VERSION)", f"Tag::Int({target})", 3)
    for source, count in (("save/far_summaries.rs", 6), ("lan/arrivals.rs", 3), ("lan/import.rs", 2)):
        change(client / source, "horizon_world::DATA_VERSION", target, count)
    change(assets.with_name("server_terrain.rs"), "        DATA_VERSION,\n", "        /* version follows the resource session */\n")
    change(assets.with_name("server_terrain.rs"), "use crate::{\n    blocks::BlockFacts,",
           "#[cfg(test)]\nuse horizon_world::DATA_VERSION;\nuse crate::{\n    blocks::BlockFacts,")
    change(session, "#[cfg(test)]\nmod tests {", """#[cfg(test)]
#[test]
fn simultaneous_resource_versions() {
    use crate::shape::{Tables, movement_nbt, block_properties_nbt};
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for version in [5023_i32, 5141] {
            let barrier = &barrier;
            scope.spawn(move || {
                let jar = Path::new("client.jar");
                let session = Session::for_game(jar, version);
                session.enter(|| {
                    barrier.wait();
                    let tables = Tables { blocks: vec![] };
                    for bytes in [movement_nbt(&tables), block_properties_nbt(&tables)] {
                        let mut expected = b"DataVersion".to_vec();
                        expected.extend(version.to_be_bytes());
                        assert!(bytes.windows(expected.len()).any(|v| v == expected));
                    }
                    Session::new(jar).enter(|| assert_eq!(Session::data_version(), 5023));
                    assert_eq!(Session::data_version(), version);
                });
                assert_eq!(Session::data_version(), 5023);
            });
        }
    });
}

#[cfg(test)]
mod tests {""")
    # Invalidate old shared-host caches whose manifest was correct but whose
    # individual tables could still be stamped with the other game's version.
    # Schema 1 omitted the ice visibility flag required by the renderer.
    if '"nclr_table_schema": 1,' in device.read_text(encoding="utf8"):
        change(device, '"nclr_table_schema": 1,', '"nclr_table_schema": 2,')
    change(device, '        "minecraft": game,\n        "data_version": data_version,',
           '        "minecraft": game,\n        "data_version": data_version,\n        "nclr_table_schema": 2,')
