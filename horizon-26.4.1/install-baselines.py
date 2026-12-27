"""Install the shared pack runtime and mod import adapter in both prepared trees."""
from pathlib import Path
import hashlib
import re
import runpy
import shutil
import sys

INTERACTIONS = {'start': '833249c570d6cb42a508ceae7e267603590f771160937732cf88658077c44eaf', 'continue_destroy': 'd559a195f82d1c3e06a316c3885d37b74dcdcdedda62b031687e6bef168ff4b2', 'start_attack': 'be88190bce1f9731c0656fb4cd5d5b8541ab1d89ec6dbe9495574858de28f86b', 'start_use_item': '6573ae67b0333eddca28e51fb1fe72cd5092ac89d5578fdd3d8d684525cde52a'}

HERE = Path(__file__).resolve().parent


def install_login(client):
    path = client / "net.rs"
    src = path.read_text(encoding="utf8")
    edits = [
        ("mod known_packs;", "mod known_packs;\nmod pack_login;"),
        ("use horizon_protocol::buf::{Codec, Reader, Writer};", "use horizon_protocol::buf::{Reader, Writer};"),
        ("""let profile = login::GameProfile::read(&mut r).map_err(e)?;
                    let _session = r.uuid().map_err(e)?;""",
         "let (profile, _session) = pack_login::legacy_finished(&payload).map_err(e)?;"),
    ]
    if "mod pack_login;" not in src:
        for old, new in edits:
            if src.count(old) != 1:
                raise ValueError("unexpected modern login path: " + old)
            src = src.replace(old, new)
    if any(src.count(new) != 1 for _, new in edits):
        raise ValueError("incomplete legacy login integration")
    shutil.copyfile(HERE/"pack_login.rs", client/"net/pack_login.rs")
    path.write_bytes(src.encode())


def install_batch_ack(client):
    path = client / "lan/hub.rs"
    src = path.read_text(encoding="utf8")
    marker = "crate::hunger::baseline_rules::batch_ack("
    memory = "g.chunks_per_tick = MEMORY_CHUNKS_PER_TICK;"
    local = """g.chunks_per_tick = if crate::hunger::baseline_rules::network_session().1 == 777 {
                                MAX_CHUNKS_PER_TICK
                            } else {
                                MEMORY_CHUNKS_PER_TICK
                            };"""
    if local not in src:
        if src.count(memory) != 1:
            raise ValueError("review local batch cap")
        src = src.replace(memory, local)
    if src.count(marker) == 1:
        path.write_bytes(src.encode())
        return
    old = """                        let congested = chunk_is_throttled(g);
                        if congested {"""
    new = """                        let congested = chunk_is_throttled(g);
                        if let Some((rate, window)) = crate::hunger::baseline_rules::batch_ack(
                            requested, g.chunks_per_tick, congested, g.max_unacknowledged,
                        ) {
                            g.chunks_per_tick = rate;
                            g.max_unacknowledged = window;
                        } else if congested {"""
    if marker in src or src.count(old) != 1:
        raise ValueError("review ChunkBatchReceived feedback")
    path.write_bytes(src.replace(old, new).encode())


def install_ingress(client):
    path = client / "game/network/remote/raw_ingress.rs"
    source = path.read_text(encoding="utf8")
    if "baseline_rules::ingress_turn(" in source:
        return
    edits = [
        ("        let overdue = r", """        let (max_age, normal_budget, catchup_budget) =
            horizon_client::hunger::baseline_rules::ingress_budget()
                .unwrap_or((BACKLOG_LIMIT, CHUNK_PACKETS_PER_FRAME, OVERDUE_CHUNK_PACKETS_PER_FRAME));
        let overdue = r"""),
        ("since.elapsed() >= BACKLOG_LIMIT", "since.elapsed() >= max_age"),
        ("            OVERDUE_CHUNK_PACKETS_PER_FRAME\n        } else {\n            CHUNK_PACKETS_PER_FRAME",
         "            catchup_budget\n        } else {\n            normal_budget"),
        ("if backlog_item_overdue(queued_at, Instant::now()) {\n                OVERDUE_CHUNK_PACKETS_PER_FRAME",
         "if queued_at.elapsed() >= max_age {\n                catchup_budget"),
        ("#[inline(always)]\nfn backlog_item_overdue", "#[cfg(test)]\n#[inline(always)]\nfn backlog_item_overdue"),
    ]
    if "baseline_rules::ingress_budget()" not in source:
        for before, after in edits:
            if source.count(before) != 1:
                raise ValueError("unexpected network ingress: " + before)
            source = source.replace(before, after)
    prior = """        let (max_age, normal_budget, catchup_budget) =
            horizon_client::hunger::baseline_rules::ingress_budget()
                .unwrap_or((BACKLOG_LIMIT, CHUNK_PACKETS_PER_FRAME, OVERDUE_CHUNK_PACKETS_PER_FRAME));
        let overdue = r
            .backlog_since
            .is_some_and(|since| since.elapsed() >= max_age);"""
    turn = """        let age = r.backlog_since.map(|since| since.elapsed()).unwrap_or_default();
        let (max_age, budget, catchup_budget) =
            horizon_client::hunger::baseline_rules::ingress_turn(age, events.len(), phase == Ingress::Frame)
                .unwrap_or_else(|| (BACKLOG_LIMIT, if age >= BACKLOG_LIMIT {
                    OVERDUE_CHUNK_PACKETS_PER_FRAME
                } else { CHUNK_PACKETS_PER_FRAME }, OVERDUE_CHUNK_PACKETS_PER_FRAME));"""
    old_budget = """        let budget = if overdue {
            catchup_budget
        } else {
            normal_budget
        };
"""
    if source.count(prior) != 1 or source.count(old_budget) != 1:
        raise ValueError("unexpected frame budget selection")
    source = source.replace(prior, turn).replace(old_budget, "")
    path.write_bytes(source.encode())


def install_dat_upgrade(src, modern):
    if "record_upgrade::upgrade_dat(" in src:
        return src
    native = "WORLD_DATA_VERSION" if modern else "DATA_VERSION"
    start = src.index("fn upgrade_tag(")
    end = src.index("\n}", start) + 2
    if hashlib.sha256(src[start:end].encode()).hexdigest() != ['c509d03f5911bc5ab451f4e1ccc7c4fc82c72c8ed386662086d19dbae5d08d9c', 'c673db986edfd4d2bcf1e1705129aceae4157089b50ea730949406f3a1ace441'][0 if modern else 1]:
        raise ValueError("review changed player and saved data upgrade")
    body = """fn upgrade_tag(tag: &mut Tag, default: i32, what: &str, ty: horizon_world::datafix::schema::Ty) {
    let target = crate::hunger::baseline_rules::save_target(NATIVE);
    if let Err(reason) = record_upgrade::upgrade_dat(tag, ty, default, target, |t| number(t.get("DataVersion"))) {
        log::warn!("Horizon: {what}: {reason}; it is read as saved");
    }
}""".replace("NATIVE", native)
    src = src[:start] + body + src[end:]
    bulk = "    horizon_world::datafix::files::upgrade_world_with(world, progress)"
    edits = [
        ("""upgrade_tag(tag, -1, "player file", |t| {
        horizon_world::datafix::update_player(t)
    });""", 'upgrade_tag(tag, -1, "player file", horizon_world::datafix::schema::Ty::Player);'),
        ("""upgrade_tag(&mut tag, 1343, "saved data", |t| {
            horizon_world::datafix::update_saved_data(ty, t)
        });""", 'upgrade_tag(&mut tag, 1343, "saved data", ty);'),
        (bulk, """    // The file fixer still stamps level.dat with its compiled version.
    if crate::hunger::baseline_rules::save_target(NATIVE) != NATIVE {
        return Err("world conversion requires the matching save codec".into());
    }
""".replace("NATIVE", native) + bulk),
    ]
    for old, new in edits:
        if src.count(old) != 1:
            raise ValueError("unexpected data upgrade call: " + old)
        src = src.replace(old, new)
    return src


def install_record_upgrade(client, modern):
    path = client/"save.rs"
    src = path.read_text(encoding="utf8")
    if "mod record_upgrade;" not in src:
        begin = src.index("fn upgrade_record<'a>")
        start = src.index("    let default = if folder == Folder::Poi", begin)
        stop = src.index("\n}", start)
        if hashlib.sha256(src[start:stop].encode()).hexdigest() != ['c8ba66ef89c19017098ab4553c491575704a593f35a8ad32d98583953cb3ed41', '4e67a3ad4d3567bcaf1364a0449fa326302b53ac8727cba19e9841beb098fc21'][0 if modern else 1]:
            raise ValueError("review changed region upgrade")
        native = "WORLD_DATA_VERSION" if modern else "DATA_VERSION"
        body = """    let kind = match folder {
        Folder::Region => RecordKind::Chunk,
        Folder::Entities => RecordKind::Entities,
        Folder::Poi => RecordKind::Poi,
    };
    let target = crate::hunger::baseline_rules::save_target(NATIVE);
    record_upgrade::upgrade(&mut record.tag, kind, target,
        |tag| number(tag.get("DataVersion")),
        || context().map(|c| (c.dimension.as_str(), c.generator.as_deref())),
    ).map_err(|message| message.into())""".replace("NATIVE", native)
        head = src[begin:start].replace("use horizon_world::datafix::{self, schema::Ty};", "use record_upgrade::RecordKind;")
        src = src[:begin] + head + body + src[stop:]
        src = src.replace("mod saved_data;", "mod saved_data;\nmod record_upgrade;")
    if src.count("record_upgrade::upgrade(") != 1 or src.count("mod record_upgrade;") != 1:
        raise ValueError("incomplete region upgrade integration")
    src = install_dat_upgrade(src, modern)
    if modern and "files::upgrade_world_to(world" not in src:
        start = src.index("    if version >= i64::from(WORLD_DATA_VERSION)")
        end = src.index("fn saved_data_version(", start)
        block = src[start:end]
        guard = block.index("    // The file fixer still stamps")
        call = "horizon_world::datafix::files::upgrade_world_with(world, progress)"
        block = (block[:guard] + "    horizon_world::datafix::files::upgrade_world_to(world, progress, target)"
                 + block[block.index(call, guard) + len(call):])
        if block.count("data_files_need_upgrade(world)") != 2 or block.count("i64::from(WORLD_DATA_VERSION)") != 2:
            raise ValueError("review world conversion checks")
        block = block.replace("data_files_need_upgrade(world)", "data_files_need_upgrade_to(world, target)")
        block = block.replace("i64::from(WORLD_DATA_VERSION)", "i64::from(target)")
        bind = "    let target = crate::hunger::baseline_rules::save_target(WORLD_DATA_VERSION);\n"
        marker = "pub fn needs_world_upgrade(world: &Path) -> bool {\n"
        src = src[:start] + bind + block.replace(marker, marker + bind) + src[end:]
    shutil.copyfile(HERE/"shared-core/record_upgrade.rs", client/"save/record_upgrade.rs")
    path.write_bytes(src.encode())


def install_saved_data(client, modern):
    path = client/"save/saved_data.rs"
    text = path.read_text(encoding="utf8")
    if "pack_nbt::unpack_saved(" in text and "pack_nbt::pack_saved(" in text:
        return
    digest = hashlib.sha256(text.rstrip().encode()).hexdigest()
    if digest != ("43ebe7f779040b6826817efd7a6b90ca65bb9e36fa3bef0a625b61aa88fe190d" if modern else "f4c18ec65c9bc0ec13f6f0e222a3c69337578c87be53098e050f72e5a0a3df74"):
        raise ValueError("review changed saved data envelope")
    read = "crate::version_rules::transform_saved_data_read(name, data)" if modern else 'crate::hunger::baseline_rules::transform_nbt("world_saved_data", name, data, false)'
    write = "crate::version_rules::transform_saved_data_write(name, data)" if modern else read.replace("false", "true")
    version = "WORLD_DATA_VERSION" if modern else "DATA_VERSION"
    begin = text.index("    let mut root = read_saved_dat" if modern else "    let root = read_saved_dat")
    stop = text.index(".or_else(|| {", begin)
    text = text[:begin] + "    pack_nbt::unpack_saved(read_saved_dat(&path)?, |data| " + read + ")" + text[stop:]
    begin = text.index("    let data = " + write)
    stop = text.index("\n}", begin)
    text = text[:begin] + ("    write_dat(&saved_data_path(world, name),\n"
        "        pack_nbt::pack_saved(data, " + version + ", |data| " + write + "))") + text[stop:]
    text = text.replace("use horizon_core::nbt::JavaString;\n", "").replace("use super::{", "use crate::hunger::baseline_rules::pack_nbt;\nuse super::{", 1)
    path.write_bytes(text.encode())


def install_nbt(client, modern):
    shutil.copyfile(HERE/"pack_nbt.rs", client/"pack_nbt.rs")
    # Upgrade previously prepared trees too, including the legacy marker path.
    path = client/"save.rs"
    src = path.read_text(encoding="utf8")
    old = ('record.tag = crate::version_rules::transform_chunk_read(record.tag.clone());' if modern else
           'record.tag = crate::hunger::baseline_rules::transform_nbt("chunk", "root", std::mem::replace(&mut record.tag, Tag::Int(0)), false);')
    read_hook = ('crate::version_rules' if modern else 'crate::hunger::baseline_rules') + '::transform_chunk_read(&mut record.tag);'
    if old in src:
        src = src.replace(old, read_hook)
        path.write_bytes(src.encode())
    if modern or '// NCLR session NBT' in src:
        if src.count(read_hook) != 1:
            raise ValueError("unexpected chunk read path")
    if modern:
        return
    call = "crate::hunger::baseline_rules::transform_nbt"
    edits = {
        "save/saved_data.rs": [
            ('root.get("data").cloned().or_else', 'root.get("data").cloned().map(|data| '+call+'("world_saved_data", name, data, false)).or_else',1),
            ('    write_dat(\n        &saved_data_path(world, name),', '    let data = '+call+'("world_saved_data", name, data, true);\n    write_dat(\n        &saved_data_path(world, name),',1)],
        "save.rs": [
            ('    }\n    root\n}', '    }\n    root.tag = '+call+'("chunk", "root", root.tag, true);\n    root\n}',3),
            ('    let default = if folder == Folder::Poi { 1945 } else { -1 };',
             '    if folder == Folder::Region {\n        ' + read_hook + '\n    }\n    let default = if folder == Folder::Poi { 1945 } else { -1 };',1),
            ('return Ok(record.tag().map(|tag| BackendChunk::Tag((*tag).clone())));',
             """return record.tag().map(|tag| {
                let mut root = (*tag).clone();
                self.upgrade_record(Folder::Region, &mut root)?;
                Ok(BackendChunk::Tag(root))
            }).transpose();""",1)],
        "save/far_regions.rs": [
            ('return record.tag().map(|tag| (*tag).clone());',
             """let mut root = record.tag().map(|tag| (*tag).clone())?;
            self.upgrade_record(Folder::Region, &mut root).ok()?;
            return Some(root);""",1)],
    }
    plan = {}
    for name, changes in edits.items():
        path = client/name
        text = path.read_text(encoding="utf8")
        if "// NCLR session NBT" in text:
            continue
        for old,new,count in changes:
            if text.count(old) != count:
                raise ValueError(f"unexpected {name} NBT anchor {old}: {text.count(old)}")
            text = text.replace(old,new)
        plan[path] = text+"\n// NCLR session NBT\n"
    for path,text in plan.items():
        path.write_bytes(text.encode())


def install_registry(client, modern):
    path = client / "net.rs"
    src = path.read_text(encoding="utf8")
    start = "            cfg::Clientbound::RegistryData(mut r) => {"
    end = "            cfg::Clientbound::UpdateTags(t)"
    rules = "crate::version_rules" if modern else "crate::hunger::baseline_rules"
    prepare = " type_attribute_values(r);" if modern else ""
    handler = """            cfg::Clientbound::RegistryData(r) => {
                let wire = writer.lock().unwrap().as_ref().map_or(PROTOCOL_VERSION, QueuedWriter::wire_protocol);
                registry_install::install(&mut registries, r, wire,
                    |wire, r| RULES::apply_registry_aliases(
                        wire, &r.registry, &mut r.entries, |e| &e.id, |e, id| e.id = id,
                    ),
                    |r| { fill_known_entries(r, resources.root());PREPARE },
                ).map_err(|error| match error {
                    registry_install::Failure::Alias(detail) => Reason::plain(detail),
                    registry_install::Failure::Limit(detail) => Reason::peer_limit(lang, detail),
                })?;
            }
""".replace("RULES", rules).replace("PREPARE", prepare)
    if "mod registry_install;" not in src:
        if src.count(start) != 1 or src.count("mod known_packs;") != 1:
            raise ValueError("unexpected configuration handler")
        begin = src.index(start)
        stop = src.index(end, begin)
        old = src[begin:stop]
        if hashlib.sha256(old.encode()).hexdigest() != ("97fe7432b1180e51ff2b1a13ea00f27743e6da63184c4e56758b4372894be6a1" if modern else "04bf09d79b1ad5989059a3eb2f145e6f297ef8f5136a52e0a1d3f15c6beff785"):
            raise ValueError("review registry handler before replacing it")
        src = (src[:begin] + handler + src[stop:]).replace("mod known_packs;", "mod registry_install;\nmod known_packs;")
    if src.count(handler) != 1:
        raise ValueError("incomplete registry integration")
    known = client / "net/known_packs.rs"
    text = known.read_text(encoding="utf8")
    old_select = """    let (namespace, id, version) = crate::lan::data::CORE_PACK;
    offered
        .into_iter()
        .filter(|p| p.namespace == namespace && p.id == id && p.version == version)
        .collect()"""
    previous = "    super::registry_install::known_core(offered, crate::hunger::baseline_rules::game_identity().1)"
    select = """    match crate::hunger::baseline_rules::negotiated_core() {
        Some(game) => super::registry_install::known_core(offered, game),
        None => Vec::new(),
    }"""
    if previous in text:
        old_select = previous
    if select not in text:
        if text.count(old_select) != 1:
            raise ValueError("review known pack selection")
        known.write_bytes(text.replace(old_select, select).encode())
    # Server resources belong to the native host. A legacy session on the
    # shared host must send full registry NBT, never relabel modern data.
    conn = client/"lan/conn.rs"
    server = conn.read_text(encoding="utf8").replace(
        "let offer_core = crate::hunger::baseline_rules::negotiated_core() == Some(CORE_PACK.2);",
        "let offer_core = crate::hunger::baseline_rules::offer_core(CORE_PACK.2);",
    )
    for before, after in (
        ("    let core = KnownPack {", """    let offer_core = crate::hunger::baseline_rules::offer_core(CORE_PACK.2);
    let core = KnownPack {"""),
        ("packs: vec![core.clone()],", "packs: if offer_core { vec![core.clone()] } else { Vec::new() },"),
        ("break p.packs == vec![core.clone()];", "break offer_core && p.packs == vec![core.clone()];"),
    ):
        if after not in server:
            if server.count(before) != 1:
                raise ValueError("review LAN registry negotiation")
            server = server.replace(before, after)
        if server.count(after) != 1:
            raise ValueError("ambiguous LAN registry negotiation")
    conn.write_bytes(server.encode())
    shutil.copyfile(HERE/"shared-core/registry_install.rs", client/"net/registry_install.rs")
    path.write_bytes(src.encode())


def install_aliases(client, modern):
    folder = client/"shared-core"
    folder.mkdir(exist_ok=True)
    shutil.copyfile(HERE/"shared-core/registry_snapshot.rs", folder/"registry_snapshot.rs")
    if modern:
        return
    net = client/"net.rs"
    save = client/"save.rs"
    src = net.read_text(encoding="utf8")
    ticks = save.read_text(encoding="utf8")
    anchor = "            cfg::Clientbound::RegistryData(mut r) => {"
    block = "            t.block_ids.get(n).map(|&i| u32::from(i))"
    fluid = 'extras.fluid_ticks = read_ticks(tag.get("fluid_ticks"), (x, z), fluid_id);'
    if "registry_install::install(" not in src and "baseline_rules::apply_registry_aliases(" not in src:
        if src.count(anchor) != 1:
            raise ValueError("unexpected legacy RegistryData handler")
        src = src.replace(anchor, anchor + """
                let wire = writer.lock().unwrap().as_ref().map_or(PROTOCOL_VERSION, QueuedWriter::wire_protocol);
                crate::hunger::baseline_rules::apply_registry_aliases(
                    wire, &r.registry, &mut r.entries, |e| &e.id, |e, id| e.id = id,
                ).map_err(Reason::plain)?;""")
    if "baseline_rules::saved_tick_id(" not in ticks:
        if ticks.count(block) != 1 or ticks.count(fluid) != 1:
            raise ValueError("unexpected legacy scheduled tick reader")
        ticks = ticks.replace(block, """            crate::hunger::baseline_rules::saved_tick_id("minecraft:block", n, |id| {
                t.block_ids.get(id).map(|&i| u32::from(i))
            })""").replace(fluid, """extras.fluid_ticks = read_ticks(tag.get("fluid_ticks"), (x, z), |n| {
            crate::hunger::baseline_rules::saved_tick_id("minecraft:fluid", n, fluid_id)
        });""")
    net.write_bytes(src.encode())
    save.write_bytes(ticks.encode())


# Only replace unmodified bridge tails published by the development branch.
PREVIOUS_BRIDGES = {
    "780f51aa805ce1ad8f1f84aef874f3bf2ee83007c0133531ac60876abb87c81c",
    "2e720394c4aee15414c1524b490649fd8b664c0636929bc45a5f2f67d4c0e0f0",
    "1960f91df3b6ab799a7a9d9bd3061c7fc43bf05d1fad95b52c8222927abfef3d",
    "2124d200622f0f645a8b0fdb7946996376b2a6e4220885b2befdde848a36c1cc",
    "7ae827b6331de46b1f011ef682fd5fa04f344b3edd86006502e884bb22bd0c13",  # 94ebb969
    "396785563a4dd21b7ee8289957b9a2c2f70b552c2bf00b0419a8e65345cc0901",  # d4911544
    "743f7416274f4f737f75865a7bbd002b640b1c51992cb2c5a6f7077f80bd3727",  # 3f06eb45
    "80e7c5a0aa1fdaca1405652730e422f9be288aa469e32e1cd47735a574566be9",  # 5f457f97
    "fc54b4dd0e6092458cafdec2adb5e98a566d86f80c4c9daeaa85f3eedc89ca7b",  # 32e1356c
    "be28b71ddb9f72645b83a5df7dd0e3e6faa55546a5f6caab5506d29ebb0281ca",  # 4a25b2d5
    "da761073670f68557f9c8c7df0634fa94412a570f559afeabada912704bdba2f",  # dd545364
    "1fdbb5bfe43303a62cd804cb76aeb4176599d11ed1922e576358db7dd67ba192",  # aa93f383
}


def install_bridge(ios, modern):
    symbol = "nclr_run_baseline_264" if modern else "nclr_run_baseline_263"
    existing = ios.read_text(encoding="utf8")
    bridge = BRIDGE.replace("RUN_BASELINE", symbol)
    if modern:
        shutil.copyfile(HERE / "resume_bridge.rs", ios.parent / "resume_bridge.rs")
        include = 'include!("resume_bridge.rs");'
        if include not in existing:
            if bridge in existing:
                existing = existing.replace(bridge, include + "\n" + bridge)
                ios.write_bytes(existing.encode())
                return
    if bridge in existing:
        return
    if symbol in existing:
        abi = existing.find("fn " + symbol + "_abi()")
        start = existing.rfind("#[unsafe(no_mangle)]", 0, abi)
        tail = existing[start:].strip().replace(symbol, "RUN_BASELINE")
        if abi < 0 or start < 0 or hashlib.sha256(tail.encode()).hexdigest() not in PREVIOUS_BRIDGES:
            raise ValueError("unrecognized baseline bridge, prepare a clean engine checkout")
        existing = existing[:start]
    if modern and include not in existing:
        existing += "\n" + include
    ios.write_bytes((existing + "\n" + bridge).encode())


def install_restart(client):
    entry = client / "entry.rs"
    loading = client / "game/runtime/loading_screen.rs"
    src = entry.read_text(encoding="utf8")
    body = loading.read_text(encoding="utf8")
    anchor = "pub mod ios_launcher {"
    include = '    include!("parked_restart.rs");'
    if include not in src:
        if src.count(anchor) != 1:
            raise ValueError("launcher state machine changed")
        src = src.replace(anchor, anchor + "\n" + include)
    if "ios_launcher::restart_inputs()" not in body:
        old = "next.options.clone(), settings, next.root.clone(), None, Instant::now(),"
        marker = "let App::Dormant(next) = self else { return false };"
        ready = "*self = App::Loading(loading);"
        if any(body.count(k) != 1 for k in (old, marker, ready)):
            raise ValueError("review changed dormant restart")
        body = body.replace(marker, marker + """
            let (options, root, commit) = match ios_launcher::restart_inputs() {
                Some((options, root, commit)) => (options, root, Some(commit)),
                None => (next.options.clone(), next.root.clone(), None),
            };""").replace(old, "options, settings, root, None, Instant::now(),")
        body = body.replace(ready, ready + "\n            if let Some(commit) = commit { commit(); }")
    mods = client / "game/modding/mods/mod.rs"
    code = mods.read_text(encoding="utf8")
    if "fn capture_session_registration(" not in code:
        start = "    (horizon_engine_slots::platform()?.install_registration_data)(\n"
        end = "        .with_entity_living(coverage::entity_type_is_living),\n    );\n    Ok(())"
        marker = "pub(super) fn install_registration_data(root: &Path) -> horizon_client::Result<()> {"
        if any(code.count(k) != 1 for k in (start, end, marker)):
            raise ValueError("review changed registration capture")
        code = code.replace(marker, marker + """
    (horizon_engine_slots::platform()?.install_registration_data)(capture_session_registration(root)?);
    Ok(())
}

pub(super) fn capture_session_registration(root: &Path) -> horizon_client::Result<mod_api::__private::RegistrationData> {""")
        code = code.replace(start, "    Ok(\n").replace(end, "        .with_entity_living(coverage::entity_type_is_living))")
    if "let pending_inventory =" not in body and "let commit = if let Some(stage)" not in body:
        marker = "None => (next.options.clone(), next.root.clone(), None),\n            };"
        done = "if let Some(commit) = commit { commit(); }"
        if body.count(marker) != 1 or body.count(done) != 1:
            raise ValueError("review changed restart transaction")
        body = body.replace(marker, marker + """
            let pending_inventory = if commit.is_some() {
                let Ok(data) = crate::game::mods::capture_session_registration(&root) else {
                    log::error!("NCLR: cannot capture replacement registration");
                    return false;
                };
                let Some(pending) = mod_api::__private::stage_registration(data) else {
                    log::error!("NCLR: registration unavailable");
                    return false;
                };
                Some(pending)
            } else { None };""")
        body = body.replace(done, "if let Some(pending) = pending_inventory { pending.commit(); }\n            " + done)
    save = client / "save/level_mods.rs"
    include = 'include!("pending_world_answer.rs");'
    shutil.copyfile(HERE / "pending_world_answer.rs", save.parent / "pending_world_answer.rs")
    if include not in save.read_text(encoding="utf8"):
        with save.open("ab") as f:
            f.write(("\n" + include + "\n").encode())
    if "let pending_answer =" not in body:
        marker = "let pending_inventory = if commit.is_some() {"
        done = "if let Some(pending) = pending_inventory { pending.commit(); }"
        if body.count(marker) != 1 or body.count(done) != 1:
            raise ValueError("review changed world transition")
        body = body.replace(marker, """let pending_answer = commit.as_ref().map(|_| horizon_client::save::level_mods::stage_world_answer());
            """ + marker)
        body = body.replace(done, done + "\n            if let Some(answer) = pending_answer { answer.commit(); }")
    if "let pending_inventory = if commit.is_some()" in body:
        body = body.replace("let pending_inventory = if commit.is_some()", "let commit = if let Some(stage) = commit")
        body = body.replace("mod_api::__private::stage_registration(data)", "stage(data)")
        body = body.replace("            if let Some(pending) = pending_inventory { pending.commit(); }\n", "")
    if "fn capture_registration_for" not in code:
        marker = "    let packages = mod_api::__private::loaded_mods();\n    let directory = Game::game_dir();"
        if code.count(marker) != 1 or code.count("            packages.ids(),") != 1:
            raise ValueError("review changed registration settings")
        code = code.replace(marker, """    let packages = mod_api::__private::loaded_mods();
    capture_registration_for(root, packages.ids())
}

fn capture_registration_for<'a>(root: &Path, ids: impl Iterator<Item = &'a str>)
    -> horizon_client::Result<mod_api::__private::RegistrationData> {
    let directory = Game::game_dir();""").replace("            packages.ids(),", "            ids,")
        code += """
// Re-read the destination switches just before renderer boot. Do not reuse
// the prior inventory or silently drop newly enabled code during a restart.
pub(super) fn restart_inventory(options: &mut super::Options, root: &Path, settings: &super::Settings)
    -> horizon_client::Result<(mod_api::__private::RegistrationData, Vec<mod_api::PackageInfo>)> {
    let home = std::env::current_dir()?.canonicalize()?;
    let target = options.game_dir.as_ref().ok_or("missing restart directory")?;
    if target.canonicalize()? != home { return Err("restart directory changed".into()); }
    let mods = &mut options.mods;
    let disabled = settings.mods.effective_disabled(&mods.native);
    mods.capture_code_switches(&disabled);
    mods.select(&home, &settings.mods.enabled);
    if !settings.mods.enabled.is_empty() || !mods.selected.is_empty() ||
        !mod_api::runtime::ParkedModSwitch::can_replace_callbacks() {
        return Err("mod selection changed during restart".into());
    }
    let packages = super::api_values::package_inventory(mods.native.packages(), &mods.selected, &[]);
    let data = capture_registration_for(root, packages.iter().map(|p| p.id()))?;
    Ok((data, packages))
}
"""
    if "crate::game::mods::restart_inventory(" not in body:
        body = body.replace("let (options, root, commit) = match ios_launcher::restart_inputs()",
                            "let (mut options, root, commit) = match ios_launcher::restart_inputs()")
        body = body.replace("let Ok(data) = crate::game::mods::capture_session_registration(&root)",
                            "let Ok((data, packages)) = crate::game::mods::restart_inventory(&mut options, &root)")
        body = body.replace("let Some(pending) = stage(data)", "let Some(pending) = stage(data, packages)")
    if "restart_inventory(&mut options, &root)" in body:
        start = body.index("            let pending_answer = commit.as_ref()")
        line = "            let settings = Settings::load(&Game::options_path());\n"
        end = body.index(line, start)
        body = body[:start] + line + body[start:end] + body[end+len(line):]
        body = body.replace("restart_inventory(&mut options, &root)", "restart_inventory(&mut options, &root, &settings)")
    mods.write_bytes(code.encode())
    shutil.copyfile(HERE / "parked_restart.rs", client / "parked_restart.rs")
    entry.write_bytes(src.encode())
    loading.write_bytes(body.encode())
    runpy.run_path(str(HERE / "install-session-overlay.py"))["install"](client)


def install_autosave(client):
    path = client / "game.rs"
    src = path.read_text(encoding="utf8")
    old = "    i64::from((rate * 300.0) as i32).max(100)"
    new = """    horizon_client::hunger::baseline_rules::autosave_ticks(rate)
        .unwrap_or_else(|| i64::from((rate * 300.0) as i32).max(100))"""
    if new not in src:
        if src.count(old) != 1:
            raise ValueError("review autosave interval")
        path.write_bytes(src.replace(old, new).encode())


def install_weather(client):
    path = client / "game/world/levels.rs"
    src = path.read_text(encoding="utf8")
    native = "                self.world.weather.tick_timers(&mut self.world.random);"
    timers = """                let w = &mut self.world.weather;
                if let Some(((rain, raining), (thunder, thundering))) =
                    horizon_client::hunger::baseline_rules::weather_timers(
                        w.clear_time, w.rain_time, w.raining, w.thunder_time, w.thundering,
                    )
                {
                    w.rain_time = rain;
                    w.raining = raining;
                    w.thunder_time = thunder;
                    w.thundering = thundering;
                } else {
                    w.tick_timers(&mut self.world.random);
                }"""
    if timers not in src:
        if src.count(native) != 1:
            raise ValueError("review local weather timers")
        src = src.replace(native, timers)
        path.write_bytes(src.encode())
    old = "            self.world.weather.tick_levels();"
    new = """            let weather = &mut self.world.weather;
            if let Some((rain, thunder)) = horizon_client::hunger::baseline_rules::weather_levels(
                weather.rain_level.1, weather.raining, weather.thunder_level.1, weather.thundering,
            ) {
                weather.rain_level = (weather.rain_level.1, rain);
                weather.thunder_level = (weather.thunder_level.1, thunder);
            } else {
                weather.tick_levels();
            }"""
    if new not in src:
        if src.count(old) != 1:
            raise ValueError("review local weather step")
        path.write_bytes(src.replace(old, new).encode())


def install(root, core):
    assert core in ("26.3", "26.4.1")
    modern = core == "26.4.1"
    client = root/"crates/horizon-client/src"
    wasm = root/"crates/horizon-mod-wasm/src"
    ios = root/"crates/horizon-ios/src/lib.rs"
    if not modern:
        lib = wasm/"lib.rs"
        if "pub mod pack_logic;" not in lib.read_text(encoding="utf8"):
            with lib.open("ab") as f:
                f.write(b"\npub mod pack_logic;\n")
        shutil.copyfile(HERE/"pack_logic.rs",wasm/"pack_logic.rs")
        shutil.copyfile(HERE/"food_host.rs",wasm/"food_host.rs")
    shutil.copyfile(HERE/"dynamic_api.rs",wasm/"dynamic_api.rs")
    lib = wasm/"lib.rs"
    if "pub mod dynamic_api;" not in lib.read_text(encoding="utf8"):
        with lib.open("ab") as f:
            f.write(b"\npub mod dynamic_api;\n")
    # Keep all original horizon.* and env.* linkage intact.
    link = wasm/"link.rs"
    text = link.read_text(encoding="utf8")
    marker = 'match (module, name, import.ty()) {'
    if '("nclr_api", symbol,' not in text:
        if text.count(marker)!=1:
            raise ValueError("unexpected WASM import resolver")
        text=text.replace(marker,marker+"""
                        ("nclr_text", symbol, ExternType::Func(_)) => {
                            let call = crate::dynamic_api::bind_text(symbol).ok_or_else(unresolved)?;
                            Extern::Func(wasmtime::Func::wrap(&mut store,
                                move |mut caller: wasmtime::Caller<'_, T>, p:i32,n:i32,q:i32,cap:i32| {
                                    crate::dynamic_api::transfer(memory.data_mut(&mut caller),p,n,q,cap,&call)
                                }))
                        }
                        ("nclr_api", symbol, ExternType::Func(_)) => {
                            let call = crate::dynamic_api::bind(symbol).ok_or_else(unresolved)?;
                            Extern::Func(wasmtime::Func::wrap(&mut store,call))
                        }""")
        link.write_bytes(text.encode())
    shutil.copyfile(HERE/"baseline_rules.rs",client/"baseline_rules.rs")
    shutil.copyfile(HERE/"regeneration.rs",client/"regeneration.rs")
    render = root/"crates/horizon-client-render/src"
    shutil.copyfile(HERE/"pack_pacing.rs", render/"pack_pacing.rs")
    render_lib = render/"lib.rs"
    if "pub mod pack_pacing;" not in render_lib.read_text(encoding="utf8"):
        with render_lib.open("ab") as f:
            f.write(b"\npub mod pack_pacing;\n")
    install_nbt(client, modern)
    install_saved_data(client, modern)
    install_record_upgrade(client, modern)
    if modern:
        runpy.run_path(str(HERE / "install-save-session.py"))["install"](root)
    runpy.run_path(str(HERE / "install-environment.py"))["install"](client, modern)
    install_aliases(client, modern)
    install_registry(client, modern)
    install_autosave(client)
    install_weather(client)
    if modern:
        install_login(client)
        install_restart(client)
        runpy.run_path(str(HERE / "install-session-hooks.py"))["install"](root/"crates/horizon-mod-vocab/src")
        runpy.run_path(str(HERE / "install-session-tables.py"))["install"](root/"crates/horizon-mod-vocab/src")
        runpy.run_path(str(HERE / "install-mod-report.py"))["install"](wasm)
        runpy.run_path(str(HERE / "install-mod-inventory.py"))["install"](root/"crates/horizon-mod-api/src")
    if modern:
        install_batch_ack(client)
    install_ingress(client)
    path = client/"hunger.rs"
    shutil.copyfile(HERE/"food_tick.inc",client/"food_tick.inc")
    if not modern:
        src = path.read_text(encoding="utf8")
        anchor = "        self.food_tick_full(context, level, resources, rules)"
        if 'include!("food_tick.inc")' not in src:
            if src.count(anchor) != 1 or "baseline_rules::food_step(" in src:
                raise ValueError("unexpected or stale 26.3 food tick")
            bridge = """        use self::baseline_rules::pack_food_tick;
        include!("food_tick.inc");
"""
            path.write_bytes(src.replace(anchor, bridge + anchor).encode())

    src = path.read_text(encoding="utf8")
    if "pub mod baseline_rules;" not in src:
        heal, food = ("pack.heal_ticks.unwrap_or(20)", "pack.food_ticks.unwrap_or(10)") if modern else ("20","10")
        first = f"if self.health.tick_count % {heal} == 0 {{"
        second = f"if self.health.tick_count % {food} == 0 && self.health.food.needs_food() {{"
        if src.count(first) != 1 or src.count(second) != 1:
            raise ValueError("unexpected hunger API")
        src = src.replace(first, f"let due = baseline_rules::due(self.health.tick_count, {heal}, {food});\n        if due & 1 != 0 {{")
        src = src.replace(second,"if due & 2 != 0 && self.health.food.needs_food() {")
        path.write_bytes((src+'\n#[path = "baseline_rules.rs"]\npub mod baseline_rules;\n').encode())
    src = path.read_text(encoding="utf8")
    if "baseline_rules::event(" not in src:
        for target,event,decl in [("self.health.food.add_exhaustion(amount);","exhaustion","let amount = "),
                                  ("let mut cancel = false;","heal","amount = ")]:
            if target not in src:
                raise ValueError("unexpected event hook")
            hook = (f'baseline_rules::event("{event}", amount, self.health.tick_count, '
                    'self.health.food.food as i32, self.health.food.saturation);')
            src = src.replace(target, decl+hook+"\n                "+target, 1)
        path.write_bytes(src.encode())
    actions = client/"first_person.rs"
    source = actions.read_text(encoding="utf8")
    if "mod nclr_interactions;" not in source:
        for method, digest in INTERACTIONS.items():
            match = re.search(r"(?ms)^    pub fn "+method+r"\(.*?^    }",source)
            if not match or hashlib.sha256(match[0].encode()).hexdigest()!=digest:
                raise ValueError("review changed interaction method: "+method)
            prefix = re.sub(r"(?:    ///[^\n]*\n)+\Z",lambda m:m[0].replace("    ///","    //"),source[:match.start()])
            source = prefix+"    nclr_interactions::shared_"+method+"!();"+source[match.end():]
        actions.write_bytes((source+'\n#[path = "interactions.rs"]\nmod nclr_interactions;\n').encode())
    shutil.copyfile(HERE/"interactions.rs",client/"interactions.rs")
    install_bridge(ios, modern)
    # Both prepared clients consume the same reviewed simulation/network/render
    # implementations, preserving each containing module's visibility and imports.
    runpy.run_path(str(HERE / "install-shared-core.py"))["install"](root, core)


BRIDGE = (HERE / "baseline_bridge.rs").read_text(encoding="utf8")

if __name__ == "__main__":
    install(Path(sys.argv[1]),sys.argv[2])
